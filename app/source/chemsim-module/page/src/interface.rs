//! The functions the WebAssembly file exports: [`crate::Module`] behind a flat C interface.
//!
//! JavaScript can hand a WebAssembly module only numbers. So everything larger goes through
//! the module's memory:
//!
//! - **In.** The caller asks for room with [`chemsim_alloc`], writes there (text as UTF-8,
//!   numbers as 64-bit floats), calls a function with the address and the length, and gives
//!   the room back with [`chemsim_free`].
//! - **Out.** A function leaves its result in the module: text in the *answer*
//!   ([`answer_ptr`]; the function that wrote it returns its length), numbers in the
//!   *numbers* ([`numbers_ptr`], [`numbers_len`]), and what went wrong in the *error*
//!   ([`error_ptr`], [`error_len`]). Each stays until the next function that writes it.
//!
//! There is one module with one world. Its first three groups of functions compute on the
//! thread that calls them: the door of the engine, the electronic structure of a molecule,
//! and a relaxation. The answer, the numbers and the error they leave are that thread's own.
//!
//! The fourth group hands work to two threads of the module, which it starts itself:
//! pictures (the electronic structure of a molecule, to be drawn) and relaxations
//! ([`crate::threads`]). An order comes back at once. What a thread has computed it tells
//! by calling a function its surroundings give it, on that thread: `picture_ready` and
//! `relaxation_at` of the import module `chemsim`. A thread of WebAssembly is another
//! instance of the file over the same memory, so those two are imported by every instance,
//! and called only in the instances that are those threads.
//!
//! Atomic numbers are handed over as 64-bit floats like every other number, so that the
//! caller has one kind of list to write.

use std::cell::RefCell;
use std::sync::{Mutex, OnceLock};

use chemsim_relax::State;

use crate::electrons::Also;
use crate::molecule::Molecule;
use crate::threads::{
    Picture, PictureKind, PictureOrder, Pictures, RelaxationAt, RelaxationKind, RelaxationOrder,
    Relaxations,
};
use crate::{Module, RelaxationLimits};

/// The module with the results it has left for the caller.
struct Loaded {
    module: Module,
    answer: String,
    numbers: Vec<f64>,
}

static LOADED: Mutex<Option<Loaded>> = Mutex::new(None);

thread_local! {
    /// What went wrong last on this thread.
    static ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

fn set_error(message: String) {
    ERROR.with(|error| {
        if let Ok(mut error) = error.try_borrow_mut() {
            *error = message;
        }
    });
}

/// A panic stops the module for good (WebAssembly has no way back from one). What it said
/// is left in the error, for the caller to show.
fn install_panic_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|info| set_error(format!("panic: {info}"))));
    });
}

/// Runs `action` on the module, which is made at the first call.
fn with_loaded<T>(action: impl FnOnce(&mut Loaded) -> T) -> T {
    install_panic_hook();
    let mut loaded = LOADED.lock().expect("the world is used from one thread");
    let loaded = loaded.get_or_insert_with(|| Loaded {
        module: Module::new(),
        answer: String::new(),
        numbers: Vec::new(),
    });
    action(loaded)
}

/// What the status of a function that computes means.
pub mod status {
    /// The result is in the numbers.
    pub const OK: i32 = 0;
    /// The electrons did not converge; the error says more.
    pub const NOT_CONVERGED: i32 = 1;
    /// It could not be computed; the error says why.
    pub const FAILED: i32 = 2;
}

/// What the state of a relaxation is written as.
pub mod relaxation_state {
    pub const GOING: i32 = 0;
    pub const CONVERGED: i32 = 1;
    pub const OUT_OF_STEPS: i32 = 2;
    /// The error says why.
    pub const FAILED: i32 = 3;
}

fn state_number(state: State) -> i32 {
    match state {
        State::Going => relaxation_state::GOING,
        State::Converged => relaxation_state::CONVERGED,
        State::OutOfSteps => relaxation_state::OUT_OF_STEPS,
        State::Failed(message) => {
            set_error(message);
            relaxation_state::FAILED
        }
    }
}

// ---- memory

/// Room for `bytes` bytes, aligned for 64-bit floats.
#[no_mangle]
pub extern "C" fn chemsim_alloc(bytes: usize) -> *mut u8 {
    let mut room = vec![0.0f64; bytes.div_ceil(8)];
    let address = room.as_mut_ptr();
    std::mem::forget(room);
    address.cast()
}

/// Gives back room got from [`chemsim_alloc`] with the same number of bytes.
///
/// # Safety
/// `address` came from [`chemsim_alloc`] called with `bytes`, and is not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn chemsim_free(address: *mut u8, bytes: usize) {
    let length = bytes.div_ceil(8);
    drop(Vec::from_raw_parts(address.cast::<f64>(), length, length));
}

/// Text the caller wrote into the module's memory.
///
/// # Safety
/// `address` points at `length` bytes the caller wrote.
unsafe fn text_at(address: *const u8, length: usize) -> String {
    let bytes = std::slice::from_raw_parts(address, length);
    String::from_utf8_lossy(bytes).into_owned()
}

/// A molecule the caller wrote into the module's memory.
///
/// # Safety
/// `atomic_numbers` points at `atom_count` floats and `positions` at three times as many.
unsafe fn molecule_at(
    atomic_numbers: *const f64,
    atom_count: usize,
    positions: *const f64,
    charge: i32,
    unpaired: i32,
) -> Molecule {
    let atomic_numbers = std::slice::from_raw_parts(atomic_numbers, atom_count);
    let positions = std::slice::from_raw_parts(positions, 3 * atom_count);
    Molecule {
        atomic_numbers: atomic_numbers
            .iter()
            .map(|&number| number as usize)
            .collect(),
        positions: positions
            .chunks_exact(3)
            .map(|atom| [atom[0], atom[1], atom[2]])
            .collect(),
        charge: i64::from(charge),
        // Negative: the lowest the electron count allows.
        unpaired: usize::try_from(unpaired).ok(),
    }
}

// ---- 1. the run

/// Calls a method of the engine by name. The three texts are the caller (who the journal
/// says acted: `user`, `ai`), the name of the method and its arguments as JSON. Leaves the
/// reply, JSON, in the answer and returns its length in bytes.
///
/// # Safety
/// Each address points at as many bytes as the length after it says.
#[no_mangle]
pub unsafe extern "C" fn engine_call(
    caller: *const u8,
    caller_length: usize,
    name: *const u8,
    name_length: usize,
    arguments: *const u8,
    arguments_length: usize,
) -> usize {
    let caller = text_at(caller, caller_length);
    let name = text_at(name, name_length);
    let arguments = text_at(arguments, arguments_length);
    with_loaded(|loaded| {
        loaded.answer = loaded.module.call(&caller, &name, &arguments);
        loaded.answer.len()
    })
}

/// Leaves the list of the engine's tools, as its MCP server lists them, in the answer (JSON)
/// and returns its length in bytes.
#[no_mangle]
pub extern "C" fn engine_tools() -> usize {
    with_loaded(|loaded| {
        loaded.answer = loaded.module.tools();
        loaded.answer.len()
    })
}

#[no_mangle]
pub extern "C" fn answer_ptr() -> *const u8 {
    with_loaded(|loaded| loaded.answer.as_ptr())
}

// ---- 2. electronic structure

/// Computes the electronic structure of a molecule and leaves it in the numbers (the layout
/// is in [`crate::electrons`]). Returns a [`status`].
///
/// `positions` are in bohr. `unpaired`: the number of unpaired electrons, negative for the
/// lowest the electron count allows. `calculator`: the calculator of a frame as JSON text.
/// `fresh` not zero: start from scratch and not from the electrons computed before.
/// `also`: what to work out beside the orbitals, as JSON text
/// ([`Also::read`](crate::electrons::Also::read)); no text asks for nothing.
///
/// # Safety
/// `atomic_numbers` points at `atom_count` floats, `positions` at three times as many,
/// `calculator` at `calculator_length` bytes and `also` at `also_length` bytes.
#[no_mangle]
pub unsafe extern "C" fn electrons_compute(
    atomic_numbers: *const f64,
    atom_count: usize,
    positions: *const f64,
    charge: i32,
    unpaired: i32,
    calculator: *const u8,
    calculator_length: usize,
    fresh: i32,
    also: *const u8,
    also_length: usize,
) -> i32 {
    let molecule = molecule_at(atomic_numbers, atom_count, positions, charge, unpaired);
    let calculator = text_at(calculator, calculator_length);
    let also = match Also::read(&text_at(also, also_length)) {
        Ok(also) => also,
        Err(message) => {
            set_error(message);
            return status::FAILED;
        }
    };
    with_loaded(|loaded| {
        let computed = loaded
            .module
            .electronic_structure(&molecule, &calculator, fresh != 0, &also);
        match computed {
            Ok(numbers) => {
                loaded.numbers = numbers;
                status::OK
            }
            Err(failure) => {
                set_error(failure.message);
                if failure.converged {
                    status::FAILED
                } else {
                    status::NOT_CONVERGED
                }
            }
        }
    })
}

#[no_mangle]
pub extern "C" fn numbers_ptr() -> *const f64 {
    with_loaded(|loaded| loaded.numbers.as_ptr())
}

/// How many numbers there are (not bytes).
#[no_mangle]
pub extern "C" fn numbers_len() -> usize {
    with_loaded(|loaded| loaded.numbers.len())
}

// ---- 3. relaxation

/// Starts relaxing a molecule, written as for [`electrons_compute`]. Returns a
/// [`relaxation_state`]: a molecule that cannot be computed where it is has failed already.
///
/// `largest_force`: the molecule is at its minimum when no component of the force on any
/// atom is larger, in hartree per bohr.
///
/// # Safety
/// As for [`electrons_compute`].
#[no_mangle]
pub unsafe extern "C" fn relax_start(
    atomic_numbers: *const f64,
    atom_count: usize,
    positions: *const f64,
    charge: i32,
    unpaired: i32,
    calculator: *const u8,
    calculator_length: usize,
    largest_force: f64,
    max_steps: u32,
) -> i32 {
    let molecule = molecule_at(atomic_numbers, atom_count, positions, charge, unpaired);
    let calculator = text_at(calculator, calculator_length);
    let limits = RelaxationLimits {
        largest_force,
        max_steps: max_steps as usize,
    };
    with_loaded(|loaded| {
        let state = loaded
            .module
            .start_relaxation(&molecule, &calculator, limits);
        state_number(state)
    })
}

/// Takes one step of the relaxation. Returns the [`relaxation_state`] after it.
#[no_mangle]
pub extern "C" fn relax_step() -> i32 {
    with_loaded(|loaded| state_number(loaded.module.step_relaxation()))
}

/// Leaves where the relaxation is in the numbers: the steps taken, the energy, the largest
/// component of the force, the number of atoms, then three numbers for the position of each
/// atom (atomic units). Returns a [`status`].
#[no_mangle]
pub extern "C" fn relax_read() -> i32 {
    with_loaded(|loaded| leave_numbers(loaded, |module| module.relaxation_numbers()))
}

/// Lets go of the relaxation.
#[no_mangle]
pub extern "C" fn relax_stop() {
    with_loaded(|loaded| loaded.module.stop_relaxation());
}

fn leave_numbers(
    loaded: &mut Loaded,
    read: impl FnOnce(&Module) -> Result<Vec<f64>, String>,
) -> i32 {
    match read(&loaded.module) {
        Ok(numbers) => {
            loaded.numbers = numbers;
            status::OK
        }
        Err(message) => {
            set_error(message);
            status::FAILED
        }
    }
}

// ---- 4. pictures and relaxations on threads of their own

/// What a thread tells its surroundings: in the WebAssembly file, by the two functions the
/// file imports.
#[cfg(target_family = "wasm")]
mod surroundings {
    #[link(wasm_import_module = "chemsim")]
    extern "C" {
        /// A picture was computed, or could not be. `kind` and `number` are those of its
        /// order. With `status` OK, `data` points at `length` numbers (the layout is in
        /// [`crate::electrons`]); with any other [`super::status`], at `length` bytes of
        /// text saying what went wrong. They stay where they are until this returns.
        pub fn picture_ready(
            kind: i32,
            number: u32,
            status: i32,
            data: *const u8,
            length: usize,
            milliseconds: f64,
        );

        /// Where a relaxation is. `state` is a [`super::relaxation_state`]. `numbers`
        /// points at `count` numbers (steps, energy, largest force, atom count, positions),
        /// none if the relaxation could not be started; `error` at `error_length` bytes of
        /// text when it has failed. They stay where they are until this returns.
        pub fn relaxation_at(
            kind: i32,
            number: u32,
            state: i32,
            numbers: *const f64,
            count: usize,
            error: *const u8,
            error_length: usize,
        );
    }
}

/// Built for the machine, for the tests, the file has no surroundings to tell.
#[cfg(not(target_family = "wasm"))]
mod surroundings {
    pub unsafe fn picture_ready(_: i32, _: u32, _: i32, _: *const u8, _: usize, _: f64) {}

    pub unsafe fn relaxation_at(
        _: i32,
        _: u32,
        _: i32,
        _: *const f64,
        _: usize,
        _: *const u8,
        _: usize,
    ) {
    }
}

/// What a picture is of, as a number.
pub mod picture_kind {
    /// A molecule at rest.
    pub const AT_REST: i32 = 0;
    /// A frame of the run.
    pub const OF_THE_RUN: i32 = 1;
    /// No picture is being computed.
    pub const NONE: i32 = -1;
}

/// How much of a relaxation is told of, as a number.
pub mod relaxation_kind {
    /// Where the molecule is after every step.
    pub const SHOWN: i32 = 0;
    /// Only where it arrives.
    pub const HIDDEN: i32 = 1;
}

fn picture_kind_number(kind: PictureKind) -> i32 {
    match kind {
        PictureKind::AtRest => picture_kind::AT_REST,
        PictureKind::OfTheRun => picture_kind::OF_THE_RUN,
    }
}

fn picture_kind_of(number: i32) -> PictureKind {
    if number == picture_kind::AT_REST {
        PictureKind::AtRest
    } else {
        PictureKind::OfTheRun
    }
}

fn tell_of_picture(picture: &Picture) {
    let kind = picture_kind_number(picture.kind);
    let number = picture.number;
    let milliseconds = picture.milliseconds;
    match picture.outcome {
        Ok(numbers) => unsafe {
            let data = numbers.as_ptr().cast();
            surroundings::picture_ready(kind, number, status::OK, data, numbers.len(), milliseconds);
        },
        Err(failure) => unsafe {
            let status = if failure.converged {
                status::FAILED
            } else {
                status::NOT_CONVERGED
            };
            let said = failure.message.as_bytes();
            surroundings::picture_ready(kind, number, status, said.as_ptr(), said.len(), milliseconds);
        },
    }
}

fn tell_of_relaxation(at: &RelaxationAt) {
    let kind = match at.kind {
        RelaxationKind::Shown => relaxation_kind::SHOWN,
        RelaxationKind::Hidden => relaxation_kind::HIDDEN,
    };
    let (state, said) = match at.state {
        State::Going => (relaxation_state::GOING, ""),
        State::Converged => (relaxation_state::CONVERGED, ""),
        State::OutOfSteps => (relaxation_state::OUT_OF_STEPS, ""),
        State::Failed(message) => (relaxation_state::FAILED, message.as_str()),
    };
    unsafe {
        surroundings::relaxation_at(
            kind,
            at.number,
            state,
            at.numbers.as_ptr(),
            at.numbers.len(),
            said.as_ptr(),
            said.len(),
        );
    }
}

fn pictures() -> &'static Pictures {
    static PICTURES: OnceLock<Pictures> = OnceLock::new();
    install_panic_hook();
    PICTURES.get_or_init(|| Pictures::new(tell_of_picture))
}

fn relaxations() -> &'static Relaxations {
    static RELAXATIONS: OnceLock<Relaxations> = OnceLock::new();
    install_panic_hook();
    RELAXATIONS.get_or_init(|| Relaxations::new(tell_of_relaxation))
}

/// [`status::OK`], or [`status::FAILED`] with the reason left in the error.
fn status_of(done: Result<(), String>) -> i32 {
    match done {
        Ok(()) => status::OK,
        Err(message) => {
            set_error(message);
            status::FAILED
        }
    }
}

/// Orders the picture of a molecule from the thread of pictures and comes back at once.
/// The thread is started if it is not going. Returns a [`status`]: FAILED when the thread
/// could not be started.
///
/// `kind` is a [`picture_kind`]. An order of the same kind that has not been begun is
/// replaced; a molecule at rest is computed before a frame of the run. `number` is the
/// caller's own, and comes back with the picture. The rest is as for [`electrons_compute`].
///
/// # Safety
/// As for [`electrons_compute`].
#[no_mangle]
pub unsafe extern "C" fn picture_order(
    kind: i32,
    number: u32,
    atomic_numbers: *const f64,
    atom_count: usize,
    positions: *const f64,
    charge: i32,
    unpaired: i32,
    calculator: *const u8,
    calculator_length: usize,
    fresh: i32,
    also: *const u8,
    also_length: usize,
) -> i32 {
    let also = match Also::read(&text_at(also, also_length)) {
        Ok(also) => also,
        Err(message) => {
            set_error(message);
            return status::FAILED;
        }
    };
    let order = PictureOrder {
        number,
        molecule: molecule_at(atomic_numbers, atom_count, positions, charge, unpaired),
        calculator: text_at(calculator, calculator_length),
        fresh: fresh != 0,
        also,
    };
    status_of(pictures().order(picture_kind_of(kind), order))
}

/// Takes back the order of this kind that waits, if it has not been begun. Returns its
/// number, or 0 if none waited: a caller numbers its orders from 1.
#[no_mangle]
pub extern "C" fn picture_take_back(kind: i32) -> u32 {
    pictures().take_back(picture_kind_of(kind)).unwrap_or(0)
}

/// The [`picture_kind`] of the picture that is being computed, or NONE.
#[no_mangle]
pub extern "C" fn picture_in_hand_kind() -> i32 {
    match pictures().in_hand() {
        Some((kind, _)) => picture_kind_number(kind),
        None => picture_kind::NONE,
    }
}

/// The number of the order that is being computed, or 0.
#[no_mangle]
pub extern "C" fn picture_in_hand_number() -> u32 {
    pictures().in_hand().map_or(0, |(_, number)| number)
}

/// Says that the thread of pictures has ended in a failure. The order it had in hand went
/// with it; the orders that wait are computed by the thread started next.
#[no_mangle]
pub extern "C" fn picture_thread_gone() {
    pictures().thread_is_gone();
}

/// Starts the thread of pictures, if it is not going. Returns a [`status`].
#[no_mangle]
pub extern "C" fn picture_thread_start() -> i32 {
    status_of(pictures().start())
}

/// Orders the relaxation of a molecule from the thread of relaxations and comes back at
/// once: it waits behind the ones ordered before it. The thread is started if it is not
/// going. Returns a [`status`]: FAILED when the thread could not be started.
///
/// `kind` is a [`relaxation_kind`]. `number` is the caller's own, and comes back with
/// every word of the relaxation. The rest is as for [`relax_start`].
///
/// # Safety
/// As for [`electrons_compute`].
#[no_mangle]
pub unsafe extern "C" fn relaxation_order(
    kind: i32,
    number: u32,
    atomic_numbers: *const f64,
    atom_count: usize,
    positions: *const f64,
    charge: i32,
    unpaired: i32,
    calculator: *const u8,
    calculator_length: usize,
    largest_force: f64,
    max_steps: u32,
) -> i32 {
    let kind = if kind == relaxation_kind::SHOWN {
        RelaxationKind::Shown
    } else {
        RelaxationKind::Hidden
    };
    let order = RelaxationOrder {
        number,
        kind,
        molecule: molecule_at(atomic_numbers, atom_count, positions, charge, unpaired),
        calculator: text_at(calculator, calculator_length),
        limits: RelaxationLimits {
            largest_force,
            max_steps: max_steps as usize,
        },
    };
    status_of(relaxations().order(order))
}

/// Calls off a relaxation by its number: one that waits is forgotten, the one that is
/// going stops after the step it is taking, and nothing more is told of either. Returns 1
/// if there was such a relaxation, 0 if not.
#[no_mangle]
pub extern "C" fn relaxation_cancel(number: u32) -> i32 {
    i32::from(relaxations().cancel(number))
}

/// The number of the relaxation that is going, or 0.
#[no_mangle]
pub extern "C" fn relaxation_in_hand() -> u32 {
    relaxations().in_hand().unwrap_or(0)
}

/// Says that the thread of relaxations has ended in a failure. The relaxation it had in
/// hand went with it; the ones that wait are relaxed by the thread started next.
#[no_mangle]
pub extern "C" fn relaxation_thread_gone() {
    relaxations().thread_is_gone();
}

/// Starts the thread of relaxations, if it is not going. Returns a [`status`].
#[no_mangle]
pub extern "C" fn relaxation_thread_start() -> i32 {
    status_of(relaxations().start())
}

// ---- what went wrong
//
// The error is the calling thread's own: what went wrong last on it.

#[no_mangle]
pub extern "C" fn error_ptr() -> *const u8 {
    ERROR.with(|error| match error.try_borrow() {
        Ok(error) => error.as_ptr(),
        Err(_) => std::ptr::null(),
    })
}

#[no_mangle]
pub extern "C" fn error_len() -> usize {
    ERROR.with(|error| match error.try_borrow() {
        Ok(error) => error.len(),
        Err(_) => 0,
    })
}

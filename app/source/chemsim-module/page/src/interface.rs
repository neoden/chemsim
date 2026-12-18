//! The functions the WebAssembly file exports: [`crate::Module`] behind a flat C interface.
//!
//! JavaScript can hand a WebAssembly module only numbers. So everything larger goes through
//! the module's memory:
//!
//! - **In.** The caller asks for room with [`chemsim_alloc`], writes there (text as UTF-8,
//!   numbers as 64-bit floats), calls a function with the address and the length, and gives
//!   the room back with [`chemsim_free`].
//! - **Out.** A function leaves its result in the module: text in the *answer*
//!   ([`answer_ptr`], [`answer_len`]), numbers in the *numbers* ([`numbers_ptr`],
//!   [`numbers_len`]), and what went wrong in the *error* ([`error_ptr`], [`error_len`]).
//!   Each stays until the next function that writes it.
//!
//! There is one module with one world, one calculator of electronic structure and one
//! relaxation. A page that needs two of something loads the file twice.
//!
//! Atomic numbers are handed over as 64-bit floats like every other number, so that the
//! caller has one kind of list to write.

use std::sync::Mutex;

use chemsim_relax::{Molecule, State};

use crate::{Module, RelaxationLimits};

/// The module with the results it has left for the caller.
struct Loaded {
    module: Module,
    answer: String,
    numbers: Vec<f64>,
}

static LOADED: Mutex<Option<Loaded>> = Mutex::new(None);
static ERROR: Mutex<String> = Mutex::new(String::new());

fn set_error(message: String) {
    if let Ok(mut error) = ERROR.lock() {
        *error = message;
    }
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
    let mut loaded = LOADED.lock().expect("the module is used from one thread");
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

#[no_mangle]
pub extern "C" fn answer_len() -> usize {
    with_loaded(|loaded| loaded.answer.len())
}

// ---- 2. electronic structure

/// Computes the electronic structure of a molecule and leaves it in the numbers (the layout
/// is in [`crate::electrons`]). Returns a [`status`].
///
/// `positions` are in bohr. `unpaired`: the number of unpaired electrons, negative for the
/// lowest the electron count allows. `calculator`: the calculator of a frame as JSON text.
/// `fresh` not zero: start from scratch and not from the electrons computed before.
///
/// # Safety
/// `atomic_numbers` points at `atom_count` floats, `positions` at three times as many, and
/// `calculator` at `calculator_length` bytes.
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
) -> i32 {
    let molecule = molecule_at(atomic_numbers, atom_count, positions, charge, unpaired);
    let calculator = text_at(calculator, calculator_length);
    with_loaded(|loaded| {
        let computed = loaded
            .module
            .electronic_structure(&molecule, &calculator, fresh != 0);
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
/// atom is larger, in hartree per bohr. `keep_orbitals` not zero: keep the orbitals at
/// every step, for [`relax_electrons`].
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
    keep_orbitals: i32,
) -> i32 {
    let molecule = molecule_at(atomic_numbers, atom_count, positions, charge, unpaired);
    let calculator = text_at(calculator, calculator_length);
    let limits = RelaxationLimits {
        largest_force,
        max_steps: max_steps as usize,
        keep_orbitals: keep_orbitals != 0,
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

/// Leaves the electronic structure of the geometry the relaxation has reached in the
/// numbers, as [`electrons_compute`] does. Returns a [`status`].
#[no_mangle]
pub extern "C" fn relax_electrons() -> i32 {
    with_loaded(|loaded| leave_numbers(loaded, |module| module.relaxation_electrons()))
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

// ---- what went wrong

#[no_mangle]
pub extern "C" fn error_ptr() -> *const u8 {
    match ERROR.lock() {
        Ok(error) => error.as_ptr(),
        Err(_) => std::ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn error_len() -> usize {
    match ERROR.lock() {
        Ok(error) => error.len(),
        Err(_) => 0,
    }
}

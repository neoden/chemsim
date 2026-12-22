//! Two threads beside the one that holds the world: one computes pictures, the other
//! relaxes molecules.
//!
//! The page computes a picture for every frame it shows, and relaxes molecules a person or
//! an agent builds. Neither may hold up the run. So each has a thread of its own, in the
//! same memory as the run: the thread of the world hands over an order and goes on, and the
//! thread that computes tells of the result when it has it.
//!
//! What they compute is what [`crate::Module`] computes on its own thread, by the same
//! code: [`crate::electrons::Electrons`] and [`crate::relaxing::Relaxing`]. A thread has its
//! own of each. Nothing of the world is read here: an order carries all it needs, as a frame
//! of the engine does.
//!
//! - [`Pictures`]: the newest order of each of two kinds waits, and one that has not been
//!   begun is replaced by a newer one. A molecule at rest, which a person has just asked
//!   for, goes before a frame of the run.
//! - [`Relaxations`]: orders wait in a row, and are relaxed one after another.
//!
//! A thread is started with the first order. If it ends in a failure (a panic stops a
//! thread of WebAssembly for good), whoever notices says so with `thread_is_gone`, and the
//! next thread goes on with the orders that wait.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

use chemsim_relax::State;

use crate::electrons::{Also, Electrons, Failure};
use crate::molecule::Molecule;
use crate::relaxing::{RelaxationLimits, Relaxing};

/// The stack of a thread, in bytes: what the thread of the world has in the WebAssembly
/// file, where the same calculations run.
const STACK: usize = 1024 * 1024;

fn start_thread(name: &str, work: impl FnOnce() + Send + 'static) -> Result<(), String> {
    let thread = std::thread::Builder::new()
        .name(name.to_string())
        .stack_size(STACK)
        .spawn(work);
    match thread {
        Ok(_) => Ok(()),
        Err(error) => Err(format!("the thread of {name} could not be started: {error}")),
    }
}

// ---- pictures

/// What a picture is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureKind {
    /// A molecule at rest, which a person or an agent is looking at.
    AtRest,
    /// A frame of the run.
    OfTheRun,
}

/// An order for a picture: everything the calculation reads.
pub struct PictureOrder {
    /// The number whoever orders gives it, to know the picture by.
    pub number: u32,
    pub molecule: Molecule,
    /// The calculator of a frame as the frame has it, JSON text.
    pub calculator: String,
    /// Start from scratch and not from the electrons of the picture before.
    pub fresh: bool,
    /// What to work out beside the orbitals.
    pub also: Also,
}

/// A picture that was computed, or why it was not.
pub struct Picture<'a> {
    pub kind: PictureKind,
    pub number: u32,
    /// The flat list of numbers described in [`crate::electrons`].
    pub outcome: Result<&'a [f64], &'a Failure>,
    /// How long the calculation took.
    pub milliseconds: f64,
}

#[derive(Default)]
struct PicturesWaiting {
    at_rest: Option<PictureOrder>,
    of_the_run: Option<PictureOrder>,
    /// The order the thread is computing.
    in_hand: Option<(PictureKind, u32)>,
    thread_is_going: bool,
}

impl PicturesWaiting {
    fn place_of(&mut self, kind: PictureKind) -> &mut Option<PictureOrder> {
        match kind {
            PictureKind::AtRest => &mut self.at_rest,
            PictureKind::OfTheRun => &mut self.of_the_run,
        }
    }

    /// The order to compute next: a molecule at rest before a frame of the run.
    fn next(&mut self) -> Option<(PictureKind, PictureOrder)> {
        if let Some(order) = self.at_rest.take() {
            return Some((PictureKind::AtRest, order));
        }
        let order = self.of_the_run.take()?;
        Some((PictureKind::OfTheRun, order))
    }
}

type TellOfPicture = dyn Fn(&Picture) + Send + Sync;

/// The orders for pictures, and the thread that computes them.
pub struct Pictures {
    waiting: Arc<(Mutex<PicturesWaiting>, Condvar)>,
    tell: Arc<TellOfPicture>,
}

impl Pictures {
    /// `tell` is called on the thread of pictures with every picture it has computed.
    pub fn new(tell: impl Fn(&Picture) + Send + Sync + 'static) -> Pictures {
        Pictures {
            waiting: Arc::default(),
            tell: Arc::new(tell),
        }
    }

    fn waiting(&self) -> MutexGuard<'_, PicturesWaiting> {
        self.waiting.0.lock().expect("the orders for pictures")
    }

    /// Orders a picture and comes back at once. An order of the same kind that has not
    /// been begun is replaced. Starts the thread if it is not going.
    pub fn order(&self, kind: PictureKind, order: PictureOrder) -> Result<(), String> {
        *self.waiting().place_of(kind) = Some(order);
        self.waiting.1.notify_one();
        self.start()
    }

    /// Takes back the order of this kind that waits, if it has not been begun: its number.
    pub fn take_back(&self, kind: PictureKind) -> Option<u32> {
        let taken = self.waiting().place_of(kind).take()?;
        Some(taken.number)
    }

    /// The order that is being computed.
    pub fn in_hand(&self) -> Option<(PictureKind, u32)> {
        self.waiting().in_hand
    }

    /// Starts the thread, if it is not going.
    pub fn start(&self) -> Result<(), String> {
        let mut waiting = self.waiting();
        if waiting.thread_is_going {
            return Ok(());
        }
        let orders = Arc::clone(&self.waiting);
        let tell = Arc::clone(&self.tell);
        start_thread("pictures", move || compute_pictures(&orders, &*tell))?;
        waiting.thread_is_going = true;
        Ok(())
    }

    /// The thread has ended in a failure: the order it had in hand went with it. The
    /// orders that wait stay, for the thread that is started next.
    pub fn thread_is_gone(&self) {
        let mut waiting = self.waiting();
        waiting.thread_is_going = false;
        waiting.in_hand = None;
    }
}

fn compute_pictures(orders: &(Mutex<PicturesWaiting>, Condvar), tell: &TellOfPicture) {
    let (waiting, there_is_an_order) = orders;
    let mut electrons = Electrons::new();
    loop {
        let (kind, order) = {
            let mut waiting = waiting.lock().expect("the orders for pictures");
            loop {
                if let Some(next) = waiting.next() {
                    waiting.in_hand = Some((next.0, next.1.number));
                    break next;
                }
                waiting = there_is_an_order
                    .wait(waiting)
                    .expect("the orders for pictures");
            }
        };

        let started = Instant::now();
        let computed = electrons.numbers_of(
            &order.molecule,
            &order.calculator,
            order.fresh,
            &order.also,
        );
        let milliseconds = started.elapsed().as_secs_f64() * 1000.0;
        // The order is no longer in hand once its picture is told of, and not before: a
        // failure while telling is a failure of this order.
        tell(&Picture {
            kind,
            number: order.number,
            outcome: computed.as_deref(),
            milliseconds,
        });
        waiting.lock().expect("the orders for pictures").in_hand = None;
    }
}

// ---- relaxations

/// How much of a relaxation is told of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelaxationKind {
    /// A person watches the molecule go downhill: where it is after every step.
    Shown,
    /// Only where it arrives.
    Hidden,
}

/// An order for a relaxation.
pub struct RelaxationOrder {
    /// The number whoever orders gives it, to know the relaxation by.
    pub number: u32,
    pub kind: RelaxationKind,
    pub molecule: Molecule,
    /// The calculator of a frame as the frame has it, JSON text.
    pub calculator: String,
    pub limits: RelaxationLimits,
}

/// Where a relaxation is.
pub struct RelaxationAt<'a> {
    pub kind: RelaxationKind,
    pub number: u32,
    pub state: &'a State,
    /// The flat list of numbers of [`Relaxing::numbers`]: steps, energy, largest force,
    /// atoms, positions. Empty if the relaxation could not even be started.
    pub numbers: &'a [f64],
}

#[derive(Default)]
struct RelaxationsWaiting {
    row: VecDeque<RelaxationOrder>,
    /// The number of the relaxation that is going.
    in_hand: Option<u32>,
    /// The one that is going is to stop after the step it is taking.
    stop_the_one_in_hand: bool,
    thread_is_going: bool,
}

type TellOfRelaxation = dyn Fn(&RelaxationAt) + Send + Sync;

/// The orders for relaxations, and the thread that relaxes.
pub struct Relaxations {
    waiting: Arc<(Mutex<RelaxationsWaiting>, Condvar)>,
    tell: Arc<TellOfRelaxation>,
}

impl Relaxations {
    /// `tell` is called on the thread of relaxations: after every step of a relaxation that
    /// is shown, and at the end of any.
    pub fn new(tell: impl Fn(&RelaxationAt) + Send + Sync + 'static) -> Relaxations {
        Relaxations {
            waiting: Arc::default(),
            tell: Arc::new(tell),
        }
    }

    fn waiting(&self) -> MutexGuard<'_, RelaxationsWaiting> {
        self.waiting.0.lock().expect("the orders for relaxations")
    }

    /// Orders a relaxation and comes back at once: it waits behind the ones ordered before
    /// it. Starts the thread if it is not going.
    pub fn order(&self, order: RelaxationOrder) -> Result<(), String> {
        self.waiting().row.push_back(order);
        self.waiting.1.notify_one();
        self.start()
    }

    /// Calls off a relaxation by its number: one that waits is taken out of the row, the
    /// one that is going stops after the step it is taking, and nothing more is told of
    /// either. Whether there was such a relaxation.
    pub fn cancel(&self, number: u32) -> bool {
        let mut waiting = self.waiting();
        if waiting.in_hand == Some(number) {
            waiting.stop_the_one_in_hand = true;
            return true;
        }
        let before = waiting.row.len();
        waiting.row.retain(|order| order.number != number);
        waiting.row.len() < before
    }

    /// The number of the relaxation that is going.
    pub fn in_hand(&self) -> Option<u32> {
        self.waiting().in_hand
    }

    /// Starts the thread, if it is not going.
    pub fn start(&self) -> Result<(), String> {
        let mut waiting = self.waiting();
        if waiting.thread_is_going {
            return Ok(());
        }
        let orders = Arc::clone(&self.waiting);
        let tell = Arc::clone(&self.tell);
        start_thread("relaxations", move || relax_molecules(&orders, &*tell))?;
        waiting.thread_is_going = true;
        Ok(())
    }

    /// The thread has ended in a failure: the relaxation it had in hand went with it. The
    /// orders that wait stay, for the thread that is started next.
    pub fn thread_is_gone(&self) {
        let mut waiting = self.waiting();
        waiting.thread_is_going = false;
        waiting.in_hand = None;
        waiting.stop_the_one_in_hand = false;
    }
}

fn relax_molecules(orders: &(Mutex<RelaxationsWaiting>, Condvar), tell: &TellOfRelaxation) {
    let (waiting, there_is_an_order) = orders;
    let mut relaxing = Relaxing::new();
    loop {
        let order = {
            let mut waiting = waiting.lock().expect("the orders for relaxations");
            loop {
                if let Some(next) = waiting.row.pop_front() {
                    waiting.in_hand = Some(next.number);
                    waiting.stop_the_one_in_hand = false;
                    break next;
                }
                waiting = there_is_an_order
                    .wait(waiting)
                    .expect("the orders for relaxations");
            }
        };

        let mut state = relaxing.start(&order.molecule, &order.calculator, order.limits);
        loop {
            let called_off = waiting
                .lock()
                .expect("the orders for relaxations")
                .stop_the_one_in_hand;
            if called_off {
                break;
            }
            let is_over = state != State::Going;
            if is_over || order.kind == RelaxationKind::Shown {
                let numbers = relaxing.numbers().unwrap_or_default();
                tell(&RelaxationAt {
                    kind: order.kind,
                    number: order.number,
                    state: &state,
                    numbers: &numbers,
                });
            }
            if is_over {
                break;
            }
            state = relaxing.step();
        }
        relaxing.stop();
        waiting.lock().expect("the orders for relaxations").in_hand = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::electrons::tests::ammonia_and_borane;
    use std::sync::mpsc::{channel, Receiver};
    use std::time::Duration;

    const GFN2: &str = r#"{ "name": "GFN2-xTB", "settings": { "scf_accuracy": 1,
        "electronic_temperature": { "unit": "K", "amount": 300 }, "solvent": null } }"#;
    const LONG: Duration = Duration::from_secs(60);

    fn water() -> Molecule {
        Molecule {
            atomic_numbers: vec![8, 1, 1],
            positions: vec![[0.0, 0.0, 0.0], [1.9, 0.0, 0.0], [-0.5, 1.8, 0.0]],
            charge: 0,
            unpaired: None,
        }
    }

    fn picture_order(number: u32, molecule: Molecule) -> PictureOrder {
        PictureOrder {
            number,
            molecule,
            calculator: GFN2.to_string(),
            fresh: true,
            also: Also::default(),
        }
    }

    /// What a thread of pictures told of: the kind, the number, and the numbers or the
    /// reason.
    type ToldOfPicture = (PictureKind, u32, Result<Vec<f64>, String>);

    fn pictures() -> (Pictures, Receiver<ToldOfPicture>) {
        let (sender, receiver) = channel();
        let sender = Mutex::new(sender);
        let pictures = Pictures::new(move |picture| {
            let outcome = picture
                .outcome
                .map(|numbers| numbers.to_vec())
                .map_err(|failure| failure.message.clone());
            let told = (picture.kind, picture.number, outcome);
            sender.lock().unwrap().send(told).unwrap();
        });
        (pictures, receiver)
    }

    #[test]
    fn a_picture_ordered_is_the_one_computed_on_the_thread_that_asks() {
        let (pictures, told) = pictures();
        let order = picture_order(7, ammonia_and_borane());
        pictures.order(PictureKind::OfTheRun, order).unwrap();
        let (kind, number, numbers) = told.recv_timeout(LONG).unwrap();
        assert_eq!((kind, number), (PictureKind::OfTheRun, 7));

        let here = Electrons::new()
            .numbers_of(&ammonia_and_borane(), GFN2, true, &Also::default())
            .unwrap();
        assert_eq!(numbers.unwrap(), here);
        assert_eq!(pictures.in_hand(), None);
    }

    #[test]
    fn an_order_that_waits_is_replaced_by_a_newer_one_or_taken_back() {
        let (pictures, told) = pictures();
        // Nothing computes yet: the thread starts with the first order, and these are
        // placed before it.
        *pictures.waiting().place_of(PictureKind::OfTheRun) = Some(picture_order(1, water()));
        *pictures.waiting().place_of(PictureKind::OfTheRun) = Some(picture_order(2, water()));
        assert_eq!(pictures.take_back(PictureKind::OfTheRun), Some(2));
        assert_eq!(pictures.take_back(PictureKind::OfTheRun), None);

        pictures
            .order(PictureKind::OfTheRun, picture_order(3, water()))
            .unwrap();
        let (_, number, _) = told.recv_timeout(LONG).unwrap();
        assert_eq!(number, 3);
    }

    #[test]
    fn a_molecule_at_rest_goes_before_a_frame_of_the_run() {
        let (pictures, told) = pictures();
        *pictures.waiting().place_of(PictureKind::OfTheRun) = Some(picture_order(1, water()));
        pictures
            .order(PictureKind::AtRest, picture_order(2, water()))
            .unwrap();
        let first = told.recv_timeout(LONG).unwrap();
        let second = told.recv_timeout(LONG).unwrap();
        assert_eq!((first.0, first.1), (PictureKind::AtRest, 2));
        assert_eq!((second.0, second.1), (PictureKind::OfTheRun, 1));
    }

    #[test]
    fn a_picture_that_cannot_be_computed_is_told_of_with_its_reason() {
        let (pictures, told) = pictures();
        let mut order = picture_order(4, water());
        order.calculator = r#"{ "name": "springs", "settings": {} }"#.to_string();
        pictures.order(PictureKind::AtRest, order).unwrap();
        let (_, number, outcome) = told.recv_timeout(LONG).unwrap();
        assert_eq!(number, 4);
        assert!(outcome.unwrap_err().contains("GFN2-xTB and g-xTB only"));
    }

    /// What a thread of relaxations told of: the number, whether it was still going, and
    /// the numbers.
    type ToldOfRelaxation = (u32, bool, Vec<f64>);

    fn relaxations() -> (Relaxations, Receiver<ToldOfRelaxation>) {
        let (sender, receiver) = channel();
        let sender = Mutex::new(sender);
        let relaxations = Relaxations::new(move |at| {
            let going = *at.state == State::Going;
            let told = (at.number, going, at.numbers.to_vec());
            sender.lock().unwrap().send(told).unwrap();
        });
        (relaxations, receiver)
    }

    fn relaxation_order(number: u32, kind: RelaxationKind, max_steps: usize) -> RelaxationOrder {
        RelaxationOrder {
            number,
            kind,
            molecule: water(),
            calculator: GFN2.to_string(),
            limits: RelaxationLimits {
                largest_force: 5e-5,
                max_steps,
            },
        }
    }

    /// Water relaxed on the thread that asks: the numbers at the end.
    fn water_relaxed_here() -> Vec<f64> {
        let mut relaxing = Relaxing::new();
        let limits = RelaxationLimits {
            largest_force: 5e-5,
            max_steps: 600,
        };
        let mut state = relaxing.start(&water(), GFN2, limits);
        while state == State::Going {
            state = relaxing.step();
        }
        relaxing.numbers().unwrap()
    }

    #[test]
    fn a_hidden_relaxation_is_told_of_once_where_it_arrives() {
        let (relaxations, told) = relaxations();
        let order = relaxation_order(5, RelaxationKind::Hidden, 600);
        relaxations.order(order).unwrap();
        let (number, going, numbers) = told.recv_timeout(LONG).unwrap();
        assert_eq!((number, going), (5, false));
        assert_eq!(numbers, water_relaxed_here());
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[test]
    fn a_shown_relaxation_is_told_of_after_every_step() {
        let (relaxations, told) = relaxations();
        let order = relaxation_order(6, RelaxationKind::Shown, 600);
        relaxations.order(order).unwrap();
        let mut steps_told = Vec::new();
        let last = loop {
            let (number, going, numbers) = told.recv_timeout(LONG).unwrap();
            assert_eq!(number, 6);
            steps_told.push(numbers[0]);
            if !going {
                break numbers;
            }
        };
        let arrived = water_relaxed_here();
        assert_eq!(last, arrived);
        // From the start, 0 steps, to the end, without a gap.
        let every_step: Vec<f64> = (0..=arrived[0] as usize).map(|step| step as f64).collect();
        assert_eq!(steps_told, every_step);
    }

    #[test]
    fn relaxations_go_one_after_another_and_one_that_waits_can_be_called_off() {
        let (relaxations, told) = relaxations();
        relaxations
            .order(relaxation_order(1, RelaxationKind::Hidden, 600))
            .unwrap();
        relaxations
            .order(relaxation_order(2, RelaxationKind::Hidden, 600))
            .unwrap();
        relaxations
            .order(relaxation_order(3, RelaxationKind::Hidden, 600))
            .unwrap();
        // The second is called off, whether it waits still or has begun.
        assert!(relaxations.cancel(2));
        assert!(!relaxations.cancel(9));

        let first = told.recv_timeout(LONG).unwrap();
        let next = told.recv_timeout(LONG).unwrap();
        assert_eq!((first.0, next.0), (1, 3));
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[test]
    fn a_relaxation_that_cannot_start_is_told_of_as_failed() {
        let (sender, told) = channel();
        let sender = Mutex::new(sender);
        let relaxations = Relaxations::new(move |at| {
            let failed = matches!(at.state, State::Failed(_));
            sender.lock().unwrap().send((failed, at.numbers.len())).unwrap();
        });
        let mut order = relaxation_order(8, RelaxationKind::Hidden, 600);
        order.calculator = r#"{ "name": "springs", "settings": {} }"#.to_string();
        relaxations.order(order).unwrap();
        // No calculator could be made: there is no geometry to tell of.
        assert_eq!(told.recv_timeout(LONG).unwrap(), (true, 0));
    }
}

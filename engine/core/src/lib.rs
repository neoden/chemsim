//! The engine of chemsim: the host of one simulated world.
//!
//! It takes a world, steps it, answers questions about it and applies actions to it. It has
//! no picture and no clock of its own: drawing, and deciding when the next step is taken, are
//! for whoever uses it.
//!
//! Start reading at [`session`]: a [`session::Session`] is what a user of the engine holds.
//! It takes and gives types. A host that speaks JSON goes through [`json`].
//!
//! Text is read once. A scenario, an action, a query, a selector: each becomes a type when it
//! arrives and is refused there if it is not one of the forms.
//!
//! The pieces, from the top down:
//!
//! - [`json`]: the engine for hosts that send and receive text.
//! - [`session`]: one world and the run around it. Start it from a scenario, take boundaries,
//!   ask, act, save. [`run`] is what a run records: its state, events, the journal, marks.
//! - [`scenario`]: the document a session is started from, and the ones it writes.
//!   [`parameters`] and [`molecules`] are the named numbers and named molecules of a
//!   scenario, both put in while it is read.
//! - [`program`]: the steps of a scenario that happen at times, after marks and on conditions.
//! - [`action`]: what is done to the world. Every action is first resolved into a form with
//!   explicit atoms and numbers, and the world changes only by applying that form.
//! - [`query`]: what the engine answers about the world: distances, bonds, interaction
//!   energies, charges.
//! - [`select`]: how atoms, points and axes are named without knowing atom numbers.
//! - [`bonds`]: which atoms are bonded now, the pieces they form, and how that changes.
//! - [`integrate`]: one time step of the nuclei, the thermostat, the wall, temperature.
//! - [`calculator`]: what gives energies and forces. `axtb_calculator` is GFN2-xTB.
//! - [`world`], [`model`]: the world itself, and how it is computed.
//! - [`units`], [`vector`], [`random`], [`error`]: constants and the table of the elements,
//!   vectors and rotations, the stream of random numbers, refusals.
//!
//! The format of what the engine reads and writes is described in
//! `engine/docs/scenario-format.md`, and the ideas behind the engine in
//! `engine/docs/engine.md`.

pub mod action;
#[cfg(feature = "axtb")]
pub mod axtb_calculator;
pub mod bonds;
pub mod calculator;
pub mod error;
pub mod fields;
pub mod integrate;
pub mod json;
pub mod model;
pub mod molecules;
pub mod parameters;
pub mod program;
pub mod quantity;
pub mod query;
pub mod random;
pub mod run;
pub mod scenario;
pub mod select;
pub mod session;
pub mod units;
pub mod vector;
pub mod world;

pub use error::{Error, ErrorKind, Result};
pub use session::{Engine, Session};

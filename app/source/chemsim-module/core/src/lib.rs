//! The engine of chemsim: the host of one simulated world.
//!
//! It takes a world, steps it, answers questions about it and applies actions to it. It has
//! no picture and no clock of its own: drawing, and deciding when the next step is taken, are
//! for whoever uses it.
//!
//! Start reading at [`api`]: the list of everything a host can do with the engine, each
//! method with its description and the schema of its arguments, and one way to call them.
//! Beneath it is [`session`]: a [`session::Session`] is one world and the run around it.
//!
//! Text is read once. A scenario, an action, a query, a selector: each becomes a type when it
//! arrives and is refused there if it is not one of the forms.
//!
//! The pieces, from the top down:
//!
//! - [`api`]: the methods of the engine, described and called by name.
//! - [`mcp`]: those methods as the tools of a Model Context Protocol server.
//! - [`reference`]: the document `API.md`, written from the same descriptions.
//! - [`session`]: one world and the run around it. Start it from a scenario, take boundaries,
//!   ask, act, save. [`run`] is what a run records: its state, its events and the journal.
//! - [`scenario`]: the document a session is started from, and the ones it writes.
//!   [`parameters`] and [`molecules`] are the named numbers and named molecules of a
//!   scenario, both put in while it is read.
//! - [`events`]: what a run looks for: named conditions on the world that are recorded when
//!   they come true, and can pause the run there.
//! - [`action`]: what is done to the world. Every action is first resolved into a form with
//!   explicit atoms and numbers, and the world changes only by applying that form.
//! - [`query`]: what the engine answers about the world: distances, bonds, interaction
//!   energies, charges. [`electron_queries`] are those of them that need the orbitals: the
//!   levels and what each is made of, bond orders, spins, the dipole moment.
//! - [`select`]: how atoms, points and axes are named without knowing atom numbers.
//! - [`shape`], [`fields`]: the tables that say what can be written to the engine, by which
//!   it is read, described to an agent as a schema, and documented.
//! - [`bonds`]: which atoms are bonded now, the fragments they form, and how that changes.
//! - [`integrate`]: one time step of the nuclei, the thermostat, the wall, temperature.
//! - [`calculator`]: what gives energies and forces. A scenario names a kind of calculator
//!   and gives it its settings; the kinds are registered with the engine. `axtb_calculator`
//!   is the kind `GFN2-xTB` and `gxtb_calculator` the kind `g-xTB`; both read what the
//!   library found with `axtb_electrons`. [`calculations`] keeps what was computed to answer a question
//!   for as long as it holds. [`electrons`] is what a calculator tells of the electrons
//!   when it is asked for the orbitals, and how a level is read from it.
//! - [`world`], [`model`]: the world itself, and how it is computed.
//! - [`units`], [`vector`], [`random`], [`error`]: constants and the table of the elements,
//!   vectors and rotations, the stream of random numbers, refusals.
//!
//! What a host can do with the engine, method by method, and the format of what it reads
//! and writes are in `API.md` beside this crate, which the engine writes itself. The ideas behind the engine are in
//! `engine/docs/engine.md`.

pub mod action;
pub mod api;
#[cfg(feature = "axtb")]
pub mod axtb_calculator;
#[cfg(feature = "axtb")]
pub mod axtb_electrons;
pub mod bonds;
pub mod calculations;
pub mod calculator;
pub mod electron_queries;
pub mod electrons;
pub mod error;
pub mod events;
pub mod fields;
#[cfg(feature = "gxtb")]
pub mod gxtb_calculator;
pub mod integrate;
pub mod mcp;
pub mod model;
pub mod molecules;
pub mod parameters;
pub mod quantity;
pub mod query;
pub mod random;
pub mod reference;
pub mod run;
pub mod scenario;
pub mod select;
pub mod session;
pub mod shape;
pub mod units;
pub mod vector;
pub mod world;

pub use error::{Error, ErrorKind, Result};
pub use session::{Engine, Session};

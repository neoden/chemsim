//! Relaxation: a molecule goes downhill to the nearest minimum of its energy.
//!
//! The energy is the one an axtb calculator gives, of any method the library has. Whoever
//! starts a relaxation makes the calculator: it says what the molecule is and how its
//! electrons are solved.
//!
//! ```no_run
//! use chemsim_relax::{Relaxation, Settings};
//!
//! // Water, in bohr.
//! let atomic_numbers = [8, 1, 1];
//! let positions = [[0.0, 0.0, 0.0], [1.9, 0.0, 0.0], [-0.5, 1.8, 0.0]];
//! let charge = 0.0;
//! let unpaired = None;
//! let calculator = axtb::Calculator::new(
//!     axtb::Hamiltonian::Gfn2,
//!     &atomic_numbers,
//!     &positions,
//!     charge,
//!     unpaired,
//!     axtb::Options::default(),
//! )
//! .unwrap();
//! let mut relaxation = Relaxation::start(
//!     Box::new(calculator),
//!     &atomic_numbers,
//!     &positions,
//!     &Settings::default(),
//! );
//! let outcome = relaxation.run_to_the_end();
//! println!("{outcome:?}: {} steps, {} Eh", relaxation.steps(), relaxation.energy());
//! ```
//!
//! Whoever uses it turns the steps: [`Relaxation::step`] takes one, so that a page can show
//! the geometry between two steps and stop when asked; [`Relaxation::run_to_the_end`] takes
//! them all.
//!
//! The pieces, from the top down:
//!
//! - [`relaxation`]: a molecule on the energy of an axtb calculator, relaxed. What a user calls.
//! - [`walk`]: the walk downhill itself (BFGS), over any energy that gives its gradient.
//! - [`model_hessian`]: a guess at the stiffness of a molecule from its geometry alone,
//!   which the walk starts from.
//!
//! Everything is in atomic units: bohr, hartree, hartree per bohr.

pub mod model_hessian;
pub mod relaxation;
pub mod walk;

pub use relaxation::{Relaxation, Settings};
pub use walk::State;

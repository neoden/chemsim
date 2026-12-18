//! Relaxation: a molecule goes downhill to the nearest minimum of its energy.
//!
//! ```no_run
//! use chemsim_relax::{Molecule, Relaxation, Settings};
//!
//! let water = Molecule {
//!     atomic_numbers: vec![8, 1, 1],
//!     // in bohr
//!     positions: vec![[0.0, 0.0, 0.0], [1.9, 0.0, 0.0], [-0.5, 1.8, 0.0]],
//!     charge: 0,
//!     unpaired: None,
//! };
//! let mut relaxation = Relaxation::start(&water, &Settings::default());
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
//! - [`relaxation`]: a molecule on the GFN2-xTB energy of axtb, relaxed. What a user calls.
//! - [`walk`]: the walk downhill itself (BFGS), over any energy that gives its gradient.
//! - [`model_hessian`]: a guess at the stiffness of a molecule from its geometry alone,
//!   which the walk starts from.
//!
//! Everything is in atomic units: bohr, hartree, hartree per bohr.

pub mod model_hessian;
pub mod relaxation;
pub mod walk;

pub use relaxation::{Molecule, Relaxation, Settings};
pub use walk::State;

//! The calculator: whatever gives the energy of a set of nuclei and the forces on them.
//!
//! The engine does not know how the electrons are solved. It hands a calculator the nuclei,
//! the charge and the number of unpaired electrons, and takes back an energy, forces and
//! atomic charges, and, when it asks for the orbitals, the electrons in full: the levels and
//! what they are made of, the bond orders, the dipole moment (see [`crate::electrons`]).
//!
//! Which calculator a world is computed with, and with what settings, the scenario says:
//!
//! ```json
//! "calculator": {
//!   "name": "GFN2-xTB",
//!   "settings": { "scf_accuracy": 0.1, "electronic_temperature": { "unit": "K", "amount": 300 },
//!                 "solvent": null }
//! }
//! ```
//!
//! The engine reads the name and finds the [`CalculatorKind`] registered under it
//! (`Engine::register_calculator`). The settings are the kind's own: the engine hands them over as
//! they are written, and the kind reads them, refuses what it does not know, and makes a
//! calculator that has them. Another kind has other settings, or none.
//!
//! The GFN2-xTB kind is in `axtb_calculator.rs`; the tests use simple ones of their own.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::calculations::SideCalculations;
use crate::electrons::Electrons;
use crate::error::Result;
use crate::fields::Fields;
use crate::shape::Field;
use crate::vector::Vec3;

/// The settings of a calculator, as a scenario writes them. Only its kind knows what they
/// mean.
pub type Settings = Map<String, Value>;

/// A kind of calculator: what a scenario names, and how one is made.
///
/// To let scenarios use a calculator of your own, implement this for it and register it with
/// the engine.
pub trait CalculatorKind: Send + Sync {
    /// What a scenario calls it: `model.calculator.name`.
    fn name(&self) -> &str;

    /// What it is, in a sentence, for whoever chooses a calculator.
    fn about(&self) -> &str;

    /// The settings it has: the name of each, what it takes, whether it must be written and
    /// what it means. A scenario is read by this table (a setting that is not in it is
    /// refused), and an agent is shown it.
    fn settings(&self) -> &'static [Field];

    /// Makes a calculator with these settings.
    ///
    /// The settings have been read by the table of [`CalculatorKind::settings`]: none is
    /// unknown. What a table cannot say (that an accuracy is positive) is checked here and
    /// refused by the name of the setting, `settings.name_of("scf_accuracy")`. A calculator
    /// that exists has settings it can compute with.
    ///
    /// A session calls this twice at its start (see [`Calculators`]), and twice
    /// again whenever a setting is changed in the run: the calculators are made anew, and
    /// begin from scratch.
    fn make(&self, settings: &Fields) -> Result<Box<dyn Calculator>>;
}

/// What a calculator is asked to compute.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The atomic numbers of the nuclei.
    pub atomic_numbers: Vec<usize>,
    /// Their positions in bohr.
    pub positions: Vec<Vec3>,
    pub charge: i64,
    /// The number of unpaired electrons. `None`: the lowest the electron count allows.
    pub unpaired: Option<i64>,
    /// Start from scratch rather than from what this calculator computed before, so that the
    /// answer does not depend on its history.
    pub fresh: bool,
    /// Tell the electrons in full: the orbitals and what goes with them. A run never asks:
    /// a calculator may take another road to the same answer when it must tell the
    /// orbitals, which costs more and leaves other last digits in the forces.
    pub orbitals: bool,
}

/// What a calculator found.
#[derive(Clone, Debug, PartialEq)]
pub struct Computed {
    /// The energy in hartree.
    pub energy: f64,
    /// The forces on the nuclei in hartree per bohr.
    pub forces: Vec<Vec3>,
    /// The charges of the atoms (Mulliken).
    pub charges: Vec<f64>,
    /// The electrons in full: the levels and what they are made of, the bond orders, the
    /// dipole moment. `None`: the request did not ask for the orbitals, or the calculator
    /// cannot tell them.
    pub electrons: Option<Electrons>,
}

/// A calculation that gave no result.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub message: String,
    /// `false` when the electronic problem did not converge: trying again with other settings
    /// of the calculator may help. `true` for every other failure.
    pub converged: bool,
}

/// A calculator can be handed to another thread (`Send`), so that a session can be too.
pub trait Calculator: Send {
    fn compute(&mut self, request: &Request) -> std::result::Result<Computed, Failure>;
}

/// The two calculators a session keeps.
///
/// The run's calculator goes from step to step and starts each from the electrons of the
/// step before. Only a step leads from one calculation to the next: after an action that
/// changes the energy of the world (atoms moved, added or removed, another charge, calculator
/// or wall), the run computes the world from scratch. Questions and trial calculations go to
/// the side calculator, each from scratch, so that asking never changes the run. What it has
/// computed for the world as it stands is kept beside it (see [`SideCalculations`]).
pub struct Calculators {
    pub run: Box<dyn Calculator>,
    pub side: SideCalculations,
    /// The kind they are, to make them anew when a setting changes.
    kind: Arc<dyn CalculatorKind>,
}

impl Calculators {
    /// The kind these calculators are.
    pub fn kind(&self) -> &dyn CalculatorKind {
        self.kind.as_ref()
    }

    /// Two calculators of one kind with the same settings.
    pub fn of_kind(
        kind: Arc<dyn CalculatorKind>,
        settings: &Settings,
        path: &str,
    ) -> Result<Calculators> {
        let settings = Fields::of_map(settings, path, kind.settings())?;
        Ok(Calculators {
            run: kind.make(&settings)?,
            side: SideCalculations::with(kind.make(&settings)?),
            kind,
        })
    }

    /// The same two made anew with other settings. What the old ones remembered of the
    /// electrons is not carried over, and neither is what the side one had computed.
    pub fn made_anew(&self, settings: &Settings, path: &str) -> Result<Calculators> {
        Calculators::of_kind(Arc::clone(&self.kind), settings, path)
    }
}

/// A kind for tests: calculators made by a function, with no settings.
#[cfg(test)]
pub(crate) struct MadeBy<F>(pub &'static str, pub F);

#[cfg(test)]
impl<F> CalculatorKind for MadeBy<F>
where
    F: Fn() -> Box<dyn Calculator> + Send + Sync,
{
    fn name(&self) -> &str {
        self.0
    }

    fn about(&self) -> &str {
        "a calculator for tests"
    }

    fn settings(&self) -> &'static [Field] {
        &[]
    }

    fn make(&self, _settings: &Fields) -> Result<Box<dyn Calculator>> {
        Ok((self.1)())
    }
}

#[cfg(test)]
impl Calculators {
    /// Two calculators made by the same function, for tests.
    pub(crate) fn from_factory<F>(make: F) -> Calculators
    where
        F: Fn() -> Box<dyn Calculator> + Send + Sync + 'static,
    {
        let kind = Arc::new(MadeBy("springs", make));
        Calculators::of_kind(kind, &Settings::new(), "").expect("it has no settings to refuse")
    }
}

//! The calculator: whatever gives the energy of a set of nuclei and the forces on them.
//!
//! The engine does not know how the electrons are solved. It hands a calculator the nuclei,
//! the charge and the number of unpaired electrons, and takes back an energy, forces and
//! atomic charges, and the orbitals when they are asked for. The GFN2-xTB calculator is in
//! `axtb_calculator.rs`; the tests use simple ones of their own.

use crate::vector::Vec3;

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
    pub electronic_temperature_kelvin: f64,
    /// A multiplier of the calculator's own thresholds: smaller is tighter.
    pub accuracy: f64,
    /// Start from scratch rather than from what this calculator computed before, so that the
    /// answer does not depend on its history.
    pub fresh: bool,
    /// Give the orbitals too. They are for pictures, and a run never asks: a calculator may
    /// take another road to the same answer when it must give them, which costs more and
    /// leaves other last digits in the forces.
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
    /// The orbitals, if the request asked for them.
    pub orbitals: Option<Orbitals>,
}

/// The orbitals of a set of nuclei, with the functions they are built of.
///
/// The functions go atom by atom and shell by shell. A shell has one function for s, three
/// for p (x, y, z) and five for d (xy, yz, z², xz, x²−y²).
#[derive(Clone, Debug, PartialEq)]
pub struct Orbitals {
    /// The energy of each orbital in hartree, the lowest first.
    pub energies: Vec<f64>,
    /// The electrons in each orbital, both spins together: 0 to 2.
    pub occupations: Vec<f64>,
    /// Those of them with spin up: 0 to 1.
    pub occupations_up: Vec<f64>,
    /// `coefficients[orbital][function]`: how much of each function an orbital has.
    pub coefficients: Vec<Vec<f64>>,
    pub shells: Vec<Shell>,
}

/// A shell of functions on one atom: a sum of Gaussians with a common angular part.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Shell {
    /// Which atom it is on: its number among the nuclei of the request.
    pub atom: usize,
    /// 0 for s, 1 for p, 2 for d.
    pub angular_momentum: usize,
    /// The exponents of its Gaussians, in bohr⁻².
    pub exponents: Vec<f64>,
    /// How much of each Gaussian it has.
    pub contractions: Vec<f64>,
}

/// A calculation that gave no result.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub message: String,
    /// `false` when the electronic problem did not converge: trying again with other settings
    /// (a higher electronic temperature) may help. `true` for every other failure.
    pub converged: bool,
}

/// A calculator can be handed to another thread (`Send`), so that a session can be too.
pub trait Calculator: Send {
    fn compute(&mut self, request: &Request) -> Result<Computed, Failure>;
}

/// The three calculators a session keeps.
///
/// The run's calculator goes from step to step and starts each from the electrons of the
/// step before. Questions and trial calculations go to the side calculator, each from scratch,
/// so that asking never changes the run. The orbitals of frames come from the view
/// calculator, which starts each from the frame before: what is drawn may depend on what was
/// drawn before, and the run does not.
pub struct Calculators {
    pub run: Box<dyn Calculator>,
    pub side: Box<dyn Calculator>,
    pub view: Box<dyn Calculator>,
}

impl Calculators {
    /// Three calculators made by the same function.
    pub fn from_factory(make: &dyn Fn() -> Box<dyn Calculator>) -> Calculators {
        Calculators {
            run: make(),
            side: make(),
            view: make(),
        }
    }
}

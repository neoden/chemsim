//! A molecule relaxed on the GFN2-xTB energy of axtb.

use axtb::{Method, Options, SinglePoint};

use crate::model_hessian::inverse_of_the_model;
use crate::walk::{Guess, Limits, Point, State, Surface, Walk};

/// A molecule to relax.
#[derive(Clone, Debug, PartialEq)]
pub struct Molecule {
    /// One for each atom.
    pub atomic_numbers: Vec<usize>,
    /// Where the atoms are, in bohr.
    pub positions: Vec<[f64; 3]>,
    pub charge: i64,
    /// The number of unpaired electrons. `None`: the lowest the electron count allows.
    pub unpaired: Option<usize>,
}

/// How a molecule is relaxed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The molecule is at its minimum when no component of the force on any atom is larger
    /// than this, in hartree per bohr.
    pub largest_force: f64,
    /// The relaxation gives up after this many steps.
    pub max_steps: usize,
    /// The temperature the electrons are smeared at, in kelvin.
    pub electronic_temperature_kelvin: f64,
    /// A multiplier of axtb's own thresholds for the electrons: 1 is its default, smaller is
    /// tighter.
    pub scf_accuracy: f64,
    /// Keep the orbitals of the geometry reached, for whoever draws them
    /// ([`Relaxation::electrons`]). It costs: axtb then solves for all the orbitals and not
    /// for the occupied ones alone.
    pub keep_orbitals: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            largest_force: 2e-5,
            max_steps: 800,
            electronic_temperature_kelvin: 300.0,
            scf_accuracy: 1.0,
            keep_orbitals: false,
        }
    }
}

/// The energy of a molecule as axtb computes it, for the walk to go down.
struct EnergyOfMolecule {
    calculator: axtb::Calculator,
}

impl EnergyOfMolecule {
    fn new(molecule: &Molecule, settings: &Settings) -> Result<EnergyOfMolecule, String> {
        let mut options = Options::default();
        // One thread: the same arithmetic in the same order on every machine.
        options.scf.threads = 1;
        options.scf.etemp = settings.electronic_temperature_kelvin;
        options.scf.accuracy = settings.scf_accuracy;
        options.scf.keep_orbitals = settings.keep_orbitals;
        let calculator = axtb::Calculator::new(
            Method::Gfn2,
            &molecule.atomic_numbers,
            &molecule.positions,
            molecule.charge as f64,
            molecule.unpaired,
            options,
        );
        match calculator {
            Ok(calculator) => Ok(EnergyOfMolecule { calculator }),
            Err(error) => Err(error.to_string()),
        }
    }
}

impl Surface for EnergyOfMolecule {
    type Found = SinglePoint;

    fn evaluate(&mut self, coordinates: &[f64]) -> Result<Point<SinglePoint>, String> {
        let positions = positions_of(coordinates);
        let with_gradient = true;
        // Each calculation starts from the electrons of the one before. When that does not
        // settle, one more attempt from scratch often does.
        let mut found = self.calculator.singlepoint(&positions, with_gradient);
        if found.is_err() {
            self.calculator.reset_guess();
            found = self.calculator.singlepoint(&positions, with_gradient);
        }
        let found = found.map_err(|error| error.to_string())?;

        let Some(gradient) = &found.gradient else {
            return Err("the calculator gave no gradient".to_string());
        };
        let gradient = gradient.iter().flatten().copied().collect();
        Ok(Point {
            energy: found.energy,
            gradient,
            found,
        })
    }
}

fn positions_of(coordinates: &[f64]) -> Vec<[f64; 3]> {
    let atoms = coordinates.chunks_exact(3);
    atoms.map(|atom| [atom[0], atom[1], atom[2]]).collect()
}

/// A molecule on its way to the nearest minimum of its energy.
pub struct Relaxation {
    /// `None`: the molecule could not be computed where it started. `state` says why.
    walk: Option<Walk<EnergyOfMolecule>>,
    /// The state when there is no walk.
    refused: State,
    start: Vec<[f64; 3]>,
}

impl Relaxation {
    /// Computes the molecule where it is. A molecule that cannot be computed there gives a
    /// relaxation that has failed already; [`Relaxation::state`] says why.
    pub fn start(molecule: &Molecule, settings: &Settings) -> Relaxation {
        let failed = |message: String| Relaxation {
            walk: None,
            refused: State::Failed(message),
            start: molecule.positions.clone(),
        };

        if molecule.atomic_numbers.len() != molecule.positions.len() {
            return failed(format!(
                "{} atomic numbers and {} positions",
                molecule.atomic_numbers.len(),
                molecule.positions.len()
            ));
        }
        let energy = match EnergyOfMolecule::new(molecule, settings) {
            Ok(energy) => energy,
            Err(message) => return failed(message),
        };
        let limits = Limits {
            largest_gradient: settings.largest_force,
            max_steps: settings.max_steps,
            ..Limits::default()
        };
        let atomic_numbers = molecule.atomic_numbers.clone();
        let guess: Guess =
            Box::new(move |coordinates| inverse_of_the_model(&atomic_numbers, coordinates));
        let coordinates: Vec<f64> = molecule.positions.iter().flatten().copied().collect();

        match Walk::start(energy, &coordinates, limits, Some(guess)) {
            Ok(walk) => Relaxation {
                walk: Some(walk),
                refused: State::Going,
                start: molecule.positions.clone(),
            },
            Err(message) => failed(message),
        }
    }

    /// Takes one step, if the relaxation is going. Returns the state after it.
    pub fn step(&mut self) -> &State {
        match &mut self.walk {
            Some(walk) => walk.step(),
            None => &self.refused,
        }
    }

    /// Takes steps until the relaxation is no longer going. Returns the state it ended in.
    pub fn run_to_the_end(&mut self) -> State {
        while self.state() == &State::Going {
            self.step();
        }
        self.state().clone()
    }

    pub fn state(&self) -> &State {
        match &self.walk {
            Some(walk) => walk.state(),
            None => &self.refused,
        }
    }

    /// Where the atoms are now, in bohr.
    pub fn positions(&self) -> Vec<[f64; 3]> {
        match &self.walk {
            Some(walk) => positions_of(walk.coordinates()),
            None => self.start.clone(),
        }
    }

    /// The energy where the atoms are now, in hartree. Not a number for a molecule that
    /// could not be computed at all.
    pub fn energy(&self) -> f64 {
        match &self.walk {
            Some(walk) => walk.point().energy,
            None => f64::NAN,
        }
    }

    /// The largest component of the force on any atom, in hartree per bohr.
    pub fn largest_force(&self) -> f64 {
        match &self.walk {
            Some(walk) => walk.largest_gradient(),
            None => f64::NAN,
        }
    }

    /// How many steps were taken.
    pub fn steps(&self) -> usize {
        match &self.walk {
            Some(walk) => walk.steps(),
            None => 0,
        }
    }

    /// What axtb found where the atoms are now: the charges and multipoles of the atoms, and
    /// the orbitals if the settings asked to keep them.
    pub fn electrons(&self) -> Option<&SinglePoint> {
        let walk = self.walk.as_ref()?;
        Some(&walk.point().found)
    }
}

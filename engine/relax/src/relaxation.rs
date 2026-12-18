//! A molecule relaxed on the energy an axtb calculator gives it.

use axtb::SinglePoint;

use crate::model_hessian::inverse_of_the_model;
use crate::walk::{Guess, Limits, Point, State, Surface, Walk};

/// How far a relaxation goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The molecule is at its minimum when no component of the force on any atom is larger
    /// than this, in hartree per bohr.
    pub largest_force: f64,
    /// The relaxation gives up after this many steps.
    pub max_steps: usize,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            largest_force: 2e-5,
            max_steps: 800,
        }
    }
}

/// The energy of a molecule as its axtb calculator computes it, for the walk to go down.
struct EnergyOfMolecule {
    calculator: axtb::Calculator,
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
    /// Starts relaxing the molecule a calculator is of, from where its atoms are (in bohr),
    /// and computes it there. A molecule that cannot be computed there gives a relaxation
    /// that has failed already; [`Relaxation::state`] says why.
    ///
    /// The calculator says what the molecule is (its atoms, charge and spin) and how its
    /// electrons are solved, in what medium: the relaxation goes down the energy it gives,
    /// whatever that is. To have the orbitals of each geometry kept for whoever draws them
    /// ([`Relaxation::electrons`]), ask the calculator to: `options.scf.keep_orbitals`.
    pub fn start(
        calculator: axtb::Calculator,
        positions: &[[f64; 3]],
        settings: &Settings,
    ) -> Relaxation {
        let atomic_numbers = calculator.molecule().numbers.clone();
        if atomic_numbers.len() != positions.len() {
            let message = format!(
                "a calculator of {} atoms and {} positions",
                atomic_numbers.len(),
                positions.len()
            );
            return Relaxation::that_could_not_start(positions, message);
        }
        let energy = EnergyOfMolecule { calculator };
        let limits = Limits {
            largest_gradient: settings.largest_force,
            max_steps: settings.max_steps,
            ..Limits::default()
        };
        let guess: Guess =
            Box::new(move |coordinates| inverse_of_the_model(&atomic_numbers, coordinates));
        let coordinates: Vec<f64> = positions.iter().flatten().copied().collect();

        match Walk::start(energy, &coordinates, limits, Some(guess)) {
            Ok(walk) => Relaxation {
                walk: Some(walk),
                refused: State::Going,
                start: positions.to_vec(),
            },
            Err(message) => Relaxation::that_could_not_start(positions, message),
        }
    }

    /// The relaxation of a molecule that has failed before its first step, for whoever
    /// could not make a calculator of the molecule at all: it reads as any other relaxation
    /// that failed, with the atoms where they were and `why` as what [`Relaxation::state`]
    /// says.
    pub fn that_could_not_start(positions: &[[f64; 3]], why: String) -> Relaxation {
        Relaxation {
            walk: None,
            refused: State::Failed(why),
            start: positions.to_vec(),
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
    /// the orbitals if the calculator was asked to keep them.
    pub fn electrons(&self) -> Option<&SinglePoint> {
        let walk = self.walk.as_ref()?;
        Some(&walk.point().found)
    }
}

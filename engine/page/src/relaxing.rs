//! The relaxation of a molecule, a step at a time: what the page asks for when a person
//! presses Relax, or an agent builds a molecule.
//!
//! The relaxation itself is `chemsim-relax`. Here a molecule and the calculator of a frame
//! become one, with the axtb calculator made by the engine's own function, so that a
//! molecule is relaxed by the method the run is computed with, in the solvent it is in.

use chemsim_relax::{Relaxation, State};

use crate::molecule::Molecule;
use crate::settings::read_calculator;

/// How a relaxation is asked for, beside the molecule and its calculator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelaxationLimits {
    /// The molecule is at its minimum when no component of the force on any atom is larger
    /// than this, in hartree per bohr.
    pub largest_force: f64,
    /// The relaxation gives up after this many steps.
    pub max_steps: usize,
}

/// One relaxation at a time.
#[derive(Default)]
pub struct Relaxing {
    /// The relaxation that is going on, if one was started.
    relaxation: Option<Relaxation>,
}

impl Relaxing {
    pub fn new() -> Relaxing {
        Relaxing { relaxation: None }
    }

    /// Starts relaxing a molecule; a relaxation that was going on is let go of. Returns the
    /// state it starts in: a molecule that cannot be computed where it is has failed already.
    ///
    /// `calculator` is the calculator of a frame as the frame has it, JSON text.
    pub fn start(
        &mut self,
        molecule: &Molecule,
        calculator: &str,
        limits: RelaxationLimits,
    ) -> State {
        self.relaxation = None;
        let settings = match read_calculator(calculator) {
            Ok(settings) => settings,
            Err(message) => return State::Failed(message),
        };
        let how_far = chemsim_relax::Settings {
            largest_force: limits.largest_force,
            max_steps: limits.max_steps,
        };
        let made = settings.method_of(
            &molecule.atomic_numbers,
            &molecule.positions,
            molecule.charge,
            molecule.unpaired,
        );
        let relaxation = match made {
            Ok(calculator) => Relaxation::start(
                calculator,
                &molecule.atomic_numbers,
                &molecule.positions,
                &how_far,
            ),
            Err(error) => Relaxation::that_could_not_start(&molecule.positions, error.to_string()),
        };
        let state = relaxation.state().clone();
        self.relaxation = Some(relaxation);
        state
    }

    /// Takes one step of the relaxation, if it is going. Returns the state after it.
    pub fn step(&mut self) -> State {
        match &mut self.relaxation {
            Some(relaxation) => relaxation.step().clone(),
            None => State::Failed(NOTHING_IS_RELAXED.to_string()),
        }
    }

    /// Lets go of the relaxation.
    pub fn stop(&mut self) {
        self.relaxation = None;
    }

    /// Where the relaxation is, as a flat list of numbers: how many steps were taken, the
    /// energy (hartree), the largest component of the force on any atom (hartree per bohr),
    /// the number of atoms, and then the position of each atom (bohr), three numbers for
    /// each.
    pub fn numbers(&self) -> Result<Vec<f64>, String> {
        let Some(relaxation) = &self.relaxation else {
            return Err(NOTHING_IS_RELAXED.to_string());
        };
        let positions = relaxation.positions();
        let mut numbers = vec![
            relaxation.steps() as f64,
            relaxation.energy(),
            relaxation.largest_force(),
            positions.len() as f64,
        ];
        numbers.extend(positions.iter().flatten());
        Ok(numbers)
    }
}

const NOTHING_IS_RELAXED: &str = "no relaxation was started";

#[cfg(test)]
mod tests {
    use super::*;

    const ANGSTROM: f64 = 1.0 / 0.529177210903;

    /// Water with its bonds a little too long and its angle a little too wide.
    fn water() -> Molecule {
        Molecule {
            atomic_numbers: vec![8, 1, 1],
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.05 * ANGSTROM, 0.0, 0.0],
                [-0.4 * ANGSTROM, 0.97 * ANGSTROM, 0.0],
            ],
            charge: 0,
            unpaired: None,
        }
    }

    /// The energy water comes to when it is relaxed with this calculator, hartree.
    fn relaxed_with(calculator: &str) -> f64 {
        let mut relaxing = Relaxing::new();
        let limits = RelaxationLimits {
            largest_force: 5e-5,
            max_steps: 600,
        };
        let mut state = relaxing.start(&water(), calculator, limits);
        while state == State::Going {
            state = relaxing.step();
        }
        assert_eq!(state, State::Converged);
        relaxing.numbers().unwrap()[1]
    }

    #[test]
    fn a_molecule_is_relaxed_by_the_method_of_its_calculator() {
        let gfn2 = r#"{ "name": "GFN2-xTB", "settings": { "scf_accuracy": 1,
            "electronic_temperature": { "unit": "K", "amount": 300 }, "solvent": null } }"#;
        let gxtb = r#"{ "name": "g-xTB", "settings": { "scf_accuracy": 1,
            "electronic_temperature": { "unit": "K", "amount": 0 } } }"#;
        // The two methods count the energy from different zeros: GFN2-xTB has the valence
        // electrons alone, about -5 Eh for water; g-xTB about -76 Eh.
        let with_gfn2 = relaxed_with(gfn2);
        let with_gxtb = relaxed_with(gxtb);
        assert!((with_gfn2 + 5.07).abs() < 0.05, "{with_gfn2}");
        assert!((with_gxtb + 76.4).abs() < 0.3, "{with_gxtb}");
    }
}

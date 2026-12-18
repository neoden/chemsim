//! The electronic structure of a molecule, straight from axtb, as a flat list of numbers.
//!
//! This is what a viewer draws from: the orbitals with the functions they are built of, and
//! the charges, dipoles and quadrupoles of the atoms. It needs no world: atoms, positions,
//! charge, spin and settings in, numbers out.
//!
//! # The layout of the numbers
//!
//! Everything is in atomic units (bohr, hartree). The list begins with a header of
//! [`HEADER`] numbers:
//!
//! | Place | |
//! |---|---|
//! | 0 | the energy |
//! | 1 | the number of atoms |
//! | 2 | the number of functions, 0 when the orbitals were not kept |
//! | 3 | the number of orbitals |
//! | 4 | the number of shells, 0 when the orbitals were not kept |
//! | 5 | how many iterations the electrons took |
//!
//! Then, one after another:
//!
//! | How many | |
//! |---|---|
//! | atoms | the charge of each atom (Mulliken) |
//! | 3 × atoms | the dipole of each atom: x, y, z |
//! | 6 × atoms | the quadrupole of each atom, traceless: xx, xy, yy, xz, yz, zz |
//! | orbitals | the energy of each orbital, the lowest first |
//! | orbitals | the electrons in each orbital, both spins together: 0 to 2 |
//! | orbitals | those of them with spin up: 0 to 1 |
//! | orbitals × functions | the coefficients, orbital by orbital |
//! | for each shell | the atom it is on, its angular momentum (0 s, 1 p, 2 d), the number of its Gaussians, their exponents, their contractions |
//!
//! The multipoles of an atom are those of its share of the electrons and its nucleus, about
//! the nucleus.
//!
//! The functions go atom by atom and shell by shell: one for s, three for p in the order
//! **x, y, z**, five for d in the order xy, yz, z², xz, x²−y². (axtb itself has its p
//! functions as y, z, x; they are put in order here.)

use axtb::{Method, Options, SinglePoint};
use chemsim_relax::Molecule;

use crate::settings::ElectronSettings;

/// How many numbers the header of the list has.
pub const HEADER: usize = 6;

/// A calculation that gave no electronic structure.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub message: String,
    /// `false` when the electrons did not converge: a higher electronic temperature may
    /// help. `true` for every other failure.
    pub converged: bool,
}

/// What makes two molecules the same one to axtb.
#[derive(Clone, PartialEq)]
struct MoleculeKey {
    atomic_numbers: Vec<usize>,
    charge: i64,
    unpaired: Option<usize>,
}

/// Computes electronic structures, one after another.
///
/// Asked to, it starts a calculation from the electrons of the one before when the molecule
/// is the same, which is quicker. Then what is found depends on what was found before, and
/// a wrong solution, once met, is carried on: GFN2-xTB has unphysical ones of lower energy.
/// The page asks for every picture `fresh`, so that a picture is of its frame alone. A run
/// never depends on any of this: it does not compute with it.
#[derive(Default)]
pub struct Electrons {
    /// The axtb calculator of the molecule computed last, with that molecule.
    current: Option<(MoleculeKey, axtb::Calculator)>,
}

impl Electrons {
    pub fn new() -> Electrons {
        Electrons { current: None }
    }

    /// The electronic structure of a molecule where its atoms are, with the orbitals.
    ///
    /// `fresh`: start from scratch and not from the electrons computed before, so that the
    /// answer does not depend on what was computed before.
    pub fn compute(
        &mut self,
        molecule: &Molecule,
        settings: &ElectronSettings,
        fresh: bool,
    ) -> Result<SinglePoint, Failure> {
        let calculator = self.calculator_for(molecule)?;
        calculator.options.scf.etemp = settings.electronic_temperature_kelvin;
        calculator.options.scf.accuracy = settings.scf_accuracy;
        calculator.options.scf.keep_orbitals = true;
        if fresh {
            calculator.reset_guess();
        }

        let with_gradient = false;
        let mut found = calculator.singlepoint(&molecule.positions, with_gradient);
        if found.is_err() {
            // The iterations started from the electrons of the geometry before and did not
            // settle. One more attempt from scratch.
            calculator.reset_guess();
            found = calculator.singlepoint(&molecule.positions, with_gradient);
        }
        found.map_err(|error| {
            // Iterations that blow up numerically are iterations that do not settle.
            let did_not_converge = matches!(
                error,
                axtb::Error::ScfNotConverged { .. } | axtb::Error::Numerical(_)
            );
            Failure {
                message: error.to_string(),
                converged: !did_not_converge,
            }
        })
    }

    /// The axtb calculator for this molecule: the one already there if the molecule is the
    /// same as the last time, a new one otherwise.
    fn calculator_for(&mut self, molecule: &Molecule) -> Result<&mut axtb::Calculator, Failure> {
        let key = MoleculeKey {
            atomic_numbers: molecule.atomic_numbers.clone(),
            charge: molecule.charge,
            unpaired: molecule.unpaired,
        };
        let is_the_same_molecule = self
            .current
            .as_ref()
            .is_some_and(|(current, _)| *current == key);
        if !is_the_same_molecule {
            self.current = None;
            let mut options = Options::default();
            // One thread: WebAssembly has one, and the arithmetic goes in the same order
            // everywhere.
            options.scf.threads = 1;
            let calculator = axtb::Calculator::new(
                Method::Gfn2,
                &molecule.atomic_numbers,
                &molecule.positions,
                molecule.charge as f64,
                molecule.unpaired,
                options,
            )
            .map_err(|error| Failure {
                message: error.to_string(),
                converged: true,
            })?;
            self.current = Some((key, calculator));
        }
        let (_, calculator) = self
            .current
            .as_mut()
            .expect("the calculator has just been set");
        Ok(calculator)
    }
}

/// What axtb found, as the flat list of numbers described at the top of this file.
///
/// Without the orbitals (a calculation that did not keep them) the list has the energies and
/// occupations of the orbitals and no coefficients or shells.
pub fn as_numbers(found: &SinglePoint) -> Result<Vec<f64>, String> {
    let atom_count = found.qat.len();
    let mut numbers = vec![0.0; HEADER];
    numbers[0] = found.energy;
    numbers[1] = atom_count as f64;
    numbers[5] = found.iterations as f64;

    numbers.extend(&found.qat);
    numbers.extend(found.dpat.iter().flatten());
    numbers.extend(found.qpat.iter().flatten());

    let Some(orbitals) = &found.orbitals else {
        numbers[3] = found.orbital_energies.len() as f64;
        numbers.extend(&found.orbital_energies);
        numbers.extend(&found.occupations);
        // Without the orbitals axtb does not say which spin the electrons have: half each.
        numbers.extend(found.occupations.iter().map(|both| 0.5 * both));
        return Ok(numbers);
    };

    // A closed shell comes as one set of orbitals holding 0 to 2 electrons each. An open
    // shell comes as two, spin up and spin down, with the same orbitals.
    let Some(up) = orbitals.sets.first() else {
        return Err("the calculator gave no orbitals".to_string());
    };
    let orbital_count = up.energies.len();
    numbers[3] = orbital_count as f64;
    numbers.extend(&up.energies);
    match orbitals.sets.get(1) {
        Some(down) => {
            let both = up.occupations.iter().zip(&down.occupations);
            numbers.extend(both.map(|(up, down)| up + down));
            numbers.extend(&up.occupations);
        }
        None => {
            numbers.extend(&up.occupations);
            numbers.extend(up.occupations.iter().map(|both| 0.5 * both));
        }
    }

    let place_in_axtb = places_in_axtb(orbitals)?;
    let function_count = place_in_axtb.len();
    numbers[2] = function_count as f64;
    if function_count > 0 {
        for orbital in up.coefficients.chunks(function_count) {
            numbers.extend(place_in_axtb.iter().map(|&place| orbital[place]));
        }
    }

    let mut shell_count = 0;
    for (atom, shells_of_atom) in orbitals.shells.iter().enumerate() {
        for shell in shells_of_atom {
            shell_count += 1;
            numbers.extend([atom as f64, shell.l as f64, shell.nprim as f64]);
            numbers.extend(&shell.alpha[..shell.nprim]);
            numbers.extend(&shell.coeff[..shell.nprim]);
        }
    }
    numbers[4] = shell_count as f64;
    Ok(numbers)
}

/// For every function in the order given here (p as x, y, z), where axtb has it (p as
/// y, z, x).
fn places_in_axtb(orbitals: &axtb::Orbitals) -> Result<Vec<usize>, String> {
    let mut places: Vec<usize> = Vec::new();
    for shell in orbitals.shells.iter().flatten() {
        let first = places.len();
        match shell.l {
            0 => places.push(first),
            1 => places.extend([first + 2, first, first + 1]),
            2 => places.extend(first..first + 5),
            l => return Err(format!("a shell with l = {l} is not supported")),
        }
    }
    Ok(places)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const ANGSTROM: f64 = 1.0 / 0.529177210903;

    pub(crate) fn settings() -> ElectronSettings {
        ElectronSettings {
            scf_accuracy: 1.0,
            electronic_temperature_kelvin: 300.0,
        }
    }

    /// Ammonia and borane 3.2 Å apart along x: nitrogen first, boron fifth.
    pub(crate) fn ammonia_and_borane() -> Molecule {
        let angstrom = [
            [0.0, 0.0, 0.0],
            [-0.38, 0.94, 0.0],
            [-0.38, -0.47, 0.814],
            [-0.38, -0.47, -0.814],
            [3.2, 0.0, 0.0],
            [3.2, 1.19, 0.0],
            [3.2, -0.595, 1.031],
            [3.2, -0.595, -1.031],
        ];
        Molecule {
            atomic_numbers: vec![7, 1, 1, 1, 5, 1, 1, 1],
            positions: angstrom
                .iter()
                .map(|atom| atom.map(|x| x * ANGSTROM))
                .collect(),
            charge: 0,
            unpaired: None,
        }
    }

    /// The list of numbers taken apart again, as the page does it.
    pub(crate) struct Unpacked {
        pub energy: f64,
        pub atom_count: usize,
        pub function_count: usize,
        pub orbital_count: usize,
        pub charges: Vec<f64>,
        pub energies: Vec<f64>,
        pub occupations: Vec<f64>,
        pub occupations_up: Vec<f64>,
        /// `coefficients[orbital][function]`
        pub coefficients: Vec<Vec<f64>>,
        /// The atom and the angular momentum of each shell.
        pub shells: Vec<(usize, usize)>,
        /// How many numbers were read: all of them, if the layout is as described.
        pub read: usize,
    }

    pub(crate) fn unpack(numbers: &[f64]) -> Unpacked {
        let atom_count = numbers[1] as usize;
        let function_count = numbers[2] as usize;
        let orbital_count = numbers[3] as usize;
        let shell_count = numbers[4] as usize;
        let mut at = HEADER;
        let mut take = |count: usize| {
            let taken = numbers[at..at + count].to_vec();
            at += count;
            taken
        };
        let charges = take(atom_count);
        let _dipoles = take(3 * atom_count);
        let _quadrupoles = take(6 * atom_count);
        let energies = take(orbital_count);
        let occupations = take(orbital_count);
        let occupations_up = take(orbital_count);
        let mut coefficients = Vec::new();
        for _ in 0..orbital_count {
            coefficients.push(take(function_count));
        }
        let mut shells = Vec::new();
        for _ in 0..shell_count {
            let shell = take(3);
            let gaussians = shell[2] as usize;
            take(gaussians);
            take(gaussians);
            shells.push((shell[0] as usize, shell[1] as usize));
        }
        Unpacked {
            energy: numbers[0],
            atom_count,
            function_count,
            orbital_count,
            charges,
            energies,
            occupations,
            occupations_up,
            coefficients,
            shells,
            read: at,
        }
    }

    #[test]
    fn the_numbers_have_the_orbitals_and_the_functions_they_are_built_of() {
        let mut electrons = Electrons::new();
        let found = electrons
            .compute(&ammonia_and_borane(), &settings(), false)
            .unwrap();
        let numbers = as_numbers(&found).unwrap();
        let unpacked = unpack(&numbers);
        assert_eq!(unpacked.read, numbers.len(), "the layout is as described");
        assert_eq!(unpacked.atom_count, 8);
        assert!((unpacked.energy - found.energy).abs() == 0.0);

        // GFN2-xTB gives hydrogen one s function, nitrogen and boron an s and three p.
        let function_count = 4 + 4 + 6;
        assert_eq!(unpacked.function_count, function_count);
        assert_eq!(unpacked.orbital_count, function_count);
        let shells_of_nitrogen: Vec<usize> = unpacked
            .shells
            .iter()
            .filter(|(atom, _)| *atom == 0)
            .map(|(_, angular_momentum)| *angular_momentum)
            .collect();
        assert_eq!(shells_of_nitrogen, [0, 1]);

        // Fourteen valence electrons, paired: seven orbitals with two each, lowest first.
        let electron_count: f64 = unpacked.occupations.iter().sum();
        assert!((electron_count - 14.0).abs() < 1e-6, "{electron_count}");
        assert!(unpacked.occupations[6] > 1.99 && unpacked.occupations[7] < 0.01);
        assert!((unpacked.occupations_up[6] - 1.0).abs() < 0.01);
        assert!(unpacked.energies.windows(2).all(|pair| pair[0] <= pair[1]));

        // The molecule is neutral, and nitrogen takes electrons from its hydrogens.
        let total_charge: f64 = unpacked.charges.iter().sum();
        assert!(total_charge.abs() < 1e-8, "{total_charge}");
        assert!(unpacked.charges[0] < -0.1);
    }

    #[test]
    fn the_p_functions_come_as_x_y_z() {
        // Nitrogen, two atoms along x. Each has an s and three p functions: s, x, y, z.
        // The orbitals along the bond (sigma) are built of s and the p along x alone; the
        // others (pi) of the p along y and z alone.
        let nitrogen = Molecule {
            atomic_numbers: vec![7, 7],
            positions: vec![[0.0, 0.0, 0.0], [1.1 * ANGSTROM, 0.0, 0.0]],
            charge: 0,
            unpaired: None,
        };
        let found = Electrons::new()
            .compute(&nitrogen, &settings(), false)
            .unwrap();
        let unpacked = unpack(&as_numbers(&found).unwrap());
        assert_eq!(unpacked.function_count, 8);

        let mut sigma_count = 0;
        let mut pi_count = 0;
        for orbital in &unpacked.coefficients {
            let along_bond = orbital[1].abs() + orbital[5].abs();
            let across_bond =
                orbital[2].abs() + orbital[3].abs() + orbital[6].abs() + orbital[7].abs();
            let has_s = orbital[0].abs() + orbital[4].abs() > 1e-6;
            if across_bond < 1e-6 {
                sigma_count += 1;
            } else {
                assert!(along_bond < 1e-6 && !has_s, "{orbital:?}");
                pi_count += 1;
            }
        }
        assert_eq!((sigma_count, pi_count), (4, 4));
    }

    #[test]
    fn an_open_shell_says_which_electrons_have_spin_up() {
        // Oxygen has two unpaired electrons.
        let oxygen = Molecule {
            atomic_numbers: vec![8, 8],
            positions: vec![[0.0, 0.0, 0.0], [1.21 * ANGSTROM, 0.0, 0.0]],
            charge: 0,
            unpaired: Some(2),
        };
        let found = Electrons::new()
            .compute(&oxygen, &settings(), false)
            .unwrap();
        let unpacked = unpack(&as_numbers(&found).unwrap());
        let both: f64 = unpacked.occupations.iter().sum();
        let up: f64 = unpacked.occupations_up.iter().sum();
        assert!((both - 12.0).abs() < 1e-6, "{both}");
        assert!((up - 7.0).abs() < 1e-6, "{up} of them have spin up");
    }

    #[test]
    fn a_molecule_that_cannot_be_computed_is_a_failure_with_its_reason() {
        let mut impossible = ammonia_and_borane();
        impossible.unpaired = Some(1);
        let failure = Electrons::new()
            .compute(&impossible, &settings(), false)
            .unwrap_err();
        assert!(failure.converged, "it is not the iterations that failed");
        assert!(!failure.message.is_empty());
    }

    #[test]
    fn frames_of_one_molecule_are_computed_one_from_another_and_a_fresh_one_from_scratch() {
        let mut electrons = Electrons::new();
        let molecule = ammonia_and_borane();
        let first = electrons.compute(&molecule, &settings(), false).unwrap();
        let second = electrons.compute(&molecule, &settings(), false).unwrap();
        let fresh = electrons.compute(&molecule, &settings(), true).unwrap();
        assert_eq!(first.guess, fresh.guess);
        assert_eq!(second.guess, "previous");
        assert_ne!(fresh.guess, "previous");
        assert!((second.energy - first.energy).abs() < 1e-8);
    }
}

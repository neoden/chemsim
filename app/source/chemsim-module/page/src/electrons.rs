//! The electronic structure of a molecule, straight from axtb, as a flat list of numbers.
//!
//! This is what a viewer draws from: the orbitals with the functions they are built of, and
//! the charges, dipoles and quadrupoles of the atoms. It needs no world: atoms, positions,
//! charge, spin and settings in, numbers out. The settings are those of the engine's
//! calculator, and the axtb calculator is made by the engine's own function
//! ([`AxtbSettings::calculator_of`]): a picture is of the molecule as the run computes it,
//! in the same solvent.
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
//! | 2 | the number of functions |
//! | 3 | the number of orbitals |
//! | 4 | the number of shells |
//! | 5 | how many iterations the electrons took |
//! | 6 | 1 if the bond orders are there, 0 if they were not asked for |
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
//! | atoms × atoms | if they were asked for: the bond order of each two atoms (Mayer), row by row; an atom has none with itself |
//!
//! What takes time to work out and is not drawn is there only when it is asked for
//! ([`Also`]): whoever draws asks for what it shows.
//!
//! The multipoles of an atom are those of its share of the electrons and its nucleus, about
//! the nucleus.
//!
//! The functions go atom by atom and shell by shell: one for s, three for p in the order
//! **x, y, z**, five for d in the order xy, yz, z², xz, x²−y². (axtb itself has its p
//! functions as y, z, x; they are put in order here.)

use axtb::method::Want;
use axtb::{Method, SinglePoint};
use chemsim_engine::axtb_calculator::AxtbSettings;

use crate::molecule::Molecule;
use crate::settings::read_calculator;

/// How many numbers the header of the list has.
pub const HEADER: usize = 7;

/// What a picture is asked to have beside the orbitals and the multipoles of the atoms.
/// Each of these takes time to work out from the electrons once they are found, and none
/// changes anything else: it is asked for only while it is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Also {
    /// The bond order of each two atoms (Mayer), the same the engine answers `bond_orders`
    /// with.
    pub bond_orders: bool,
}

impl Also {
    /// The bit of [`Also::bond_orders`] in the whole number the flat interface takes.
    pub const BOND_ORDERS: i32 = 1;

    /// From the whole number the flat interface takes: the sum of the bits of what is
    /// asked for.
    pub fn from_bits(bits: i32) -> Also {
        Also {
            bond_orders: bits & Also::BOND_ORDERS != 0,
        }
    }
}

/// A calculation that gave no electronic structure.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub message: String,
    /// `false` when the electrons did not converge: a higher electronic temperature may
    /// help. `true` for every other failure.
    pub converged: bool,
}

/// What an axtb calculator was made for: the molecule (its atoms, charge and spin, wherever
/// the atoms are) and the settings. Asked for the same again, the calculator is used again.
#[derive(Clone, PartialEq)]
struct MadeFor {
    atomic_numbers: Vec<usize>,
    charge: i64,
    unpaired: Option<usize>,
    settings: AxtbSettings,
}

/// Computes electronic structures, one after another.
///
/// Asked to, it starts a calculation from the electrons of the one before when the molecule
/// and the settings are the same, which is quicker. Then what is found depends on what was
/// found before, and a wrong solution, once met, is carried on: GFN2-xTB has unphysical ones
/// of lower energy. The page asks for every picture `fresh`, so that a picture is of its
/// frame alone. A run never depends on any of this: it does not compute with it.
#[derive(Default)]
pub struct Electrons {
    /// The axtb calculator of the molecule computed last, with what it was made for.
    current: Option<(MadeFor, axtb::Calculator)>,
}

impl Electrons {
    pub fn new() -> Electrons {
        Electrons { current: None }
    }

    /// The electronic structure of a molecule where its atoms are, with the orbitals.
    ///
    /// `fresh`: start from scratch and not from the electrons computed before, so that the
    /// answer does not depend on what was computed before. `also`: what to work out beside
    /// the orbitals.
    pub fn compute(
        &mut self,
        molecule: &Molecule,
        settings: &AxtbSettings,
        fresh: bool,
        also: Also,
    ) -> Result<SinglePoint, Failure> {
        let calculator = self.calculator_for(molecule, settings)?;
        if fresh {
            calculator.reset_wavefunction();
        }

        // When the iterations started from the electrons of the geometry before do not
        // settle, axtb itself makes one more attempt from scratch.
        let want = Want {
            orbitals: true,
            bond_orders: also.bond_orders,
            ..Want::ENERGY
        };
        let found = calculator.singlepoint(&molecule.positions, &want);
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

    /// The electronic structure of a molecule where its atoms are, as the flat list of
    /// numbers described at the top of this file.
    ///
    /// `calculator` is the calculator of a frame as the frame has it, JSON text:
    /// `{ "name": "GFN2-xTB", "settings": { ... } }`.
    pub fn numbers_of(
        &mut self,
        molecule: &Molecule,
        calculator: &str,
        fresh: bool,
        also: Also,
    ) -> Result<Vec<f64>, Failure> {
        let not_computed = |message: String| Failure {
            message,
            converged: true,
        };
        let settings = read_calculator(calculator).map_err(not_computed)?;
        let found = self.compute(molecule, &settings, fresh, also)?;
        as_numbers(&found).map_err(not_computed)
    }

    /// The axtb calculator for this molecule with these settings: the one already there if
    /// both are the same as the last time, a new one otherwise. The settings are part of
    /// it: axtb fixes the solvent when a calculator is made, and a calculator made for one
    /// solvent would go on computing in it.
    fn calculator_for(
        &mut self,
        molecule: &Molecule,
        settings: &AxtbSettings,
    ) -> Result<&mut axtb::Calculator, Failure> {
        let wanted = MadeFor {
            atomic_numbers: molecule.atomic_numbers.clone(),
            charge: molecule.charge,
            unpaired: molecule.unpaired,
            settings: *settings,
        };
        let is_the_one_there = self
            .current
            .as_ref()
            .is_some_and(|(made_for, _)| *made_for == wanted);
        if !is_the_one_there {
            self.current = None;
            let calculator = settings
                .calculator_of(
                    &molecule.atomic_numbers,
                    &molecule.positions,
                    molecule.charge,
                    molecule.unpaired,
                )
                .map_err(|error| Failure {
                    message: error.to_string(),
                    converged: true,
                })?;
            self.current = Some((wanted, calculator));
        }
        let (_, calculator) = self
            .current
            .as_mut()
            .expect("the calculator has just been set");
        Ok(calculator)
    }
}

/// What axtb found in a calculation asked for the orbitals, as the flat list of numbers
/// described at the top of this file.
pub fn as_numbers(found: &SinglePoint) -> Result<Vec<f64>, String> {
    let Some(electronic) = &found.electronic else {
        return Err("the calculator found no electrons".to_string());
    };
    let atom_count = found.charges.len();
    let mut numbers = vec![0.0; HEADER];
    numbers[0] = found.energy;
    numbers[1] = atom_count as f64;
    numbers[5] = electronic.scf.iterations as f64;

    numbers.extend(&found.charges);
    numbers.extend(electronic.atomic_dipoles.iter().flatten());
    numbers.extend(electronic.atomic_quadrupoles.iter().flatten());

    let Some(orbitals) = &electronic.orbitals else {
        return Err("the calculator did not keep the orbitals".to_string());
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

    // The bond orders are there when the calculation was asked for them.
    if let Some(bond_orders) = &electronic.bond_orders {
        numbers[6] = 1.0;
        numbers.extend(bond_orders);
    }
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
    use chemsim_engine::axtb_calculator::Solvent;

    const ANGSTROM: f64 = 1.0 / 0.529177210903;

    pub(crate) fn settings() -> AxtbSettings {
        AxtbSettings {
            accuracy: 1.0,
            electronic_temperature_kelvin: 300.0,
            solvent: None,
        }
    }

    fn settings_in(solvent: &str) -> AxtbSettings {
        AxtbSettings {
            solvent: Solvent::named(solvent),
            ..settings()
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
    fn the_bond_orders_come_when_they_are_asked_for() {
        let molecule = ammonia_and_borane();
        let atom_count = molecule.atomic_numbers.len();
        let mut electrons = Electrons::new();
        let asked = Also { bond_orders: true };
        let without = as_numbers(
            &electrons
                .compute(&molecule, &settings(), true, Also::default())
                .unwrap(),
        )
        .unwrap();
        let with = as_numbers(&electrons.compute(&molecule, &settings(), true, asked).unwrap())
            .unwrap();

        assert_eq!(without[6], 0.0);
        assert_eq!(with[6], 1.0);
        assert_eq!(with.len(), without.len() + atom_count * atom_count);
        // Asking for them changes nothing else.
        assert_eq!(with[..6], without[..6]);
        assert_eq!(with[HEADER..without.len()], without[HEADER..]);

        let orders = &with[without.len()..];
        let order = |first: usize, second: usize| orders[first * atom_count + second];
        // The nitrogen (atom 0) holds its three hydrogens, and not the boron 3.2 A away.
        for hydrogen in 1..4 {
            assert!(order(0, hydrogen) > 0.8, "N-H: {}", order(0, hydrogen));
            assert_eq!(order(0, hydrogen), order(hydrogen, 0));
        }
        assert!(order(0, 4) < 0.1, "N-B apart: {}", order(0, 4));
        assert_eq!(order(0, 0), 0.0);
    }

    #[test]
    fn the_numbers_have_the_orbitals_and_the_functions_they_are_built_of() {
        let mut electrons = Electrons::new();
        let found = electrons
            .compute(&ammonia_and_borane(), &settings(), false, Also::default())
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
            .compute(&nitrogen, &settings(), false, Also::default())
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
            .compute(&oxygen, &settings(), false, Also::default())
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
            .compute(&impossible, &settings(), false, Also::default())
            .unwrap_err();
        assert!(failure.converged, "it is not the iterations that failed");
        assert!(!failure.message.is_empty());
    }

    #[test]
    fn frames_of_one_molecule_are_computed_one_from_another_and_a_fresh_one_from_scratch() {
        let mut electrons = Electrons::new();
        let molecule = ammonia_and_borane();
        let first = electrons.compute(&molecule, &settings(), false, Also::default()).unwrap();
        let second = electrons.compute(&molecule, &settings(), false, Also::default()).unwrap();
        let fresh = electrons.compute(&molecule, &settings(), true, Also::default()).unwrap();
        let started_from = |found: &SinglePoint| found.scf().unwrap().start;
        assert_eq!(started_from(&first), started_from(&fresh));
        assert_eq!(started_from(&second), "previous");
        assert_ne!(started_from(&fresh), "previous");
        assert!((second.energy - first.energy).abs() < 1e-8);
    }

    #[test]
    fn the_electrons_are_those_of_the_molecule_in_its_solvent() {
        // Ammonium, an ion: water lowers its energy by 0.14 Eh and its orbitals with it.
        let ammonium = Molecule {
            atomic_numbers: vec![7, 1, 1, 1, 1],
            positions: [
                [0.0, 0.0, 0.0],
                [0.594403, 0.594403, 0.594403],
                [0.594403, -0.594403, -0.594403],
                [-0.594403, 0.594403, -0.594403],
                [-0.594403, -0.594403, 0.594403],
            ]
            .iter()
            .map(|atom| atom.map(|x| x * ANGSTROM))
            .collect(),
            charge: 1,
            unpaired: None,
        };
        let mut electrons = Electrons::new();
        let in_vacuum = electrons.compute(&ammonium, &settings(), true, Also::default()).unwrap();
        let in_water = electrons
            .compute(&ammonium, &settings_in("water"), true, Also::default())
            .unwrap();
        assert!(in_water.energy < in_vacuum.energy - 0.1);
        let highest_occupied = 3;
        let level_of = |found: &SinglePoint| {
            let levels = &found.electronic.as_ref().unwrap().levels;
            levels[0].energies[highest_occupied]
        };
        let level_in_water = level_of(&in_water);
        let level_in_vacuum = level_of(&in_vacuum);
        let raised_by = level_in_water - level_in_vacuum;
        assert!(raised_by > 0.1, "{raised_by} Eh");
    }

    #[test]
    fn a_molecule_asked_for_in_another_solvent_is_computed_in_that_one() {
        // One calculator of electrons, the same molecule, the solvent changed back and
        // forth, never from scratch: each answer is the one a new calculator gives.
        let molecule = ammonia_and_borane();
        let alone = |settings: &AxtbSettings| {
            let found = Electrons::new().compute(&molecule, settings, true, Also::default());
            found.unwrap().energy
        };
        let in_vacuum = alone(&settings());
        let in_water = alone(&settings_in("water"));
        let in_hexane = alone(&settings_in("hexane"));
        assert!(in_water < in_hexane && in_hexane < in_vacuum);

        let mut electrons = Electrons::new();
        let asked = [
            (settings(), in_vacuum),
            (settings_in("water"), in_water),
            (settings_in("water"), in_water),
            (settings_in("hexane"), in_hexane),
            (settings(), in_vacuum),
            (settings_in("water"), in_water),
        ];
        for (settings, expected) in asked {
            let found = electrons.compute(&molecule, &settings, false, Also::default()).unwrap();
            assert!(
                (found.energy - expected).abs() < 1e-8,
                "{:?}: {} Eh, alone {expected} Eh",
                settings.solvent,
                found.energy
            );
        }
    }

    #[test]
    fn hotter_electrons_asked_for_are_the_ones_computed() {
        // The other settings reach a calculator that is already there too.
        let molecule = ammonia_and_borane();
        let hot = AxtbSettings {
            electronic_temperature_kelvin: 5000.0,
            ..settings()
        };
        let mut electrons = Electrons::new();
        let cold = electrons.compute(&molecule, &settings(), false, Also::default()).unwrap();
        let cold_energy = cold.energy;
        let hot_energy = electrons.compute(&molecule, &hot, false, Also::default()).unwrap().energy;
        let alone = Electrons::new().compute(&molecule, &hot, true, Also::default()).unwrap().energy;
        assert!((hot_energy - cold_energy).abs() > 1e-6);
        assert!((hot_energy - alone).abs() < 1e-8);
    }
}

//! The electronic structure of a molecule, straight from axtb, as a flat list of numbers.
//!
//! This is what a viewer draws from: the orbitals with the functions they are built of, and
//! the charges, dipoles and quadrupoles of the atoms. It needs no world: atoms, positions,
//! charge, spin and the calculator of a frame in, numbers out. The method and its settings
//! are those of the engine's calculator, and the axtb calculator is made by the engine's
//! own function for that method ([`FrameCalculator::method_of`]): a picture is of the
//! molecule as the run computes it, by the same method, in the same solvent.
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
//! | 3 | the number of levels: as many as there are functions, or twice as many where the two spins have levels of their own (g-xTB with unpaired electrons) |
//! | 4 | the number of shells |
//! | 5 | how many iterations the electrons took |
//! | 6 | 1 if the bond orders are there, 0 if they were not asked for |
//! | 7 | 1 if the shares of the levels on chosen atoms are there, 0 if they were not asked for |
//! | 8 | one more than the place of the level that is told in full (its number as `levels` numbers them), 0 if none is |
//!
//! Then, one after another:
//!
//! | How many | |
//! |---|---|
//! | atoms | the charge of each atom (Mulliken) |
//! | 3 × atoms | the dipole of each atom: x, y, z |
//! | 6 × atoms | the quadrupole of each atom, traceless: xx, xy, yy, xz, yz, zz |
//! | levels | the energy of each level, the lowest first |
//! | levels | the electrons in each level: 0 to 2 in a level for both spins, 0 to 1 in a level for one |
//! | levels | those of them with spin up: 0 to 1 |
//! | levels | which electrons each level is for: 0 both spins, 1 spin up, 2 spin down |
//! | levels × functions | the coefficients, level by level |
//! | for each shell | the atom it is on, its angular momentum (0 s, 1 p, 2 d), the number of its Gaussians, their exponents, their contractions |
//! | atoms × atoms | if they were asked for: the bond order of each two atoms (Mayer), row by row; an atom has none with itself |
//!
//! Then, if the shares on two sets of chosen atoms were asked for ([`Also::shares_on`]):
//!
//! | How many | |
//! |---|---|
//! | levels | the share of each level on the atoms of the first set, all of them together |
//! | levels | the same on the second set |
//! | levels | the overlap of the two sets in each level: above zero the level holds them together, below zero it pushes them apart |
//!
//! Then, if a level was asked for in full ([`Also::level_in_full`]), what it is made of:
//!
//! | How many | |
//! |---|---|
//! | shells | the principal number of each shell: 2 for `2p` |
//! | shells | the share of each shell in the level; they add up to one |
//! | 1 | what the level does between atoms: 0 bonding, 1 antibonding, 2 bonding and antibonding, 3 nonbonding |
//! | 1 | the number of pairs of atoms it holds together or pushes apart |
//! | 3 × pairs | of each pair the two atoms and their overlap in the level, the strongest first; pairs with an overlap below 0.1 either way are left out |
//!
//! Both are read by the engine's own code (`chemsim_engine::electrons`, Mulliken's way): a
//! picture says of a level what the engine answers the query `orbital` with.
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
use chemsim_engine::axtb_electrons::levels_of;
use chemsim_engine::electrons::{Character, Spin};
use serde_json::Value;

use crate::molecule::Molecule;
use crate::settings::{read_calculator, FrameCalculator};

/// How many numbers the header of the list has.
pub const HEADER: usize = 9;

/// What a picture is asked to have beside the orbitals and the multipoles of the atoms.
/// Each of these takes time to work out from the electrons once they are found, and none
/// changes anything else: it is asked for only while it is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Also {
    /// The bond order of each two atoms (Mayer), the same the engine answers `bond_orders`
    /// with.
    pub bond_orders: bool,
    /// Two sets of atoms, by their places in the molecule: of every level, its share on
    /// each set and the overlap of the two sets in it. The second set may be empty.
    pub shares_on: Option<[Vec<usize>; 2]>,
    /// A level to tell in full: what it is made of, as the engine answers `orbital`.
    pub level_in_full: Option<WhichLevel>,
}

/// Which level is told in full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhichLevel {
    /// By its place among the levels, the lowest being 0. A place beyond the last level
    /// asks for nothing.
    Place(usize),
    /// The highest level with at least half an electron; if no level has electrons, the
    /// lowest one: the level a molecule is first drawn with.
    Homo,
    /// The lowest level with room for at least half an electron more; none if every level
    /// is full.
    Lumo,
}

impl Also {
    /// From JSON text, as the flat interface takes it:
    /// `{ "bond_orders": true, "shares_on": [[0], [4]], "level_in_full": 6 }`. The level is
    /// its place, the lowest being 0, or `"homo"` or `"lumo"`. Every field may be left out;
    /// empty text asks for nothing.
    pub fn read(written: &str) -> Result<Also, String> {
        if written.trim().is_empty() {
            return Ok(Also::default());
        }
        let value: Value = match serde_json::from_str(written) {
            Ok(value) => value,
            Err(error) => return Err(format!("also: not JSON: {error}")),
        };
        let Some(fields) = value.as_object() else {
            return Err("also: expected an object".to_string());
        };

        let mut also = Also::default();
        for (name, written) in fields {
            match name.as_str() {
                "bond_orders" => {
                    let Some(asked) = written.as_bool() else {
                        return Err("also.bond_orders: expected true or false".to_string());
                    };
                    also.bond_orders = asked;
                }
                "shares_on" => {
                    if written.is_null() {
                        continue;
                    }
                    let sets = written.as_array().filter(|sets| sets.len() == 2);
                    let Some(sets) = sets else {
                        return Err("also.shares_on: expected two lists of atoms".to_string());
                    };
                    let first = places_written(&sets[0], "also.shares_on[0]")?;
                    let second = places_written(&sets[1], "also.shares_on[1]")?;
                    also.shares_on = Some([first, second]);
                }
                "level_in_full" => {
                    if written.is_null() {
                        continue;
                    }
                    let which = match (written.as_u64(), written.as_str()) {
                        (Some(place), _) => WhichLevel::Place(place as usize),
                        (None, Some("homo")) => WhichLevel::Homo,
                        (None, Some("lumo")) => WhichLevel::Lumo,
                        _ => {
                            let expected = "a whole number, \"homo\" or \"lumo\"";
                            return Err(format!("also.level_in_full: expected {expected}"));
                        }
                    };
                    also.level_in_full = Some(which);
                }
                unknown => return Err(format!("also: unknown field `{unknown}`")),
            }
        }
        Ok(also)
    }
}

/// A list of places of atoms from JSON. `path`: what the list is called in a refusal.
fn places_written(written: &Value, path: &str) -> Result<Vec<usize>, String> {
    let Some(listed) = written.as_array() else {
        return Err(format!("{path}: expected a list of atoms"));
    };
    let mut places = Vec::with_capacity(listed.len());
    for one in listed {
        let Some(place) = one.as_u64() else {
            return Err(format!("{path}: expected whole numbers, the places of atoms"));
        };
        places.push(place as usize);
    }
    Ok(places)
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
/// the atoms are), the method and its settings. Asked for the same again, the calculator is
/// used again.
#[derive(Clone, PartialEq)]
struct MadeFor {
    atomic_numbers: Vec<usize>,
    charge: i64,
    unpaired: Option<usize>,
    calculator: FrameCalculator,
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
    current: Option<(MadeFor, Box<dyn Method>)>,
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
        settings: &FrameCalculator,
        fresh: bool,
        also: &Also,
    ) -> Result<SinglePoint, Failure> {
        let calculator = self.calculator_for(molecule, settings)?;
        if fresh {
            calculator.reset_wavefunction();
        }

        // When the iterations started from the electrons of the geometry before do not
        // settle, axtb itself makes one more attempt from scratch.
        // The levels are read with the overlap of the functions, which axtb has anyway.
        let reads_levels = also.shares_on.is_some() || also.level_in_full.is_some();
        let want = Want {
            orbitals: true,
            bond_orders: also.bond_orders,
            overlap: reads_levels,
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
        also: &Also,
    ) -> Result<Vec<f64>, Failure> {
        let not_computed = |message: String| Failure {
            message,
            converged: true,
        };
        let settings = read_calculator(calculator).map_err(not_computed)?;
        let found = self.compute(molecule, &settings, fresh, also)?;
        as_numbers(&found, &molecule.atomic_numbers, also, &settings).map_err(not_computed)
    }

    /// The axtb calculator for this molecule by this method with these settings: the one
    /// already there if all are the same as the last time, a new one otherwise. The
    /// settings are part of it: axtb fixes the solvent when a calculator is made, and a
    /// calculator made for one solvent would go on computing in it.
    fn calculator_for(
        &mut self,
        molecule: &Molecule,
        settings: &FrameCalculator,
    ) -> Result<&mut Box<dyn Method>, Failure> {
        let wanted = MadeFor {
            atomic_numbers: molecule.atomic_numbers.clone(),
            charge: molecule.charge,
            unpaired: molecule.unpaired,
            calculator: *settings,
        };
        let is_the_one_there = self
            .current
            .as_ref()
            .is_some_and(|(made_for, _)| *made_for == wanted);
        if !is_the_one_there {
            self.current = None;
            let calculator = settings
                .method_of(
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
/// described at the top of this file. `atomic_numbers`: of the atoms of the calculation.
/// `also`: what the list is to have beside the orbitals; the calculation has to have been
/// asked for the same. `calculator`: the method that found it, which says how its levels are
/// read.
pub fn as_numbers(
    found: &SinglePoint,
    atomic_numbers: &[usize],
    also: &Also,
    calculator: &FrameCalculator,
) -> Result<Vec<f64>, String> {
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

    // The levels as the engine reads them, in its order: one set for both spins, or the
    // levels of spin up and those of spin down where the method solves the two apart.
    let levels = levels_of(orbitals, calculator.two_spins())
        .map_err(|message| format!("the calculator gave orbitals that cannot be read: {message}"))?;
    let orbital_count = levels.len();
    numbers[3] = orbital_count as f64;
    numbers.extend(levels.iter().map(|level| level.energy));
    numbers.extend(levels.iter().map(|level| level.electrons));
    numbers.extend(levels.iter().map(|level| level.spin_up));
    numbers.extend(levels.iter().map(|level| match level.spin {
        Spin::Both => 0.0,
        Spin::Up => 1.0,
        Spin::Down => 2.0,
    }));

    let place_in_axtb = places_in_axtb(orbitals)?;
    let function_count = place_in_axtb.len();
    numbers[2] = function_count as f64;
    for level in &levels {
        numbers.extend(place_in_axtb.iter().map(|&place| level.coefficients[place]));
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

    if also.bond_orders {
        let Some(bond_orders) = &electronic.bond_orders else {
            return Err("the calculator did not work out the bond orders".to_string());
        };
        numbers[6] = 1.0;
        numbers.extend(bond_orders);
    }

    if also.shares_on.is_none() && also.level_in_full.is_none() {
        return Ok(numbers);
    }
    // The engine's own reading of the levels.
    let electrons = calculator
        .electrons_of(found, atomic_numbers)
        .map_err(|failure| failure.message)?;
    if let Some([first, second]) = &also.shares_on {
        numbers[7] = 1.0;
        add_shares_on(&mut numbers, &electrons, first, second)?;
    }
    let place_in_full = match also.level_in_full {
        Some(WhichLevel::Place(place)) => Some(place).filter(|&place| place < orbital_count),
        Some(WhichLevel::Homo) => electrons
            .highest_with_electrons()
            .or(if orbital_count > 0 { Some(0) } else { None }),
        Some(WhichLevel::Lumo) => electrons.lowest_with_room(),
        None => None,
    };
    if let Some(place) = place_in_full {
        numbers[8] = (place + 1) as f64;
        add_level_in_full(&mut numbers, &electrons, place);
    }
    Ok(numbers)
}

/// Adds the share of every level on each of two sets of atoms and the overlap of the two
/// sets in it (the layout is at the top of this file).
fn add_shares_on(
    numbers: &mut Vec<f64>,
    electrons: &chemsim_engine::electrons::Electrons,
    first: &[usize],
    second: &[usize],
) -> Result<(), String> {
    let atom_count = electrons.atom_count();
    let as_marks = |places: &[usize]| {
        let mut is_in_set = vec![false; atom_count];
        for &place in places {
            if place >= atom_count {
                return Err(format!(
                    "also.shares_on: there is no atom at place {place}: the molecule has {atom_count}"
                ));
            }
            is_in_set[place] = true;
        }
        Ok(is_in_set)
    };
    let is_in_first = as_marks(first)?;
    let is_in_second = as_marks(second)?;

    for level in &electrons.levels {
        numbers.push(electrons.share_of_atoms(level, &is_in_first));
    }
    for level in &electrons.levels {
        numbers.push(electrons.share_of_atoms(level, &is_in_second));
    }
    for level in &electrons.levels {
        numbers.push(electrons.overlap_between_sets(level, &is_in_first, &is_in_second));
    }
    Ok(())
}

/// Adds what one level is made of (the layout is at the top of this file).
fn add_level_in_full(
    numbers: &mut Vec<f64>,
    electrons: &chemsim_engine::electrons::Electrons,
    place: usize,
) {
    let level = &electrons.levels[place];
    for (_atom, shell) in electrons.shells() {
        numbers.push(shell.principal as f64);
    }
    numbers.extend(electrons.shares_of_shells(level));

    let between = electrons.overlap_between_atoms(level);
    let character = match Character::of(&between) {
        Character::Bonding => 0.0,
        Character::Antibonding => 1.0,
        Character::BondingAndAntibonding => 2.0,
        Character::Nonbonding => 3.0,
    };
    numbers.push(character);
    let pairs = Character::noticeable_pairs(&between);
    numbers.push(pairs.len() as f64);
    for (first, second, overlap) in pairs {
        numbers.extend([first as f64, second as f64, overlap]);
    }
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
            3 => {
                return Err("the molecule has f functions, which a picture cannot be made of \
                            yet: g-xTB gives them to the lanthanides and the actinides"
                    .to_string())
            }
            l => return Err(format!("a shell with l = {l} is not supported")),
        }
    }
    Ok(places)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use chemsim_engine::axtb_calculator::{AxtbSettings, Solvent};
    use chemsim_engine::gxtb_calculator::GxtbSettings;

    const ANGSTROM: f64 = 1.0 / 0.529177210903;

    /// GFN2-xTB in vacuum, with axtb's own settings.
    pub(crate) fn settings() -> FrameCalculator {
        FrameCalculator::Gfn2Xtb(gfn2_settings())
    }

    fn gfn2_settings() -> AxtbSettings {
        AxtbSettings {
            accuracy: 1.0,
            electronic_temperature_kelvin: 300.0,
            solvent: None,
        }
    }

    /// g-xTB with its own settings.
    pub(crate) fn gxtb() -> FrameCalculator {
        FrameCalculator::GXtb(GxtbSettings {
            accuracy: 1.0,
            electronic_temperature_kelvin: 0.0,
        })
    }

    fn settings_in(solvent: &str) -> FrameCalculator {
        FrameCalculator::Gfn2Xtb(AxtbSettings {
            solvent: Solvent::named(solvent),
            ..gfn2_settings()
        })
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
        /// Which electrons each level is for: 0 both spins, 1 spin up, 2 spin down.
        pub spins: Vec<f64>,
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
        let spins = take(orbital_count);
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
            spins,
            coefficients,
            shells,
            read: at,
        }
    }

    /// The flat list of a molecule computed from scratch, with this beside the orbitals.
    fn numbers_with(molecule: &Molecule, also: &Also) -> Vec<f64> {
        let found = Electrons::new()
            .compute(molecule, &settings(), true, also)
            .unwrap();
        as_numbers(&found, &molecule.atomic_numbers, also, &settings()).unwrap()
    }

    /// The list as it is with nothing asked for beside the orbitals.
    fn plain_numbers(found: &SinglePoint, molecule: &Molecule) -> Vec<f64> {
        as_numbers(found, &molecule.atomic_numbers, &Also::default(), &settings()).unwrap()
    }

    #[test]
    fn what_is_asked_for_beside_the_orbitals_is_read_from_json() {
        assert_eq!(Also::read("").unwrap(), Also::default());
        assert_eq!(Also::read("{}").unwrap(), Also::default());
        let all = r#"{ "bond_orders": true, "shares_on": [[0], [4, 5]], "level_in_full": 6 }"#;
        let read = Also::read(all).unwrap();
        assert_eq!(
            read,
            Also {
                bond_orders: true,
                shares_on: Some([vec![0], vec![4, 5]]),
                level_in_full: Some(WhichLevel::Place(6)),
            }
        );
        let nothing = r#"{ "shares_on": null, "level_in_full": null }"#;
        assert_eq!(Also::read(nothing).unwrap(), Also::default());

        for refused in [
            "[]",
            r#"{ "bond_order": true }"#,
            r#"{ "shares_on": [[0]] }"#,
            r#"{ "shares_on": [[0], ["N1"]] }"#,
            r#"{ "level_in_full": -1 }"#,
        ] {
            assert!(Also::read(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn the_bond_orders_come_when_they_are_asked_for() {
        let molecule = ammonia_and_borane();
        let atom_count = molecule.atomic_numbers.len();
        let asked = Also {
            bond_orders: true,
            ..Also::default()
        };
        let without = numbers_with(&molecule, &Also::default());
        let with = numbers_with(&molecule, &asked);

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

    /// Ammonia and borane 1.66 A apart, as in their adduct: nitrogen first, boron fifth.
    fn the_adduct() -> Molecule {
        let mut molecule = ammonia_and_borane();
        for atom in 4..8 {
            molecule.positions[atom][0] -= (3.2 - 1.66) * ANGSTROM;
        }
        molecule
    }

    #[test]
    fn the_shares_of_the_levels_on_chosen_atoms_come_when_they_are_asked_for() {
        let molecule = ammonia_and_borane();
        let level_count = 14;
        let on_nitrogen_and_boron = Also {
            shares_on: Some([vec![0], vec![4]]),
            ..Also::default()
        };
        let without = numbers_with(&molecule, &Also::default());
        let with = numbers_with(&molecule, &on_nitrogen_and_boron);

        // Asking changes nothing else, and brings no bond orders with it.
        assert_eq!((with[6], with[7], with[8]), (0.0, 1.0, 0.0));
        assert_eq!(with[..6], without[..6]);
        assert_eq!(with[HEADER..without.len()], without[HEADER..]);
        assert_eq!(with.len(), without.len() + 3 * level_count);

        let read = &with[without.len()..];
        let on_nitrogen = &read[..level_count];
        let on_boron = &read[level_count..2 * level_count];
        let between = &read[2 * level_count..];
        // The highest level with electrons is the lone pair of the nitrogen; the lowest
        // empty one is the empty 2p of the boron. 3.2 A apart, no level joins the two.
        assert!(on_nitrogen[6] > 0.9 && on_boron[6] < 0.01, "{}", on_nitrogen[6]);
        assert!(on_boron[7] > 0.9 && on_nitrogen[7] < 0.01, "{}", on_boron[7]);
        assert!(between.iter().all(|overlap| overlap.abs() < 0.1), "{between:?}");

        // In the adduct a level with electrons holds the two together.
        let adduct = numbers_with(&the_adduct(), &on_nitrogen_and_boron);
        let between = &adduct[adduct.len() - level_count..];
        let holding = between[..7].iter().cloned().fold(f64::MIN, f64::max);
        assert!(holding > 0.1, "{between:?}");

        // A molecule as one set: every level is on it whole. An empty set has nothing.
        let whole = Also {
            shares_on: Some([(0..8).collect(), Vec::new()]),
            ..Also::default()
        };
        let of_whole = numbers_with(&molecule, &whole);
        let read = &of_whole[without.len()..];
        assert!(read[..level_count].iter().all(|share| (share - 1.0).abs() < 1e-9));
        assert!(read[level_count..].iter().all(|&number| number == 0.0));

        // An atom the molecule does not have is refused.
        let beyond = Also {
            shares_on: Some([vec![8], Vec::new()]),
            ..Also::default()
        };
        let found = Electrons::new()
            .compute(&molecule, &settings(), true, &beyond)
            .unwrap();
        assert!(as_numbers(&found, &molecule.atomic_numbers, &beyond, &settings()).is_err());
    }

    #[test]
    fn a_level_is_told_in_full_when_it_is_asked_for() {
        let molecule = the_adduct();
        let shell_count = 2 + 3 + 2 + 3;
        let without = numbers_with(&molecule, &Also::default());
        let read_level = |place: usize| {
            let asked = Also {
                level_in_full: Some(WhichLevel::Place(place)),
                ..Also::default()
            };
            let with = numbers_with(&molecule, &asked);
            assert_eq!((with[6], with[7]), (0.0, 0.0));
            assert_eq!(with[HEADER..without.len()], without[HEADER..]);
            with[without.len()..].to_vec()
        };

        // Nitrogen and boron have a 2s and a 2p shell each, a hydrogen its 1s.
        let lowest = read_level(0);
        assert_eq!(lowest[..shell_count], [2.0, 2.0, 1.0, 1.0, 1.0, 2.0, 2.0, 1.0, 1.0, 1.0]);
        let shares = &lowest[shell_count..2 * shell_count];
        let whole: f64 = shares.iter().sum();
        assert!((whole - 1.0).abs() < 1e-9, "{whole}");
        // The lowest level is the 2s of the nitrogen with its hydrogens: bonding.
        assert!(shares[0] > 0.4, "{shares:?}");
        const BONDING: f64 = 0.0;
        assert_eq!(lowest[2 * shell_count], BONDING);
        let pair_count = lowest[2 * shell_count + 1] as usize;
        assert!(pair_count >= 3);
        assert_eq!(lowest.len(), 2 * shell_count + 2 + 3 * pair_count, "the layout is as described");
        let pairs = &lowest[2 * shell_count + 2..];
        let mut strongest = f64::INFINITY;
        for pair in pairs.chunks(3) {
            assert!(pair[0] < pair[1]);
            assert!(pair[2].abs() >= 0.1 && pair[2].abs() <= strongest);
            strongest = pair[2].abs();
        }

        // The header says which level it is; a level the molecule does not have is none.
        let asked = Also {
            level_in_full: Some(WhichLevel::Place(3)),
            ..Also::default()
        };
        assert_eq!(numbers_with(&molecule, &asked)[8], 4.0);
        let beyond = Also {
            level_in_full: Some(WhichLevel::Place(14)),
            ..Also::default()
        };
        let none = numbers_with(&molecule, &beyond);
        assert_eq!(none[8], 0.0);
        assert_eq!(none.len(), without.len());

        // By name: the highest level with electrons is the seventh, the lowest with room
        // the eighth.
        let named = |which: WhichLevel| {
            let asked = Also {
                level_in_full: Some(which),
                ..Also::default()
            };
            numbers_with(&molecule, &asked)[8]
        };
        assert_eq!(named(WhichLevel::Homo), 7.0);
        assert_eq!(named(WhichLevel::Lumo), 8.0);
        assert_eq!(
            Also::read(r#"{ "level_in_full": "homo" }"#).unwrap().level_in_full,
            Some(WhichLevel::Homo)
        );
        assert!(Also::read(r#"{ "level_in_full": "highest" }"#).is_err());

        // Everything at once: the bond orders, then the shares, then the level.
        let everything = Also {
            bond_orders: true,
            shares_on: Some([vec![0], vec![4]]),
            level_in_full: Some(WhichLevel::Place(0)),
        };
        let all = numbers_with(&molecule, &everything);
        assert_eq!((all[6], all[7], all[8]), (1.0, 1.0, 1.0));
        assert_eq!(all.len(), without.len() + 64 + 3 * 14 + lowest.len());
        assert_eq!(all[all.len() - lowest.len()..], lowest[..]);
    }

    #[test]
    fn the_numbers_have_the_orbitals_and_the_functions_they_are_built_of() {
        let mut electrons = Electrons::new();
        let found = electrons
            .compute(&ammonia_and_borane(), &settings(), false, &Also::default())
            .unwrap();
        let numbers = plain_numbers(&found, &ammonia_and_borane());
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
            .compute(&nitrogen, &settings(), false, &Also::default())
            .unwrap();
        let unpacked = unpack(&plain_numbers(&found, &nitrogen));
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
            .compute(&oxygen, &settings(), false, &Also::default())
            .unwrap();
        let unpacked = unpack(&plain_numbers(&found, &oxygen));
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
            .compute(&impossible, &settings(), false, &Also::default())
            .unwrap_err();
        assert!(failure.converged, "it is not the iterations that failed");
        assert!(!failure.message.is_empty());
    }

    #[test]
    fn frames_of_one_molecule_are_computed_one_from_another_and_a_fresh_one_from_scratch() {
        let mut electrons = Electrons::new();
        let molecule = ammonia_and_borane();
        let first = electrons.compute(&molecule, &settings(), false, &Also::default()).unwrap();
        let second = electrons.compute(&molecule, &settings(), false, &Also::default()).unwrap();
        let fresh = electrons.compute(&molecule, &settings(), true, &Also::default()).unwrap();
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
        let in_vacuum = electrons.compute(&ammonium, &settings(), true, &Also::default()).unwrap();
        let in_water = electrons
            .compute(&ammonium, &settings_in("water"), true, &Also::default())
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
        let alone = |settings: &FrameCalculator| {
            let found = Electrons::new().compute(&molecule, settings, true, &Also::default());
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
            let found = electrons.compute(&molecule, &settings, false, &Also::default()).unwrap();
            assert!(
                (found.energy - expected).abs() < 1e-8,
                "{settings:?}: {} Eh, alone {expected} Eh",
                found.energy
            );
        }
    }

    #[test]
    fn hotter_electrons_asked_for_are_the_ones_computed() {
        // The other settings reach a calculator that is already there too.
        let molecule = ammonia_and_borane();
        let hot = FrameCalculator::Gfn2Xtb(AxtbSettings {
            electronic_temperature_kelvin: 5000.0,
            ..gfn2_settings()
        });
        let mut electrons = Electrons::new();
        let cold = electrons.compute(&molecule, &settings(), false, &Also::default()).unwrap();
        let cold_energy = cold.energy;
        let hot_energy = electrons.compute(&molecule, &hot, false, &Also::default()).unwrap().energy;
        let alone = Electrons::new().compute(&molecule, &hot, true, &Also::default()).unwrap().energy;
        assert!((hot_energy - cold_energy).abs() > 1e-6);
        assert!((hot_energy - alone).abs() < 1e-8);
    }
    /// A methyl radical, flat, in the xy plane: one unpaired electron.
    fn methyl() -> Molecule {
        Molecule {
            atomic_numbers: vec![6, 1, 1, 1],
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.079 * ANGSTROM, 0.0, 0.0],
                [-0.5395 * ANGSTROM, 0.9345 * ANGSTROM, 0.0],
                [-0.5395 * ANGSTROM, -0.9345 * ANGSTROM, 0.0],
            ],
            charge: 0,
            unpaired: Some(1),
        }
    }

    #[test]
    fn a_molecule_on_g_xtb_is_computed_with_g_xtb() {
        // The library's own number for these nuclei (its Python package, `gxtb-v2.0.1`, its
        // default settings) is of ammonia and borane 3.0 A apart; here they are 3.2 A apart,
        // so the energies of the two methods are told apart by their size: GFN2-xTB counts
        // the valence electrons alone and has -7.2 Eh, g-xTB has -83.1 Eh.
        let molecule = ammonia_and_borane();
        let with_gxtb = Electrons::new().compute(&molecule, &gxtb(), true, &Also::default()).unwrap();
        let with_gfn2 = Electrons::new().compute(&molecule, &settings(), true, &Also::default()).unwrap();
        assert!((with_gxtb.energy + 83.14).abs() < 0.05, "{}", with_gxtb.energy);
        assert!((with_gfn2.energy + 7.17).abs() < 0.05, "{}", with_gfn2.energy);

        // Without unpaired electrons the two spins share their levels: as many levels as
        // functions, each for both spins. The lowest empty level is near zero, where
        // GFN2-xTB has it at -0.25 Eh.
        let numbers = as_numbers(&with_gxtb, &molecule.atomic_numbers, &Also::default(), &gxtb()).unwrap();
        let unpacked = unpack(&numbers);
        assert_eq!(unpacked.read, numbers.len());
        assert_eq!(unpacked.function_count, 14);
        assert_eq!(unpacked.orbital_count, 14);
        assert!(unpacked.spins.iter().all(|spin| *spin == 0.0), "{:?}", unpacked.spins);
        assert!(unpacked.energies[7].abs() < 0.03, "{}", unpacked.energies[7]);
    }

    #[test]
    fn the_two_spins_of_a_radical_on_g_xtb_come_as_levels_of_their_own() {
        let molecule = methyl();
        let also = Also {
            level_in_full: Some(WhichLevel::Homo),
            ..Also::default()
        };
        let found = Electrons::new().compute(&molecule, &gxtb(), true, &also).unwrap();
        let numbers = as_numbers(&found, &molecule.atomic_numbers, &also, &gxtb()).unwrap();
        let unpacked = unpack(&numbers);
        // Seven functions, and seven levels of each spin.
        assert_eq!(unpacked.function_count, 7);
        assert_eq!(unpacked.orbital_count, 14);
        assert_eq!(unpacked.coefficients.len(), 14);
        let of_spin = |spin: f64| -> Vec<usize> {
            (0..14).filter(|&level| unpacked.spins[level] == spin).collect()
        };
        let (up, down) = (of_spin(1.0), of_spin(2.0));
        assert_eq!((up.len(), down.len()), (7, 7));
        // Four electrons of spin up, three of spin down, at most one to a level.
        let electrons_in = |levels: &[usize]| -> f64 {
            levels.iter().map(|&level| unpacked.occupations[level]).sum()
        };
        assert!((electrons_in(&up) - 4.0).abs() < 1e-6);
        assert!((electrons_in(&down) - 3.0).abs() < 1e-6);
        for level in 0..14 {
            assert!(unpacked.occupations[level] <= 1.0 + 1e-9);
            let expected_up = if unpacked.spins[level] == 1.0 { unpacked.occupations[level] } else { 0.0 };
            assert_eq!(unpacked.occupations_up[level], expected_up);
        }
        // The lowest first.
        for level in 1..14 {
            assert!(unpacked.energies[level] >= unpacked.energies[level - 1]);
        }
        // The level told in full is the highest with an electron: a level of spin up.
        let told = numbers[8] as usize - 1;
        assert_eq!(unpacked.spins[told], 1.0);
        assert!((unpacked.occupations[told] - 1.0).abs() < 1e-6);

        // With GFN2-xTB the same radical has one set of levels for both spins.
        let found = Electrons::new().compute(&molecule, &settings(), true, &Also::default()).unwrap();
        let unpacked = unpack(&plain_numbers(&found, &molecule));
        assert_eq!(unpacked.orbital_count, 7);
        assert!(unpacked.spins.iter().all(|spin| *spin == 0.0));
    }

    #[test]
    fn a_molecule_with_f_functions_says_that_it_cannot_be_pictured() {
        // Cerium has an f shell in g-xTB, which the pictures of the page do not know.
        let cerium = Molecule {
            atomic_numbers: vec![58],
            positions: vec![[0.0, 0.0, 0.0]],
            charge: 4,
            unpaired: Some(0),
        };
        let failure = Electrons::new()
            .numbers_of(&cerium, r#"{ "name": "g-xTB", "settings": { "scf_accuracy": 1, "electronic_temperature": { "unit": "K", "amount": 300 } } }"#, true, &Also::default())
            .unwrap_err();
        assert!(failure.message.contains("f functions"), "{}", failure.message);
    }

}

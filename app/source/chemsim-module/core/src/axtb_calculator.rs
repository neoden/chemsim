//! The GFN2-xTB calculator: the axtb library behind the engine's [`Calculator`].
//!
//! A scenario names it `GFN2-xTB` and gives it three settings, all of them required:
//!
//! | Setting | |
//! |---|---|
//! | `scf_accuracy` | a multiplier of axtb's own thresholds: 1 is its default, smaller is tighter |
//! | `electronic_temperature` | the temperature the electrons are smeared at, a quantity in `K` |
//! | `solvent` | the medium the molecules are in, one of [`SOLVENTS`] by its name, or `null`: vacuum |
//!
//! # Spin
//!
//! The energy of GFN2-xTB has no term that depends on spin. The number of unpaired electrons
//! a request gives is taken as it is: it says how many of the electrons have spin up, and
//! so how the levels are filled, and nothing more. A nitrogen atom with one unpaired electron
//! and with three has the same levels with the same electrons in them, and energies 0.1 eV
//! apart, the wrong way round (the real atom has three, by 2.4 eV); an oxygen molecule
//! without unpaired electrons comes out 0.07 eV below the one with two (the real one is
//! 1 eV above). Those small differences come from the smearing of the electrons at the
//! electronic temperature, not from the spins.
//!
//! So the calculator cannot tell which spin state is the lower one, and whoever builds a
//! world must say the number. Where the unpaired electrons sit, once their number is given,
//! is found: on the levels that are half filled.
//!
//! # The solvent
//!
//! A solvent here is a continuous medium around the molecules (the ALPB model of xtb), with
//! no molecules of its own. It screens charges, which is what steadies ions, and it has a
//! price for the surface of what is dissolved. It adds to the energy and to the forces, and
//! the electrons are solved in it: the charges of the atoms and the orbitals are those of the
//! molecule in the medium. It makes no hydrogen bond and passes no proton on: for that the
//! molecules of the solvent must be in the world themselves.
//!
//! # One place where settings become axtb's
//!
//! [`AxtbSettings::calculator_of`] makes the axtb calculator of a molecule. The engine's
//! calculator is made by it, and so are the calculators of whoever draws the electrons or
//! relaxes a molecule with the settings of a world (the page's module): a setting cannot
//! reach one of them and miss another.
//!
//! axtb keeps one calculator per molecule (its atoms, charge and spin) and starts each
//! calculation from the electrons of the one before. When the iterations do not settle from
//! those, axtb itself tries once more from scratch. This wrapper makes a new axtb calculator
//! whenever the molecule changes.

use axtb::method::{ScfData, Want, Wavefunction, WavefunctionData};
use axtb::{Hamiltonian, Method, Options, ReferenceState, SolvationModel, SolvationSpec};
use serde_json::Value;

use axtb::param::gfn2_data::PRINCIPAL_QUANTUM_NUMBER;

use crate::calculator::{Calculator, CalculatorKind, Computed, Failure, Request};
use crate::electrons::{Electrons, Function, Level, Shell};
use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::quantity::Temperature;
use crate::shape::{fits, Described, Field, Kind};
use crate::vector::Vec3;

/// The kind of calculator a scenario names `GFN2-xTB`.
pub struct Gfn2Xtb;

impl CalculatorKind for Gfn2Xtb {
    fn name(&self) -> &str {
        "GFN2-xTB"
    }

    fn about(&self) -> &str {
        "GFN2-xTB: a semiempirical quantum-chemical method for the elements H to Rn. It gives \
         energies, forces, atomic charges and, asked for the orbitals, the levels with what \
         they are made of, the bond orders and the dipole moment. Its energy does not depend \
         on spin. The number of unpaired electrons is taken as it is given and only says how \
         the levels are filled: the calculator cannot tell which spin state is the lower \
         one, and does not object to a wrong number"
    }

    fn settings(&self) -> &'static [Field] {
        AxtbSettings::FIELDS
    }

    fn make(&self, settings: &Fields) -> Result<Box<dyn Calculator>> {
        let settings = AxtbSettings::read(settings)?;
        Ok(Box::new(AxtbCalculator::new(settings)))
    }
}

/// A solvent GFN2-xTB has: a continuous medium around the molecules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Solvent {
    /// What a scenario calls it.
    name: &'static str,
    /// What axtb calls it.
    in_axtb: &'static str,
}

/// The solvents GFN2-xTB has, by the names a scenario writes: one name for each, as a
/// chemist writes it. (axtb takes xtb's names and their synonyms: `ch2cl2`, `h2o`, `nhexan`.
/// A scenario does not, so that one medium is always written one way.)
pub const SOLVENTS: &[Solvent] = &[
    Solvent::called("acetone", "acetone"),
    Solvent::called("acetonitrile", "acetonitrile"),
    Solvent::called("aniline", "aniline"),
    Solvent::called("benzaldehyde", "benzaldehyde"),
    Solvent::called("benzene", "benzene"),
    Solvent::called("carbon_disulfide", "cs2"),
    Solvent::called("chloroform", "chcl3"),
    Solvent::called("dichloromethane", "ch2cl2"),
    Solvent::called("diethyl_ether", "ether"),
    Solvent::called("dioxane", "dioxane"),
    Solvent::called("dmf", "dmf"),
    Solvent::called("dmso", "dmso"),
    Solvent::called("ethanol", "ethanol"),
    Solvent::called("ethyl_acetate", "ethylacetate"),
    Solvent::called("furan", "furane"),
    Solvent::called("hexadecane", "hexadecane"),
    Solvent::called("hexane", "hexane"),
    Solvent::called("methanol", "methanol"),
    Solvent::called("nitromethane", "nitromethane"),
    Solvent::called("octanol", "octanol"),
    Solvent::called("phenol", "phenol"),
    Solvent::called("thf", "thf"),
    Solvent::called("toluene", "toluene"),
    Solvent::called("water", "water"),
    // Octanol that has taken up water, as it is when it lies under water: the other side of
    // the octanol-water partition of a molecule.
    Solvent::called("wet_octanol", "woctanol"),
];

/// The names of [`SOLVENTS`], in the same order: what the setting may be.
const SOLVENT_NAMES: [&str; SOLVENTS.len()] = {
    let mut names = [""; SOLVENTS.len()];
    let mut index = 0;
    while index < SOLVENTS.len() {
        names[index] = SOLVENTS[index].name;
        index += 1;
    }
    names
};

impl Solvent {
    const fn called(name: &'static str, in_axtb: &'static str) -> Solvent {
        Solvent { name, in_axtb }
    }

    /// The solvent a scenario calls this, if there is one.
    pub fn named(name: &str) -> Option<Solvent> {
        SOLVENTS.iter().copied().find(|solvent| solvent.name == name)
    }

    /// What a scenario calls it.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// How axtb is told of it. The model is ALPB, which has every solvent of [`SOLVENTS`]
    /// (the other model of xtb, GBSA, has 14 of them). The energy is counted as xtb counts
    /// it when it is not told otherwise (`gsolv`): the other ways shift it by a constant and
    /// change no force.
    fn in_axtb(&self) -> SolvationSpec {
        SolvationSpec {
            model: SolvationModel::Alpb,
            solvent: self.in_axtb.to_string(),
            state: ReferenceState::Gsolv,
        }
    }
}

impl Described for Solvent {
    const KIND: Kind = Kind::OneOf(&SOLVENT_NAMES);
}

/// How GFN2-xTB is solved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxtbSettings {
    /// A multiplier of axtb's own thresholds: smaller is tighter.
    pub accuracy: f64,
    pub electronic_temperature_kelvin: f64,
    /// The medium the molecules are in. `None`: vacuum.
    pub solvent: Option<Solvent>,
}

impl AxtbSettings {
    const FIELDS: &'static [Field] = &[
        Field::required(
            "scf_accuracy",
            Kind::Number,
            "a multiplier of the thresholds the electrons are solved to: 1 is the method's \
             default, smaller is tighter. Positive",
        ),
        Field::required(
            "electronic_temperature",
            <Temperature>::KIND,
            "the temperature the electrons are smeared at. Not negative. Raising it helps when \
             the electrons do not converge",
        ),
        Field::required(
            "solvent",
            Kind::OrNull(&<Solvent>::KIND),
            "the medium the molecules are in, or null: vacuum. A solvent is a continuous \
             medium around the molecules, with no molecules of its own: it screens charges, \
             which steadies ions, and it changes the energy, the forces, the charges of the \
             atoms and the orbitals. It makes no hydrogen bonds and passes no protons on. It \
             is the solvent at room temperature, whatever the thermostat is set to",
        ),
    ];

    /// Reads the settings from what a scenario writes.
    pub fn read(fields: &Fields) -> Result<AxtbSettings> {
        let accuracy: f64 = fields.required("scf_accuracy")?;
        let electronic_temperature: Temperature = fields.required("electronic_temperature")?;
        let solvent = fields.required_with("solvent", solvent_written)?;

        if !(accuracy.is_finite() && accuracy > 0.0) {
            return Err(Error::action(format!(
                "{} must be a positive number",
                fields.name_of("scf_accuracy")
            )));
        }
        let kelvin = electronic_temperature.in_kelvin();
        if !(kelvin.is_finite() && kelvin >= 0.0) {
            return Err(Error::action(format!(
                "{} must not be negative",
                fields.name_of("electronic_temperature")
            )));
        }
        Ok(AxtbSettings {
            accuracy,
            electronic_temperature_kelvin: kelvin,
            solvent,
        })
    }

    /// The axtb calculator of a molecule with these settings: its atoms, where they are (in
    /// bohr), its charge and its unpaired electrons (`None`: the lowest their number allows).
    ///
    /// The one place where the settings of a world become axtb's. A calculator made here
    /// has them all; what a single calculation asks for beyond them (the orbitals) is said
    /// with that calculation.
    pub fn calculator_of(
        &self,
        atomic_numbers: &[usize],
        positions: &[Vec3],
        charge: i64,
        unpaired: Option<usize>,
    ) -> std::result::Result<axtb::Calculator, axtb::Error> {
        let mut options = Options::default();
        // One thread: the same arithmetic in the same order on every machine.
        options.threads = 1;
        // The medium is part of the method: axtb fixes it when the calculator is made.
        options.solvation = self.solvent.map(|solvent| solvent.in_axtb());
        let mut calculator = axtb::Calculator::new(
            Hamiltonian::Gfn2,
            atomic_numbers,
            positions,
            charge as f64,
            unpaired,
            options,
        )?;
        // How the electrons are solved is set once the calculator is made, so that axtb
        // sets the method up (its functions and integrals) at its own accuracy and these
        // settings touch the iterations alone.
        calculator.options.scf.etemp = Some(self.electronic_temperature_kelvin);
        calculator.options.scf.accuracy = self.accuracy;
        Ok(calculator)
    }
}

/// The solvent a scenario writes: one of the names, or `null` for vacuum. Anything else is
/// refused with the names there are, and never taken for vacuum.
fn solvent_written(written: &Value, name: &str) -> Result<Option<Solvent>> {
    if written.is_null() {
        return Ok(None);
    }
    let known = written.as_str().and_then(Solvent::named);
    if let Some(solvent) = known {
        return Ok(Some(solvent));
    }
    // Refused in the words any field of its kind is refused in.
    let refused = match fits(written, &<Solvent>::KIND, name) {
        Err(message) => message,
        Ok(()) => format!("{name}: {written} is not a solvent the calculator has"),
    };
    Err(Error::action(refused))
}

/// What makes two requests the same molecule to axtb.
#[derive(Clone, PartialEq)]
struct MoleculeKey {
    atomic_numbers: Vec<usize>,
    charge: i64,
    unpaired: Option<i64>,
}

pub struct AxtbCalculator {
    settings: AxtbSettings,
    /// The calculator for the molecule of the last request, with that molecule.
    current: Option<(MoleculeKey, axtb::Calculator)>,
}

impl AxtbCalculator {
    pub fn new(settings: AxtbSettings) -> AxtbCalculator {
        AxtbCalculator {
            settings,
            current: None,
        }
    }

    /// The axtb calculator for the molecule of this request: the one already there if the
    /// molecule is the same, a new one otherwise.
    fn calculator_for(
        &mut self,
        request: &Request,
    ) -> std::result::Result<&mut axtb::Calculator, Failure> {
        let key = MoleculeKey {
            atomic_numbers: request.atomic_numbers.clone(),
            charge: request.charge,
            unpaired: request.unpaired,
        };
        let is_the_same_molecule = self
            .current
            .as_ref()
            .is_some_and(|(current, _)| *current == key);
        if !is_the_same_molecule {
            self.current = None;
            let unpaired = match request.unpaired {
                None => None,
                Some(count) => Some(usize::try_from(count).map_err(|_| Failure {
                    message: format!("{count} unpaired electrons"),
                    converged: true,
                })?),
            };
            let calculator = self
                .settings
                .calculator_of(
                    &request.atomic_numbers,
                    &request.positions,
                    request.charge,
                    unpaired,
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

impl Calculator for AxtbCalculator {
    fn compute(&mut self, request: &Request) -> std::result::Result<Computed, Failure> {
        let calculator = self.calculator_for(request)?;
        // The orbitals and the bond orders are worked out from the electrons once they are
        // found: asking for them takes time and changes nothing else. A run never asks.
        let want = Want {
            gradient: true,
            orbitals: request.orbitals,
            bond_orders: request.orbitals,
            ..Want::ENERGY
        };
        if request.fresh {
            calculator.reset_wavefunction();
        }

        match calculator.singlepoint(&request.positions, &want) {
            Ok(found) => {
                make_nothing_zero(calculator);
                let electrons = if request.orbitals {
                    Some(electrons_of(&found, &request.atomic_numbers)?)
                } else {
                    None
                };
                let gradient = found.gradient.unwrap_or_default();
                Ok(Computed {
                    energy: found.energy,
                    // The force is the downhill direction: minus the gradient of the energy.
                    forces: gradient.iter().map(|g| [-g[0], -g[1], -g[2]]).collect(),
                    charges: found.charges,
                    electrons,
                })
            }
            Err(error) => {
                // Iterations that blow up numerically are the same thing as iterations that
                // do not settle: the electronic problem did not converge.
                let did_not_converge = matches!(
                    error,
                    axtb::Error::ScfNotConverged { .. } | axtb::Error::Numerical(_)
                );
                Err(Failure {
                    message: error.to_string(),
                    converged: !did_not_converge,
                })
            }
        }
    }
}

/// A shell charge, dipole or quadrupole this small is nothing. One electron on one atom is a
/// charge of 1, and a calculation tells charges apart to about 1e-16.
const NOTHING: f64 = 1e-60;

/// Makes zero of what is nothing in the electrons the next calculation starts from.
///
/// axtb starts a calculation from the shell charges, dipoles and quadrupoles that the one
/// before found. Where a symmetry makes some of them zero (a lone atom has no dipole), they
/// come out not as zero but as something tiny, and tinier with every calculation in a row:
/// 1e-50, then 1e-52, and so on. Once they are too small for their squares to be numbers,
/// axtb (0.1.2, and 0.3.0 still) answers with an atom that has no electrons. For a lone
/// helium atom that is the eighteenth calculation in a row, and its energy is 3.56 hartree
/// off: a run noticed that the energy did not follow the forces and started the electrons
/// again, every eighteen steps.
///
/// Electrons that have nothing this small are left exactly as they are.
fn make_nothing_zero(calculator: &mut axtb::Calculator) {
    let Some(found) = calculator.wavefunction() else {
        return;
    };
    let WavefunctionData::Scf(numbers_found) = found.data() else {
        return;
    };
    let mut electrons: ScfData = numbers_found.clone();
    let mut changed = false;
    let mut zero_if_nothing = |number: &mut f64| {
        if *number != 0.0 && number.abs() < NOTHING {
            *number = 0.0;
            changed = true;
        }
    };
    electrons
        .shell_charges
        .iter_mut()
        .for_each(&mut zero_if_nothing);
    electrons
        .atomic_dipoles
        .iter_mut()
        .flatten()
        .for_each(&mut zero_if_nothing);
    electrons
        .atomic_quadrupoles
        .iter_mut()
        .flatten()
        .for_each(&mut zero_if_nothing);
    if changed {
        let of_the_same_molecule = found.fingerprint().clone();
        let cleaned = Wavefunction::new(of_the_same_molecule, WavefunctionData::Scf(electrons));
        calculator
            .set_history(Some(&cleaned))
            .expect("they are the electrons axtb found, with some numbers made zero");
    }
}

/// The electrons in full, as the engine takes them, from what axtb found with its orbitals.
///
/// axtb gives the orbitals by their coefficients in its functions. How far the functions
/// overlap is not asked of it here: the orbitals say it themselves. They are orthonormal
/// under the overlap, so the overlap is the inverse of the matrix of coefficients times its
/// own transpose.
fn electrons_of(
    found: &axtb::SinglePoint,
    atomic_numbers: &[usize],
) -> std::result::Result<Electrons, Failure> {
    let cannot_tell = |message: &str| Failure {
        message: format!("the orbitals cannot be told: {message}"),
        converged: true,
    };
    let electronic = found
        .electronic
        .as_ref()
        .ok_or_else(|| cannot_tell("axtb found no electrons"))?;
    let orbitals = electronic
        .orbitals
        .as_ref()
        .ok_or_else(|| cannot_tell("axtb did not keep them"))?;
    let bond_orders = electronic
        .bond_orders
        .as_ref()
        .ok_or_else(|| cannot_tell("axtb did not work out the bond orders"))?;

    // The functions, atom by atom and shell by shell. A shell has 2l + 1 of them.
    let mut functions = Vec::new();
    for (atom, shells_of_atom) in orbitals.shells.iter().enumerate() {
        let principal_numbers = PRINCIPAL_QUANTUM_NUMBER[atomic_numbers[atom] - 1];
        for (place, shell) in shells_of_atom.iter().enumerate() {
            let shell_of_the_functions = Shell {
                principal: principal_numbers[place],
                angular: shell.l,
            };
            for _ in 0..(2 * shell.l + 1) {
                functions.push(Function {
                    atom,
                    shell: shell_of_the_functions,
                });
            }
        }
    }
    let function_count = functions.len();

    // A closed shell comes as one set of orbitals, with up to two electrons in each. An open
    // shell comes as two sets, which for GFN2-xTB are the same orbitals: one with the
    // electrons of spin up, the other with those of spin down.
    let first_set = orbitals
        .sets
        .first()
        .ok_or_else(|| cannot_tell("axtb gave no orbitals"))?;
    let spin_down_set = orbitals.sets.get(1);
    let orbital_count = first_set.energies.len();
    if orbital_count != function_count {
        return Err(cannot_tell("there are fewer orbitals than functions"));
    }

    // coefficients[orbital * n + function], and inverse[function * n + orbital].
    let inverse = inverse_of(&first_set.coefficients, function_count)
        .ok_or_else(|| cannot_tell("the orbitals are not independent"))?;
    let mut overlap = vec![vec![0.0; function_count]; function_count];
    for first in 0..function_count {
        for second in 0..=first {
            let mut sum = 0.0;
            for orbital in 0..orbital_count {
                sum += inverse[first * function_count + orbital]
                    * inverse[second * function_count + orbital];
            }
            overlap[first][second] = sum;
            overlap[second][first] = sum;
        }
    }

    let mut levels = Vec::with_capacity(orbital_count);
    for orbital in 0..orbital_count {
        let in_first_set = first_set.occupations[orbital];
        let (electrons, spin_up) = match spin_down_set {
            Some(spin_down_set) => {
                let spin_up = in_first_set;
                let spin_down = spin_down_set.occupations[orbital];
                (spin_up + spin_down, spin_up)
            }
            None => (in_first_set, in_first_set / 2.0),
        };
        let from = orbital * function_count;
        levels.push(Level {
            energy: first_set.energies[orbital],
            electrons,
            spin_up,
            coefficients: first_set.coefficients[from..from + function_count].to_vec(),
        });
    }

    let atom_count = atomic_numbers.len();
    let bond_orders = bond_orders
        .chunks(atom_count)
        .map(|orders_of_atom| orders_of_atom.to_vec())
        .collect();

    Ok(Electrons {
        functions,
        overlap,
        levels,
        bond_orders,
        dipole: found.dipole,
    })
}

/// The inverse of a square matrix of `size × size` numbers, row by row, by Gauss–Jordan
/// elimination with the largest pivot of each column. `None`: the matrix has no inverse.
fn inverse_of(matrix: &[f64], size: usize) -> Option<Vec<f64>> {
    let mut left = matrix.to_vec();
    let mut right = vec![0.0; size * size];
    for diagonal in 0..size {
        right[diagonal * size + diagonal] = 1.0;
    }

    for column in 0..size {
        let mut pivot_row = column;
        for row in (column + 1)..size {
            if left[row * size + column].abs() > left[pivot_row * size + column].abs() {
                pivot_row = row;
            }
        }
        let pivot = left[pivot_row * size + column];
        if pivot.abs() < 1e-12 {
            return None;
        }
        if pivot_row != column {
            for k in 0..size {
                left.swap(column * size + k, pivot_row * size + k);
                right.swap(column * size + k, pivot_row * size + k);
            }
        }
        for k in 0..size {
            left[column * size + k] /= pivot;
            right[column * size + k] /= pivot;
        }
        for row in 0..size {
            if row == column {
                continue;
            }
            let factor = left[row * size + column];
            if factor == 0.0 {
                continue;
            }
            for k in 0..size {
                left[row * size + k] -= factor * left[column * size + k];
                right[row * size + k] -= factor * right[column * size + k];
            }
        }
    }
    Some(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inverse_of_a_matrix_undoes_it() {
        let matrix = [2.0, 1.0, 0.0, 0.0, 0.0, 3.0, 1.0, 0.0, 1.0];
        let inverse = inverse_of(&matrix, 3).unwrap();
        for row in 0..3 {
            for column in 0..3 {
                let mut product = 0.0;
                for k in 0..3 {
                    product += matrix[row * 3 + k] * inverse[k * 3 + column];
                }
                let expected = if row == column { 1.0 } else { 0.0 };
                assert!((product - expected).abs() < 1e-12, "{row}, {column}");
            }
        }
        // Two equal rows: no inverse.
        assert!(inverse_of(&[1.0, 2.0, 1.0, 2.0], 2).is_none());
    }

    #[test]
    fn a_lone_atom_computed_many_times_in_a_row_keeps_its_energy() {
        // A helium atom that stands still, each calculation from the electrons of the one
        // before, as a run computes it. Without `make_nothing_zero` the eighteenth answer
        // was an atom without electrons, 3.56 hartree higher.
        let settings = AxtbSettings {
            accuracy: 0.1,
            electronic_temperature_kelvin: 300.0,
            solvent: None,
        };
        let mut calculator = AxtbCalculator::new(settings);
        let mut helium = Request {
            atomic_numbers: vec![2],
            positions: vec![[1.0, 0.5, 0.25]],
            charge: 0,
            unpaired: Some(0),
            fresh: true,
            orbitals: false,
        };
        let from_scratch = calculator.compute(&helium).unwrap();
        helium.fresh = false;
        for call in 1..=60 {
            let computed = calculator.compute(&helium).unwrap();
            let off = (computed.energy - from_scratch.energy).abs();
            assert!(off < 1e-9, "calculation {call} is {off} hartree off");
        }
    }

    const ANGSTROM: f64 = 1.0 / 0.529177210903;

    fn settings() -> AxtbSettings {
        AxtbSettings {
            accuracy: 0.1,
            electronic_temperature_kelvin: 300.0,
            solvent: None,
        }
    }

    /// Water in the yz plane: the oxygen, then the two hydrogens.
    fn water(orbitals: bool) -> Request {
        Request {
            atomic_numbers: vec![8, 1, 1],
            positions: vec![
                [0.0, 0.0, 0.117 * ANGSTROM],
                [0.0, 0.757 * ANGSTROM, -0.469 * ANGSTROM],
                [0.0, -0.757 * ANGSTROM, -0.469 * ANGSTROM],
            ],
            charge: 0,
            unpaired: Some(0),
            fresh: true,
            orbitals,
        }
    }

    #[test]
    fn the_electrons_of_water_are_told_in_full() {
        let mut calculator = AxtbCalculator::new(settings());
        let computed = calculator.compute(&water(true)).unwrap();
        let electrons = computed.electrons.expect("the orbitals were asked for");

        // Oxygen has a 2s and three 2p functions, each hydrogen a 1s: six functions, and as
        // many levels.
        let shells: Vec<String> = electrons
            .functions
            .iter()
            .map(|function| format!("{} {}", function.atom, function.shell.name()))
            .collect();
        assert_eq!(shells, ["0 2s", "0 2p", "0 2p", "0 2p", "1 1s", "2 1s"]);
        assert_eq!(electrons.levels.len(), 6);
        for (function, overlaps) in electrons.overlap.iter().enumerate() {
            assert!((overlaps[function] - 1.0).abs() < 1e-10, "{function}");
        }

        // Eight electrons, in the four lowest levels, and every level shared out whole.
        let in_all: f64 = electrons.levels.iter().map(|level| level.electrons).sum();
        assert!((in_all - 8.0).abs() < 1e-9);
        assert_eq!(electrons.highest_with_electrons(), Some(3));
        assert_eq!(electrons.lowest_with_room(), Some(4));
        for level in &electrons.levels {
            let whole: f64 = electrons.shares_of_functions(level).iter().sum();
            assert!((whole - 1.0).abs() < 1e-10);
        }

        // The highest filled level is a 2p function of oxygen alone, across the plane of the
        // molecule: the hydrogens have no part in it and it holds nothing together.
        let highest_filled = &electrons.levels[3];
        let shares = electrons.shares_of_functions(highest_filled);
        let on_oxygen: f64 = shares[..4].iter().sum();
        assert!((on_oxygen - 1.0).abs() < 1e-6, "{shares:?}");
        let between = electrons.overlap_between_atoms(highest_filled);
        assert!(between[0][1].abs() < 1e-6 && between[0][2].abs() < 1e-6);
        // The level below the two pairs is the one that holds the hydrogens to the oxygen;
        // the lowest empty one would push them from it.
        let holds = electrons.overlap_between_atoms(&electrons.levels[1]);
        assert!(holds[0][1] > 0.1 && holds[0][2] > 0.1, "{holds:?}");
        let pushes = electrons.overlap_between_atoms(&electrons.levels[4]);
        assert!(pushes[0][1] < -0.5 && pushes[0][2] < -0.5, "{pushes:?}");

        // Two single bonds, and nothing between the hydrogens.
        let orders = &electrons.bond_orders;
        assert!((orders[0][1] - 0.92).abs() < 0.05 && (orders[0][2] - 0.92).abs() < 0.05);
        assert!(orders[1][2] < 0.01);
        // The dipole lies along the axis of the molecule and points to the hydrogens.
        let [x, y, z] = electrons.dipole;
        assert!(x.abs() < 1e-9 && y.abs() < 1e-9 && z < -0.5, "{:?}", electrons.dipole);
        // Nothing is unpaired.
        assert!(electrons.spins_of_atoms().iter().all(|spin| *spin == 0.0));
    }

    #[test]
    fn the_unpaired_electron_of_a_methyl_radical_is_on_its_carbon() {
        let mut calculator = AxtbCalculator::new(settings());
        let methyl = Request {
            atomic_numbers: vec![6, 1, 1, 1],
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.079 * ANGSTROM, 0.0, 0.0],
                [-0.5395 * ANGSTROM, 0.9344 * ANGSTROM, 0.0],
                [-0.5395 * ANGSTROM, -0.9344 * ANGSTROM, 0.0],
            ],
            charge: 0,
            unpaired: Some(1),
            fresh: true,
            orbitals: true,
        };
        let electrons = calculator.compute(&methyl).unwrap().electrons.unwrap();
        // The fourth level has the one electron, and both holds one and has room for one.
        assert_eq!(electrons.highest_with_electrons(), Some(3));
        assert_eq!(electrons.lowest_with_room(), Some(3));
        let half_filled = &electrons.levels[3];
        assert!((half_filled.electrons - 1.0).abs() < 1e-9);
        assert!((half_filled.unpaired() - 1.0).abs() < 1e-9);
        let spins = electrons.spins_of_atoms();
        assert!((spins[0] - 1.0).abs() < 1e-6, "{spins:?}");
    }

    #[test]
    fn working_out_the_bond_orders_changes_nothing_else() {
        // A calculation with the orbitals is asked for the bond orders too. They are worked
        // out from the electrons once those are found: the energy, the forces and the
        // charges are, to the last digit, those of a calculation that is not asked.
        let request = water(true);
        let found_with = |bond_orders: bool| {
            let mut calculator = settings()
                .calculator_of(
                    &request.atomic_numbers,
                    &request.positions,
                    request.charge,
                    Some(0),
                )
                .unwrap();
            let want = Want {
                gradient: true,
                orbitals: true,
                bond_orders,
                ..Want::ENERGY
            };
            calculator.singlepoint(&request.positions, &want).unwrap()
        };
        let without = found_with(false);
        let with = found_with(true);
        let electrons_without = without.electronic.unwrap();
        let electrons_with = with.electronic.unwrap();
        assert!(electrons_without.bond_orders.is_none() && electrons_with.bond_orders.is_some());
        assert_eq!(with.energy.to_bits(), without.energy.to_bits());
        assert_eq!(with.gradient, without.gradient);
        assert_eq!(with.charges, without.charges);
        assert_eq!(electrons_with.levels, electrons_without.levels);
    }
}

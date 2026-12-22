//! The g-xTB calculator: the other method of the axtb library behind the engine's
//! [`Calculator`].
//!
//! A scenario names it `g-xTB` and gives it two settings, both required:
//!
//! | Setting | |
//! |---|---|
//! | `scf_accuracy` | a multiplier of the method's own thresholds: 1 is its default, smaller is tighter |
//! | `electronic_temperature` | the temperature the electrons are smeared at, a quantity in `K`; the method's own is 0 |
//!
//! It is g-xTB 2.0.1, in the conventions of the library (which differ from the g-xTB program's
//! where the library corrects it).
//!
//! # How it differs from GFN2-xTB
//!
//! - **Its energy depends on spin.** Two spin states of one world have different energies,
//!   with the right sign (measured: an oxygen molecule without unpaired electrons is 1.3 eV
//!   above the one with two; the real one is 1.0 eV above). So the number of unpaired
//!   electrons matters here, and a wrong one gives another world.
//! - **In a world with unpaired electrons the two spins have levels of their own**, with their
//!   own energies and shapes ([`crate::electrons::Spin`]).
//! - **The energy of an ion is about right.** The energy to take an electron out of water,
//!   as the ion less the molecule, is 13.0 eV (measured: 12.6); GFN2-xTB has 18.3.
//! - **The empty levels are about where they should be.** For ammonia and borane 3 A apart
//!   the lowest is at +0.2 eV (DFT: +1.3 eV, GFN2-xTB: -6.8 eV).
//! - **A bond that breaks into two radicals is wrong while the world has no unpaired
//!   electrons**: two hydrogen atoms 6 A apart come out 3.7 eV above two atoms, and smearing
//!   the electrons does not mend it. Say the two unpaired electrons, or use GFN2-xTB there.
//! - **It is slower**: about twice (8 atoms: 2.0 ms for 1.2 ms; 50 atoms: 26 ms for 10 ms).
//! - **It has no solvent of its own**, and this calculator offers none.
//!
//! The numbers were measured with this library; see `ideas/05-methods.md` of the project.

use axtb::method::Want;
use axtb::param::gfn2_data;
use axtb::Method;
use axtb_gxtb::{Options, Version};

use crate::axtb_electrons::{electrons_from, TwoSpins};
use crate::calculator::{Calculator, CalculatorKind, Computed, Failure, Request};
use crate::electrons::Electrons;
use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::quantity::Temperature;
use crate::shape::{Described, Field, Kind};
use crate::vector::Vec3;

/// The kind of calculator a scenario names `g-xTB`.
pub struct GXtb;

impl CalculatorKind for GXtb {
    fn name(&self) -> &str {
        "g-xTB"
    }

    fn about(&self) -> &str {
        "g-xTB 2.0.1: a semiempirical quantum-chemical method for the elements H to Lr, about \
         twice as slow as GFN2-xTB. It gives energies, forces, atomic charges and, asked for the orbitals, the levels with what \
         they are made of, the bond orders and the dipole moment. Its energy depends on \
         spin: the number of unpaired electrons must be the right one, and in a world that \
         has some the two spins have levels of their own. The energies of ions and of empty \
         levels are about right, which those of GFN2-xTB are not. A bond that breaks into \
         two radicals comes out several eV too high while the world is said to have no \
         unpaired electrons. It has no solvent"
    }

    fn settings(&self) -> &'static [Field] {
        GxtbSettings::FIELDS
    }

    fn make(&self, settings: &Fields) -> Result<Box<dyn Calculator>> {
        let settings = GxtbSettings::read(settings)?;
        Ok(Box::new(GxtbCalculator::new(settings)))
    }
}

/// The settings of the g-xTB calculator, read and checked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GxtbSettings {
    /// A multiplier of the method's own thresholds: smaller is tighter.
    pub accuracy: f64,
    pub electronic_temperature_kelvin: f64,
}

impl GxtbSettings {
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
            "the temperature the electrons are smeared at. Not negative; the method's own is \
             0. Raising it helps when the electrons do not converge",
        ),
    ];

    /// Reads the settings from what a scenario writes.
    pub fn read(fields: &Fields) -> Result<GxtbSettings> {
        let accuracy: f64 = fields.required("scf_accuracy")?;
        let electronic_temperature: Temperature = fields.required("electronic_temperature")?;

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
        Ok(GxtbSettings {
            accuracy,
            electronic_temperature_kelvin: kelvin,
        })
    }

    /// The library's calculator of a molecule with these settings: its atoms, where they
    /// are (in bohr), its charge and its unpaired electrons (`None`: the lowest their number
    /// allows).
    pub fn calculator_of(
        &self,
        atomic_numbers: &[usize],
        positions: &[Vec3],
        charge: i64,
        unpaired: Option<usize>,
    ) -> std::result::Result<axtb_gxtb::Calculator, axtb::Error> {
        let mut options = Options::default();
        // One thread: the same arithmetic in the same order on every machine.
        options.threads = 1;
        options.scf.accuracy = self.accuracy;
        options.scf.etemp = Some(self.electronic_temperature_kelvin);
        axtb_gxtb::Calculator::new(
            Version::V2_0_1,
            atomic_numbers,
            positions,
            charge as f64,
            unpaired,
            options,
        )
    }
}

/// What makes two requests the same molecule to the library.
#[derive(Clone, PartialEq)]
struct MoleculeKey {
    atomic_numbers: Vec<usize>,
    charge: i64,
    unpaired: Option<i64>,
}

pub struct GxtbCalculator {
    settings: GxtbSettings,
    /// The calculator for the molecule of the last request, with that molecule.
    current: Option<(MoleculeKey, axtb_gxtb::Calculator)>,
}

impl GxtbCalculator {
    pub fn new(settings: GxtbSettings) -> GxtbCalculator {
        GxtbCalculator {
            settings,
            current: None,
        }
    }

    /// The library's calculator for the molecule of this request: the one already there if
    /// the molecule is the same, a new one otherwise.
    fn calculator_for(
        &mut self,
        request: &Request,
    ) -> std::result::Result<&mut axtb_gxtb::Calculator, Failure> {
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

impl Calculator for GxtbCalculator {
    fn compute(&mut self, request: &Request) -> std::result::Result<Computed, Failure> {
        let calculator = self.calculator_for(request)?;
        // The orbitals, the bond orders and the overlap of the functions are asked for
        // together: the levels are read with all three. A run never asks.
        let want = Want {
            gradient: true,
            orbitals: request.orbitals,
            bond_orders: request.orbitals,
            overlap: request.orbitals,
            ..Want::ENERGY
        };
        if request.fresh {
            calculator.reset_wavefunction();
        }

        match calculator.singlepoint(&request.positions, &want) {
            Ok(found) => {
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

/// The electrons in full, as the engine takes them, from what g-xTB found with its orbitals
/// and the overlap of its functions.
///
/// It is public for whoever computes with g-xTB beside a world (the module of the page, for
/// its pictures) and reads the levels the way the engine does.
pub fn electrons_of(
    found: &axtb::SinglePoint,
    atomic_numbers: &[usize],
) -> std::result::Result<Electrons, Failure> {
    let principal_number_of = |atom: usize, _place_of_shell: usize, angular: usize| {
        principal_number(atomic_numbers[atom], angular)
    };
    electrons_from(found, &principal_number_of, TWO_SPINS)
}

/// The two spins of a world with unpaired electrons have orbitals of their own in g-xTB.
pub const TWO_SPINS: TwoSpins = TwoSpins::OwnOrbitals;

/// The period of an element: the row of the table it is in.
fn period_of(atomic_number: usize) -> usize {
    const LAST_OF_EACH_PERIOD: [usize; 7] = [2, 10, 18, 36, 54, 86, 118];
    let mut period = 1;
    for last in LAST_OF_EACH_PERIOD {
        if atomic_number <= last {
            break;
        }
        period += 1;
    }
    period
}

/// The principal number of the shell of an element with this angular momentum in g-xTB:
/// 2 for the `2p` of carbon.
///
/// g-xTB gives an element at most one shell of each angular momentum. It is named as
/// GFN2-xTB names its shell of that angular momentum, so that the two calculators call the
/// same shell the same: `3d` in iron, `4d` in bromine. Where GFN2-xTB has no such shell:
/// the d shell of thallium to polonium is the outer one, `6d`, as in the elements above
/// them; an f shell is two periods back, `4f` in the lanthanides.
fn principal_number(atomic_number: usize, angular: usize) -> usize {
    let has_gfn2_data = atomic_number <= gfn2_data::NSHELL.len();
    if has_gfn2_data {
        let element = atomic_number - 1;
        for place in 0..gfn2_data::NSHELL[element] {
            if gfn2_data::ANG_SHELL[element][place] == angular {
                return gfn2_data::PRINCIPAL_QUANTUM_NUMBER[element][place];
            }
        }
    }
    let period = period_of(atomic_number);
    match angular {
        // (beyond radon, where GFN2-xTB has nothing: the d shell of the actinides is one
        // period back)
        2 if !has_gfn2_data => period - 1,
        3 => period - 2,
        _ => period,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_atom_computed_many_times_in_a_row_keeps_its_energy() {
        // A helium atom that stands still, each calculation from the electrons of the one
        // before, as a run computes it. GFN2-xTB in this library loses the atom's electrons
        // on the eighteenth such calculation unless it is helped (`make_nothing_zero` in
        // axtb_calculator.rs); g-xTB needs no help.
        let settings = GxtbSettings {
            accuracy: 1.0,
            electronic_temperature_kelvin: 0.0,
        };
        let mut calculator = GxtbCalculator::new(settings);
        let request = Request {
            atomic_numbers: vec![2],
            positions: vec![[0.0, 0.0, 0.0]],
            charge: 0,
            unpaired: Some(0),
            fresh: false,
            orbitals: false,
        };
        let at_first = calculator
            .compute(&request)
            .expect("helium is computed")
            .energy;
        for time in 2..=60 {
            let energy = calculator
                .compute(&request)
                .expect("helium is computed")
                .energy;
            assert_eq!(energy, at_first, "calculation {time}");
        }
    }

    #[test]
    fn shells_are_named_as_a_chemist_names_them() {
        let named = |atomic_number, angular| principal_number(atomic_number, angular);
        // hydrogen 1s; carbon 2s 2p; iron 4s 4p 3d; bromine 4s 4p 4d
        assert_eq!(named(1, 0), 1);
        assert_eq!([named(6, 0), named(6, 1)], [2, 2]);
        assert_eq!([named(26, 0), named(26, 1), named(26, 2)], [4, 4, 3]);
        assert_eq!([named(35, 0), named(35, 1), named(35, 2)], [4, 4, 4]);
        // cerium has an f shell here and none in GFN2-xTB: 6s 6p 5d 4f
        assert_eq!(
            [named(58, 0), named(58, 1), named(58, 2), named(58, 3)],
            [6, 6, 5, 4]
        );
        // lead has a d shell here and none in GFN2-xTB: 6s 6p 6d
        assert_eq!([named(82, 0), named(82, 1), named(82, 2)], [6, 6, 6]);
        // uranium, beyond what GFN2-xTB has: 7s 7p 6d 5f
        assert_eq!(
            [named(92, 0), named(92, 1), named(92, 2), named(92, 3)],
            [7, 7, 6, 5]
        );
    }
}

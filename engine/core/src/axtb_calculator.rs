//! The GFN2-xTB calculator: the axtb library behind the engine's [`Calculator`].
//!
//! A scenario names it `GFN2-xTB` and gives it three settings, all of them required:
//!
//! | Setting | |
//! |---|---|
//! | `scf_accuracy` | a multiplier of axtb's own thresholds: 1 is its default, smaller is tighter |
//! | `electronic_temperature` | the temperature the electrons are smeared at, a quantity in `K` |
//! | `solvent` | `null`: there are no solvents here, the world is in vacuum |
//!
//! axtb keeps one calculator per molecule (its atoms, charge and spin) and starts each
//! calculation from the electrons of the one before. This wrapper makes a new axtb calculator
//! whenever the molecule changes, and tries once more from scratch when a calculation fails:
//! the iterations sometimes do not settle from the previous geometry's electrons and do from
//! a fresh start.

use axtb::{Method, Options};

use crate::calculator::{Calculator, CalculatorKind, Computed, Failure, Orbitals, Request, Shell};
use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::quantity::Temperature;
use crate::shape::{Described, Field, Kind};

/// The kind of calculator a scenario names `GFN2-xTB`.
pub struct Gfn2Xtb;

impl CalculatorKind for Gfn2Xtb {
    fn name(&self) -> &str {
        "GFN2-xTB"
    }

    fn about(&self) -> &str {
        "GFN2-xTB: a semiempirical quantum-chemical method for the elements H to Rn. It gives \
         energies, forces, atomic charges and orbitals"
    }

    fn settings(&self) -> &'static [Field] {
        AxtbSettings::FIELDS
    }

    fn make(&self, settings: &Fields) -> Result<Box<dyn Calculator>> {
        let settings = AxtbSettings::read(settings)?;
        Ok(Box::new(AxtbCalculator::new(settings)))
    }
}

/// How GFN2-xTB is solved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxtbSettings {
    /// A multiplier of axtb's own thresholds: smaller is tighter.
    pub accuracy: f64,
    pub electronic_temperature_kelvin: f64,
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
            Kind::OrNull(&Kind::Text),
            "null: there are no solvents here, the world is in vacuum",
        ),
    ];

    /// Reads the settings from what a scenario writes.
    fn read(fields: &Fields) -> Result<AxtbSettings> {
        let accuracy: f64 = fields.required("scf_accuracy")?;
        let electronic_temperature: Temperature = fields.required("electronic_temperature")?;
        let solvent = fields.written("solvent").cloned();
        let Some(solvent) = solvent else {
            return Err(Error::action(format!(
                "missing field `{}`",
                fields.name_of("solvent")
            )));
        };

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
        if !solvent.is_null() {
            return Err(Error::action(format!(
                "{}: GFN2-xTB has no solvents here; write null, which is vacuum, not {solvent}",
                fields.name_of("solvent")
            )));
        }
        Ok(AxtbSettings {
            accuracy,
            electronic_temperature_kelvin: kelvin,
        })
    }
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
            let mut options = Options::default();
            // One thread: the same arithmetic in the same order on every machine.
            options.scf.threads = 1;
            let unpaired = match request.unpaired {
                None => None,
                Some(count) => Some(usize::try_from(count).map_err(|_| Failure {
                    message: format!("{count} unpaired electrons"),
                    converged: true,
                })?),
            };
            let calculator = axtb::Calculator::new(
                Method::Gfn2,
                &request.atomic_numbers,
                &request.positions,
                request.charge as f64,
                unpaired,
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

impl Calculator for AxtbCalculator {
    fn compute(&mut self, request: &Request) -> std::result::Result<Computed, Failure> {
        let settings = self.settings;
        let calculator = self.calculator_for(request)?;
        calculator.options.scf.etemp = settings.electronic_temperature_kelvin;
        calculator.options.scf.accuracy = settings.accuracy;
        // Asked for the orbitals, axtb diagonalizes in full rather than for the occupied
        // orbitals alone. That costs twice the time and leaves other last bits in the forces,
        // which is why a run never asks.
        calculator.options.scf.keep_orbitals = request.orbitals;
        if request.fresh {
            calculator.reset_guess();
        }

        let with_forces = true;
        let mut result = calculator.singlepoint(&request.positions, with_forces);
        if result.is_err() {
            calculator.reset_guess();
            result = calculator.singlepoint(&request.positions, with_forces);
        }

        match result {
            Ok(found) => {
                let orbitals = match &found.orbitals {
                    Some(orbitals) => Some(orbitals_of(orbitals)?),
                    None => None,
                };
                let gradient = found.gradient.unwrap_or_default();
                Ok(Computed {
                    energy: found.energy,
                    // The force is the downhill direction: minus the gradient of the energy.
                    forces: gradient.iter().map(|g| [-g[0], -g[1], -g[2]]).collect(),
                    charges: found.qat,
                    orbitals,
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

/// The orbitals as the engine gives them, from the orbitals as axtb has them.
fn orbitals_of(found: &axtb::Orbitals) -> std::result::Result<Orbitals, Failure> {
    let unsupported = |message: String| Failure {
        message,
        converged: true,
    };

    // axtb has its p functions in the order y, z, x; the engine gives x, y, z. This lists,
    // for every function in the engine's order, where axtb has it.
    let mut shells = Vec::new();
    let mut place_in_axtb: Vec<usize> = Vec::new();
    for (atom, shells_of_atom) in found.shells.iter().enumerate() {
        for shell in shells_of_atom {
            let first = place_in_axtb.len();
            match shell.l {
                0 => place_in_axtb.push(first),
                1 => place_in_axtb.extend([first + 2, first, first + 1]),
                2 => place_in_axtb.extend(first..first + 5),
                l => {
                    return Err(unsupported(format!(
                        "a shell with l = {l} is not supported"
                    )))
                }
            }
            shells.push(Shell {
                atom,
                angular_momentum: shell.l,
                exponents: shell.alpha[..shell.nprim].to_vec(),
                contractions: shell.coeff[..shell.nprim].to_vec(),
            });
        }
    }

    // A closed shell comes as one set of orbitals holding 0 to 2 electrons each. An open
    // shell comes as two, spin up and spin down, with the same orbitals.
    let Some(up) = found.sets.first() else {
        return Err(unsupported("the calculator gave no orbitals".into()));
    };
    let (occupations, occupations_up) = match found.sets.get(1) {
        Some(down) => {
            let both = up.occupations.iter().zip(&down.occupations);
            let both = both.map(|(up, down)| up + down).collect();
            (both, up.occupations.clone())
        }
        None => {
            let half = up.occupations.iter().map(|both| 0.5 * both).collect();
            (up.occupations.clone(), half)
        }
    };

    let function_count = place_in_axtb.len();
    let coefficients = up
        .coefficients
        .chunks(function_count)
        .map(|orbital| place_in_axtb.iter().map(|&place| orbital[place]).collect())
        .collect();
    Ok(Orbitals {
        energies: up.energies.clone(),
        occupations,
        occupations_up,
        coefficients,
        shells,
    })
}

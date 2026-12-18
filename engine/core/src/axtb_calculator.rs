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

use crate::calculator::{Calculator, CalculatorKind, Computed, Failure, Request};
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
         energies, forces, atomic charges and the spin on each atom"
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
        // The orbitals are needed only to tell the spin on each atom. Asked to keep them, axtb
        // diagonalizes in full rather than for the occupied orbitals alone, which costs twice
        // the time and leaves other last bits in the forces: a run never asks.
        calculator.options.scf.keep_orbitals = request.spins;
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
                let spins = match &found.orbitals {
                    Some(orbitals) if request.spins => Some(spins_of_atoms(orbitals)?),
                    _ => None,
                };
                let gradient = found.gradient.unwrap_or_default();
                Ok(Computed {
                    energy: found.energy,
                    // The force is the downhill direction: minus the gradient of the energy.
                    forces: gradient.iter().map(|g| [-g[0], -g[1], -g[2]]).collect(),
                    charges: found.qat,
                    spins,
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

/// The spin on each atom: how many more of its electrons have spin up than spin down.
///
/// An orbital with more electrons of one spin than of the other carries that much spin, and
/// its share on an atom is the orbital's Mulliken population there: the sum, over the
/// functions of the atom, of the coefficient times the overlap-weighted coefficient. The
/// orbitals are orthonormal under the overlap, so the overlap-weighted coefficients are the
/// inverse of the matrix of coefficients, and the overlap itself is not needed.
fn spins_of_atoms(found: &axtb::Orbitals) -> std::result::Result<Vec<f64>, Failure> {
    let cannot_tell = |message: &str| Failure {
        message: format!("the spin on the atoms cannot be told: {message}"),
        converged: true,
    };
    let atom_count = found.shells.len();
    // A closed shell comes as one set of orbitals: no spin anywhere.
    let (Some(up), Some(down)) = (found.sets.first(), found.sets.get(1)) else {
        return Ok(vec![0.0; atom_count]);
    };

    // Which atom each function is on. A shell has 2l + 1 functions.
    let mut atom_of_function = Vec::new();
    for (atom, shells_of_atom) in found.shells.iter().enumerate() {
        for shell in shells_of_atom {
            for _ in 0..(2 * shell.l + 1) {
                atom_of_function.push(atom);
            }
        }
    }
    let function_count = atom_of_function.len();
    let orbital_count = up.energies.len();
    if orbital_count != function_count {
        return Err(cannot_tell("there are fewer orbitals than functions"));
    }

    // coefficients[orbital * n + function]; inverse[function * n + orbital] is then the
    // overlap-weighted coefficient of that function in that orbital.
    let inverse = inverse_of(&up.coefficients, function_count)
        .ok_or_else(|| cannot_tell("the orbitals are not independent"))?;

    let mut spins = vec![0.0; atom_count];
    for orbital in 0..orbital_count {
        let spin_of_orbital = up.occupations[orbital] - down.occupations[orbital];
        if spin_of_orbital.abs() < 1e-12 {
            continue;
        }
        for function in 0..function_count {
            let coefficient = up.coefficients[orbital * function_count + function];
            let weighted = inverse[function * function_count + orbital];
            spins[atom_of_function[function]] += spin_of_orbital * coefficient * weighted;
        }
    }
    Ok(spins)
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
}

//! The electrons in full, as the engine takes them, from what the axtb library found.
//!
//! Both calculators of the library, GFN2-xTB and g-xTB, answer with the same kind of result,
//! and it is read here the same way. Two things differ between them, and each says its own:
//! what the shells of its functions are called, and what the two spins of a world with
//! unpaired electrons have in common.

use axtb::SinglePoint;

use crate::calculator::Failure;
use crate::electrons::{Electrons, Function, Level, Shell, Spin};

/// What the electrons of spin up and those of spin down have in common, where a method
/// solves them as two sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TwoSpins {
    /// The same orbitals with the same energies, filled differently (GFN2-xTB, whose energy
    /// does not depend on spin). They are read as one set of levels for both spins.
    SameOrbitals,
    /// Orbitals of their own, with their own energies (g-xTB). They are read as the levels
    /// of spin up and the levels of spin down, in the order of their energies.
    OwnOrbitals,
}

/// The electrons in full from what axtb found with its orbitals.
///
/// `found` has to have its orbitals and the overlap of its functions. If it has no bond
/// orders, the electrons have none ([`Electrons::bond_orders`] is empty); everything else
/// is read the same.
///
/// `principal_number_of`: the principal number of a shell, from the place of its atom among
/// the atoms, the place of the shell among the shells of that atom, and its angular
/// momentum.
pub fn electrons_from(
    found: &SinglePoint,
    principal_number_of: &dyn Fn(usize, usize, usize) -> usize,
    two_spins: TwoSpins,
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
    let overlap_of_functions = electronic
        .overlap
        .as_ref()
        .ok_or_else(|| cannot_tell("axtb did not keep the overlap of its functions"))?;

    // The functions, atom by atom and shell by shell. A shell has 2l + 1 of them.
    let mut functions = Vec::new();
    for (atom, shells_of_atom) in orbitals.shells.iter().enumerate() {
        for (place, shell) in shells_of_atom.iter().enumerate() {
            let shell_of_the_functions = Shell {
                principal: principal_number_of(atom, place, shell.l),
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

    let levels = levels_of(orbitals, two_spins).map_err(|message| cannot_tell(&message))?;
    if overlap_of_functions.len() != function_count * function_count {
        return Err(cannot_tell("the overlap is not of these functions"));
    }
    let overlap = overlap_of_functions
        .chunks(function_count.max(1))
        .map(|overlaps_of_function| overlaps_of_function.to_vec())
        .collect();

    let atom_count = orbitals.shells.len();
    let bond_orders = match &electronic.bond_orders {
        Some(orders) => orders
            .chunks(atom_count.max(1))
            .map(|orders_of_atom| orders_of_atom.to_vec())
            .collect(),
        None => Vec::new(),
    };

    Ok(Electrons {
        functions,
        overlap,
        levels,
        bond_orders,
        dipole: found.dipole,
    })
}

/// The levels alone, the lowest first, from the orbitals axtb found: what
/// [`electrons_from`] reads them as. The coefficients of a level are in the order axtb has
/// its functions in. It is public for whoever needs the levels without the overlap of the
/// functions (the module of the page, for its pictures) and must have them in the order the
/// engine has them in.
pub fn levels_of(
    orbitals: &axtb::Orbitals,
    two_spins: TwoSpins,
) -> std::result::Result<Vec<Level>, String> {
    let function_count = orbitals.nao();
    // A closed shell comes as one set of orbitals, with up to two electrons in each. An open
    // shell comes as two sets: one with the electrons of spin up, the other with those of
    // spin down, up to one electron in each orbital.
    let Some(first_set) = orbitals.sets.first() else {
        return Err("axtb gave no orbitals".to_string());
    };
    let spin_down_set = orbitals.sets.get(1);
    let orbital_count = first_set.energies.len();
    if orbital_count != function_count {
        return Err("there are fewer orbitals than functions".to_string());
    }

    // The coefficients of one orbital of a set, which has them orbital after orbital.
    let coefficients_of = |of_the_set: &[f64], orbital: usize| {
        let from = orbital * function_count;
        of_the_set[from..from + function_count].to_vec()
    };

    let mut levels = Vec::with_capacity(orbital_count);
    match (spin_down_set, two_spins) {
        (None, _) => {
            for orbital in 0..orbital_count {
                let electrons = first_set.occupations[orbital];
                levels.push(Level {
                    energy: first_set.energies[orbital],
                    spin: Spin::Both,
                    electrons,
                    spin_up: electrons / 2.0,
                    coefficients: coefficients_of(&first_set.coefficients, orbital),
                });
            }
        }
        (Some(spin_down_set), TwoSpins::SameOrbitals) => {
            for orbital in 0..orbital_count {
                let spin_up = first_set.occupations[orbital];
                let spin_down = spin_down_set.occupations[orbital];
                levels.push(Level {
                    energy: first_set.energies[orbital],
                    spin: Spin::Both,
                    electrons: spin_up + spin_down,
                    spin_up,
                    coefficients: coefficients_of(&first_set.coefficients, orbital),
                });
            }
        }
        (Some(spin_down_set), TwoSpins::OwnOrbitals) => {
            if spin_down_set.energies.len() != orbital_count {
                return Err("the two spins have different numbers of orbitals".to_string());
            }
            for orbital in 0..orbital_count {
                let electrons = first_set.occupations[orbital];
                levels.push(Level {
                    energy: first_set.energies[orbital],
                    spin: Spin::Up,
                    electrons,
                    spin_up: electrons,
                    coefficients: coefficients_of(&first_set.coefficients, orbital),
                });
            }
            for orbital in 0..orbital_count {
                levels.push(Level {
                    energy: spin_down_set.energies[orbital],
                    spin: Spin::Down,
                    electrons: spin_down_set.occupations[orbital],
                    spin_up: 0.0,
                    coefficients: coefficients_of(&spin_down_set.coefficients, orbital),
                });
            }
            // The lowest first. Where a level of spin up and one of spin down have the same
            // energy, the one of spin up stays first: the sort keeps their order.
            levels.sort_by(|one, other| one.energy.total_cmp(&other.energy));
        }
    }
    Ok(levels)
}

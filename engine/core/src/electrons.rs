//! The electrons of a calculation, told in full: the levels and what they are made of.
//!
//! A calculator that solves orbitals can tell more of the electrons than the charges of the
//! atoms. Asked to ([`crate::calculator::Request::orbitals`]), it gives an [`Electrons`]:
//! the functions the orbitals are built of, each on an atom and in one of its shells, how
//! far those functions overlap, every level with its energy, its electrons and its
//! coefficients, the bond orders and the dipole moment.
//!
//! What a level is made of is read from that here, the same way for any calculator. The
//! reading is Mulliken's. An electron of a level is shared out among the functions: a
//! function has the square of its coefficient, and half of what it has in common with each
//! other function (twice the product of the two coefficients and their overlap). Summed
//! over the functions of an atom, that is the share of the atom in the level. What two atoms
//! have in common in a level, the whole of it and not the half, is their overlap in it:
//! above zero the electron sits between them and holds them together, below zero it keeps
//! out from between them and pushes them apart.
//!
//! This is a way of sharing out, not something that can be measured, and it depends on the
//! functions a calculator uses. In a small basis, such as GFN2-xTB has, it is a fair one.

use crate::vector::Vec3;

/// A shell of an atom: `2p` has principal number 2 and angular momentum 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Shell {
    pub principal: usize,
    /// 0 for s, 1 for p, 2 for d.
    pub angular: usize,
}

impl Shell {
    /// The shell as a chemist writes it: `1s`, `2p`, `3d`.
    pub fn name(&self) -> String {
        const LETTERS: [&str; 5] = ["s", "p", "d", "f", "g"];
        let letter = LETTERS.get(self.angular).copied().unwrap_or("?");
        format!("{}{letter}", self.principal)
    }
}

/// A function the orbitals are built of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Function {
    /// The atom it is on: its place among the atoms the calculator was given.
    pub atom: usize,
    pub shell: Shell,
}

/// One level: an orbital with its energy and its electrons.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    /// In hartree.
    pub energy: f64,
    /// The electrons in it, of both spins: 0 to 2.
    pub electrons: f64,
    /// Those of them with spin up: 0 to 1.
    pub spin_up: f64,
    /// How much of each function the orbital has, in the order of [`Electrons::functions`].
    pub coefficients: Vec<f64>,
}

impl Level {
    /// How many more of its electrons have spin up than spin down.
    pub fn unpaired(&self) -> f64 {
        let spin_down = self.electrons - self.spin_up;
        self.spin_up - spin_down
    }
}

/// What a calculator tells of the electrons when it is asked for the orbitals.
#[derive(Clone, Debug, PartialEq)]
pub struct Electrons {
    pub functions: Vec<Function>,
    /// How far each two functions overlap: `overlap[first][second]`. A function overlaps
    /// itself by one.
    pub overlap: Vec<Vec<f64>>,
    /// The levels, the lowest first.
    pub levels: Vec<Level>,
    /// The bond order of each two atoms (Mayer): `bond_orders[first][second]`, by the place
    /// of the atoms among those the calculator was given.
    pub bond_orders: Vec<Vec<f64>>,
    /// The dipole moment about the origin, in units of the electron charge times bohr. It
    /// points from where the electrons are in excess to where they are short.
    pub dipole: Vec3,
}

/// A level holds an electron, as far as naming the highest such level goes, when it has at
/// least this many.
const HALF_AN_ELECTRON: f64 = 0.5;
/// A level has room for two.
const FULL: f64 = 2.0;

/// What a level does between atoms, by their overlap in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Character {
    Bonding,
    Antibonding,
    /// Bonding between some atoms and antibonding between others.
    BondingAndAntibonding,
    Nonbonding,
}

impl Character {
    /// The words an answer has for each character.
    pub const WORDS: &'static [&'static str] = &[
        "bonding",
        "antibonding",
        "bonding and antibonding",
        "nonbonding",
    ];

    pub fn in_words(self) -> &'static str {
        match self {
            Character::Bonding => "bonding",
            Character::Antibonding => "antibonding",
            Character::BondingAndAntibonding => "bonding and antibonding",
            Character::Nonbonding => "nonbonding",
        }
    }

    /// Two atoms whose overlap in a level is at least this, either way, are held together or
    /// pushed apart by it.
    pub const NOTICEABLE_OVERLAP: f64 = 0.1;

    /// The rule of [`Character::of`], in words, given with every answer that rests on it.
    pub const RULE: &'static str = "character: overlaps above zero hold atoms together, \
         those below push them apart; where a level does both, the lesser sum counts only \
         if it is at least a third of the greater";

    /// The character of a level with these overlaps between its atoms
    /// ([`Electrons::overlap_between_atoms`]).
    ///
    /// A level that pushes two bonded atoms apart often has a little in common between the
    /// atoms at their far ends: the empty level of water that would break its O-H bonds
    /// holds the two hydrogens together by a sixth as much. That does not make it bonding.
    pub fn of(overlap_between_atoms: &[Vec<f64>]) -> Character {
        const LESSER_THAT_COUNTS: f64 = 1.0 / 3.0;
        let mut holding_together = 0.0;
        let mut pushing_apart = 0.0;
        for (first, row) in overlap_between_atoms.iter().enumerate() {
            for &overlap in &row[..first] {
                if overlap >= Character::NOTICEABLE_OVERLAP {
                    holding_together += overlap;
                }
                if overlap <= -Character::NOTICEABLE_OVERLAP {
                    pushing_apart -= overlap;
                }
            }
        }
        let holds = holding_together > 0.0 && holding_together >= LESSER_THAT_COUNTS * pushing_apart;
        let pushes = pushing_apart > 0.0 && pushing_apart >= LESSER_THAT_COUNTS * holding_together;
        match (holds, pushes) {
            (true, false) => Character::Bonding,
            (false, true) => Character::Antibonding,
            (true, true) => Character::BondingAndAntibonding,
            (false, false) => Character::Nonbonding,
        }
    }
}

impl Electrons {
    /// How many atoms the calculation had.
    pub fn atom_count(&self) -> usize {
        self.bond_orders.len()
    }

    /// The highest level that holds at least half an electron: its place in
    /// [`Electrons::levels`]. `None`: there are no electrons.
    pub fn highest_with_electrons(&self) -> Option<usize> {
        self.levels
            .iter()
            .rposition(|level| level.electrons >= HALF_AN_ELECTRON)
    }

    /// The lowest level that has room for at least half an electron more. `None`: every
    /// level is full.
    pub fn lowest_with_room(&self) -> Option<usize> {
        self.levels
            .iter()
            .position(|level| level.electrons <= FULL - HALF_AN_ELECTRON)
    }

    /// For each function, what the other functions of the level have in common with it: the
    /// sum of their coefficients, each times its overlap with this function.
    fn seen_by_each_function(&self, level: &Level) -> Vec<f64> {
        let mut seen = Vec::with_capacity(self.functions.len());
        for overlaps_of_function in &self.overlap {
            let mut sum = 0.0;
            for (overlap, coefficient) in overlaps_of_function.iter().zip(&level.coefficients) {
                sum += overlap * coefficient;
            }
            seen.push(sum);
        }
        seen
    }

    /// The share of each function in a level. The shares add up to one.
    pub fn shares_of_functions(&self, level: &Level) -> Vec<f64> {
        let seen = self.seen_by_each_function(level);
        let mut shares = Vec::with_capacity(seen.len());
        for (coefficient, seen_by_it) in level.coefficients.iter().zip(&seen) {
            shares.push(coefficient * seen_by_it);
        }
        shares
    }

    /// The overlap of each two atoms in a level, for one electron in it:
    /// `overlap[first][second]`. An atom has none with itself.
    pub fn overlap_between_atoms(&self, level: &Level) -> Vec<Vec<f64>> {
        let atom_count = self.atom_count();
        let mut between = vec![vec![0.0; atom_count]; atom_count];
        for (first, function_of_first) in self.functions.iter().enumerate() {
            for (second, function_of_second) in self.functions.iter().enumerate() {
                if function_of_first.atom == function_of_second.atom {
                    continue;
                }
                let in_common = level.coefficients[first]
                    * self.overlap[first][second]
                    * level.coefficients[second];
                // Each pair of functions comes twice, once from either side: the two halves
                // are the whole of what the two atoms have in common.
                between[function_of_first.atom][function_of_second.atom] += in_common;
                between[function_of_second.atom][function_of_first.atom] += in_common;
            }
        }
        between
    }

    /// The spin on each atom: how many more of its electrons have spin up than spin down.
    /// A level with more electrons of one spin than of the other carries that much spin, and
    /// each atom has its share of the level of it. The spins add up to the unpaired
    /// electrons of the whole.
    pub fn spins_of_atoms(&self) -> Vec<f64> {
        const NO_SPIN: f64 = 1e-12;
        let mut spins = vec![0.0; self.atom_count()];
        for level in &self.levels {
            let spin_of_level = level.unpaired();
            if spin_of_level.abs() < NO_SPIN {
                continue;
            }
            let shares = self.shares_of_functions(level);
            for (function, share) in self.functions.iter().zip(&shares) {
                spins[function.atom] += spin_of_level * share;
            }
        }
        spins
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const S: Shell = Shell {
        principal: 1,
        angular: 0,
    };

    /// Two atoms with one function each, which overlap by this much, and the two levels
    /// they make: both functions with the same sign below, with opposite signs above. The
    /// lower level has `electrons`, `spin_up` of them with spin up.
    pub(crate) fn two_atoms(overlap: f64, electrons: f64, spin_up: f64) -> Electrons {
        let together = 1.0 / (2.0 + 2.0 * overlap).sqrt();
        let against = 1.0 / (2.0 - 2.0 * overlap).sqrt();
        Electrons {
            functions: vec![Function { atom: 0, shell: S }, Function { atom: 1, shell: S }],
            overlap: vec![vec![1.0, overlap], vec![overlap, 1.0]],
            levels: vec![
                Level {
                    energy: -0.6,
                    electrons,
                    spin_up,
                    coefficients: vec![together, together],
                },
                Level {
                    energy: 0.2,
                    electrons: 0.0,
                    spin_up: 0.0,
                    coefficients: vec![against, -against],
                },
            ],
            bond_orders: vec![vec![0.0, 1.0], vec![1.0, 0.0]],
            dipole: [0.0, 0.0, 0.0],
        }
    }

    fn close(first: f64, second: f64) -> bool {
        (first - second).abs() < 1e-12
    }

    #[test]
    fn an_electron_of_a_level_is_shared_out_whole() {
        let electrons = two_atoms(0.6, 2.0, 1.0);
        for level in &electrons.levels {
            let shares = electrons.shares_of_functions(level);
            assert!(close(shares[0], 0.5) && close(shares[1], 0.5), "{shares:?}");
        }
    }

    #[test]
    fn the_level_with_the_same_sign_on_both_atoms_holds_them_together() {
        let electrons = two_atoms(0.6, 2.0, 1.0);
        let below = electrons.overlap_between_atoms(&electrons.levels[0]);
        let above = electrons.overlap_between_atoms(&electrons.levels[1]);
        // Twice the product of the coefficients and the overlap: 2 * 0.6 / (2 + 1.2).
        assert!(close(below[0][1], 0.375) && close(below[1][0], 0.375));
        assert!(close(above[0][1], -1.5), "{above:?}");
        assert_eq!(below[0][0], 0.0);
        assert_eq!(Character::of(&below), Character::Bonding);
        assert_eq!(Character::of(&above), Character::Antibonding);

        // Two atoms that barely overlap have nothing between them, in either level.
        let apart = two_atoms(0.01, 2.0, 1.0);
        let between = apart.overlap_between_atoms(&apart.levels[0]);
        assert_eq!(Character::of(&between), Character::Nonbonding);
    }

    /// The overlaps of three atoms in a level: between the first and each of the other two,
    /// and between those two.
    fn three_atoms(with_each: f64, between_the_two: f64) -> Vec<Vec<f64>> {
        vec![
            vec![0.0, with_each, with_each],
            vec![with_each, 0.0, between_the_two],
            vec![with_each, between_the_two, 0.0],
        ]
    }

    #[test]
    fn a_level_is_named_by_what_it_mostly_does() {
        // The empty level of water: it pushes each hydrogen from the oxygen, and holds the
        // two hydrogens together by much less.
        assert_eq!(Character::of(&three_atoms(-0.86, 0.30)), Character::Antibonding);
        assert_eq!(Character::of(&three_atoms(0.16, -0.06)), Character::Bonding);
        // It does both, and neither by much less than the other.
        assert_eq!(
            Character::of(&three_atoms(0.2, -0.25)),
            Character::BondingAndAntibonding
        );
        assert_eq!(Character::of(&three_atoms(0.001, 0.03)), Character::Nonbonding);
    }

    #[test]
    fn the_levels_that_give_and_take_electrons_are_told_by_their_electrons() {
        let filled = two_atoms(0.6, 2.0, 1.0);
        assert_eq!(filled.highest_with_electrons(), Some(0));
        assert_eq!(filled.lowest_with_room(), Some(1));

        // A level with one electron both holds one and has room for one.
        let half_filled = two_atoms(0.6, 1.0, 1.0);
        assert_eq!(half_filled.highest_with_electrons(), Some(0));
        assert_eq!(half_filled.lowest_with_room(), Some(0));

        let empty = two_atoms(0.6, 0.0, 0.0);
        assert_eq!(empty.highest_with_electrons(), None);
        assert_eq!(empty.lowest_with_room(), Some(0));
    }

    #[test]
    fn the_spin_of_a_half_filled_level_is_shared_as_the_level_is() {
        let paired = two_atoms(0.6, 2.0, 1.0);
        assert_eq!(paired.spins_of_atoms(), [0.0, 0.0]);

        let one_unpaired = two_atoms(0.6, 1.0, 1.0);
        let spins = one_unpaired.spins_of_atoms();
        assert!(close(spins[0], 0.5) && close(spins[1], 0.5), "{spins:?}");
    }

    #[test]
    fn a_shell_is_named_as_a_chemist_writes_it() {
        let shell = |principal, angular| Shell { principal, angular }.name();
        assert_eq!(shell(1, 0), "1s");
        assert_eq!(shell(2, 1), "2p");
        assert_eq!(shell(3, 2), "3d");
    }
}

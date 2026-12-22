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

/// Which electrons a level is for.
///
/// Where the calculator solves one set of orbitals for all electrons, a level is for both
/// spins and holds up to two. Where it solves the electrons of spin up and those of spin
/// down apart (g-xTB, when some are unpaired), the two spins have levels of their own, with
/// their own energies and their own shapes, and each holds up to one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spin {
    Both,
    Up,
    Down,
}

impl Spin {
    /// The words a spin is written with, in the order of [`Spin::in_words`].
    pub const WORDS: &'static [&'static str] = &["both", "up", "down"];

    pub fn in_words(self) -> &'static str {
        match self {
            Spin::Both => "both",
            Spin::Up => "up",
            Spin::Down => "down",
        }
    }

    /// How many electrons a level for this spin holds when it is full.
    pub fn holds(self) -> f64 {
        match self {
            Spin::Both => 2.0,
            Spin::Up | Spin::Down => 1.0,
        }
    }
}

/// One level: an orbital with its energy and its electrons.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    /// In hartree.
    pub energy: f64,
    /// Which electrons it is for.
    pub spin: Spin,
    /// The electrons in it: 0 to 2 in a level for both spins, 0 to 1 in a level for one.
    pub electrons: f64,
    /// Those of them with spin up: 0 to 1. In a level for spin up, all of them; in a level
    /// for spin down, none.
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
    /// of the atoms among those the calculator was given. Empty when the calculation was
    /// not asked for them: the engine always asks.
    pub bond_orders: Vec<Vec<f64>>,
    /// The dipole moment about the origin, in units of the electron charge times bohr. It
    /// points from where the electrons are in excess to where they are short.
    pub dipole: Vec3,
}

/// A level holds an electron, as far as naming the highest such level goes, when it has at
/// least this many.
const HALF_AN_ELECTRON: f64 = 0.5;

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

    /// The pairs of atoms a level holds together or pushes apart, from the overlaps between
    /// its atoms ([`Electrons::overlap_between_atoms`]): those with an overlap of at least
    /// [`Character::NOTICEABLE_OVERLAP`] either way, the strongest first. Each is the two
    /// atoms, the one that comes first among the atoms first, and their overlap.
    pub fn noticeable_pairs(overlap_between_atoms: &[Vec<f64>]) -> Vec<(usize, usize, f64)> {
        let mut pairs = Vec::new();
        for (second, overlaps_of_second) in overlap_between_atoms.iter().enumerate() {
            for (first, &overlap) in overlaps_of_second[..second].iter().enumerate() {
                if overlap.abs() < Character::NOTICEABLE_OVERLAP {
                    continue;
                }
                pairs.push((first, second, overlap));
            }
        }
        pairs.sort_by(|one, other| other.2.abs().total_cmp(&one.2.abs()));
        pairs
    }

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
    /// How many atoms the calculation had: every atom has at least one function.
    pub fn atom_count(&self) -> usize {
        let mut count = 0;
        for function in &self.functions {
            count = count.max(function.atom + 1);
        }
        count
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
            .position(|level| level.electrons <= level.spin.holds() - HALF_AN_ELECTRON)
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

    /// The share of some atoms in a level, all of them together: the sum of the shares of
    /// their functions ([`Electrons::shares_of_functions`]). `is_one_of_them[atom]` says of
    /// each atom whether it is one of them.
    ///
    /// Only the functions of those atoms are gone through, or, when they are most of the
    /// functions, only the others: the shares of a level add up to one.
    pub fn share_of_atoms(&self, level: &Level, is_one_of_them: &[bool]) -> f64 {
        let mut function_count_of_them = 0;
        for function in &self.functions {
            if is_one_of_them[function.atom] {
                function_count_of_them += 1;
            }
        }
        let through_the_others = 2 * function_count_of_them > self.functions.len();

        let mut share = 0.0;
        for (place, function) in self.functions.iter().enumerate() {
            if is_one_of_them[function.atom] == through_the_others {
                continue;
            }
            let mut seen_by_it = 0.0;
            for (overlap, coefficient) in self.overlap[place].iter().zip(&level.coefficients) {
                seen_by_it += overlap * coefficient;
            }
            share += level.coefficients[place] * seen_by_it;
        }
        if through_the_others {
            1.0 - share
        } else {
            share
        }
    }

    /// The overlap of two sets of atoms in a level, for one electron in it: the sum of the
    /// overlaps ([`Electrons::overlap_between_atoms`]) of each atom of the first set with
    /// each atom of the second. `is_in_first[atom]` and `is_in_second[atom]` say of each
    /// atom whether it is in the set; an atom in both has none with itself.
    pub fn overlap_between_sets(
        &self,
        level: &Level,
        is_in_first: &[bool],
        is_in_second: &[bool],
    ) -> f64 {
        // The functions of each set, so that nothing else is gone through.
        let functions_of = |is_in_set: &[bool]| {
            let mut places = Vec::new();
            for (place, function) in self.functions.iter().enumerate() {
                if is_in_set[function.atom] {
                    places.push(place);
                }
            }
            places
        };
        let of_first = functions_of(is_in_first);
        let of_second = functions_of(is_in_second);

        let mut between = 0.0;
        for &first in &of_first {
            for &second in &of_second {
                if self.functions[first].atom == self.functions[second].atom {
                    continue;
                }
                // Twice: what two atoms have in common is counted from either side.
                between += 2.0
                    * level.coefficients[first]
                    * self.overlap[first][second]
                    * level.coefficients[second];
            }
        }
        between
    }

    /// The shells the functions are in, in the order of the functions: the atom of each and
    /// the shell. Functions that follow one another on one atom in one shell are one shell.
    pub fn shells(&self) -> Vec<(usize, Shell)> {
        let mut shells: Vec<(usize, Shell)> = Vec::new();
        for function in &self.functions {
            let of_this_function = (function.atom, function.shell);
            if shells.last() != Some(&of_this_function) {
                shells.push(of_this_function);
            }
        }
        shells
    }

    /// The share of each shell in a level, in the order of [`Electrons::shells`]: the sum
    /// of the shares of its functions.
    pub fn shares_of_shells(&self, level: &Level) -> Vec<f64> {
        let shares_of_functions = self.shares_of_functions(level);
        let mut shares: Vec<f64> = Vec::new();
        let mut shell_before: Option<(usize, Shell)> = None;
        for (function, share) in self.functions.iter().zip(&shares_of_functions) {
            let of_this_function = (function.atom, function.shell);
            if shell_before != Some(of_this_function) {
                shares.push(0.0);
                shell_before = Some(of_this_function);
            }
            let last = shares.len() - 1;
            shares[last] += share;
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
                    spin: Spin::Both,
                    electrons,
                    spin_up,
                    coefficients: vec![together, together],
                },
                Level {
                    energy: 0.2,
                    spin: Spin::Both,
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
    fn the_pairs_a_level_tells_of_are_the_noticeable_ones_the_strongest_first() {
        let pairs = Character::noticeable_pairs(&three_atoms(0.16, -0.86));
        assert_eq!(pairs, [(1, 2, -0.86), (0, 1, 0.16), (0, 2, 0.16)]);
        assert!(Character::noticeable_pairs(&three_atoms(0.09, -0.09)).is_empty());
    }

    #[test]
    fn the_shares_of_the_shells_are_those_of_their_functions() {
        // An atom with an s and a p shell beside an atom with an s shell: five functions
        // that overlap only themselves, and a level spread over them unevenly.
        let p = Shell {
            principal: 2,
            angular: 1,
        };
        let on = |atom, shell| Function { atom, shell };
        let mut overlap = vec![vec![0.0; 5]; 5];
        for function in 0..5 {
            overlap[function][function] = 1.0;
        }
        let electrons = Electrons {
            functions: vec![on(0, S), on(0, p), on(0, p), on(0, p), on(1, S)],
            overlap,
            levels: vec![Level {
                energy: -0.5,
                spin: Spin::Both,
                electrons: 2.0,
                spin_up: 1.0,
                coefficients: vec![0.5, 0.5, 0.5, 0.0, 0.5],
            }],
            bond_orders: vec![vec![0.0; 2]; 2],
            dipole: [0.0, 0.0, 0.0],
        };
        assert_eq!(electrons.shells(), [(0, S), (0, p), (1, S)]);
        let shares = electrons.shares_of_shells(&electrons.levels[0]);
        assert_eq!(shares, [0.25, 0.5, 0.25]);
    }

    /// Three atoms in a row, each with one function that overlaps its neighbour, and one
    /// level spread over them unevenly, normalized.
    fn three_in_a_row() -> Electrons {
        let on = |atom| Function { atom, shell: S };
        let overlap = vec![
            vec![1.0, 0.4, 0.1],
            vec![0.4, 1.0, 0.3],
            vec![0.1, 0.3, 1.0],
        ];
        let unnormalized: [f64; 3] = [0.7, 0.5, -0.2];
        let mut norm: f64 = 0.0;
        for first in 0..3 {
            for second in 0..3 {
                norm += unnormalized[first] * overlap[first][second] * unnormalized[second];
            }
        }
        let coefficients = unnormalized.iter().map(|c| c / norm.sqrt()).collect();
        Electrons {
            functions: vec![on(0), on(1), on(2)],
            overlap,
            levels: vec![Level {
                energy: -0.5,
                spin: Spin::Both,
                electrons: 2.0,
                spin_up: 1.0,
                coefficients,
            }],
            bond_orders: Vec::new(),
            dipole: [0.0, 0.0, 0.0],
        }
    }

    #[test]
    fn the_share_of_some_atoms_is_the_sum_of_the_shares_of_their_functions() {
        let electrons = three_in_a_row();
        assert_eq!(electrons.atom_count(), 3);
        let level = &electrons.levels[0];
        let shares = electrons.shares_of_functions(level);
        let whole: f64 = shares.iter().sum();
        assert!(close(whole, 1.0), "{whole}");

        let of = |atoms: [bool; 3]| electrons.share_of_atoms(level, &atoms);
        assert!(close(of([true, false, false]), shares[0]));
        assert!(close(of([false, false, true]), shares[2]));
        // Most of the functions: counted through the one that is left.
        assert!(close(of([true, true, false]), shares[0] + shares[1]));
        assert!(close(of([true, true, true]), 1.0));
        assert!(close(of([false, false, false]), 0.0));
    }

    #[test]
    fn the_overlap_of_two_sets_of_atoms_is_the_sum_of_the_overlaps_of_their_atoms() {
        let electrons = three_in_a_row();
        let level = &electrons.levels[0];
        let between = electrons.overlap_between_atoms(level);
        let of = |first: [bool; 3], second: [bool; 3]| {
            electrons.overlap_between_sets(level, &first, &second)
        };
        let only = |atom: usize| {
            let mut set = [false; 3];
            set[atom] = true;
            set
        };
        assert!(close(of(only(0), only(1)), between[0][1]));
        assert!(close(of(only(1), only(0)), between[0][1]));
        assert!(close(of(only(2), only(1)), between[1][2]));
        // The first atom against the other two.
        let against_both = of(only(0), [false, true, true]);
        assert!(close(against_both, between[0][1] + between[0][2]));
        // An atom has no overlap with itself.
        assert!(close(of(only(1), only(1)), 0.0));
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

//! Which atoms are bonded now, and what follows from it: the fragments (the molecules as they
//! are at this moment) and the events of a step (a bond formed or broken).
//!
//! A bond is judged by the distance between two atoms against the sum of their covalent radii.
//! There is hysteresis, so that a bond stretching back and forth near the limit does not
//! flicker: it forms below one limit and breaks above a larger one. When there is no earlier
//! judgement to remember (at the start, after atoms were moved by hand) a limit in between is
//! used.
//!
//! For example B–N, with radii summing to 1.55 Å, forms at 1.86 Å and breaks at 2.25 Å; the
//! adduct has 1.66 Å. H–H forms at 1.0 Å and breaks at 1.25 Å.

use std::collections::{BTreeMap, BTreeSet};

use crate::units::{bohr_to_angstrom, Element};
use crate::vector::{distance, Vec3};
use crate::world::Atom;

/// The rule in words, given with every answer that rests on it.
pub const BOND_RULE: &str = "distance against the sum of covalent radii r (Cordero): forms below \
     max(1.0 A, 1.2 r), breaks above max(1.25 A, 1.45 r); judged afresh: below max(1.05 A, 1.3 r)";

/// A limit on the distance of a bonded pair: the larger of a fixed length and a multiple of
/// the sum of the covalent radii.
struct BondLimit {
    least_angstrom: f64,
    times_radii: f64,
}

impl BondLimit {
    fn for_radii(&self, sum_of_radii: f64) -> f64 {
        self.least_angstrom.max(self.times_radii * sum_of_radii)
    }
}

/// With no earlier judgement to go by.
const JUDGED_AFRESH: BondLimit = BondLimit {
    least_angstrom: 1.05,
    times_radii: 1.3,
};
/// For a pair that was not bonded: closer than this, it is.
const FORMS_BELOW: BondLimit = BondLimit {
    least_angstrom: 1.0,
    times_radii: 1.2,
};
/// For a pair that was bonded: it stays so up to this.
const BREAKS_ABOVE: BondLimit = BondLimit {
    least_angstrom: 1.25,
    times_radii: 1.45,
};

/// The bonded pairs of atoms, each as (lower index, higher index).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BondGraph {
    pairs: BTreeSet<(usize, usize)>,
}

impl BondGraph {
    /// Judges every pair of atoms that are in the world. With `previous`, a pair that was
    /// bonded stays bonded up to the larger limit, and one that was not must come under the
    /// smaller one.
    pub fn judge(atoms: &[Atom], positions: &[Vec3], previous: Option<&BondGraph>) -> BondGraph {
        judge_pairs(atoms, positions, |first, second| match previous {
            None => &JUDGED_AFRESH,
            Some(graph) if graph.has(first, second) => &BREAKS_ABOVE,
            Some(_) => &FORMS_BELOW,
        })
    }

    /// Judges the bonds again after an action moved atoms or brought new ones.
    ///
    /// What is remembered still counts: a bond stays up to the larger limit. `newcomers` are
    /// the atoms the action brought. Two newcomers have no past together and are judged
    /// afresh; a newcomer and an atom that was there were not bonded, having never met.
    pub fn judge_again(
        &self,
        atoms: &[Atom],
        positions: &[Vec3],
        newcomers: &[usize],
    ) -> BondGraph {
        judge_pairs(atoms, positions, |first, second| {
            if newcomers.contains(&first) && newcomers.contains(&second) {
                &JUDGED_AFRESH
            } else if self.has(first, second) {
                &BREAKS_ABOVE
            } else {
                &FORMS_BELOW
            }
        })
    }

    pub fn has(&self, first: usize, second: usize) -> bool {
        self.pairs.contains(&ordered(first, second))
    }

    pub fn insert(&mut self, first: usize, second: usize) {
        self.pairs.insert(ordered(first, second));
    }

    /// The bonded pairs in order: by the lower atom, then by the higher.
    pub fn pairs(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.pairs.iter().copied()
    }

    /// For every atom, the atoms it is bonded to.
    pub fn neighbours(&self, atom_count: usize) -> Vec<Vec<usize>> {
        let mut neighbours = vec![Vec::new(); atom_count];
        for (first, second) in self.pairs() {
            neighbours[first].push(second);
            neighbours[second].push(first);
        }
        neighbours
    }

    /// The same bonds without those of atoms that have left the world.
    pub fn among_present(&self, atoms: &[Atom]) -> BondGraph {
        let pairs = self
            .pairs()
            .filter(|&(first, second)| !atoms[first].gone && !atoms[second].gone)
            .collect();
        BondGraph { pairs }
    }

    /// The fragments the bonds hold together. Atoms that have left the world are in no fragment.
    pub fn fragments(&self, atoms: &[Atom]) -> Fragments {
        let atom_count = atoms.len();
        // Union–find: every atom starts as its own fragment, and each bond joins two fragments.
        let mut parent: Vec<usize> = (0..atom_count).collect();
        for (first, second) in self.pairs() {
            let root_of_first = find_root(&mut parent, first);
            let root_of_second = find_root(&mut parent, second);
            parent[root_of_first] = root_of_second;
        }

        // The fragments are numbered in the order of their first atoms.
        let mut fragment_of_root: Vec<Option<usize>> = vec![None; atom_count];
        let mut fragment_of = vec![None; atom_count];
        let mut list: Vec<Vec<usize>> = Vec::new();
        for atom in 0..atom_count {
            if atoms[atom].gone {
                continue;
            }
            let root = find_root(&mut parent, atom);
            let fragment = *fragment_of_root[root].get_or_insert_with(|| {
                list.push(Vec::new());
                list.len() - 1
            });
            fragment_of[atom] = Some(fragment);
            list[fragment].push(atom);
        }
        Fragments { fragment_of, list }
    }
}

/// The distance in ångström below which two atoms that were not bonded become bonded.
pub fn bonding_distance_angstrom(first: &Atom, second: &Atom) -> f64 {
    let radii =
        first.element.covalent_radius_angstrom() + second.element.covalent_radius_angstrom();
    FORMS_BELOW.for_radii(radii)
}

/// Judges every pair of atoms that are in the world, each by the limit `limit_for` gives it.
fn judge_pairs<'a>(
    atoms: &[Atom],
    positions: &[Vec3],
    limit_for: impl Fn(usize, usize) -> &'a BondLimit,
) -> BondGraph {
    let radii: Vec<f64> = atoms
        .iter()
        .map(|atom| atom.element.covalent_radius_angstrom())
        .collect();

    let mut pairs = BTreeSet::new();
    for first in 0..atoms.len() {
        for second in (first + 1)..atoms.len() {
            if atoms[first].gone || atoms[second].gone {
                continue;
            }
            let separation = bohr_to_angstrom(distance(positions[first], positions[second]));
            let limit = limit_for(first, second);
            if separation < limit.for_radii(radii[first] + radii[second]) {
                pairs.insert((first, second));
            }
        }
    }
    BondGraph { pairs }
}

fn ordered(first: usize, second: usize) -> (usize, usize) {
    if first < second {
        (first, second)
    } else {
        (second, first)
    }
}

fn find_root(parent: &mut [usize], atom: usize) -> usize {
    let mut root = atom;
    while parent[root] != root {
        root = parent[root];
    }
    // Point everything on the way straight at the root, so that the next search is short.
    let mut current = atom;
    while parent[current] != root {
        let next = parent[current];
        parent[current] = root;
        current = next;
    }
    root
}

/// The molecules as they are now: sets of atoms held together by bonds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fragments {
    /// For every atom, the number of its fragment; `None` for an atom that has left the world.
    pub fragment_of: Vec<Option<usize>>,
    /// The fragments as lists of atom indices.
    pub list: Vec<Vec<usize>>,
}

/// The formula of a set of atoms in Hill order: carbon first, then hydrogen, then the rest
/// alphabetically; without carbon everything alphabetically.
pub fn formula(atoms: &[Atom], indices: &[usize]) -> String {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for &index in indices {
        let symbol = atoms[index].element.symbol();
        match counts.iter_mut().find(|(known, _)| *known == symbol) {
            Some((_, count)) => *count += 1,
            None => counts.push((symbol, 1)),
        }
    }
    formula_of_counts(counts)
}

/// A formula in Hill order from how many atoms of each element there are.
fn formula_of_counts(mut counts: Vec<(&str, usize)>) -> String {
    let has_carbon = counts.iter().any(|(symbol, _)| *symbol == "C");
    let hill_rank = |symbol: &str| match symbol {
        "C" if has_carbon => 0,
        "H" if has_carbon => 1,
        _ => 2,
    };
    counts.sort_by(|(left, _), (right, _)| {
        hill_rank(left)
            .cmp(&hill_rank(right))
            .then_with(|| left.cmp(right))
    });

    let mut text = String::new();
    for (symbol, count) in counts {
        text.push_str(symbol);
        if count > 1 {
            text.push_str(&count.to_string());
        }
    }
    text
}

/// A formula as somebody wrote it, in the engine's own order of elements: `NH3` is `H3N`.
/// `None` if the text is not a formula of elements the engine has.
pub fn formula_in_hill_order(written: &str) -> Option<String> {
    let characters: Vec<char> = written.chars().collect();
    let mut counts: Vec<(&str, usize)> = Vec::new();
    let mut at = 0;
    while at < characters.len() {
        // An element: a capital letter and, if what follows is small letters, those too.
        if !characters[at].is_ascii_uppercase() {
            return None;
        }
        let mut end = at + 1;
        while end < characters.len() && characters[end].is_ascii_lowercase() {
            end += 1;
        }
        let symbol: String = characters[at..end].iter().collect();
        let element = Element::from_symbol(&symbol)?;
        at = end;

        // How many of it: digits, or one if there are none.
        while end < characters.len() && characters[end].is_ascii_digit() {
            end += 1;
        }
        let digits: String = characters[at..end].iter().collect();
        let count = if digits.is_empty() {
            1
        } else {
            digits.parse::<usize>().ok().filter(|count| *count > 0)?
        };
        at = end;

        match counts
            .iter_mut()
            .find(|(known, _)| *known == element.symbol())
        {
            Some((_, known_count)) => *known_count += count,
            None => counts.push((element.symbol(), count)),
        }
    }
    if counts.is_empty() {
        return None;
    }
    Some(formula_of_counts(counts))
}

/// What a composition says, whatever way it was written: how many fragments of each formula.
///
/// `"NH3 + BH3"`, `"BH3 + H3N"` and `"H3N + BH3"` say the same and read the same. `None` if
/// the text is not a composition.
pub fn fragments_of_composition(written: &str) -> Option<BTreeMap<String, usize>> {
    let mut fragments = BTreeMap::new();
    if written.trim().is_empty() {
        // A world without atoms has no fragments.
        return Some(fragments);
    }
    for part in written.split('+') {
        let part = part.trim();
        // "2 H2O": a number of equal fragments, then the formula.
        let (count, written_formula) = match part.split_once(' ') {
            Some((count, rest)) => (count.parse::<usize>().ok()?, rest.trim()),
            None => (1, part),
        };
        if count == 0 {
            return None;
        }
        let fragment_formula = formula_in_hill_order(written_formula)?;
        *fragments.entry(fragment_formula).or_insert(0) += count;
    }
    Some(fragments)
}

/// The formulas of the fragments, equal ones counted: `"H3N + BH3"`, `"2 H2O"`.
pub fn composition(atoms: &[Atom], fragments: &Fragments) -> String {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for fragment in &fragments.list {
        let fragment_formula = formula(atoms, fragment);
        match counts
            .iter_mut()
            .find(|(known, _)| *known == fragment_formula)
        {
            Some((_, count)) => *count += 1,
            None => counts.push((fragment_formula, 1)),
        }
    }
    let parts: Vec<String> = counts
        .into_iter()
        .map(|(fragment_formula, count)| {
            if count > 1 {
                format!("{count} {fragment_formula}")
            } else {
                fragment_formula
            }
        })
        .collect();
    parts.join(" + ")
}

/// A bond that formed or broke between two judgements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BondChange {
    pub formed: bool,
    /// The ids of the two atoms.
    pub atoms: [String; 2],
}

/// What changed between two graphs over the same atoms: the bonds formed, then those broken.
pub fn bond_changes(atoms: &[Atom], before: &BondGraph, after: &BondGraph) -> Vec<BondChange> {
    let named =
        |(first, second): (usize, usize)| [atoms[first].id.clone(), atoms[second].id.clone()];

    let mut changes = Vec::new();
    for pair in after.pairs() {
        if !before.has(pair.0, pair.1) {
            changes.push(BondChange {
                formed: true,
                atoms: named(pair),
            });
        }
    }
    for pair in before.pairs() {
        if !after.has(pair.0, pair.1) {
            changes.push(BondChange {
                formed: false,
                atoms: named(pair),
            });
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::angstrom_to_bohr;

    #[test]
    fn a_formula_is_read_in_any_order_and_written_in_one() {
        assert_eq!(formula_in_hill_order("NH3").as_deref(), Some("H3N"));
        assert_eq!(formula_in_hill_order("H3N").as_deref(), Some("H3N"));
        assert_eq!(formula_in_hill_order("OH2").as_deref(), Some("H2O"));
        // With carbon: carbon, hydrogen, then the rest.
        assert_eq!(formula_in_hill_order("OHCH3").as_deref(), Some("CH4O"));
        assert_eq!(formula_in_hill_order("ClNa").as_deref(), Some("ClNa"));
        for not_a_formula in ["", "nh3", "Xx2", "H0", "N H3", "ammonia"] {
            assert_eq!(
                formula_in_hill_order(not_a_formula),
                None,
                "{not_a_formula}"
            );
        }
    }

    #[test]
    fn a_composition_says_how_many_fragments_of_each_formula() {
        let read = |written: &str| fragments_of_composition(written).unwrap();
        assert_eq!(read("NH3 + BH3"), read("BH3 + H3N"));
        assert_eq!(read("2 H2O"), read("H2O + OH2"));
        assert_ne!(read("2 H2O"), read("H2O"));
        assert!(read("").is_empty(), "a world without atoms");
        assert_eq!(fragments_of_composition("two H2O"), None);
        assert_eq!(fragments_of_composition("H2O +"), None);
    }

    fn atoms(symbols: &[&str]) -> Vec<Atom> {
        symbols
            .iter()
            .enumerate()
            .map(|(index, symbol)| Atom {
                id: format!("{symbol}{}", index + 1),
                element: Element::from_symbol(symbol).unwrap(),
                gone: false,
            })
            .collect()
    }

    /// Two atoms on the x axis, the given number of ångström apart.
    fn pair_apart(angstrom: f64) -> Vec<Vec3> {
        vec![[0.0, 0.0, 0.0], [angstrom_to_bohr(angstrom), 0.0, 0.0]]
    }

    #[test]
    fn judged_afresh_the_limit_lies_in_between() {
        // B–N: the radii sum to 1.55 Å, so a fresh judgement bonds below 1.3 × 1.55 = 2.015 Å.
        let boron_nitrogen = atoms(&["B", "N"]);
        let inside = BondGraph::judge(&boron_nitrogen, &pair_apart(2.0), None);
        assert!(inside.has(0, 1));
        let outside = BondGraph::judge(&boron_nitrogen, &pair_apart(2.1), None);
        assert!(!outside.has(0, 1));
    }

    #[test]
    fn hysteresis_keeps_a_stretched_bond_and_refuses_a_loose_pair() {
        // B–N forms below 1.2 × 1.55 = 1.86 Å and breaks above 1.45 × 1.55 = 2.2475 Å.
        let boron_nitrogen = atoms(&["B", "N"]);
        let bonded = BondGraph::judge(&boron_nitrogen, &pair_apart(1.66), None);
        assert!(bonded.has(0, 1));
        let unbonded = BondGraph::default();

        // At 2.0 Å a bond that was there stays, and a pair that was apart stays apart.
        let stretched = BondGraph::judge(&boron_nitrogen, &pair_apart(2.0), Some(&bonded));
        assert!(stretched.has(0, 1));
        let approaching = BondGraph::judge(&boron_nitrogen, &pair_apart(2.0), Some(&unbonded));
        assert!(!approaching.has(0, 1));

        // Beyond 2.2475 Å the bond breaks; under 1.86 Å the pair bonds.
        let broken = BondGraph::judge(&boron_nitrogen, &pair_apart(2.3), Some(&bonded));
        assert!(!broken.has(0, 1));
        let formed = BondGraph::judge(&boron_nitrogen, &pair_apart(1.8), Some(&unbonded));
        assert!(formed.has(0, 1));
    }

    #[test]
    fn fragments_are_numbered_by_their_first_atoms() {
        let mut graph = BondGraph::default();
        graph.insert(0, 2);
        graph.insert(3, 1);
        let five = atoms(&["H", "H", "H", "H", "H"]);
        let fragments = graph.fragments(&five);
        assert_eq!(fragments.list, vec![vec![0, 2], vec![1, 3], vec![4]]);
        assert_eq!(
            fragments.fragment_of,
            vec![Some(0), Some(1), Some(0), Some(1), Some(2)]
        );
    }

    #[test]
    fn an_atom_that_is_gone_has_no_bonds_and_is_in_no_fragment() {
        let mut water = atoms(&["O", "H", "H"]);
        let positions = vec![[0.0, 0.0, 0.0], [1.8, 0.0, 0.0], [-1.8, 0.0, 0.0]];
        let whole = BondGraph::judge(&water, &positions, None);
        assert!(whole.has(0, 1) && whole.has(0, 2));

        water[2].gone = true;
        let without_one = BondGraph::judge(&water, &positions, Some(&whole));
        assert!(without_one.has(0, 1) && !without_one.has(0, 2));
        assert_eq!(whole.among_present(&water), without_one);

        let fragments = without_one.fragments(&water);
        assert_eq!(fragments.list, vec![vec![0, 1]]);
        assert_eq!(fragments.fragment_of, vec![Some(0), Some(0), None]);
        assert_eq!(composition(&water, &fragments), "HO");
    }

    #[test]
    fn formulas_follow_hill_order() {
        let ammonia = atoms(&["N", "H", "H", "H"]);
        assert_eq!(formula(&ammonia, &[0, 1, 2, 3]), "H3N");
        let methanol = atoms(&["O", "H", "C", "H", "H", "H"]);
        assert_eq!(formula(&methanol, &[0, 1, 2, 3, 4, 5]), "CH4O");
        let borane = atoms(&["B", "H", "H", "H"]);
        assert_eq!(formula(&borane, &[0, 1, 2, 3]), "BH3");
    }

    #[test]
    fn composition_counts_equal_fragments() {
        let two_hydrogens = atoms(&["H", "H", "H", "H", "O"]);
        let mut graph = BondGraph::default();
        graph.insert(0, 1);
        graph.insert(2, 3);
        let fragments = graph.fragments(&two_hydrogens);
        assert_eq!(composition(&two_hydrogens, &fragments), "2 H2 + O");
    }

    #[test]
    fn changes_list_bonds_formed_then_broken() {
        let three = atoms(&["H", "H", "H"]);
        let mut before = BondGraph::default();
        before.insert(0, 1);
        let mut after = BondGraph::default();
        after.insert(1, 2);
        let changes = bond_changes(&three, &before, &after);
        assert_eq!(changes.len(), 2);
        assert!(changes[0].formed);
        assert_eq!(changes[0].atoms, ["H2".to_string(), "H3".to_string()]);
        assert!(!changes[1].formed);
        assert_eq!(changes[1].atoms, ["H1".to_string(), "H2".to_string()]);
    }
}

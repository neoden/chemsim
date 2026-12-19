//! Questions about the electrons that need the orbitals: the levels, what a level is made
//! of, the bond orders, the spin on the atoms, the dipole moment.
//!
//! All of them are read from one calculation of the whole world with its orbitals, which
//! the side calculator makes from scratch and keeps while it holds (see
//! [`crate::calculations`]). Asked one after another about a world that stands, they cost
//! that one calculation between them.
//!
//! The charges of the atoms are not read from it. The query `charges` has a calculation of
//! its own, without the orbitals, which comes to the same charges with other last digits.
//! If `charges` took whichever of the two was there, its answer would depend on what was
//! asked before; if it always took the one with the orbitals, it would cost twice as much.
//!
//! How a level is read (the shares of the atoms, the overlaps between them, the character)
//! is in [`crate::electrons`].

use std::sync::Arc;

use serde::Serialize;

use crate::calculations::SideCalculations;
use crate::calculator::Computed;
use crate::electrons::{Character, Electrons, Level, Shell};
use crate::error::{Error, Result};
use crate::quantity::{Dipole, Energy};
use crate::query::{centre_of_mass, compute_on_the_side, ByAtom};
use crate::shape::{Described, Field, Kind};
use crate::vector::{length, scale, subtract, Vec3};
use crate::world::World;

/// An atom with less of a level than this is not listed among the atoms of the level, nor
/// a shell of an atom among its shells.
const SHARE_WORTH_TELLING: f64 = 0.01;
/// Two atoms with a bond order below this are not listed among the bond orders.
const BOND_ORDER_WORTH_TELLING: f64 = 0.05;

const FROM_ONE_CALCULATION: &str =
    "from a calculation of the whole world with its orbitals, from scratch";

pub const LEVELS_RULE: &str = "from a calculation of the whole world with its orbitals, from \
     scratch. homo: the highest level with at least half an electron; lumo: the lowest with \
     room for at least half an electron more";

pub const BOND_ORDER_RULE: &str = "Mayer bond order, from a calculation of the whole world \
     with its orbitals, from scratch";

pub const BOND_ORDERS_RULE: &str = "Mayer bond orders, from a calculation of the whole world \
     with its orbitals, from scratch; pairs with an order below 0.05 are left out";

pub const SPINS_RULE: &str = "Mulliken spins, from a calculation of the whole world with its \
     orbitals, from scratch";

pub const DIPOLE_RULE: &str = "from a calculation of the whole world with its orbitals, from \
     scratch; about the centre of mass, which matters only when the world has a charge; it \
     points from the negative end to the positive";

/// The rule the answer of `orbital` rests on.
pub fn orbital_rule() -> String {
    format!(
        "Mulliken shares and overlaps, {FROM_ONE_CALCULATION}; atoms and shells with a share \
         below 0.01 and pairs with an overlap below 0.1 either way are left out. {}",
        Character::RULE
    )
}

/// Which level a question is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhichLevel {
    /// By its number, as `levels` numbers them: 1 is the lowest.
    Number(usize),
    /// The highest that holds an electron.
    Homo,
    /// The lowest that has room for one.
    Lumo,
}

/// How a level is written in the answer of `levels`.
pub const LEVEL: &[Field] = &[
    Field::required(
        "number",
        Kind::Count,
        "the number of the level: 1 is the lowest",
    ),
    Field::required("energy", <Energy>::KIND, "its energy"),
    Field::required(
        "electrons",
        Kind::Number,
        "the electrons in it, of both spins: 0 to 2",
    ),
    Field::required(
        "unpaired",
        Kind::Number,
        "how many more of them have spin up than spin down",
    ),
];

/// How the answer of `levels` is written.
pub const LEVELS: &[Field] = &[
    Field::required(
        "homo",
        Kind::OrNull(&Kind::Count),
        "the number of the highest level that holds at least half an electron: where the \
         world gives electrons from; null: it has no electrons",
    ),
    Field::required(
        "lumo",
        Kind::OrNull(&Kind::Count),
        "the number of the lowest level with room for at least half an electron more: where \
         the world takes electrons into; null: every level is full. A level with one \
         electron is both `homo` and `lumo`",
    ),
    Field::required(
        "gap",
        Kind::OrNull(&<Energy>::KIND),
        "the energy of `lumo` less that of `homo`; null: one of the two is not there",
    ),
    Field::required(
        "levels",
        Kind::List(&Kind::Object(LEVEL)),
        "every level, the lowest first",
    ),
];

const ATOM_IN_LEVEL: &[Field] = &[
    Field::required("atom", Kind::Text, "the id of the atom"),
    Field::required(
        "share",
        Kind::Number,
        "how much of the level is on the atom: the shares of all atoms add up to 1",
    ),
    Field::required(
        "shells",
        Kind::Map(&Kind::Number),
        "that share by the shells of the atom that have some of it: `2s`, `2p`",
    ),
];

const PAIR_IN_LEVEL: &[Field] = &[
    Field::required(
        "atoms",
        Kind::ListOf(&Kind::Text, 2),
        "the ids of the two atoms",
    ),
    Field::required(
        "overlap",
        Kind::Number,
        "what the two have in common in the level: above zero an electron of the level \
         holds them together, below zero it pushes them apart",
    ),
];

/// How the answer of `orbital` is written.
pub const ORBITAL: &[Field] = &[
    LEVEL[0],
    LEVEL[1],
    LEVEL[2],
    LEVEL[3],
    Field::required(
        "character",
        Kind::OneOf(Character::WORDS),
        "what the level does between atoms",
    ),
    Field::required(
        "on_atoms",
        Kind::List(&Kind::Object(ATOM_IN_LEVEL)),
        "the atoms the level is on, the one with the largest share first",
    ),
    Field::required(
        "between_atoms",
        Kind::List(&Kind::Object(PAIR_IN_LEVEL)),
        "the pairs of atoms the level holds together or pushes apart, the strongest first",
    ),
];

const BOND_ORDER_OF_PAIR: &[Field] = &[
    Field::required(
        "atoms",
        Kind::ListOf(&Kind::Text, 2),
        "the ids of the two atoms",
    ),
    Field::required("order", Kind::Number, "their bond order"),
];

/// How the answer of `bond_orders` is written.
pub const BOND_ORDERS: Kind = Kind::List(&Kind::Object(BOND_ORDER_OF_PAIR));

/// How the answer of `dipole` is written.
pub const DIPOLE: &[Field] = &[
    Field::required(
        "moment",
        <Dipole<Vec3>>::KIND,
        "the dipole moment: its three components",
    ),
    Field::required("size", <Dipole>::KIND, "how large it is"),
];

/// One level, as `levels` lists it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LevelFound {
    pub number: usize,
    pub energy: Energy,
    pub electrons: f64,
    pub unpaired: f64,
}

/// The levels of the world.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LevelsFound {
    pub homo: Option<usize>,
    pub lumo: Option<usize>,
    pub gap: Option<Energy>,
    pub levels: Vec<LevelFound>,
}

/// Shares by shell, in the order of the shells of the atom. Written as an object.
#[derive(Clone, Debug, PartialEq)]
pub struct ByShell(pub Vec<(String, f64)>);

impl Serialize for ByShell {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(shell, share)| (shell, share)))
    }
}

/// An atom a level is on.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AtomInLevel {
    pub atom: String,
    pub share: f64,
    pub shells: ByShell,
}

/// Two atoms a level holds together or pushes apart.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PairInLevel {
    pub atoms: [String; 2],
    pub overlap: f64,
}

/// What one level is made of.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OrbitalFound {
    pub number: usize,
    pub energy: Energy,
    pub electrons: f64,
    pub unpaired: f64,
    pub character: &'static str,
    pub on_atoms: Vec<AtomInLevel>,
    pub between_atoms: Vec<PairInLevel>,
}

/// The bond order of two atoms.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BondOrderOfPair {
    pub atoms: [String; 2],
    pub order: f64,
}

/// The dipole moment of the world.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DipoleFound {
    pub moment: Dipole<Vec3>,
    pub size: Dipole,
}

/// The calculation of the whole world with its orbitals.
struct OfTheWorld {
    computed: Arc<Computed>,
    /// The atoms of the world it has, in the order the calculator saw them.
    atoms: Vec<usize>,
}

impl OfTheWorld {
    fn electrons(&self) -> &Electrons {
        let electrons = self.computed.electrons.as_ref();
        electrons.expect("it was checked when the calculation was taken")
    }

    /// Where an atom of the world is among the atoms of the calculation.
    fn place_of(&self, atom: usize) -> usize {
        let place = self.atoms.iter().position(|&index| index == atom);
        place.expect("an atom that is in the world is in the calculation of the world")
    }
}

fn electrons_of_the_world(world: &World, side: &mut SideCalculations) -> Result<OfTheWorld> {
    let atoms = world.present_indices();
    if atoms.is_empty() {
        return Err(Error::selector(
            "the world has no atoms, and no electrons to ask about",
        ));
    }
    let with_orbitals = true;
    let computed = compute_on_the_side(
        world,
        side,
        &atoms,
        world.charge(),
        Some(world.unpaired()),
        with_orbitals,
    )?;
    if computed.electrons.is_none() {
        return Err(Error::selector(
            "the calculator of this world cannot tell the orbitals",
        ));
    }
    Ok(OfTheWorld { computed, atoms })
}

/// A level as `levels` lists it. `place`: where it is among the levels, from 0.
fn level_found(place: usize, level: &Level) -> LevelFound {
    LevelFound {
        number: place + 1,
        energy: Energy::hartree_as_electronvolts(level.energy),
        electrons: level.electrons,
        unpaired: level.unpaired(),
    }
}

/// The levels of the world, with the two between which it gives and takes electrons.
pub fn levels(world: &World, side: &mut SideCalculations) -> Result<LevelsFound> {
    let of_the_world = electrons_of_the_world(world, side)?;
    let electrons = of_the_world.electrons();
    let homo = electrons.highest_with_electrons();
    let lumo = electrons.lowest_with_room();
    let gap = match (homo, lumo) {
        (Some(homo), Some(lumo)) => {
            let apart = electrons.levels[lumo].energy - electrons.levels[homo].energy;
            Some(Energy::hartree_as_electronvolts(apart))
        }
        _ => None,
    };
    let mut listed = Vec::with_capacity(electrons.levels.len());
    for (place, level) in electrons.levels.iter().enumerate() {
        listed.push(level_found(place, level));
    }
    Ok(LevelsFound {
        homo: homo.map(|place| place + 1),
        lumo: lumo.map(|place| place + 1),
        gap,
        levels: listed,
    })
}

/// Where the level that is asked about is among the levels, from 0.
fn place_of_level(electrons: &Electrons, which: WhichLevel) -> Result<usize> {
    let level_count = electrons.levels.len();
    match which {
        WhichLevel::Number(number) => {
            if number == 0 || number > level_count {
                return Err(Error::selector(format!(
                    "there is no level {number}: the levels are numbered from 1 to {level_count}"
                )));
            }
            Ok(number - 1)
        }
        WhichLevel::Homo => electrons.highest_with_electrons().ok_or_else(|| {
            Error::selector("no level holds an electron: the world has no homo")
        }),
        WhichLevel::Lumo => electrons
            .lowest_with_room()
            .ok_or_else(|| Error::selector("every level is full: the world has no lumo")),
    }
}

/// The atoms a level is on, the one with the largest share first.
fn atoms_of_level(world: &World, of_the_world: &OfTheWorld, level: &Level) -> Vec<AtomInLevel> {
    let electrons = of_the_world.electrons();
    let shares = electrons.shares_of_functions(level);
    let mut on_atoms = Vec::new();
    for (place, &atom) in of_the_world.atoms.iter().enumerate() {
        let mut share_of_atom = 0.0;
        let mut by_shell: Vec<(Shell, f64)> = Vec::new();
        for (function, &share) in electrons.functions.iter().zip(&shares) {
            if function.atom != place {
                continue;
            }
            share_of_atom += share;
            let known = by_shell
                .iter_mut()
                .find(|(shell, _)| *shell == function.shell);
            match known {
                Some((_, share_of_shell)) => *share_of_shell += share,
                None => by_shell.push((function.shell, share)),
            }
        }
        if share_of_atom < SHARE_WORTH_TELLING {
            continue;
        }
        let mut shells = Vec::new();
        for (shell, share_of_shell) in by_shell {
            if share_of_shell < SHARE_WORTH_TELLING {
                continue;
            }
            shells.push((shell.name(), share_of_shell));
        }
        on_atoms.push(AtomInLevel {
            atom: world.atoms()[atom].id.clone(),
            share: share_of_atom,
            shells: ByShell(shells),
        });
    }
    // Atoms with equal shares stay in the order of the world.
    on_atoms.sort_by(|first, second| second.share.total_cmp(&first.share));
    on_atoms
}

/// The pairs of atoms a level holds together or pushes apart, the strongest first, and the
/// character that gives the level.
fn pairs_of_level(
    world: &World,
    of_the_world: &OfTheWorld,
    level: &Level,
) -> (Vec<PairInLevel>, Character) {
    let electrons = of_the_world.electrons();
    let between = electrons.overlap_between_atoms(level);
    let mut pairs = Vec::new();
    for (second_place, overlaps_of_second) in between.iter().enumerate() {
        for (first_place, &overlap) in overlaps_of_second[..second_place].iter().enumerate() {
            if overlap.abs() < Character::NOTICEABLE_OVERLAP {
                continue;
            }
            let first = of_the_world.atoms[first_place];
            let second = of_the_world.atoms[second_place];
            pairs.push(PairInLevel {
                atoms: [
                    world.atoms()[first].id.clone(),
                    world.atoms()[second].id.clone(),
                ],
                overlap,
            });
        }
    }
    pairs.sort_by(|first, second| second.overlap.abs().total_cmp(&first.overlap.abs()));
    (pairs, Character::of(&between))
}

/// What one level is made of.
pub fn orbital(
    world: &World,
    side: &mut SideCalculations,
    which: WhichLevel,
) -> Result<OrbitalFound> {
    let of_the_world = electrons_of_the_world(world, side)?;
    let electrons = of_the_world.electrons();
    let place = place_of_level(electrons, which)?;
    let level = &electrons.levels[place];
    let listed = level_found(place, level);
    let on_atoms = atoms_of_level(world, &of_the_world, level);
    let (between_atoms, character) = pairs_of_level(world, &of_the_world, level);
    Ok(OrbitalFound {
        number: listed.number,
        energy: listed.energy,
        electrons: listed.electrons,
        unpaired: listed.unpaired,
        character: character.in_words(),
        on_atoms,
        between_atoms,
    })
}

/// The bond order of two atoms of the world.
pub fn bond_order(
    world: &World,
    side: &mut SideCalculations,
    first: usize,
    second: usize,
) -> Result<f64> {
    if first == second {
        return Err(Error::selector(
            "a bond order is of two atoms, and the two selectors name the same one",
        ));
    }
    let of_the_world = electrons_of_the_world(world, side)?;
    let first_place = of_the_world.place_of(first);
    let second_place = of_the_world.place_of(second);
    Ok(of_the_world.electrons().bond_orders[first_place][second_place])
}

/// The bond orders of the pairs of atoms that share electrons: all of them, or those that
/// have one of the atoms `touching`. In the order of the atoms of the world.
pub fn bond_orders(
    world: &World,
    side: &mut SideCalculations,
    touching: Option<&[usize]>,
) -> Result<Vec<BondOrderOfPair>> {
    let of_the_world = electrons_of_the_world(world, side)?;
    let orders = &of_the_world.electrons().bond_orders;
    let mut found = Vec::new();
    for (first_place, &first) in of_the_world.atoms.iter().enumerate() {
        for (second_place, &second) in of_the_world.atoms.iter().enumerate() {
            if second_place <= first_place {
                continue;
            }
            let order = orders[first_place][second_place];
            if order < BOND_ORDER_WORTH_TELLING {
                continue;
            }
            let is_asked_about = match touching {
                Some(atoms) => atoms.contains(&first) || atoms.contains(&second),
                None => true,
            };
            if !is_asked_about {
                continue;
            }
            found.push(BondOrderOfPair {
                atoms: [
                    world.atoms()[first].id.clone(),
                    world.atoms()[second].id.clone(),
                ],
                order,
            });
        }
    }
    Ok(found)
}

/// The spin on the chosen atoms, by atom id.
pub fn spins(
    world: &World,
    side: &mut SideCalculations,
    chosen: &[usize],
) -> Result<ByAtom<f64>> {
    let of_the_world = electrons_of_the_world(world, side)?;
    let spins_of_atoms = of_the_world.electrons().spins_of_atoms();
    let mut spins = Vec::new();
    for (spin, &atom) in spins_of_atoms.iter().zip(&of_the_world.atoms) {
        if chosen.contains(&atom) {
            spins.push((world.atoms()[atom].id.clone(), *spin));
        }
    }
    Ok(ByAtom(spins))
}

/// The dipole moment of the world, about its centre of mass.
pub fn dipole(world: &World, side: &mut SideCalculations) -> Result<DipoleFound> {
    let of_the_world = electrons_of_the_world(world, side)?;
    let about_the_origin = of_the_world.electrons().dipole;
    // Moving the point a dipole is taken about by a shift changes it by the charge times
    // that shift: not at all for a world without a charge.
    let centre = centre_of_mass(world, &of_the_world.atoms, &world.masses()).position;
    let charge = world.charge() as f64;
    let moment = subtract(about_the_origin, scale(centre, charge));
    Ok(DipoleFound {
        moment: Dipole::atomic_as_debye(moment),
        size: Dipole::atomic_as_debye(length(moment)),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::calculator::{Calculator, Calculators, Failure, Request};
    use crate::electrons::Function;
    use crate::integrate::tests::Springs;
    use crate::query::{ask, Query, QUERIES};
    use crate::select::tests::ammonia_and_borane;
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Springs that tell orbitals, and count the calculations they are asked for.
    ///
    /// The orbitals are made up: every atom has one 1s function that overlaps no other, and
    /// each level is one of those functions alone, in the order of the atoms. The first
    /// half of the levels are full. The first two atoms have a bond order of 1.
    pub(crate) struct SpringsWithOrbitals {
        springs: Springs,
        asked: Arc<AtomicUsize>,
    }

    impl SpringsWithOrbitals {
        /// Springs that count for themselves.
        pub(crate) fn new() -> SpringsWithOrbitals {
            SpringsWithOrbitals {
                springs: Springs::new(),
                asked: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    fn made_up_electrons(atom_count: usize) -> Electrons {
        let shell = Shell {
            principal: 1,
            angular: 0,
        };
        let mut functions = Vec::new();
        let mut overlap = Vec::new();
        let mut levels = Vec::new();
        for atom in 0..atom_count {
            functions.push(Function { atom, shell });
            let mut alone = vec![0.0; atom_count];
            alone[atom] = 1.0;
            overlap.push(alone.clone());
            let is_full = atom < atom_count / 2;
            levels.push(Level {
                energy: -0.5 + 0.1 * atom as f64,
                electrons: if is_full { 2.0 } else { 0.0 },
                spin_up: if is_full { 1.0 } else { 0.0 },
                coefficients: alone,
            });
        }
        let mut bond_orders = vec![vec![0.0; atom_count]; atom_count];
        bond_orders[0][1] = 1.0;
        bond_orders[1][0] = 1.0;
        Electrons {
            functions,
            overlap,
            levels,
            bond_orders,
            dipole: [1.0, 0.0, 0.0],
        }
    }

    impl Calculator for SpringsWithOrbitals {
        fn compute(&mut self, request: &Request) -> std::result::Result<Computed, Failure> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            let mut computed = self.springs.compute(request)?;
            if request.orbitals {
                computed.electrons = Some(made_up_electrons(request.positions.len()));
            }
            Ok(computed)
        }
    }

    fn calculators_with_orbitals() -> (Calculators, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let for_the_calculators = Arc::clone(&asked);
        let calculators = Calculators::from_factory(move || {
            Box::new(SpringsWithOrbitals {
                springs: Springs::new(),
                asked: Arc::clone(&for_the_calculators),
            })
        });
        (calculators, asked)
    }

    fn questions() -> Vec<Value> {
        vec![
            json!({ "query": "levels" }),
            json!({ "query": "orbital", "level": 1 }),
            json!({ "query": "orbital", "level": "homo" }),
            json!({ "query": "orbital", "level": "lumo" }),
            json!({ "query": "bond_order", "between": ["N1", "H1"] }),
            json!({ "query": "bond_orders" }),
            json!({ "query": "bond_orders", "of": "B1" }),
            json!({ "query": "spins" }),
            json!({ "query": "spins", "of": { "fragment_of": "B1" } }),
            json!({ "query": "dipole" }),
        ]
    }

    #[test]
    fn the_questions_about_the_electrons_share_one_calculation() {
        let world = ammonia_and_borane();
        let (mut calculators, asked) = calculators_with_orbitals();
        for question in questions() {
            let query = Query::from_json(&question).unwrap();
            ask(&world, None, &mut calculators, &query).unwrap();
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1, "the world with its orbitals");

        // The charges have a calculation of their own, without the orbitals.
        let charges = Query::from_json(&json!({ "query": "charges" })).unwrap();
        ask(&world, None, &mut calculators, &charges).unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn every_answer_is_written_as_the_list_of_queries_says() {
        let world = ammonia_and_borane();
        let (mut calculators, _) = calculators_with_orbitals();
        for question in questions() {
            let query = Query::from_json(&question).unwrap();
            let answer = ask(&world, None, &mut calculators, &query).unwrap();
            let name = question["query"].as_str().unwrap();
            let kind = QUERIES.iter().find(|kind| kind.name == name).unwrap();
            let fits = crate::shape::fits(&answer.written(), &kind.answer_kind, name);
            assert_eq!(fits, Ok(()), "{question}: {}", answer.written());
            assert!(answer.rule.is_some(), "{question} says by what rule");
        }
    }

    #[test]
    fn the_levels_are_numbered_from_one_and_the_two_at_the_gap_are_named() {
        let world = ammonia_and_borane();
        let (mut calculators, _) = calculators_with_orbitals();
        let found = levels(&world, &mut calculators.side).unwrap();
        // Eight atoms, eight made-up levels, the lower four full.
        assert_eq!(found.levels.len(), 8);
        assert_eq!(found.levels[0].number, 1);
        assert_eq!(found.homo, Some(4));
        assert_eq!(found.lumo, Some(5));
        // A tenth of a hartree apart, in eV.
        let gap = found.gap.unwrap();
        assert_eq!(gap.unit, crate::quantity::EnergyUnit::ElectronVolt);
        assert!((gap.amount - 2.7211386).abs() < 1e-6, "{}", gap.amount);
    }

    #[test]
    fn a_level_is_told_by_the_ids_of_the_atoms_of_the_world() {
        let world = ammonia_and_borane();
        let (mut calculators, _) = calculators_with_orbitals();
        // The made-up level 5 is the function of the fifth atom alone, which is B1.
        let found = orbital(&world, &mut calculators.side, WhichLevel::Lumo).unwrap();
        assert_eq!(found.number, 5);
        assert_eq!(found.character, "nonbonding");
        assert_eq!(found.on_atoms.len(), 1, "atoms without a share are left out");
        assert_eq!(found.on_atoms[0].atom, "B1");
        assert_eq!(found.on_atoms[0].share, 1.0);
        assert_eq!(found.on_atoms[0].shells, ByShell(vec![("1s".into(), 1.0)]));
        assert!(found.between_atoms.is_empty());

        // An atom that left the world is not in the calculation: the atoms after it are
        // still told by their own ids.
        let mut without_a_hydrogen = world.clone();
        let hydrogen = without_a_hydrogen.index_of("H1").unwrap();
        without_a_hydrogen.atoms[hydrogen].gone = true;
        without_a_hydrogen.unpaired = 1;
        let found = orbital(
            &without_a_hydrogen,
            &mut calculators.side,
            WhichLevel::Number(4),
        );
        assert_eq!(found.unwrap().on_atoms[0].atom, "B1");
        let orders = bond_orders(&without_a_hydrogen, &mut calculators.side, None).unwrap();
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].atoms, ["N1".to_string(), "H2".to_string()]);
    }

    #[test]
    fn a_dipole_of_a_charged_world_is_taken_about_its_centre_of_mass() {
        let world = ammonia_and_borane();
        let (mut calculators, _) = calculators_with_orbitals();
        // The made-up dipole is one electron charge times one bohr along x, about the origin.
        let neutral = dipole(&world, &mut calculators.side).unwrap();
        assert_eq!(neutral.size.unit, crate::quantity::DipoleUnit::Debye);
        assert!((neutral.size.amount - 2.541746473).abs() < 1e-9);

        let mut charged = world.clone();
        charged.charge = 1;
        charged.unpaired = 1;
        let centre = centre_of_mass(&charged, &charged.present_indices(), &charged.masses());
        let about_the_centre = dipole(&charged, &mut calculators.side).unwrap();
        let in_atomic_units = about_the_centre
            .moment
            .in_unit(crate::quantity::DipoleUnit::ElectronBohr);
        assert!((in_atomic_units[0] - (1.0 - centre.position[0])).abs() < 1e-9);
        assert!((in_atomic_units[1] + centre.position[1]).abs() < 1e-9);
    }

    #[test]
    fn a_question_that_cannot_be_answered_is_refused_in_words() {
        let world = ammonia_and_borane();
        let (mut calculators, _) = calculators_with_orbitals();
        let refusal = |calculators: &mut Calculators, question: Value| {
            let query = Query::from_json(&question).unwrap();
            ask(&world, None, calculators, &query).unwrap_err().message
        };
        assert_eq!(
            refusal(&mut calculators, json!({ "query": "orbital", "level": 9 })),
            "there is no level 9: the levels are numbered from 1 to 8"
        );
        assert_eq!(
            refusal(&mut calculators, json!({ "query": "orbital", "level": 0 })),
            "there is no level 0: the levels are numbered from 1 to 8"
        );
        assert_eq!(
            refusal(
                &mut calculators,
                json!({ "query": "bond_order", "between": ["N1", "N1"] })
            ),
            "a bond order is of two atoms, and the two selectors name the same one"
        );
        // A level is named by its number or by one of two words.
        let misnamed = Query::from_json(&json!({ "query": "orbital", "level": "somo" }));
        assert!(misnamed.is_err());

        // Springs that tell no orbitals.
        let mut springs = Calculators::from_factory(|| Box::new(Springs::new()));
        assert_eq!(
            refusal(&mut springs, json!({ "query": "levels" })),
            "the calculator of this world cannot tell the orbitals"
        );
    }
}

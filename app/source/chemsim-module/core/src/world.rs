//! The world as the engine holds it.
//!
//! The world is the nuclei (their names, elements, positions and velocities), the charge and
//! the number of unpaired electrons of the whole, the time, and the model it is computed with.
//!
//! Next to that the world has **state the engine keeps**: what the positions and velocities
//! do not tell and what happens next depends on. That is the bond graph (whether a stretched
//! pair still counts as bonded depends on whether it was bonded a step ago) and how far the
//! thermostat's stream of random kicks has gone. It is saved with the world, in the `state`
//! of the `world` section ([`KeptState`]).
//!
//! Everything in the world is saved, and nothing in it can be computed from the rest. The
//! forces and the energy at the current positions can be, so they are not here: see
//! [`crate::integrate::Calculation`].
//!
//! The engine names the atoms it adds: the symbol of the element and a number no atom of that
//! element has had (`H7`). A fragment is a piece of history: the atoms
//! one `add` brought, under the name it gave them. It stays the same whatever reacts later.
//!
//! **An atom never disappears from the world.** One that is removed, or that flew away and
//! was left out, stays in the list as gone: it keeps its id, its element and the place it was
//! last at. It is no longer computed, bonded, asked about or drawn. So the number of an atom
//! in the list never changes, and an id, once given, always means the same atom.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::bonds::BondGraph;
use crate::error::{Error, Result};
use crate::model::Model;
use crate::quantity::{Duration, Length, Velocity};
use crate::shape::{Definition, Described, Field, Kind};
use crate::units::{electron_count, Element};
use crate::vector::Vec3;

#[derive(Clone, Debug, PartialEq)]
pub struct Atom {
    pub id: String,
    pub element: Element,
    /// The atom has left the world: it was removed, or flew away and was left out.
    pub gone: bool,
}

/// The atoms one `add` brought, under the name it gave them.
#[derive(Clone, Debug, PartialEq)]
pub struct Fragment {
    pub name: String,
    /// The ids of its atoms, those that have left the world included.
    pub atoms: Vec<String>,
}

/// A boundary between two steps: its number and the time of the world there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub step: u64,
    pub time_fs: f64,
}

const MOMENT_FIELDS: &[Field] = &[
    Field::required(
        "step",
        Kind::Count,
        "the number of the step the world stands at",
    ),
    Field::required(
        "time",
        <Duration>::KIND,
        "what the clock of the world shows there",
    ),
];

fn fields_of_a_moment() -> Kind {
    Kind::Object(MOMENT_FIELDS)
}

/// How a moment is written.
pub const MOMENT: Definition = Definition {
    name: "moment",
    about: "A boundary between two steps of the run: its number, and the time of the world \
            there.",
    kind: fields_of_a_moment,
};

impl Described for Moment {
    const KIND: Kind = Kind::Defined(&MOMENT);
}

impl Serialize for Moment {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        let time = Duration::femtoseconds(self.time_fs);
        serde_json::json!({ "step": self.step, "time": time }).serialize(serializer)
    }
}

#[derive(Clone, Debug)]
pub struct World {
    pub(crate) model: Model,
    pub(crate) time_fs: f64,
    pub(crate) step: u64,
    /// The charge of the whole world: electrons = valence electrons − charge.
    pub(crate) charge: i64,
    pub(crate) unpaired: i64,
    pub(crate) atoms: Vec<Atom>,
    /// Positions in bohr, one per atom.
    pub(crate) positions: Vec<Vec3>,
    /// Velocities in atomic units, one per atom.
    pub(crate) velocities: Vec<Vec3>,
    pub(crate) fragments: Vec<Fragment>,

    // State the engine keeps: saved with the world.
    /// The bond graph with the hysteresis it remembers. It is judged when the world is made
    /// and again whenever its atoms move, so a world always knows its bonds.
    pub(crate) bonds: BondGraph,
    /// How far the thermostat's stream of random kicks has gone. `None`: it has not begun,
    /// and begins from the seed of the model's thermostat.
    pub(crate) thermostat_stream: Option<u32>,
}

/// The `world` section of a scenario: a ready world.
///
/// The engine writes it in the units it computes in (bohr, atomic units of velocity), so
/// that a saved world loads to the bit. Positions and velocities are lists with one entry
/// for each atom, in the order of `atoms`; the unit is said once for the whole list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldSection {
    pub time: Duration,
    /// The number of the step the world stands at. A world written by hand may leave it out
    /// and starts at 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub step: u64,
    pub charge: i64,
    pub unpaired: i64,
    pub atoms: Vec<WorldSectionAtom>,
    pub positions: Length<Vec<Vec3>>,
    pub velocities: Velocity<Vec<Vec3>>,
    #[serde(default)]
    pub fragments: Vec<WorldSectionFragment>,
    /// State of the engine's own that belongs to the world. A world written by hand has
    /// none, and the engine then reads the world afresh.
    #[serde(default, skip_serializing_if = "KeptState::is_empty")]
    pub state: KeptState,
}

/// State the engine keeps for a world besides its atoms: what the positions and velocities
/// do not tell, and what happens next depends on.
///
/// Each part is optional. A part that is not written means "nothing is kept", and the engine
/// judges that matter afresh from the world as it is.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptState {
    /// The pairs of atoms that count as bonded, by their ids.
    ///
    /// A bond forms below one distance and breaks above a larger one, so that it does not
    /// flicker while it vibrates. Between the two, whether a pair is bonded is a matter of
    /// what it was before, which is what this list keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bonds: Option<Vec<[String; 2]>>,
    /// How far the thermostat's stream of random kicks has gone: the state of the generator.
    /// Not written: the stream begins from the seed of the model's thermostat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermostat_rng: Option<u32>,
}

impl KeptState {
    fn is_empty(&self) -> bool {
        self.bonds.is_none() && self.thermostat_rng.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldSectionAtom {
    pub id: String,
    pub element: Element,
    /// The atom has left the world. Its position and velocity are those it left with.
    #[serde(default, skip_serializing_if = "is_false")]
    pub gone: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldSectionFragment {
    pub name: String,
    pub atoms: Vec<String>,
}

impl World {
    pub fn empty(model: Model) -> World {
        World {
            model,
            time_fs: 0.0,
            step: 0,
            charge: 0,
            unpaired: 0,
            atoms: Vec::new(),
            positions: Vec::new(),
            velocities: Vec::new(),
            fragments: Vec::new(),
            bonds: BondGraph::judge(&[], &[], None),
            thermostat_stream: None,
        }
    }

    /// A world from the `world` section of a scenario.
    pub fn from_section(section: &WorldSection, model: Model) -> Result<World> {
        let mut world = World::empty(model);
        if !section.time.amount.is_finite() {
            return Err(Error::scenario("world.time must be a number"));
        }
        let atom_count = section.atoms.len();
        if section.positions.amount.len() != atom_count
            || section.velocities.amount.len() != atom_count
        {
            return Err(Error::scenario(format!(
                "world: positions and velocities have one entry for each of the {atom_count} atoms"
            )));
        }
        world.time_fs = section.time.in_femtoseconds();
        world.positions = section.positions.in_bohr();
        world.velocities = section.velocities.in_atomic_units();
        world.step = section.step;
        world.thermostat_stream = section.state.thermostat_rng;
        world.charge = section.charge;
        world.unpaired = section.unpaired;

        for atom in &section.atoms {
            let id_is_new = world.name_like(&atom.id).is_none();
            if !is_valid_name(&atom.id) || !id_is_new {
                return Err(Error::scenario(format!(
                    "world: atom id {:?} is not valid or not unique",
                    atom.id
                )));
            }
            world.atoms.push(Atom {
                id: atom.id.clone(),
                element: atom.element,
                gone: atom.gone,
            });
        }

        for fragment in &section.fragments {
            for id in &fragment.atoms {
                if world.index_of(id).is_none() {
                    return Err(Error::scenario(format!(
                        "world: fragment {} names atom {id}, which is not there",
                        fragment.name
                    )));
                }
            }
            world.fragments.push(Fragment {
                name: fragment.name.clone(),
                atoms: fragment.atoms.clone(),
            });
        }

        check_names(&world.atoms, &world.fragments)?;
        check_spin(
            &world.present_elements(),
            world.charge,
            world.unpaired,
            "the world",
        )?;
        // A saved world remembers its bonds. One written by hand has them judged afresh.
        world.bonds = match &section.state.bonds {
            Some(pairs) => world.remembered_bonds_from(pairs)?,
            None => BondGraph::judge(&world.atoms, &world.positions, None),
        };
        Ok(world)
    }

    /// The bond graph a saved world remembers, from the pairs of ids it is written as.
    fn remembered_bonds_from(&self, pairs: &[[String; 2]]) -> Result<BondGraph> {
        let mut bonds = BondGraph::default();
        for [first, second] in pairs {
            let refuse = |message: &str| {
                Error::scenario(format!(
                    "world.state.bonds: the bond {first}-{second}: {message}"
                ))
            };
            let number_of = |id: &str| match self.index_of(id) {
                Some(index) if self.is_present(index) => Ok(index),
                Some(_) => Err(refuse(&format!("atom {id} has left the world"))),
                None => Err(refuse(&format!("there is no atom {id}"))),
            };
            let (first_atom, second_atom) = (number_of(first)?, number_of(second)?);
            if first_atom == second_atom {
                return Err(refuse("an atom is not bonded to itself"));
            }
            bonds.insert(first_atom, second_atom);
        }
        Ok(bonds)
    }

    /// The state the engine keeps for this world, as it is saved.
    fn kept_state(&self) -> KeptState {
        let bonds: Vec<[String; 2]> = self
            .bonds
            .pairs()
            .map(|(first, second)| [self.atoms[first].id.clone(), self.atoms[second].id.clone()])
            .collect();
        KeptState {
            bonds: Some(bonds),
            thermostat_rng: self.thermostat_stream,
        }
    }

    /// The `world` section of a scenario, in the units the engine computes in. JSON numbers
    /// keep doubles exactly, so it loads back to the bit.
    pub fn to_section(&self) -> WorldSection {
        let atoms = self
            .atoms
            .iter()
            .map(|atom| WorldSectionAtom {
                id: atom.id.clone(),
                element: atom.element,
                gone: atom.gone,
            })
            .collect();
        let fragments = self
            .fragments
            .iter()
            .map(|fragment| WorldSectionFragment {
                name: fragment.name.clone(),
                atoms: fragment.atoms.clone(),
            })
            .collect();
        WorldSection {
            time: Duration::femtoseconds(self.time_fs),
            step: self.step,
            charge: self.charge,
            unpaired: self.unpaired,
            atoms,
            positions: Length::bohr(self.positions.clone()),
            velocities: Velocity::atomic(self.velocities.clone()),
            fragments,
            state: self.kept_state(),
        }
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn time_fs(&self) -> f64 {
        self.time_fs
    }

    /// The charge of the whole world.
    pub fn charge(&self) -> i64 {
        self.charge
    }

    pub fn unpaired(&self) -> i64 {
        self.unpaired
    }

    pub fn atoms(&self) -> &[Atom] {
        &self.atoms
    }

    /// The positions of the atoms in bohr.
    pub fn positions(&self) -> &[Vec3] {
        &self.positions
    }

    /// The velocities of the atoms in atomic units.
    pub fn velocities(&self) -> &[Vec3] {
        &self.velocities
    }

    pub fn fragments(&self) -> &[Fragment] {
        &self.fragments
    }

    /// The ids of the atoms that are in the world, in its order.
    pub fn ids(&self) -> Vec<String> {
        self.ids_of(&self.present_indices())
    }

    /// The boundary the world stands at.
    pub fn moment(&self) -> Moment {
        Moment {
            step: self.step,
            time_fs: self.time_fs,
        }
    }

    /// How many atoms the world has ever had: those that are gone are counted too. The numbers
    /// of atoms run from 0 to this.
    pub fn atom_count(&self) -> usize {
        self.atoms.len()
    }

    /// How many atoms are in the world now.
    pub fn present_count(&self) -> usize {
        self.atoms.iter().filter(|atom| !atom.gone).count()
    }

    pub fn is_present(&self, index: usize) -> bool {
        !self.atoms[index].gone
    }

    /// The numbers of the atoms that are in the world now, in order.
    pub fn present_indices(&self) -> Vec<usize> {
        (0..self.atoms.len())
            .filter(|&index| self.is_present(index))
            .collect()
    }

    /// The elements of the atoms that are in the world now.
    pub fn present_elements(&self) -> Vec<Element> {
        self.atoms
            .iter()
            .filter(|atom| !atom.gone)
            .map(|atom| atom.element)
            .collect()
    }

    /// The masses of the atoms in atomic units, one for every atom the world has had.
    pub fn masses(&self) -> Vec<f64> {
        self.atoms.iter().map(|atom| atom.element.mass()).collect()
    }

    /// The atom id or fragment name the world has that is this name, or differs from it only
    /// by the case of its letters. No two names of a world may be that alike: `H2` an atom
    /// and `h2` a molecule would be one slip of a finger apart.
    pub fn name_like(&self, name: &str) -> Option<&str> {
        let atom_ids = self.atoms.iter().map(|atom| atom.id.as_str());
        let fragment_names = self.fragments.iter().map(|fragment| fragment.name.as_str());
        atom_ids
            .chain(fragment_names)
            .find(|known| known.eq_ignore_ascii_case(name))
    }

    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.atoms.iter().position(|atom| atom.id == id)
    }

    /// The numbers of the atoms with these ids, in the order given. All of them must be in
    /// the world now.
    pub fn indices_of(&self, ids: &[String]) -> Result<Vec<usize>> {
        ids.iter()
            .map(|id| match self.index_of(id) {
                Some(index) if self.is_present(index) => Ok(index),
                Some(_) => {
                    let has_left = Error::action(format!("atom {id} has left the world"));
                    Err(has_left.not_now())
                }
                None => Err(Error::action(format!("no atom {id}"))),
            })
            .collect()
    }

    pub fn ids_of(&self, indices: &[usize]) -> Vec<String> {
        indices
            .iter()
            .map(|&index| self.atoms[index].id.clone())
            .collect()
    }

    /// The atoms that are in the world now and not among `indices`.
    pub fn indices_other_than(&self, indices: &[usize]) -> Vec<usize> {
        self.present_indices()
            .into_iter()
            .filter(|index| !indices.contains(index))
            .collect()
    }

    /// Judges the bonds again after an action moved atoms, brought new ones (`newcomers`) or
    /// took some out. What the world remembers of its bonds still counts.
    pub(crate) fn judge_bonds_again(&mut self, newcomers: &[usize]) {
        self.bonds = self
            .bonds
            .judge_again(&self.atoms, &self.positions, newcomers);
    }

    /// The bonds of the world: which pairs of atoms count as bonded now.
    pub fn bonds(&self) -> &BondGraph {
        &self.bonds
    }

    /// Judges the bonds from the positions alone, forgetting what was remembered. For tests
    /// that move atoms by hand.
    #[cfg(test)]
    pub(crate) fn judge_bonds_afresh(&mut self) {
        self.bonds = BondGraph::judge(&self.atoms, &self.positions, None);
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// Whether a text may name an atom or a fragment: a letter, then letters, digits and `_#+-`.
pub fn is_valid_name(text: &str) -> bool {
    let mut characters = text.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    if !first.is_ascii_alphabetic() {
        return false;
    }
    characters.all(|c| c.is_ascii_alphanumeric() || "_#+-".contains(c))
}

/// Refuses a charge and a number of unpaired electrons that the atoms cannot have.
pub fn check_spin(elements: &[Element], charge: i64, unpaired: i64, what: &str) -> Result<()> {
    if unpaired < 0 {
        return Err(Error::scenario(format!(
            "{what}: unpaired must be a whole number >= 0, not {unpaired}"
        )));
    }
    if elements.is_empty() {
        return Ok(());
    }
    let electrons = electron_count(elements, charge);
    if electrons < 0 {
        return Err(Error::scenario(format!(
            "{what}: charge {charge} leaves {electrons} electrons"
        )));
    }
    let paired_electrons = electrons - unpaired;
    if unpaired > electrons || paired_electrons % 2 != 0 {
        return Err(Error::scenario(format!(
            "{what}: {electrons} electrons cannot have {unpaired} unpaired (charge {charge})"
        )));
    }
    Ok(())
}

/// Fragment names and atom ids share one space of names, because selectors take either. No
/// two names in it may be the same, or differ only by the case of their letters.
pub fn check_names(atoms: &[Atom], fragments: &[Fragment]) -> Result<()> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for atom in atoms {
        if !seen.insert(atom.id.to_ascii_lowercase()) {
            return Err(Error::scenario(format!(
                "atom id {} is the same as another, or differs from it only by case",
                atom.id
            )));
        }
    }
    for fragment in fragments {
        let name = fragment.name.as_str();
        let like_an_atom = atoms.iter().find(|atom| atom.id.eq_ignore_ascii_case(name));
        if let Some(atom) = like_an_atom {
            return Err(Error::scenario(format!(
                "fragment name {name} is the same as the atom id {}, or differs from it only \
                 by case",
                atom.id
            )));
        }
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(Error::scenario(format!(
                "two fragments are called {name}, or differ only by case"
            )));
        }
        if !is_valid_name(name) {
            return Err(Error::scenario(format!(
                "fragment name {name:?} is not valid"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::tests::example_model_json;
    use serde_json::json;

    pub(crate) fn example_model() -> Model {
        Model::from_json(&example_model_json()).unwrap()
    }

    pub(crate) fn element(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    /// A neutral world at rest at time 0, as it is written: its atoms as (id, element,
    /// position), with the unit of the positions.
    pub(crate) fn section_at_rest(unit: &str, atoms: &[(&str, &str, Vec3)]) -> serde_json::Value {
        let listed: Vec<serde_json::Value> = atoms
            .iter()
            .map(|(id, element, _)| json!({ "id": id, "element": element }))
            .collect();
        let positions: Vec<Vec3> = atoms.iter().map(|(_, _, position)| *position).collect();
        json!({
            "time": { "unit": "fs", "amount": 0.0 },
            "charge": 0,
            "unpaired": 0,
            "atoms": listed,
            "positions": { "unit": unit, "amount": positions },
            "velocities": { "unit": "au", "amount": vec![[0.0; 3]; atoms.len()] }
        })
    }

    /// Water, roughly at its geometry, at rest. Positions in bohr.
    pub(crate) fn water_section() -> WorldSection {
        let mut written = section_at_rest(
            "bohr",
            &[
                ("O1", "O", [0.0, 0.0, 0.0]),
                ("H1", "H", [1.43, 1.11, 0.0]),
                ("H2", "H", [-1.43, 1.11, 0.0]),
            ],
        );
        written["fragments"] = json!([{ "name": "h2o", "atoms": ["O1", "H1", "H2"] }]);
        serde_json::from_value(written).unwrap()
    }

    pub(crate) fn water() -> World {
        World::from_section(&water_section(), example_model()).unwrap()
    }

    #[test]
    fn a_world_goes_to_its_section_and_back_unchanged() {
        let world = water();
        let section = world.to_section();
        // The world is written with the bonds it judged when it was made.
        let mut with_its_bonds = water_section();
        with_its_bonds.state.bonds = Some(vec![
            ["O1".to_string(), "H1".to_string()],
            ["O1".to_string(), "H2".to_string()],
        ]);
        assert_eq!(section, with_its_bonds);
        let text = serde_json::to_string(&section).unwrap();
        let again: WorldSection = serde_json::from_str(&text).unwrap();
        assert_eq!(again, section);
    }

    #[test]
    fn an_atom_that_is_gone_is_written_as_gone_and_not_counted() {
        let mut section = water_section();
        section.atoms[2].gone = true;
        section.unpaired = 1;
        let world = World::from_section(&section, example_model()).unwrap();
        assert_eq!(world.present_indices(), [0, 1]);
        assert_eq!(world.ids(), ["O1", "H1"]);
        assert_eq!(world.atom_count(), 3);

        let written = serde_json::to_value(world.to_section()).unwrap();
        assert_eq!(written["atoms"][2]["gone"], serde_json::json!(true));
        assert!(
            written["atoms"][0].get("gone").is_none(),
            "only where it is true"
        );
        let mut again: WorldSection = serde_json::from_value(written).unwrap();
        assert_eq!(
            again.state.bonds,
            Some(vec![["O1".to_string(), "H1".to_string()]]),
            "the atom that is gone has no bonds"
        );
        again.state = KeptState::default();
        assert_eq!(again, section);
    }

    /// Two hydrogen atoms 1.114 Å apart: too far to be judged bonded afresh (the limit is
    /// 1.05 Å), near enough to stay bonded if they were (up to 1.25 Å).
    fn stretched_hydrogen(state: serde_json::Value) -> Result<World> {
        let mut written = section_at_rest(
            "A",
            &[("H1", "H", [0.0, 0.0, 0.0]), ("H2", "H", [1.114, 0.0, 0.0])],
        );
        written["state"] = state;
        let section: WorldSection =
            serde_json::from_value(written).map_err(|error| Error::scenario(error.to_string()))?;
        World::from_section(&section, example_model())
    }

    #[test]
    fn a_remembered_bond_is_loaded_and_saved_with_the_world() {
        let afresh = stretched_hydrogen(json!({})).unwrap();
        assert!(!afresh.bonds().has(0, 1), "judged afresh, it is no bond");

        let remembered = stretched_hydrogen(json!({ "bonds": [["H1", "H2"]] })).unwrap();
        assert!(remembered.bonds().has(0, 1), "remembered, it still is one");

        let written = serde_json::to_value(remembered.to_section()).unwrap();
        assert_eq!(written["state"], json!({ "bonds": [["H1", "H2"]] }));
    }

    #[test]
    fn a_world_always_writes_the_bonds_it_knows() {
        let world = water();
        let written = serde_json::to_value(world.to_section()).unwrap();
        assert_eq!(
            written["state"]["bonds"],
            json!([["O1", "H1"], ["O1", "H2"]])
        );

        let none_bonded = stretched_hydrogen(json!({ "bonds": [] })).unwrap();
        let written = serde_json::to_value(none_bonded.to_section()).unwrap();
        assert_eq!(
            written["state"],
            json!({ "bonds": [] }),
            "no bonds is not nothing kept"
        );
    }

    #[test]
    fn a_remembered_bond_must_be_between_atoms_of_the_world() {
        let refusal = |state| stretched_hydrogen(state).unwrap_err().message;
        assert!(refusal(json!({ "bonds": [["H1", "H9"]] })).contains("there is no atom H9"));
        assert!(refusal(json!({ "bonds": [["H1", "H1"]] })).contains("not bonded to itself"));
        assert!(refusal(json!({ "bonds": [["H1"]] })).contains("length 2"));
        assert!(refusal(json!({ "orbitals": [] })).contains("orbitals"));
    }

    #[test]
    fn an_atom_id_given_twice_is_refused() {
        let mut section = water_section();
        section.atoms[2].id = "H1".into();
        section.fragments.clear();
        assert!(World::from_section(&section, example_model()).is_err());
    }

    #[test]
    fn a_fragment_cannot_take_the_name_of_an_atom() {
        let mut section = water_section();
        section.fragments[0].name = "O1".into();
        let error = World::from_section(&section, example_model()).unwrap_err();
        assert!(
            error.message.contains("is the same as the atom id O1"),
            "{}",
            error.message
        );
    }

    #[test]
    fn the_spin_must_fit_the_electrons() {
        let water = [element("O"), element("H"), element("H")];
        assert!(check_spin(&water, 0, 0, "water").is_ok());
        assert!(check_spin(&water, 0, 2, "water").is_ok());
        let error = check_spin(&water, 0, 1, "water").unwrap_err();
        assert!(
            error.message.contains("cannot have 1 unpaired"),
            "{}",
            error.message
        );
        assert!(check_spin(&water, 1, 1, "the cation").is_ok());
        assert!(check_spin(&water, 9, 0, "stripped").is_err());
    }

    #[test]
    fn names_start_with_a_letter() {
        assert!(is_valid_name("N1"));
        assert!(is_valid_name("nh3#2"));
        assert!(!is_valid_name("1N"));
        assert!(!is_valid_name("nh3.h"));
        assert!(!is_valid_name(""));
        assert!(
            is_valid_name("all"),
            "no word is kept back: selectors are not texts"
        );
    }
}

//! Selectors: how to point at atoms without knowing their numbers.
//!
//! A selector is a question to the world as it is now, and it leans on the engine's reading
//! of the world (its bonds and pieces). It is the language of scenarios and of live commands;
//! the journal keeps actions resolved to explicit atoms.
//!
//! A selector is written as a text, or as a list of texts (the union):
//!
//! | Text | Atoms |
//! |---|---|
//! | `N1` | an atom by its id |
//! | `nh3`, `from nh3` | the atoms a fragment brought (history: true after any reaction) |
//! | `N from nh3` | those of one element |
//! | `bonded to N1` | the atoms bonded to it now; `H bonded to N1`: of one element |
//! | `nearest H to B1` | the nearest atom of that element (or `atom`) to a set, outside it |
//! | `piece of N1` | the molecule the atom is in now |
//! | `all` | every atom |
//!
//! A **point** is a selector (the centroid of its atoms), `mid N1 B1` (the middle between
//! two), or a position, `{ "unit": "A", "amount": [x, y, z] }`.
//!
//! An **axis** is `nh3.lp` (the lone pair: away from the bonds of the most bonded atom of the
//! fragment), `bh3.normal` (the normal of a planar fragment, either sign), or
//! `{ "from": point, "to": point }`.
//!
//! The text is read once, into the types below. A text that is none of the forms is refused
//! when it is read, before anything is done with it. Whether a name is an atom or a fragment
//! can only be told against a world, so that is left for when the selector is used.

use std::fmt;

use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::bonds::{BondGraph, Pieces};
use crate::error::{as_the_world_is, Error, Result};
use crate::quantity::Length;
use crate::units::{bohr_to_angstrom, Element};
use crate::vector::{
    add, centroid, distance, dot, length, scale, subtract, symmetric_eigenpairs, unit, Vec3, ZERO,
};
use crate::world::{is_valid_name, World};

/// Atoms, named by what they are or by where they are.
#[derive(Clone, Debug, PartialEq)]
pub enum Selector {
    /// Every atom.
    All,
    /// An atom by its id, or the atoms of a fragment by its name.
    Named(String),
    /// The atoms a fragment brought, perhaps only those of one element.
    FromFragment {
        fragment: String,
        element: ElementFilter,
    },
    /// The atoms bonded to those of `base` and not among them.
    BondedTo {
        base: Box<Selector>,
        element: ElementFilter,
    },
    /// The one atom nearest to the centroid of `base` and not among its atoms.
    NearestTo {
        base: Box<Selector>,
        element: ElementFilter,
    },
    /// The whole molecules the atoms are in now.
    PieceOf(Box<Selector>),
    /// The atoms of any of these.
    Union(Vec<Selector>),
}

impl Selector {
    /// The names of atoms and fragments the selector refers to, added to `names`.
    pub fn collect_names<'a>(&'a self, names: &mut Vec<&'a str>) {
        match self {
            Selector::All => {}
            Selector::Named(name) => names.push(name),
            Selector::FromFragment { fragment, .. } => names.push(fragment),
            Selector::BondedTo { base, .. } | Selector::NearestTo { base, .. } => {
                base.collect_names(names);
            }
            Selector::PieceOf(inner) => inner.collect_names(names),
            Selector::Union(items) => {
                for item in items {
                    item.collect_names(names);
                }
            }
        }
    }
}

impl PointSpec {
    /// The names the point refers to, added to `names`.
    pub fn collect_names<'a>(&'a self, names: &mut Vec<&'a str>) {
        match self {
            PointSpec::Position(_) => {}
            PointSpec::Centroid(selector) => selector.collect_names(names),
            PointSpec::Middle(first, second) => {
                first.collect_names(names);
                second.collect_names(names);
            }
        }
    }
}

impl AxisSpec {
    /// The names the axis refers to, added to `names`.
    pub fn collect_names<'a>(&'a self, names: &mut Vec<&'a str>) {
        match self {
            AxisSpec::LonePair { fragment } | AxisSpec::Normal { fragment } => {
                names.push(fragment);
            }
            AxisSpec::Between { from, to } => {
                from.collect_names(names);
                to.collect_names(names);
            }
        }
    }
}

/// Which atoms a form like `H bonded to N1` keeps: those of one element, or all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementFilter {
    AnyAtom,
    Only(Element),
}

impl ElementFilter {
    fn keeps(self, world: &World, index: usize) -> bool {
        match self {
            ElementFilter::AnyAtom => true,
            ElementFilter::Only(element) => world.atoms[index].element == element,
        }
    }

    /// The filter as it is written in front of `bonded to` or after `nearest`.
    fn word(self) -> &'static str {
        match self {
            ElementFilter::AnyAtom => "atom",
            ElementFilter::Only(element) => element.symbol(),
        }
    }

    /// Reads `H`, `Cl` or `atom`. `None`: the word is neither.
    fn from_word(word: &str) -> Option<ElementFilter> {
        if word == "atom" {
            return Some(ElementFilter::AnyAtom);
        }
        Element::from_symbol(word).map(ElementFilter::Only)
    }
}

impl Selector {
    /// Reads a selector from its text.
    pub fn parse(text: &str) -> Result<Selector> {
        let text = text.trim();
        if text.is_empty() {
            return Err(Error::selector("a selector is not an empty text"));
        }
        if text == "all" {
            return Ok(Selector::All);
        }
        if let Some(inner) = text.strip_prefix("piece of ") {
            return Ok(Selector::PieceOf(Box::new(Selector::parse(inner)?)));
        }
        if let Some(base) = text.strip_prefix("bonded to ") {
            return Ok(Selector::BondedTo {
                base: Box::new(Selector::parse(base)?),
                element: ElementFilter::AnyAtom,
            });
        }
        if let Some(fragment) = text.strip_prefix("from ") {
            return Ok(Selector::FromFragment {
                fragment: valid_name(fragment, text)?,
                element: ElementFilter::AnyAtom,
            });
        }
        if let Some(rest) = text.strip_prefix("nearest ") {
            return Selector::parse_nearest(rest, text);
        }

        // "H bonded to N1" and "H from nh3": a word that filters, then the form.
        if let Some((word, rest)) = text.split_once(' ') {
            let filter = ElementFilter::from_word(word);
            if let (Some(element), Some(base)) = (filter, rest.strip_prefix("bonded to ")) {
                return Ok(Selector::BondedTo {
                    base: Box::new(Selector::parse(base)?),
                    element,
                });
            }
            if let (Some(element @ ElementFilter::Only(_)), Some(fragment)) =
                (filter, rest.strip_prefix("from "))
            {
                return Ok(Selector::FromFragment {
                    fragment: valid_name(fragment, text)?,
                    element,
                });
            }
        }
        Ok(Selector::Named(valid_name(text, text)?))
    }

    /// Reads what follows `nearest `: `H to B1` or `atom to B1`.
    fn parse_nearest(rest: &str, whole: &str) -> Result<Selector> {
        let wrong_form = || {
            Error::selector(format!(
                "\"{whole}\": nearest is written \"nearest H to B1\" or \"nearest atom to B1\""
            ))
        };
        let (word, after_word) = rest.split_once(' ').ok_or_else(wrong_form)?;
        let element = ElementFilter::from_word(word).ok_or_else(wrong_form)?;
        let base = after_word.strip_prefix("to ").ok_or_else(wrong_form)?;
        Ok(Selector::NearestTo {
            base: Box::new(Selector::parse(base)?),
            element,
        })
    }

    pub fn from_json(value: &Value) -> Result<Selector> {
        match value {
            Value::String(text) => Selector::parse(text),
            Value::Array(items) => {
                let mut parts = Vec::new();
                for item in items {
                    let text = item
                        .as_str()
                        .ok_or_else(|| Error::selector(format!("not a selector: {value}")))?;
                    parts.push(Selector::parse(text)?);
                }
                Ok(Selector::Union(parts))
            }
            _ => Err(Error::selector(format!("not a selector: {value}"))),
        }
    }

    /// The selector as it is written, in quotes, for messages.
    pub fn describe(&self) -> String {
        match self {
            Selector::Union(_) => self.to_string(),
            single => format!("\"{single}\""),
        }
    }
}

/// A name of an atom or a fragment, or a refusal that quotes the whole selector.
fn valid_name(name: &str, whole_selector: &str) -> Result<String> {
    if is_valid_name(name) {
        Ok(name.to_string())
    } else {
        Err(Error::selector(format!(
            "unknown selector \"{whole_selector}\": not a name of an atom or a fragment, nor \
             one of the forms (all, from X, H from X, bonded to X, H bonded to X, nearest H to \
             X, piece of X)"
        )))
    }
}

impl fmt::Display for Selector {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Selector::All => write!(formatter, "all"),
            Selector::Named(name) => write!(formatter, "{name}"),
            Selector::FromFragment { fragment, element } => match element {
                ElementFilter::AnyAtom => write!(formatter, "from {fragment}"),
                ElementFilter::Only(only) => write!(formatter, "{} from {fragment}", only.symbol()),
            },
            Selector::BondedTo { base, element } => match element {
                ElementFilter::AnyAtom => write!(formatter, "bonded to {base}"),
                ElementFilter::Only(only) => {
                    write!(formatter, "{} bonded to {base}", only.symbol())
                }
            },
            Selector::NearestTo { base, element } => {
                write!(formatter, "nearest {} to {base}", element.word())
            }
            Selector::PieceOf(inner) => write!(formatter, "piece of {inner}"),
            Selector::Union(parts) => {
                let texts: Vec<String> = parts.iter().map(|part| format!("\"{part}\"")).collect();
                write!(formatter, "[{}]", texts.join(", "))
            }
        }
    }
}

/// A place in the world.
#[derive(Clone, Debug, PartialEq)]
pub enum PointSpec {
    /// A position: `{ "unit": "A", "amount": [x, y, z] }`.
    Position(Length<Vec3>),
    /// The centroid of the atoms of a selector.
    Centroid(Selector),
    /// The middle between the centroids of two selectors: `mid N1 B1`.
    Middle(Selector, Selector),
}

impl PointSpec {
    pub fn from_json(value: &Value) -> Result<PointSpec> {
        match value {
            Value::String(text) => PointSpec::parse(text),
            Value::Object(_) => serde_json::from_value(value.clone())
                .map(PointSpec::Position)
                .map_err(|error| {
                    Error::selector(format!(
                        "a point is a selector, \"mid A B\" or a position; as a position: {error}"
                    ))
                }),
            _ => Ok(PointSpec::Centroid(Selector::from_json(value)?)),
        }
    }

    fn parse(text: &str) -> Result<PointSpec> {
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.first() != Some(&"mid") || words.len() == 1 {
            return Ok(PointSpec::Centroid(Selector::parse(text)?));
        }
        let [_, first, second] = words[..] else {
            return Err(Error::selector(format!(
                "\"{text}\": a middle is written \"mid A B\", with two names"
            )));
        };
        Ok(PointSpec::Middle(
            Selector::parse(first)?,
            Selector::parse(second)?,
        ))
    }
}

/// A direction in the world with the point it starts from.
#[derive(Clone, Debug, PartialEq)]
pub enum AxisSpec {
    /// `fragment.lp`: away from the bonds of the most bonded atom of the fragment.
    LonePair {
        fragment: String,
    },
    /// `fragment.normal`: the normal of a planar fragment, either sign.
    Normal {
        fragment: String,
    },
    Between {
        from: PointSpec,
        to: PointSpec,
    },
}

impl AxisSpec {
    pub fn from_json(value: &Value) -> Result<AxisSpec> {
        match value {
            Value::String(text) => AxisSpec::parse(text),
            Value::Object(fields) => {
                let (Some(from), Some(to)) = (fields.get("from"), fields.get("to")) else {
                    return Err(Error::selector(format!(
                        "an axis object is {{ from, to }}, not {value}"
                    )));
                };
                if fields.len() != 2 {
                    return Err(Error::selector(format!(
                        "an axis object is {{ from, to }} and nothing else, not {value}"
                    )));
                }
                Ok(AxisSpec::Between {
                    from: PointSpec::from_json(from)?,
                    to: PointSpec::from_json(to)?,
                })
            }
            _ => Err(Error::selector(format!(
                "unknown axis {value}: use fragment.lp, fragment.normal or {{ from, to }}"
            ))),
        }
    }

    fn parse(text: &str) -> Result<AxisSpec> {
        let unknown = || {
            Error::selector(format!(
                "unknown axis \"{text}\": use fragment.lp, fragment.normal or {{ from, to }}"
            ))
        };
        let (fragment, kind) = text.rsplit_once('.').ok_or_else(unknown)?;
        if !is_valid_name(fragment) {
            return Err(unknown());
        }
        let fragment = fragment.to_string();
        match kind {
            "lp" => Ok(AxisSpec::LonePair { fragment }),
            "normal" => Ok(AxisSpec::Normal { fragment }),
            _ => Err(unknown()),
        }
    }
}

// These three are read through `from_json`, so that a wrong one is refused in our own words.
impl<'de> Deserialize<'de> for Selector {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Selector::from_json(&value).map_err(serde::de::Error::custom)
    }
}

impl<'de> Deserialize<'de> for PointSpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        PointSpec::from_json(&value).map_err(serde::de::Error::custom)
    }
}

impl<'de> Deserialize<'de> for AxisSpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        AxisSpec::from_json(&value).map_err(serde::de::Error::custom)
    }
}

/// How the engine reads the world at this moment: its bonds, and what follows from them.
#[derive(Clone, Debug)]
pub struct Reading {
    pub bonds: BondGraph,
    /// For every atom, the atoms it is bonded to.
    pub neighbours: Vec<Vec<usize>>,
    pub pieces: Pieces,
}

impl Reading {
    /// Reads the world: its bonds, and the neighbours and pieces that follow from them.
    pub fn of(world: &World) -> Reading {
        let bonds = world.bonds().clone();
        Reading {
            neighbours: bonds.neighbours(world.atom_count()),
            pieces: bonds.pieces(&world.atoms),
            bonds,
        }
    }
}

/// The atoms a selector names: their indices, in order, each once.
pub fn resolve(world: &World, reading: &Reading, selector: &Selector) -> Result<Vec<usize>> {
    let mut indices = match selector {
        Selector::All => world.present_indices(),
        Selector::Named(name) => atoms_named(world, name)?,
        Selector::FromFragment { fragment, element } => fragment_atoms(world, fragment)?
            .into_iter()
            .filter(|&index| element.keeps(world, index))
            .collect(),
        Selector::BondedTo { base, element } => {
            let base = resolve(world, reading, base)?;
            let mut bonded = Vec::new();
            for &index in &base {
                for &neighbour in &reading.neighbours[index] {
                    if !base.contains(&neighbour) && element.keeps(world, neighbour) {
                        bonded.push(neighbour);
                    }
                }
            }
            bonded
        }
        Selector::NearestTo { base, element } => {
            vec![nearest_atom(world, reading, base, *element)?]
        }
        Selector::PieceOf(inner) => {
            let inner = resolve(world, reading, inner)?;
            let wanted: Vec<Option<usize>> = inner
                .iter()
                .map(|&index| reading.pieces.piece_of[index])
                .collect();
            world
                .present_indices()
                .into_iter()
                .filter(|&index| wanted.contains(&reading.pieces.piece_of[index]))
                .collect()
        }
        Selector::Union(parts) => {
            let mut together = Vec::new();
            for part in parts {
                together.extend(resolve(world, reading, part)?);
            }
            together
        }
    };
    indices.sort_unstable();
    indices.dedup();
    Ok(indices)
}

/// The atoms a selector names, of which there must be at least one.
pub fn resolve_some(world: &World, reading: &Reading, selector: &Selector) -> Result<Vec<usize>> {
    let indices = resolve(world, reading, selector)?;
    if indices.is_empty() {
        return Err(as_the_world_is(format!(
            "{} matches no atom",
            selector.describe()
        )));
    }
    Ok(indices)
}

/// The one atom a selector names. If it names none or several, the error lists them.
pub fn resolve_one(world: &World, reading: &Reading, selector: &Selector) -> Result<usize> {
    let indices = resolve(world, reading, selector)?;
    if let [index] = indices[..] {
        return Ok(index);
    }
    let ids = world.ids_of(&indices);
    if ids.is_empty() {
        // Nothing is there now: that depends on the world, not on what was written.
        let message = format!("{} matches no atom", selector.describe());
        return Err(as_the_world_is(message));
    }
    // One atom was wanted and the selector is not that exact: whoever wrote it must choose.
    let message = format!("{} is ambiguous: {}", selector.describe(), ids.join(", "));
    Err(Error::selector(message).with_candidates(ids))
}

/// The atom with this id, or the atoms of the fragment with this name.
fn atoms_named(world: &World, name: &str) -> Result<Vec<usize>> {
    if let Some(index) = world.index_of(name) {
        if world.is_present(index) {
            return Ok(vec![index]);
        }
        let has_left = Error::selector(format!("atom {name} has left the world"));
        return Err(has_left.not_now());
    }
    if world.fragments.iter().any(|fragment| fragment.name == name) {
        return fragment_atoms(world, name);
    }
    // A name that is right but for the case of its letters is most likely a slip.
    let advice = match world.name_like(name) {
        Some(known) => format!("; it has {known}"),
        None => String::new(),
    };
    Err(Error::selector(format!(
        "\"{name}\" is neither an atom nor a fragment of this world{advice}"
    )))
}

fn nearest_atom(
    world: &World,
    reading: &Reading,
    base: &Selector,
    element: ElementFilter,
) -> Result<usize> {
    let base_atoms = resolve(world, reading, base)?;
    let centre = centroid_of(world, reading, base)?;

    let mut nearest: Option<(usize, f64)> = None;
    for index in world.present_indices() {
        if base_atoms.contains(&index) || !element.keeps(world, index) {
            continue;
        }
        let separation = distance(world.positions[index], centre);
        let is_nearer = nearest.is_none_or(|(_, least)| separation < least);
        if is_nearer {
            nearest = Some((index, separation));
        }
    }
    nearest
        .map(|(index, _)| index)
        .ok_or_else(|| as_the_world_is(format!("no {} other than {base}", element.word())))
}

/// The atoms a fragment brought that are still in the world, in order.
pub fn fragment_atoms(world: &World, name: &str) -> Result<Vec<usize>> {
    let fragment = world
        .fragments
        .iter()
        .find(|fragment| fragment.name == name)
        .ok_or_else(|| Error::selector(format!("no fragment {name}")))?;
    let mut indices: Vec<usize> = fragment
        .atoms
        .iter()
        .filter_map(|id| world.index_of(id))
        .filter(|&index| world.is_present(index))
        .collect();
    indices.sort_unstable();
    Ok(indices)
}

/// A point of the world, in bohr.
pub fn point(world: &World, reading: &Reading, spec: &PointSpec) -> Result<Vec3> {
    match spec {
        PointSpec::Position(position) => Ok(position.in_bohr()),
        PointSpec::Centroid(selector) => centroid_of(world, reading, selector),
        PointSpec::Middle(first, second) => {
            let first = centroid_of(world, reading, first)?;
            let second = centroid_of(world, reading, second)?;
            Ok(scale(add(first, second), 0.5))
        }
    }
}

/// The atoms a point is made of: none for a position.
pub fn atoms_of_point(world: &World, reading: &Reading, spec: &PointSpec) -> Result<Vec<usize>> {
    match spec {
        PointSpec::Position(_) => Ok(Vec::new()),
        PointSpec::Centroid(selector) => resolve(world, reading, selector),
        PointSpec::Middle(first, second) => {
            let both = Selector::Union(vec![first.clone(), second.clone()]);
            resolve(world, reading, &both)
        }
    }
}

fn centroid_of(world: &World, reading: &Reading, selector: &Selector) -> Result<Vec3> {
    let indices = resolve(world, reading, selector)?;
    if indices.is_empty() {
        return Err(as_the_world_is(format!(
            "{} matches no atom",
            selector.describe()
        )));
    }
    Ok(centroid(&world.positions, &indices))
}

/// An axis in the world: where it starts and which way it points.
#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    /// In bohr.
    pub origin: Vec3,
    /// A vector of length one.
    pub direction: Vec3,
    /// The axis has no preferred end (the normal of a plane): either sign is as good.
    pub two_sided: bool,
    /// For a lone pair: the id of the atom it belongs to.
    pub centre: Option<String>,
}

impl Axis {
    /// The direction of the axis, turned to the side of `towards` if the axis is two-sided.
    pub fn direction_towards(&self, towards: Vec3) -> Vec3 {
        let points_away = dot(self.direction, towards) < 0.0;
        if self.two_sided && points_away {
            scale(self.direction, -1.0)
        } else {
            self.direction
        }
    }
}

pub fn axis(world: &World, reading: &Reading, spec: &AxisSpec) -> Result<Axis> {
    match spec {
        AxisSpec::LonePair { fragment } => lone_pair_axis(world, reading, fragment),
        AxisSpec::Normal { fragment } => normal_axis(world, fragment),
        AxisSpec::Between { from, to } => {
            let origin = point(world, reading, from)?;
            let target = point(world, reading, to)?;
            if distance(origin, target) < 1e-9 {
                return Err(as_the_world_is(
                    "an axis { from, to }: from and to are the same point",
                ));
            }
            Ok(Axis {
                origin,
                direction: unit(subtract(target, origin)),
                two_sided: false,
                centre: None,
            })
        }
    }
}

/// The lone pair of a fragment: from its most bonded atom, away from that atom's bonds.
fn lone_pair_axis(world: &World, reading: &Reading, fragment: &str) -> Result<Axis> {
    let atoms = fragment_atoms(world, fragment)?;
    let bonds_inside = |index: usize| -> Vec<usize> {
        reading.neighbours[index]
            .iter()
            .copied()
            .filter(|neighbour| atoms.contains(neighbour))
            .collect()
    };

    let mut centre: Option<usize> = None;
    let mut most_bonds = 0;
    for &index in &atoms {
        let bond_count = bonds_inside(index).len();
        if bond_count > most_bonds {
            most_bonds = bond_count;
            centre = Some(index);
        }
    }
    let Some(centre) = centre else {
        return Err(as_the_world_is(format!(
            "{fragment} has no bonds: no lone pair direction"
        )));
    };

    let origin = world.positions[centre];
    let mut sum_of_bond_directions = ZERO;
    for neighbour in bonds_inside(centre) {
        let towards_neighbour = unit(subtract(world.positions[neighbour], origin));
        sum_of_bond_directions = add(sum_of_bond_directions, towards_neighbour);
    }

    // The bonds of a planar or linear centre sum to (nearly) nothing: there is no direction.
    let least_sum = 0.25 * most_bonds as f64 / 3.0;
    if most_bonds > 1 && length(sum_of_bond_directions) < least_sum {
        return Err(as_the_world_is(format!(
            "{fragment}: the bonds of {} are (nearly) planar, there is no lone pair direction",
            world.atoms[centre].id
        )));
    }
    Ok(Axis {
        origin,
        direction: unit(scale(sum_of_bond_directions, -1.0)),
        two_sided: false,
        centre: Some(world.atoms[centre].id.clone()),
    })
}

/// The normal of a planar fragment: the direction in which its atoms spread least.
fn normal_axis(world: &World, fragment: &str) -> Result<Axis> {
    let atoms = fragment_atoms(world, fragment)?;
    if atoms.len() < 3 {
        return Err(as_the_world_is(format!(
            "{fragment} has fewer than 3 atoms: no plane"
        )));
    }

    let centre = centroid(&world.positions, &atoms);
    let mut spread = [[0.0; 3]; 3];
    for &index in &atoms {
        let from_centre = subtract(world.positions[index], centre);
        for row in 0..3 {
            for column in 0..3 {
                spread[row][column] += from_centre[row] * from_centre[column];
            }
        }
    }
    let pairs = symmetric_eigenpairs(spread);
    let out_of_plane = pairs[0];
    let in_plane = pairs[1];

    if out_of_plane.value > 0.02 * in_plane.value {
        let rms = bohr_to_angstrom((out_of_plane.value / atoms.len() as f64).sqrt());
        return Err(as_the_world_is(format!(
            "{fragment} is not planar (out of plane {rms} A rms)"
        )));
    }
    Ok(Axis {
        origin: centre,
        direction: unit(out_of_plane.vector),
        two_sided: true,
        centre: None,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::world::tests::{example_model, section_at_rest};
    use crate::world::{World, WorldSection};
    use serde_json::json;

    /// Ammonia and borane, 3.2 Å apart along x, at rest. Borane is planar, in the yz plane.
    pub(crate) fn ammonia_and_borane() -> World {
        let mut written = section_at_rest(
            "A",
            &[
                ("N1", "N", [0.0, 0.0, 0.0]),
                ("H1", "H", [-0.37, 0.82, 0.47]),
                ("H2", "H", [-0.37, -0.82, 0.47]),
                ("H3", "H", [-0.37, 0.0, -0.94]),
                ("B1", "B", [3.2, 0.0, 0.0]),
                ("H4", "H", [3.2, 0.0, 1.16]),
                ("H5", "H", [3.2, -1.01, -0.58]),
                ("H6", "H", [3.2, 1.01, -0.58]),
            ],
        );
        written["fragments"] = json!([
            { "name": "nh3", "atoms": ["N1", "H1", "H2", "H3"] },
            { "name": "bh3", "atoms": ["B1", "H4", "H5", "H6"] }
        ]);
        let section: WorldSection = serde_json::from_value(written).unwrap();
        World::from_section(&section, example_model()).unwrap()
    }

    fn ids(world: &mut World, selector: Value) -> Vec<String> {
        let reading = Reading::of(world);
        let selector = Selector::from_json(&selector).unwrap();
        let indices = resolve(world, &reading, &selector).unwrap();
        world.ids_of(&indices)
    }

    fn refusal(text: &str) -> String {
        Selector::parse(text).unwrap_err().message
    }

    #[test]
    fn a_text_is_read_into_what_it_means() {
        let hydrogen = ElementFilter::Only(Element::from_symbol("H").unwrap());
        assert_eq!(Selector::parse("all").unwrap(), Selector::All);
        assert_eq!(
            Selector::parse(" N1 ").unwrap(),
            Selector::Named("N1".into())
        );
        assert_eq!(
            Selector::parse("H bonded to N1").unwrap(),
            Selector::BondedTo {
                base: Box::new(Selector::Named("N1".into())),
                element: hydrogen,
            }
        );
        assert_eq!(
            Selector::parse("piece of nearest atom to bh3").unwrap(),
            Selector::PieceOf(Box::new(Selector::NearestTo {
                base: Box::new(Selector::Named("bh3".into())),
                element: ElementFilter::AnyAtom,
            }))
        );
    }

    #[test]
    fn a_selector_is_written_back_as_it_was_read() {
        for text in [
            "all",
            "N1",
            "from nh3",
            "H from nh3",
            "bonded to N1",
            "H bonded to N1",
            "nearest atom to B1",
            "nearest Cl to piece of N1",
        ] {
            assert_eq!(Selector::parse(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn a_text_that_is_no_form_is_refused_when_it_is_read() {
        assert!(refusal("bonded too H1").contains("unknown selector \"bonded too H1\""));
        assert!(refusal("nearest H B1").contains("nearest is written"));
        assert!(refusal("nearest Xx to B1").contains("nearest is written"));
        assert!(refusal("").contains("empty"));
        assert!(refusal("piece of").contains("unknown selector"));
        assert!(Selector::from_json(&json!(5)).is_err());
        assert!(Selector::from_json(&json!(["N1", 5])).is_err());
    }

    #[test]
    fn atoms_are_found_by_id_fragment_and_element() {
        let mut world = ammonia_and_borane();
        assert_eq!(ids(&mut world, json!("N1")), ["N1"]);
        assert_eq!(ids(&mut world, json!("bh3")), ["B1", "H4", "H5", "H6"]);
        assert_eq!(ids(&mut world, json!("from nh3")), ["N1", "H1", "H2", "H3"]);
        assert_eq!(ids(&mut world, json!("H from nh3")), ["H1", "H2", "H3"]);
        assert_eq!(ids(&mut world, json!("all")).len(), 8);
    }

    #[test]
    fn atoms_are_found_by_their_bonds() {
        let mut world = ammonia_and_borane();
        assert_eq!(ids(&mut world, json!("bonded to N1")), ["H1", "H2", "H3"]);
        assert_eq!(ids(&mut world, json!("H bonded to B1")), ["H4", "H5", "H6"]);
        assert_eq!(ids(&mut world, json!("N bonded to H1")), ["N1"]);
        assert_eq!(
            ids(&mut world, json!("piece of H5")),
            ["B1", "H4", "H5", "H6"]
        );
    }

    #[test]
    fn the_nearest_atom_is_outside_what_it_is_nearest_to() {
        let mut world = ammonia_and_borane();
        assert_eq!(ids(&mut world, json!("nearest B to nh3")), ["B1"]);
        assert_eq!(ids(&mut world, json!("nearest atom to B1")).len(), 1);
        assert_eq!(ids(&mut world, json!("nearest N to bh3")), ["N1"]);
    }

    #[test]
    fn a_list_is_the_union_in_the_order_of_the_world() {
        let mut world = ammonia_and_borane();
        assert_eq!(
            ids(&mut world, json!(["B1", "H1", "N1", "H1"])),
            ["N1", "H1", "B1"]
        );
    }

    #[test]
    fn one_atom_means_one() {
        let mut world = ammonia_and_borane();
        let reading = Reading::of(&mut world);
        let boron = Selector::parse("B1").unwrap();
        assert_eq!(resolve_one(&world, &reading, &boron).unwrap(), 4);

        let hydrogens = Selector::parse("H bonded to N1").unwrap();
        let error = resolve_one(&world, &reading, &hydrogens).unwrap_err();
        assert_eq!(error.message, "\"H bonded to N1\" is ambiguous: H1, H2, H3");
        assert_eq!(error.candidates, ["H1", "H2", "H3"]);
    }

    #[test]
    fn a_name_the_world_does_not_have_is_refused_when_it_is_used() {
        let mut world = ammonia_and_borane();
        let reading = Reading::of(&mut world);
        let unknown = resolve(&world, &reading, &Selector::parse("water").unwrap()).unwrap_err();
        assert!(unknown.message.contains("neither an atom nor a fragment"));
        let wrong_case = resolve(&world, &reading, &Selector::parse("NH3").unwrap()).unwrap_err();
        assert_eq!(
            wrong_case.message,
            "\"NH3\" is neither an atom nor a fragment of this world; it has nh3"
        );
        let no_fragment =
            resolve(&world, &reading, &Selector::parse("from water").unwrap()).unwrap_err();
        assert_eq!(no_fragment.message, "no fragment water");
    }

    fn point_of(world: &mut World, written: Value) -> Vec3 {
        let reading = Reading::of(world);
        point(world, &reading, &PointSpec::from_json(&written).unwrap()).unwrap()
    }

    #[test]
    fn points_are_centroids_middles_and_positions() {
        let mut world = ammonia_and_borane();
        let middle = point_of(&mut world, json!("mid N1 B1"));
        assert!((bohr_to_angstrom(middle[0]) - 1.6).abs() < 1e-12);

        let position = point_of(
            &mut world,
            json!({ "unit": "A", "amount": [1.0, 2.0, 3.0] }),
        );
        assert!((bohr_to_angstrom(position[2]) - 3.0).abs() < 1e-12);

        let boron = point_of(&mut world, json!("B1"));
        assert_eq!(boron, world.positions[4]);
    }

    #[test]
    fn a_point_knows_the_atoms_it_is_made_of() {
        let mut world = ammonia_and_borane();
        let reading = Reading::of(&mut world);
        let atoms = |written: Value| {
            let spec = PointSpec::from_json(&written).unwrap();
            world.ids_of(&atoms_of_point(&world, &reading, &spec).unwrap())
        };
        assert_eq!(atoms(json!("mid N1 B1")), ["N1", "B1"]);
        assert_eq!(atoms(json!("bh3")), ["B1", "H4", "H5", "H6"]);
        assert!(atoms(json!({ "unit": "A", "amount": [0, 0, 0] })).is_empty());
    }

    #[test]
    fn a_middle_takes_two_names() {
        let error = PointSpec::from_json(&json!("mid N1")).unwrap_err();
        assert!(error.message.contains("mid A B"), "{}", error.message);
        assert!(PointSpec::from_json(&json!("mid N1 B1 H1")).is_err());
        assert_eq!(
            PointSpec::from_json(&json!("mid")).unwrap(),
            PointSpec::Centroid(Selector::Named("mid".into())),
            "on its own it is a name like any other"
        );
    }

    fn axis_of(world: &mut World, written: Value) -> Result<Axis> {
        let reading = Reading::of(world);
        axis(world, &reading, &AxisSpec::from_json(&written)?)
    }

    #[test]
    fn the_lone_pair_of_ammonia_points_away_from_its_hydrogens() {
        let mut world = ammonia_and_borane();
        let lone_pair = axis_of(&mut world, json!("nh3.lp")).unwrap();
        assert_eq!(lone_pair.centre.as_deref(), Some("N1"));
        assert!(!lone_pair.two_sided);
        // The hydrogens are at negative x, so the lone pair points along +x, at the boron.
        assert!(lone_pair.direction[0] > 0.99, "{:?}", lone_pair.direction);
    }

    #[test]
    fn planar_borane_has_a_normal_and_no_lone_pair() {
        let mut world = ammonia_and_borane();
        let normal = axis_of(&mut world, json!("bh3.normal")).unwrap();
        assert!(normal.two_sided);
        assert!(normal.direction[0].abs() > 0.999, "{:?}", normal.direction);

        let no_lone_pair = axis_of(&mut world, json!("bh3.lp")).unwrap_err();
        assert!(no_lone_pair.message.contains("planar"));
        let not_planar = axis_of(&mut world, json!("nh3.normal")).unwrap_err();
        assert!(not_planar.message.contains("not planar"));
    }

    #[test]
    fn an_axis_between_two_points_goes_from_the_first_to_the_second() {
        let mut world = ammonia_and_borane();
        let towards_nitrogen = axis_of(&mut world, json!({ "from": "B1", "to": "N1" })).unwrap();
        assert!(towards_nitrogen.direction[0] < -0.999);
        assert_eq!(towards_nitrogen.origin, world.positions[4]);
    }

    #[test]
    fn a_wrong_shape_is_refused_when_it_is_read() {
        assert!(PointSpec::from_json(&json!({ "position": [0, 0, 0] })).is_err());
        assert!(AxisSpec::from_json(&json!({ "from": "N1" })).is_err());
        assert!(AxisSpec::from_json(&json!(["N1", "B1"])).is_err());
        assert!(AxisSpec::from_json(&json!("nh3.up")).is_err());
        assert!(AxisSpec::from_json(&json!("nh3")).is_err());
    }
}

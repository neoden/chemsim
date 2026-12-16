//! Selectors: how to point at atoms without knowing their numbers.
//!
//! A selector is a question to the world as it is now, and it leans on the engine's reading
//! of the world (its bonds and pieces). It is the language of scenarios and of live commands;
//! the journal keeps actions resolved to explicit atoms.
//!
//! A **selector** names atoms. It is written as one of:
//!
//! | Written | Atoms |
//! |---|---|
//! | `"N1"` | an atom, by its id |
//! | `"nh3"` | the atoms a fragment brought (history: true after any reaction) |
//! | `{ "fragment": "nh3", "element": "N" }` | those of one element |
//! | `{ "bonded_to": "N1" }` | the atoms bonded to it now; with `"element": "H"`, of one element |
//! | `{ "nearest_to": "B1" }` | the one nearest atom to a set, outside it; with `"element"`, of one element |
//! | `{ "piece_of": "N1" }` | the molecule the atom is in now |
//! | `{ "all": true }` | every atom |
//! | `["nh3", "bh3"]` | the atoms of all of these together |
//!
//! Where a form takes atoms (`bonded_to`, `nearest_to`, `piece_of`), it takes any selector.
//!
//! A **point** is a selector (the centroid of its atoms), `{ "middle_of": [a, b] }` (the
//! middle between two), or a position, `{ "unit": "A", "amount": [x, y, z] }`.
//!
//! An **axis** is `{ "lone_pair_of": "nh3" }` (away from the bonds of the most bonded atom
//! of the fragment), `{ "normal_of": "bh3" }` (the normal of a planar fragment, either
//! sign), or `{ "from": point, "to": point }`.
//!
//! What is written is read once, into the types below, by the tables that also describe it
//! to an agent ([`SELECTOR`], [`POINT`], [`AXIS`]). What is none of the forms is refused when
//! it is read. Whether a name is an atom or a fragment can only be told against a world, so
//! that is left for when the selector is used.

use std::fmt;

use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};

use crate::bonds::{BondGraph, Pieces};
use crate::error::{as_the_world_is, Error, Result};
use crate::fields::Fields;
use crate::quantity::Length;
use crate::shape::{Definition, Described, Field, Kind};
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

/// Which atoms a form with `element` keeps: those of one element, or all.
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

    /// The filter as the field `element` of a selector, if it is one.
    fn written(self) -> Option<&'static str> {
        match self {
            ElementFilter::AnyAtom => None,
            ElementFilter::Only(element) => Some(element.symbol()),
        }
    }

    /// Reads the field `element` of a selector: not written, it keeps every atom.
    fn of_field(fields: &Fields) -> Result<ElementFilter> {
        let element: Option<Element> = fields.optional("element").map_err(as_selector_error)?;
        Ok(match element {
            Some(element) => ElementFilter::Only(element),
            None => ElementFilter::AnyAtom,
        })
    }
}

const ELEMENT_ABOUT: &str = "only the atoms of this element; not written: of any element";

const FROM_FRAGMENT: &[Field] = &[
    Field::required(
        "fragment",
        Kind::Text,
        "the name of a fragment: the atoms it brought into the world, whatever has become of them",
    ),
    Field::optional("element", Kind::Element, ELEMENT_ABOUT),
];

const BONDED_TO: &[Field] = &[
    Field::required(
        "bonded_to",
        Kind::Defined(&SELECTOR),
        "the atoms bonded now to these, and not among them",
    ),
    Field::optional("element", Kind::Element, ELEMENT_ABOUT),
];

const NEAREST_TO: &[Field] = &[
    Field::required(
        "nearest_to",
        Kind::Defined(&SELECTOR),
        "the one atom nearest to the centroid of these, and not among them",
    ),
    Field::optional("element", Kind::Element, ELEMENT_ABOUT),
];

const PIECE_OF: &[Field] = &[Field::required(
    "piece_of",
    Kind::Defined(&SELECTOR),
    "the whole molecules these atoms are in now, by the bonds as they are",
)];

const ALL: &[Field] = &[Field::required(
    "all",
    Kind::True,
    "every atom in the world",
)];

/// How a selector is written.
pub const SELECTOR: Definition = Definition {
    name: "selector",
    about: "Atoms. A text is a name: the id of an atom (\"N1\") or the name of a fragment \
            (\"nh3\": the atoms it brought). An object picks atoms by what they are now. A list \
            is the atoms of all its items together.",
    kind: forms_of_a_selector,
};

fn forms_of_a_selector() -> Kind {
    Kind::Either(&[
        Kind::Text,
        Kind::Object(FROM_FRAGMENT),
        Kind::Object(BONDED_TO),
        Kind::Object(NEAREST_TO),
        Kind::Object(PIECE_OF),
        Kind::Object(ALL),
        Kind::List(&Kind::Defined(&SELECTOR)),
    ])
}

const MIDDLE_OF: &[Field] = &[Field::required(
    "middle_of",
    Kind::ListOf(&Kind::Defined(&SELECTOR), 2),
    "two sets of atoms: the point halfway between their centroids",
)];

/// How a point is written.
pub const POINT: Definition = Definition {
    name: "point",
    about: "A place. A selector is the centroid of its atoms; { middle_of: [a, b] } is halfway \
            between two; a length with [x, y, z] for its amount is a position.",
    kind: forms_of_a_point,
};

fn forms_of_a_point() -> Kind {
    Kind::Either(&[
        Kind::Defined(&SELECTOR),
        Kind::Object(MIDDLE_OF),
        <Length<Vec3> as Described>::KIND,
    ])
}

const LONE_PAIR_OF: &[Field] = &[Field::required(
    "lone_pair_of",
    Kind::Text,
    "the name of a fragment: the axis from its most bonded atom, away from that atom's bonds",
)];

const NORMAL_OF: &[Field] = &[Field::required(
    "normal_of",
    Kind::Text,
    "the name of a planar fragment: the axis through its centre, at right angles to its plane; \
     it has no preferred end",
)];

const FROM_TO: &[Field] = &[
    Field::required("from", Kind::Defined(&POINT), "where the axis starts"),
    Field::required("to", Kind::Defined(&POINT), "the point it goes towards"),
];

/// How an axis is written.
pub const AXIS: Definition = Definition {
    name: "axis",
    about: "A direction with the point it starts from: the lone pair of a fragment, the normal \
            of a planar fragment, or from one point to another.",
    kind: forms_of_an_axis,
};

fn forms_of_an_axis() -> Kind {
    Kind::Either(&[
        Kind::Object(LONE_PAIR_OF),
        Kind::Object(NORMAL_OF),
        Kind::Object(FROM_TO),
    ])
}

impl Described for Selector {
    const KIND: Kind = Kind::Defined(&SELECTOR);
}

impl Described for PointSpec {
    const KIND: Kind = Kind::Defined(&POINT);
}

impl Described for AxisSpec {
    const KIND: Kind = Kind::Defined(&AXIS);
}

/// A refusal of a field, as one of a selector.
fn as_selector_error(error: Error) -> Error {
    Error::selector(error.message)
}

/// The fields of one of the forms an object may have, read by its table.
fn fields_of<'a>(
    written: &'a serde_json::Map<String, Value>,
    table: &'static [Field],
) -> Result<Fields<'a>> {
    Fields::of_map(written, "", table).map_err(as_selector_error)
}

const SELECTOR_FORMS: &str = "a name (\"N1\", \"nh3\"), { fragment, element? }, { bonded_to, \
                              element? }, { nearest_to, element? }, { piece_of }, { all: true }, \
                              or a list of these";

impl Selector {
    /// Reads a selector as it is written.
    pub fn from_json(value: &Value) -> Result<Selector> {
        match value {
            Value::String(name) => Ok(Selector::Named(valid_name(name)?)),
            Value::Array(items) => {
                let mut parts = Vec::new();
                for item in items {
                    parts.push(Selector::from_json(item)?);
                }
                Ok(Selector::Union(parts))
            }
            Value::Object(written) => Selector::from_object(written, value),
            _ => Err(Error::selector(format!(
                "{value} is not a selector: write {SELECTOR_FORMS}"
            ))),
        }
    }

    /// Reads the object forms. The field that only one form has says which form it is.
    fn from_object(written: &serde_json::Map<String, Value>, whole: &Value) -> Result<Selector> {
        let inner = |fields: &Fields, key: &str| -> Result<Box<Selector>> {
            let selector: Selector = fields.required(key).map_err(as_selector_error)?;
            Ok(Box::new(selector))
        };
        if written.contains_key("fragment") {
            let fields = fields_of(written, FROM_FRAGMENT)?;
            let fragment: String = fields.required("fragment").map_err(as_selector_error)?;
            return Ok(Selector::FromFragment {
                fragment: valid_name(&fragment)?,
                element: ElementFilter::of_field(&fields)?,
            });
        }
        if written.contains_key("bonded_to") {
            let fields = fields_of(written, BONDED_TO)?;
            return Ok(Selector::BondedTo {
                base: inner(&fields, "bonded_to")?,
                element: ElementFilter::of_field(&fields)?,
            });
        }
        if written.contains_key("nearest_to") {
            let fields = fields_of(written, NEAREST_TO)?;
            return Ok(Selector::NearestTo {
                base: inner(&fields, "nearest_to")?,
                element: ElementFilter::of_field(&fields)?,
            });
        }
        if written.contains_key("piece_of") {
            let fields = fields_of(written, PIECE_OF)?;
            return Ok(Selector::PieceOf(inner(&fields, "piece_of")?));
        }
        if written.contains_key("all") {
            fields_of(written, ALL)?;
            if written["all"] != Value::Bool(true) {
                return Err(Error::selector(
                    "every atom is written { \"all\": true }".to_string(),
                ));
            }
            return Ok(Selector::All);
        }
        Err(Error::selector(format!(
            "{whole} is not a selector: write {SELECTOR_FORMS}"
        )))
    }

    /// The selector as it is written.
    pub fn to_json(&self) -> Value {
        let with_element = |mut written: Value, element: &ElementFilter| {
            if let Some(symbol) = element.written() {
                written["element"] = json!(symbol);
            }
            written
        };
        match self {
            Selector::All => json!({ "all": true }),
            Selector::Named(name) => json!(name),
            Selector::FromFragment { fragment, element } => {
                with_element(json!({ "fragment": fragment }), element)
            }
            Selector::BondedTo { base, element } => {
                with_element(json!({ "bonded_to": base.to_json() }), element)
            }
            Selector::NearestTo { base, element } => {
                with_element(json!({ "nearest_to": base.to_json() }), element)
            }
            Selector::PieceOf(inner) => json!({ "piece_of": inner.to_json() }),
            Selector::Union(parts) => Value::Array(parts.iter().map(Selector::to_json).collect()),
        }
    }

    /// The selector as it is written, for messages: what is said back can be written again.
    pub fn describe(&self) -> String {
        self.to_json().to_string()
    }
}

/// A name of an atom or a fragment, or a refusal.
fn valid_name(name: &str) -> Result<String> {
    if is_valid_name(name) {
        Ok(name.to_string())
    } else {
        Err(Error::selector(format!(
            "\"{name}\" is not a name of an atom or a fragment: a name is letters, digits and \
             _ and begins with a letter. Atoms are picked by what they are with an object: \
             {SELECTOR_FORMS}"
        )))
    }
}

// A name is printed as it is, anything else as it is written.
impl fmt::Display for Selector {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Selector::Named(name) => write!(formatter, "{name}"),
            other => write!(formatter, "{}", other.to_json()),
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
    /// The middle between the centroids of two selectors: `{ "middle_of": [a, b] }`.
    Middle(Selector, Selector),
}

impl PointSpec {
    pub fn from_json(value: &Value) -> Result<PointSpec> {
        let Value::Object(written) = value else {
            return Ok(PointSpec::Centroid(Selector::from_json(value)?));
        };
        if written.contains_key("unit") {
            let position = serde_json::from_value(value.clone());
            return position.map(PointSpec::Position).map_err(|error| {
                Error::selector(format!("a position is a length with [x, y, z]: {error}"))
            });
        }
        if written.contains_key("middle_of") {
            let fields = fields_of(written, MIDDLE_OF)?;
            let ends: Vec<Selector> = fields
                .required_with("middle_of", |written, _| {
                    serde_json::from_value(written.clone())
                        .map_err(|error| Error::selector(format!("middle_of: {error}")))
                })
                .map_err(as_selector_error)?;
            let [first, second] = <[Selector; 2]>::try_from(ends).map_err(|_| {
                Error::selector("middle_of takes two sets of atoms: { \"middle_of\": [a, b] }")
            })?;
            return Ok(PointSpec::Middle(first, second));
        }
        Ok(PointSpec::Centroid(Selector::from_json(value)?))
    }
}

/// A direction in the world with the point it starts from.
#[derive(Clone, Debug, PartialEq)]
pub enum AxisSpec {
    /// `{ "lone_pair_of": fragment }`: away from the bonds of the most bonded atom of the
    /// fragment.
    LonePair {
        fragment: String,
    },
    /// `{ "normal_of": fragment }`: the normal of a planar fragment, either sign.
    Normal {
        fragment: String,
    },
    Between {
        from: PointSpec,
        to: PointSpec,
    },
}

const AXIS_FORMS: &str = "{ \"lone_pair_of\": fragment }, { \"normal_of\": fragment } or { \
                          \"from\": point, \"to\": point }";

impl AxisSpec {
    /// Whether what is written is one of the forms of an axis, by the fields only they have.
    pub fn is_written_as_one(value: &Value) -> bool {
        let Value::Object(written) = value else {
            return false;
        };
        let has = |key: &str| written.contains_key(key);
        has("lone_pair_of") || has("normal_of") || (has("from") && has("to"))
    }

    pub fn from_json(value: &Value) -> Result<AxisSpec> {
        let not_an_axis = || Error::selector(format!("{value} is not an axis: write {AXIS_FORMS}"));
        let Value::Object(written) = value else {
            return Err(not_an_axis());
        };
        let name_in = |table: &'static [Field], key: &str| -> Result<String> {
            let fields = fields_of(written, table)?;
            let fragment: String = fields.required(key).map_err(as_selector_error)?;
            valid_name(&fragment)
        };
        if written.contains_key("lone_pair_of") {
            return Ok(AxisSpec::LonePair {
                fragment: name_in(LONE_PAIR_OF, "lone_pair_of")?,
            });
        }
        if written.contains_key("normal_of") {
            return Ok(AxisSpec::Normal {
                fragment: name_in(NORMAL_OF, "normal_of")?,
            });
        }
        if written.contains_key("from") || written.contains_key("to") {
            let fields = fields_of(written, FROM_TO)?;
            return Ok(AxisSpec::Between {
                from: fields.required("from").map_err(as_selector_error)?,
                to: fields.required("to").map_err(as_selector_error)?,
            });
        }
        Err(not_an_axis())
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
    nearest.map(|(index, _)| index).ok_or_else(|| {
        as_the_world_is(format!(
            "no {} other than {base}",
            element.written().unwrap_or("atom")
        ))
    })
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

    fn read(written: Value) -> Selector {
        Selector::from_json(&written).unwrap()
    }

    fn refusal(written: Value) -> String {
        Selector::from_json(&written).unwrap_err().message
    }

    #[test]
    fn what_is_written_is_read_into_what_it_means() {
        let hydrogen = ElementFilter::Only(Element::from_symbol("H").unwrap());
        assert_eq!(read(json!({ "all": true })), Selector::All);
        assert_eq!(read(json!("N1")), Selector::Named("N1".into()));
        assert_eq!(
            read(json!({ "bonded_to": "N1", "element": "H" })),
            Selector::BondedTo {
                base: Box::new(Selector::Named("N1".into())),
                element: hydrogen,
            }
        );
        // Where a form takes atoms it takes any selector, and the nesting is what is written.
        assert_eq!(
            read(json!({ "piece_of": { "nearest_to": "bh3" } })),
            Selector::PieceOf(Box::new(Selector::NearestTo {
                base: Box::new(Selector::Named("bh3".into())),
                element: ElementFilter::AnyAtom,
            }))
        );
        assert_eq!(
            read(json!(["N1", { "fragment": "bh3" }])),
            Selector::Union(vec![
                Selector::Named("N1".into()),
                Selector::FromFragment {
                    fragment: "bh3".into(),
                    element: ElementFilter::AnyAtom,
                }
            ])
        );
    }

    #[test]
    fn a_selector_is_written_back_as_it_was_read() {
        let written = [
            json!({ "all": true }),
            json!("N1"),
            json!({ "fragment": "nh3" }),
            json!({ "fragment": "nh3", "element": "H" }),
            json!({ "bonded_to": "N1" }),
            json!({ "bonded_to": "N1", "element": "H" }),
            json!({ "nearest_to": "B1" }),
            json!({ "nearest_to": { "piece_of": "N1" }, "element": "Cl" }),
            json!(["N1", { "bonded_to": "N1" }]),
        ];
        for selector in written {
            assert_eq!(read(selector.clone()).to_json(), selector);
        }
        // In a message it is said as it is written, so that it can be written again.
        let hydrogens = read(json!({ "bonded_to": "N1", "element": "H" }));
        assert_eq!(hydrogens.describe(), r#"{"bonded_to":"N1","element":"H"}"#);
    }

    #[test]
    fn what_is_no_form_is_refused_when_it_is_read_by_the_name_of_the_field() {
        assert_eq!(
            refusal(json!({ "bonded_too": "H1" })),
            "{\"bonded_too\":\"H1\"} is not a selector: write a name (\"N1\", \"nh3\"), { fragment, \
             element? }, { bonded_to, element? }, { nearest_to, element? }, { piece_of }, { all: \
             true }, or a list of these"
        );
        assert_eq!(
            refusal(json!({ "bonded_to": "H1", "elemnt": "H" })),
            "unknown field `elemnt`; it may have: bonded_to, element"
        );
        assert!(refusal(json!({ "nearest_to": "B1", "element": "Xx" })).contains("element"));
        assert!(refusal(json!({ "piece_of": 5 })).contains("piece_of"));
        assert_eq!(
            refusal(json!({ "all": false })),
            "every atom is written { \"all\": true }"
        );
        // The words of the old language are not names: a name has no spaces.
        let old_text = refusal(json!("hydrogens of N1"));
        assert!(
            old_text.starts_with("\"hydrogens of N1\" is not a name of an atom or a fragment"),
            "{old_text}"
        );
        assert!(refusal(json!("")).contains("is not a name"));
        assert!(Selector::from_json(&json!(5)).is_err());
        assert!(Selector::from_json(&json!(["N1", 5])).is_err());
    }

    #[test]
    fn what_can_be_written_is_what_the_schema_says() {
        // Everything that is read fits the kind the schema is written from.
        let selectors = [
            json!("N1"),
            json!({ "fragment": "nh3", "element": "H" }),
            json!({ "bonded_to": { "piece_of": "N1" } }),
            json!({ "nearest_to": ["N1", "B1"], "element": "H" }),
            json!({ "all": true }),
            json!(["nh3", { "bonded_to": "B1" }]),
        ];
        for written in selectors {
            assert!(Selector::from_json(&written).is_ok(), "{written}");
            let fitted = crate::shape::fits(&written, &Selector::KIND, "selector");
            assert_eq!(fitted, Ok(()), "{written}");
        }
        let points = [
            json!("bh3"),
            json!({ "middle_of": ["N1", "B1"] }),
            json!({ "unit": "A", "amount": [0, 0, 1] }),
        ];
        for written in points {
            assert!(PointSpec::from_json(&written).is_ok(), "{written}");
            assert_eq!(
                crate::shape::fits(&written, &PointSpec::KIND, "point"),
                Ok(())
            );
        }
        let axes = [
            json!({ "lone_pair_of": "nh3" }),
            json!({ "normal_of": "bh3" }),
            json!({ "from": "N1", "to": { "middle_of": ["H1", "H2"] } }),
        ];
        for written in axes {
            assert!(AxisSpec::from_json(&written).is_ok(), "{written}");
            assert_eq!(
                crate::shape::fits(&written, &AxisSpec::KIND, "axis"),
                Ok(())
            );
        }
        // And what the schema refuses, the reader refuses.
        let wrong = [
            json!({ "bonded_too": "N1" }),
            json!({ "all": false }),
            json!(5),
        ];
        for written in wrong {
            assert!(Selector::from_json(&written).is_err(), "{written}");
            assert!(crate::shape::fits(&written, &Selector::KIND, "selector").is_err());
        }

        let schema = crate::shape::schema_of_kind(&AxisSpec::KIND);
        let names: Vec<&String> = schema["$defs"].as_object().unwrap().keys().collect();
        assert_eq!(names, ["axis", "point", "selector", "length_xyz"]);
    }

    #[test]
    fn atoms_are_found_by_id_fragment_and_element() {
        let mut world = ammonia_and_borane();
        assert_eq!(ids(&mut world, json!("N1")), ["N1"]);
        assert_eq!(ids(&mut world, json!("bh3")), ["B1", "H4", "H5", "H6"]);
        assert_eq!(
            ids(&mut world, json!({ "fragment": "nh3" })),
            ["N1", "H1", "H2", "H3"]
        );
        assert_eq!(
            ids(&mut world, json!({ "fragment": "nh3", "element": "H" })),
            ["H1", "H2", "H3"]
        );
        assert_eq!(ids(&mut world, json!({ "all": true })).len(), 8);
    }

    #[test]
    fn atoms_are_found_by_their_bonds() {
        let mut world = ammonia_and_borane();
        assert_eq!(
            ids(&mut world, json!({ "bonded_to": "N1" })),
            ["H1", "H2", "H3"]
        );
        assert_eq!(
            ids(&mut world, json!({ "bonded_to": "B1", "element": "H" })),
            ["H4", "H5", "H6"]
        );
        assert_eq!(
            ids(&mut world, json!({ "bonded_to": "H1", "element": "N" })),
            ["N1"]
        );
        assert_eq!(
            ids(&mut world, json!({ "piece_of": "H5" })),
            ["B1", "H4", "H5", "H6"]
        );
    }

    #[test]
    fn the_nearest_atom_is_outside_what_it_is_nearest_to() {
        let mut world = ammonia_and_borane();
        assert_eq!(
            ids(&mut world, json!({ "nearest_to": "nh3", "element": "B" })),
            ["B1"]
        );
        assert_eq!(ids(&mut world, json!({ "nearest_to": "B1" })).len(), 1);
        assert_eq!(
            ids(&mut world, json!({ "nearest_to": "bh3", "element": "N" })),
            ["N1"]
        );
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
        let boron = read(json!("B1"));
        assert_eq!(resolve_one(&world, &reading, &boron).unwrap(), 4);

        let hydrogens = read(json!({ "bonded_to": "N1", "element": "H" }));
        let error = resolve_one(&world, &reading, &hydrogens).unwrap_err();
        assert_eq!(
            error.message,
            r#"{"bonded_to":"N1","element":"H"} is ambiguous: H1, H2, H3"#
        );
        assert_eq!(error.candidates, ["H1", "H2", "H3"]);
    }

    #[test]
    fn a_name_the_world_does_not_have_is_refused_when_it_is_used() {
        let mut world = ammonia_and_borane();
        let reading = Reading::of(&mut world);
        let unknown = resolve(&world, &reading, &read(json!("water"))).unwrap_err();
        assert!(unknown.message.contains("neither an atom nor a fragment"));
        let wrong_case = resolve(&world, &reading, &read(json!("NH3"))).unwrap_err();
        assert_eq!(
            wrong_case.message,
            "\"NH3\" is neither an atom nor a fragment of this world; it has nh3"
        );
        let no_fragment =
            resolve(&world, &reading, &read(json!({ "fragment": "water" }))).unwrap_err();
        assert_eq!(no_fragment.message, "no fragment water");
    }

    fn point_of(world: &mut World, written: Value) -> Vec3 {
        let reading = Reading::of(world);
        point(world, &reading, &PointSpec::from_json(&written).unwrap()).unwrap()
    }

    #[test]
    fn points_are_centroids_middles_and_positions() {
        let mut world = ammonia_and_borane();
        let middle = point_of(&mut world, json!({ "middle_of": ["N1", "B1"] }));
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
        assert_eq!(atoms(json!({ "middle_of": ["N1", "B1"] })), ["N1", "B1"]);
        assert_eq!(atoms(json!("bh3")), ["B1", "H4", "H5", "H6"]);
        assert!(atoms(json!({ "unit": "A", "amount": [0, 0, 0] })).is_empty());
    }

    #[test]
    fn a_middle_takes_two_sets_of_atoms() {
        let error = PointSpec::from_json(&json!({ "middle_of": ["N1"] })).unwrap_err();
        assert!(
            error.message.contains("middle_of takes two sets of atoms"),
            "{}",
            error.message
        );
        assert!(PointSpec::from_json(&json!({ "middle_of": ["N1", "B1", "H1"] })).is_err());
        assert!(PointSpec::from_json(&json!({ "middle_of": ["N1", "B1"], "of": 1 })).is_err());
    }

    fn axis_of(world: &mut World, written: Value) -> Result<Axis> {
        let reading = Reading::of(world);
        axis(world, &reading, &AxisSpec::from_json(&written)?)
    }

    #[test]
    fn the_lone_pair_of_ammonia_points_away_from_its_hydrogens() {
        let mut world = ammonia_and_borane();
        let lone_pair = axis_of(&mut world, json!({ "lone_pair_of": "nh3" })).unwrap();
        assert_eq!(lone_pair.centre.as_deref(), Some("N1"));
        assert!(!lone_pair.two_sided);
        // The hydrogens are at negative x, so the lone pair points along +x, at the boron.
        assert!(lone_pair.direction[0] > 0.99, "{:?}", lone_pair.direction);
    }

    #[test]
    fn planar_borane_has_a_normal_and_no_lone_pair() {
        let mut world = ammonia_and_borane();
        let normal = axis_of(&mut world, json!({ "normal_of": "bh3" })).unwrap();
        assert!(normal.two_sided);
        assert!(normal.direction[0].abs() > 0.999, "{:?}", normal.direction);

        let no_lone_pair = axis_of(&mut world, json!({ "lone_pair_of": "bh3" })).unwrap_err();
        assert!(no_lone_pair.message.contains("planar"));
        let not_planar = axis_of(&mut world, json!({ "normal_of": "nh3" })).unwrap_err();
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
        assert!(AxisSpec::from_json(&json!({ "up_of": "nh3" })).is_err());
        assert!(AxisSpec::from_json(&json!("nh3")).is_err());
        assert!(AxisSpec::from_json(&json!({ "lone_pair_of": "nh3", "to": "B1" })).is_err());
    }
}

//! Actions: what a scenario, a person or an AI does to the world.
//!
//! An action is read in two stages. First it is **resolved** against the world as it is now:
//! its selectors and axes, which rest on the engine's reading of the world, become explicit
//! atoms and amounts. The result is one or more [`ResolvedAction`]s with no interpretation
//! left in them. Then the world changes by applying those, and only by that.
//!
//! The journal keeps the resolved form. Replaying a journal therefore gives the same world on
//! any engine with the same model, without asking the engine to interpret anything again.
//!
//! | Action | Resolves to |
//! |---|---|
//! | `add` | `add_atoms` with explicit atoms and positions |
//! | `remove` | `remove_atoms` with explicit atom ids |
//! | `place` | `translate` |
//! | `orient` | one `rotate`, or two with `roll` |
//! | `push`, `thermalize`, `shake` | `set_state` |
//! | `set` | `set` |
//!
//! Every amount in an action is a quantity with its unit (see [`crate::quantity`]), and a
//! field that is wrong is refused by name: `push: energy: "kcal" is not a unit of energy`.

mod perform;
mod resolved;

pub use perform::{perform, Outcome, Placement, Report};
pub use resolved::{apply_resolved, ModelPatch, ResolvedAction, ResolvedAtom, RESOLVED_ACTIONS};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::quantity::{Duration, Energy, Length, Temperature};
use crate::select::{AxisSpec, PointSpec, Selector, AXIS, POINT, SELECTOR};
use crate::shape::{Definition, Described, Field, Kind};
use crate::units::Element;
use crate::vector::Vec3;

/// One kind of action: what it is called, what it does, the fields it takes, what it
/// reports.
pub struct ActionKind {
    pub name: &'static str,
    /// What the action does, in words for whoever chooses one.
    pub about: &'static str,
    /// What its report says, in words.
    pub report: &'static str,
    /// How its report is written. An action that has nothing to report writes `null`.
    pub report_kind: Kind,
    pub fields: &'static [Field],
    /// Fields that make sense in a world of ammonia (`nh3`) and borane (`bh3`), as JSON.
    pub example: &'static str,
}

/// Every action that is interpreted against the world. An action is read by this list, and
/// an agent is shown it.
pub const ACTIONS: &[ActionKind] = &[
    ActionKind {
        name: "add",
        about: "Brings a molecule into the world. The engine names the new atoms: the symbol \
                of the element and the next number no atom of that element has had (H7, H8). \
                The report says which ids they got: they are how the new atoms are named \
                afterwards.",
        report: "the new atoms, and what placing them left behind",
        report_kind: Kind::Object(perform::ADDED),
        fields: Add::FIELDS,
        example: r#"{ "molecule": { "charge": 0, "elements": ["H", "H"], "positions": { "unit": "A", "amount": [[0, 0, 0], [0.74, 0, 0]] } }, "center": { "unit": "A", "amount": [0, 6, 0] } }"#,
    },
    ActionKind {
        name: "remove",
        about: "Takes atoms out of the world. They stay listed, as gone, and their ids are \
                never given again.",
        report: "the atoms that left, and the charge and spin of the world now",
        report_kind: Kind::Object(perform::REMOVED),
        fields: Remove::FIELDS,
        example: r#"{ "what": { "fragment_of": "B1" }, "charge": 0 }"#,
    },
    ActionKind {
        name: "place",
        about: "Moves atoms, without turning them, so that a point of theirs lands at a target.",
        report: "what placing the atoms left behind",
        report_kind: Kind::Object(perform::PLACED),
        fields: Place::FIELDS,
        example: r#"{ "what": { "fragment_of": "B1" }, "at": { "from": "N1", "distance": { "unit": "A", "amount": 4 }, "along": { "lone_pair_of": "N1" } } }"#,
    },
    ActionKind {
        name: "orient",
        about: "Turns atoms about the point an axis starts from, so that the axis points at a \
                target. That point stays where it is, and every other atom that is turned \
                moves: a lone pair starts at its atom, the normal of planar atoms at their \
                centroid, { from, to } at `from`. So what was aimed earlier at one of \
                the atoms turned now may be a little off afterwards. Aim at what the turn \
                leaves in place (for a normal, the planar atoms as a whole and not one of \
                them), or do that aiming last.",
        report: "how far the atoms were turned, and what that left behind",
        report_kind: Kind::Object(perform::ORIENTED),
        fields: Orient::FIELDS,
        example: r#"{ "what": { "fragment_of": "B1" }, "axis": { "normal_of": { "fragment_of": "B1" } }, "toward": "N1" }"#,
    },
    ActionKind {
        name: "push",
        about: "Sends atoms at a target with a collision energy. Only the pushed atoms change: \
                their centre of mass gets the velocity that carries it at the target.",
        report: "how the two move now",
        report_kind: Kind::Object(perform::PUSHED),
        fields: Push::FIELDS,
        example: r#"{ "what": { "fragment_of": "N1" }, "toward": { "fragment_of": "B1" }, "energy": { "unit": "kcal_mol", "amount": 3 } }"#,
    },
    ActionKind {
        name: "thermalize",
        about: "Gives atoms thermal velocities at exactly a temperature, without drift.",
        report: "the temperature that was given",
        report_kind: Kind::Object(perform::THERMALIZED),
        fields: Thermalize::FIELDS,
        example: r#"{ "temperature": { "unit": "K", "amount": 300 }, "seed": 7 }"#,
    },
    ActionKind {
        name: "shake",
        about: "Shakes molecules, each on its own, at a temperature for a while, and lays each \
                back onto its place: they get a thermal inner geometry and motion and keep \
                their arrangement.",
        report: "what was shaken and what was not",
        report_kind: Kind::Object(perform::SHAKEN),
        fields: Shake::FIELDS,
        example: r#"{ "molecules": [{ "fragment_of": "N1" }, { "fragment_of": "B1" }], "temperature": { "unit": "K", "amount": 300 }, "duration": { "unit": "fs", "amount": 20 }, "seed": 1 }"#,
    },
    ActionKind {
        name: "set",
        about: "Changes how the world is computed: the settings of the calculator, the time \
                step, the thermostat, the wall, or the charge and spin of the whole world. Only \
                what is to change is written.",
        report: "nothing",
        report_kind: Kind::Nothing,
        fields: ModelPatch::FIELDS,
        example: r#"{ "thermostat": { "temperature": { "unit": "K", "amount": 350 } } }"#,
    },
];

/// The field that says which action an object is: `"action": "push"`.
fn action_field(name: &'static str) -> Field {
    // A list of one word for each action, kept for as long as the program runs.
    static NAMES: std::sync::LazyLock<Vec<[&'static str; 1]>> = std::sync::LazyLock::new(|| {
        let interpreted = ACTIONS.iter().map(|kind| [kind.name]);
        let resolved = RESOLVED_ACTIONS.iter().map(|(name, _)| [*name]);
        interpreted.chain(resolved).collect()
    });
    let only_this = NAMES
        .iter()
        .find(|only| only[0] == name)
        .expect("the action is in the list");
    Field::required("action", Kind::OneOf(only_this), "which action this is")
}

/// The tables of the actions as they are written whole: `action`, which names the action, then
/// its fields. The actions a host writes come first, then the resolved ones the engine
/// writes into a journal.
static WRITTEN_ACTIONS: std::sync::LazyLock<Vec<Vec<Field>>> = std::sync::LazyLock::new(|| {
    let interpreted = ACTIONS.iter().map(|kind| (kind.name, kind.fields));
    let resolved = RESOLVED_ACTIONS.iter().copied();
    let mut tables = Vec::new();
    for (name, fields) in interpreted.chain(resolved) {
        let mut table = vec![action_field(name)];
        table.extend_from_slice(fields);
        tables.push(table);
    }
    tables
});

/// The fields of an action as it is written whole: `action`, which names it, then its own.
/// For an action that is interpreted or a resolved one, by its name.
pub fn written_fields(name: &str) -> Option<&'static [Field]> {
    let is_this_action = |table: &&Vec<Field>| match table[0].kind {
        Kind::OneOf(only) => only[0] == name,
        _ => false,
    };
    WRITTEN_ACTIONS
        .iter()
        .find(is_this_action)
        .map(Vec::as_slice)
}

fn tables_of_actions() -> Vec<&'static [Field]> {
    WRITTEN_ACTIONS.iter().map(Vec::as_slice).collect()
}

fn one_of_the_actions() -> Kind {
    Kind::OneObjectOf(tables_of_actions)
}

/// How an action is written whole, as a setup has it: one of the actions, by its `action`.
pub const ACTION: Definition = Definition {
    name: "action",
    about: "Something done to the world: `action` says what, the other fields are its own. A \
            resolved action (add_atoms, remove_atoms, translate, rotate, set_state) is one the \
            engine wrote into a journal, with explicit atoms and amounts.",
    kind: one_of_the_actions,
};

/// The names of the actions, for a refusal.
fn names_of_actions() -> String {
    let names: Vec<&str> = ACTIONS.iter().map(|kind| kind.name).collect();
    names.join(", ")
}

/// The resolved actions, as they are written.
pub const RESOLVED_NAMES: [&str; 6] = [
    "add_atoms",
    "remove_atoms",
    "translate",
    "rotate",
    "set_state",
    "set",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Add(Add),
    Remove(Remove),
    Place(Place),
    Orient(Orient),
    Push(Push),
    Thermalize(Thermalize),
    Shake(Shake),
    Set(ModelPatch),
    /// An action that is resolved already, as a journal has it.
    Resolved(ResolvedAction),
}

/// Adds a molecule.
///
/// The engine names the new atoms: the symbol of the element and the next number no atom of
/// that element has had in this world (`H7`, `H8`). The names are in what the action resolves
/// to and in its report.
///
/// The molecule comes with the fewest unpaired electrons it can have (none, or one if its
/// electrons are odd in number), on top of those the world has. The report says how many the
/// world has then. Where that is not what is meant (two radicals put together make a singlet
/// or a triplet), follow with `set` and `world_unpaired`.
#[derive(Clone, Debug, PartialEq)]
pub struct Add {
    /// The molecule itself. A scenario may name one of its `molecules` instead; the name is
    /// replaced by the molecule before the action is read (see [`crate::molecules`]).
    pub molecule: Molecule,
    /// Where the centroid of the molecule goes.
    pub center: Length<Vec3>,
    /// The molecule may land so close to others that it bonds to them. See [`Place::may_bond`].
    pub may_bond: bool,
}

/// A molecule to add, as a scenario describes it: its atoms in any place and any orientation.
/// `add` moves it to where it should be.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Molecule {
    /// The charge of the molecule. Adding it changes the charge of the world by this much.
    pub charge: i64,
    /// The elements of its atoms.
    pub elements: Vec<Element>,
    /// Where its atoms are: one position for each, in the order of `elements`.
    pub positions: Length<Vec<Vec3>>,
    /// What the molecule is called: a note. The world does not keep it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Where the geometry came from: a note, never a link the engine follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
}

/// Takes atoms out of the world. They stay in its list, as gone.
///
/// They leave with the unpaired electrons the action says, or with the fewest they can have
/// if it does not say, and the world keeps the rest. The report says how many it has then.
#[derive(Clone, Debug, PartialEq)]
pub struct Remove {
    pub what: Selector,
    /// The charge the atoms take with them. The charge of the world falls by this much. The
    /// engine cannot know it (the electrons belong to the whole world); the query `part`
    /// gives an estimate.
    pub charge: i64,
    /// The unpaired electrons the atoms take with them. `None`: the fewest their electron
    /// count allows. The query `part` gives an estimate of this too.
    pub unpaired: Option<i64>,
}

/// Moves atoms, without turning them, so that an anchor lands at a point.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub what: Selector,
    /// The point of the moved atoms that lands at the target. Default: their centroid.
    pub anchor: Option<PointSpec>,
    pub at: PlaceTarget,
    /// The atoms may land so close to others that they bond to them.
    ///
    /// Without this, an action that would bond a moved atom to one it was not bonded to is
    /// refused, with the pairs and their distances: putting atoms within bonding distance is
    /// rarely what was meant, and what follows from it makes no sense when it was not.
    pub may_bond: bool,
}

/// Where `place` puts the anchor.
#[derive(Clone, Debug, PartialEq)]
pub enum PlaceTarget {
    /// A position: `{ "unit": "A", "amount": [x, y, z] }`.
    Position(Length<Vec3>),
    /// At a distance from a point: `{ "from": ..., "distance": ..., "along": ... }`.
    FromPoint {
        from: PointSpec,
        distance: Length,
        /// Which way from `from`. `None`: the direction the anchor is in already.
        along: Option<Direction>,
    },
}

/// A direction for `place`: along an axis, or towards a point.
#[derive(Clone, Debug, PartialEq)]
pub enum Direction {
    Axis(AxisSpec),
    Toward(PointSpec),
}

/// Turns atoms about the origin of an axis so that the axis points at a point.
#[derive(Clone, Debug, PartialEq)]
pub struct Orient {
    pub what: Selector,
    pub axis: AxisSpec,
    pub toward: PointSpec,
    /// Then turn about that line until an atom faces a point as well as it can.
    pub roll: Option<Roll>,
    /// The turned atoms may end so close to others that they bond. See [`Place::may_bond`].
    pub may_bond: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Roll {
    /// A selector that names exactly one atom.
    pub atom: Selector,
    pub toward: PointSpec,
}

/// Sends atoms at a target. Only `what` changes: its centre of mass gets the velocity that
/// carries it at `toward` with the given energy, and the motion inside it is kept. The
/// target is left as it was, so the momentum of the world changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Push {
    pub what: Selector,
    pub toward: Selector,
    /// The collision energy: the kinetic energy of the motion of `what` relative to the
    /// target, as the target moves now. Zero: `what` moves along with the target.
    pub energy: Energy,
    /// How far from the target's centre the motion aims. Default: head on.
    pub impact: Option<Length>,
    /// Which way the aim is off centre.
    pub side: Option<PointSpec>,
}

/// Gives atoms thermal velocities at exactly a temperature, without drift.
#[derive(Clone, Debug, PartialEq)]
pub struct Thermalize {
    pub temperature: Temperature,
    /// The same seed gives the same velocities.
    pub seed: u32,
    /// Default: all atoms.
    pub what: Option<Selector>,
}

/// Shakes molecules, each on its own, at a temperature for a while, and lays each back onto
/// its place. They get a thermal inner geometry and motion and keep their arrangement.
#[derive(Clone, Debug, PartialEq)]
pub struct Shake {
    /// The molecules to shake: a list, and each item of it is one molecule, shaken on its
    /// own. An item is a selector like any other, usually { fragment_of: an atom }; it may itself be
    /// a list of atoms that make one molecule.
    ///
    /// The field is not called `what`, because a list means something else here: everywhere
    /// else a list of selectors is all their atoms together.
    pub molecules: Vec<Selector>,
    pub temperature: Temperature,
    /// How long each molecule is shaken. Zero: nothing happens.
    pub duration: Duration,
    pub seed: u32,
    /// How quickly the thermostat acts while shaking. Default: as the model's thermostat.
    pub tau: Option<Duration>,
    /// The charge of each molecule on its own, in the order of `molecules`. Default: the
    /// charge it has in the world, read from the charges of its atoms (as the query `part`
    /// does), which costs one calculation of the whole world unless it is computed already.
    /// The report says what was taken.
    pub charges: Option<Vec<i64>>,
    /// The unpaired electrons of each molecule on its own. Default: the fewest its electrons
    /// allow.
    pub unpaired: Option<Vec<i64>>,
}

impl Action {
    /// Reads an action. A refusal starts with the name of the action and names the field.
    pub fn from_json(value: &Value) -> Result<Action> {
        let not_an_action = || {
            Error::action(format!(
                "an action is an object with \"action\", not {value}"
            ))
        };
        let object = value.as_object().ok_or_else(not_an_action)?;
        let op = object
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(not_an_action)?;

        let mut written = object.clone();
        written.remove("action");

        let fields = |table: &'static [Field]| Fields::of_map(&written, "", table);
        let read = || -> Result<Action> {
            Ok(match op {
                "add" => Action::Add(Add::from_fields(&fields(Add::FIELDS)?)?),
                "remove" => Action::Remove(Remove::from_fields(&fields(Remove::FIELDS)?)?),
                "place" => Action::Place(Place::from_fields(&fields(Place::FIELDS)?)?),
                "orient" => Action::Orient(Orient::from_fields(&fields(Orient::FIELDS)?)?),
                "push" => Action::Push(Push::from_fields(&fields(Push::FIELDS)?)?),
                "thermalize" => {
                    Action::Thermalize(Thermalize::from_fields(&fields(Thermalize::FIELDS)?)?)
                }
                "shake" => Action::Shake(Shake::from_fields(&fields(Shake::FIELDS)?)?),
                "set" => Action::Set(ModelPatch::from_json(&Value::Object(written.clone()))?),
                _ => unreachable!("the action was checked to be one of these"),
            })
        };

        match op {
            "add_atoms" | "remove_atoms" | "translate" | "rotate" | "set_state" => {
                Ok(Action::Resolved(ResolvedAction::from_json(value)?))
            }
            _ if ACTIONS.iter().any(|kind| kind.name == op) => {
                read().map_err(|error| error.in_context(op))
            }
            _ => Err(Error::action(format!(
                "unknown action \"{op}\"; known: {}, and the resolved {}",
                names_of_actions(),
                RESOLVED_NAMES.join(", ")
            ))),
        }
    }

    /// The name the action is written with.
    pub fn name(&self) -> &'static str {
        match self {
            Action::Add(_) => "add",
            Action::Remove(_) => "remove",
            Action::Place(_) => "place",
            Action::Orient(_) => "orient",
            Action::Push(_) => "push",
            Action::Thermalize(_) => "thermalize",
            Action::Shake(_) => "shake",
            Action::Set(_) => "set",
            Action::Resolved(resolved) => resolved.name(),
        }
    }
}

const MAY_BOND_ABOUT: &str = "true: the atoms may end so close to others that they bond to them. \
                              Not written, an action that would bond a moved atom to one it was \
                              not bonded to is refused, with the pairs and their distances";

impl Molecule {
    pub const FIELDS: &'static [Field] = &[
        Field::required(
            "charge",
            Kind::Integer,
            "the charge of the molecule; adding it changes the charge of the world by this much",
        ),
        Field::required(
            "elements",
            Kind::List(&Kind::Element),
            "the elements of its atoms",
        ),
        Field::required(
            "positions",
            <Length<Vec<Vec3>>>::KIND,
            "where its atoms are, one position for each, in any place and orientation: the \
             action moves the molecule to where it should be",
        ),
        Field::optional("name", Kind::Text, "what the molecule is called"),
        Field::optional("source", Kind::Text, "where the geometry came from: a note"),
        Field::optional("about", Kind::Text, "a note"),
    ];

    /// Reads a molecule that is given outright. A name of one of the scenario's molecules
    /// has been replaced by the molecule before this (see [`crate::molecules`]).
    fn from_json(value: &Value, path: &str) -> Result<Molecule> {
        if let Value::String(name) = value {
            return Err(Error::action(format!(
                "{path}: no molecule \"{name}\" is known here; give the molecule itself, with \
                 its charge, elements and positions"
            )));
        }
        serde_json::from_value(value.clone())
            .map_err(|error| Error::action(format!("{path}: {error}")))
    }
}

impl Add {
    pub const FIELDS: &'static [Field] = &[
        Field::required(
            "molecule",
            Kind::Either(&[Kind::Text, Kind::Object(Molecule::FIELDS)]),
            "the molecule to bring: the name of one of the scenario's molecules (the query \
             `molecules` lists them), or the molecule itself",
        ),
        Field::required(
            "center",
            <Length<Vec3>>::KIND,
            "where the centroid of the molecule goes",
        ),
        Field::optional("may_bond", Kind::YesNo, MAY_BOND_ABOUT),
    ];

    fn from_fields(fields: &Fields) -> Result<Add> {
        Ok(Add {
            molecule: fields.required_with("molecule", Molecule::from_json)?,
            center: fields.required("center")?,
            may_bond: fields.or_default("may_bond")?,
        })
    }
}

impl Remove {
    pub const FIELDS: &'static [Field] = &[
        Field::required(
            "what",
            Kind::Defined(&SELECTOR),
            "the atoms to take out; they stay listed, as gone, and keep their ids",
        ),
        Field::required(
            "charge",
            Kind::Integer,
            "the charge the atoms take with them: the charge of the world falls by this much. \
             The engine cannot know it; the query `part` gives an estimate",
        ),
        Field::optional(
            "unpaired",
            Kind::Integer,
            "the unpaired electrons the atoms take with them; not written: the fewest their \
             electron count allows (none, or one if it is odd). Write it where more leave: an \
             oxygen molecule takes two. The query `part` gives an estimate",
        ),
    ];

    fn from_fields(fields: &Fields) -> Result<Remove> {
        Ok(Remove {
            what: fields.required("what")?,
            charge: fields.required("charge")?,
            unpaired: fields.optional("unpaired")?,
        })
    }
}

impl Place {
    pub const FIELDS: &'static [Field] = &[
        Field::required(
            "what",
            Kind::Defined(&SELECTOR),
            "the atoms to move; they are shifted together, without turning",
        ),
        Field::required(
            "at",
            Kind::Either(&[<Length<Vec3>>::KIND, Kind::Object(PlaceTarget::FIELDS)]),
            "where the anchor lands: a position, or a distance from a point",
        ),
        Field::optional(
            "anchor",
            Kind::Defined(&POINT),
            "the point of the moved atoms that lands at the target; not written: their centroid",
        ),
        Field::optional("may_bond", Kind::YesNo, MAY_BOND_ABOUT),
    ];

    fn from_fields(fields: &Fields) -> Result<Place> {
        Ok(Place {
            what: fields.required("what")?,
            anchor: fields.optional("anchor")?,
            at: fields.required_with("at", PlaceTarget::from_json)?,
            may_bond: fields.or_default("may_bond")?,
        })
    }
}

impl PlaceTarget {
    pub const FIELDS: &'static [Field] = &[
        Field::required(
            "from",
            Kind::Defined(&POINT),
            "the point the distance is measured from",
        ),
        Field::required("distance", <Length>::KIND, "how far from that point"),
        Field::optional(
            "along",
            Kind::Either(&[Kind::Defined(&AXIS), Kind::Defined(&POINT)]),
            "which way from that point: along an axis, or towards a point; not written: the \
             direction the anchor is in already",
        ),
    ];

    fn from_json(value: &Value, path: &str) -> Result<PlaceTarget> {
        let is_a_position = value.get("unit").is_some();
        if is_a_position {
            let position = serde_json::from_value(value.clone())
                .map_err(|error| Error::action(format!("{path}: {error}")))?;
            return Ok(PlaceTarget::Position(position));
        }
        let fields = Fields::of(value, path, PlaceTarget::FIELDS).map_err(|error| {
            Error::action(format!(
                "{}; \"{path}\" is a position, {{ \"unit\": \"A\", \"amount\": [x, y, z] }}, or \
                 {{ from, distance, along? }}",
                error.message
            ))
        })?;
        Ok(PlaceTarget::FromPoint {
            from: fields.required("from")?,
            distance: fields.required("distance")?,
            along: fields.optional_with("along", Direction::from_json)?,
        })
    }
}

impl Direction {
    fn from_json(value: &Value, path: &str) -> Result<Direction> {
        let named = |error: Error| Error::action(format!("{path}: {}", error.message));
        match value {
            _ if AxisSpec::is_written_as_one(value) => {
                Ok(Direction::Axis(AxisSpec::from_json(value).map_err(named)?))
            }
            // A list of atoms as a direction reads two ways: towards their middle, or from
            // the first to the second. It is refused, so that neither is guessed.
            Value::Array(_) => Err(Error::action(format!(
                "{path} is an axis or one point, not a list ({value}); for the direction from \
                 one atom to another write {{ \"from\": ..., \"to\": ... }}"
            ))),
            _ => Ok(Direction::Toward(
                PointSpec::from_json(value).map_err(named)?,
            )),
        }
    }
}

impl Orient {
    pub const FIELDS: &'static [Field] = &[
        Field::required(
            "what",
            Kind::Defined(&SELECTOR),
            "the atoms to turn, about the point the axis starts from: that point stays, the \
             other atoms move",
        ),
        Field::required(
            "axis",
            Kind::Defined(&AXIS),
            "the axis that is to point at the target",
        ),
        Field::required(
            "toward",
            Kind::Defined(&POINT),
            "the point the axis is turned to",
        ),
        Field::optional(
            "roll",
            Kind::Object(Roll::FIELDS),
            "then turn about that line until an atom faces a point as well as it can",
        ),
        Field::optional("may_bond", Kind::YesNo, MAY_BOND_ABOUT),
    ];

    fn from_fields(fields: &Fields) -> Result<Orient> {
        Ok(Orient {
            what: fields.required("what")?,
            axis: fields.required("axis")?,
            toward: fields.required("toward")?,
            roll: fields.optional_with("roll", Roll::from_json)?,
            may_bond: fields.or_default("may_bond")?,
        })
    }
}

impl Roll {
    pub const FIELDS: &'static [Field] = &[
        Field::required(
            "atom",
            Kind::Defined(&SELECTOR),
            "a selector that names exactly one atom",
        ),
        Field::required(
            "toward",
            Kind::Defined(&POINT),
            "the point that atom is to face",
        ),
    ];

    fn from_json(value: &Value, path: &str) -> Result<Roll> {
        let fields = Fields::of(value, path, Roll::FIELDS)?;
        Ok(Roll {
            atom: fields.required("atom")?,
            toward: fields.required("toward")?,
        })
    }
}

impl Push {
    pub const FIELDS: &'static [Field] = &[
        Field::required(
            "what",
            Kind::Defined(&SELECTOR),
            "the atoms to send; only they change, and the motion inside them is kept",
        ),
        Field::required(
            "toward",
            Kind::Defined(&SELECTOR),
            "the target they are sent at; it is left as it was",
        ),
        Field::required(
            "energy",
            <Energy>::KIND,
            "the collision energy: the kinetic energy of the motion relative to the target, as \
             the target moves now. Zero: they move along with the target",
        ),
        Field::optional(
            "impact",
            <Length>::KIND,
            "how far from the centre of the target the motion aims; not written: head on",
        ),
        Field::optional(
            "side",
            Kind::Defined(&POINT),
            "which way the aim is off centre: towards this point. It needs `impact`",
        ),
    ];

    fn from_fields(fields: &Fields) -> Result<Push> {
        let push = Push {
            what: fields.required("what")?,
            toward: fields.required("toward")?,
            energy: fields.required("energy")?,
            impact: fields.optional("impact")?,
            side: fields.optional("side")?,
        };
        if push.side.is_some() && push.impact.is_none() {
            return Err(Error::action(
                "side says which way to miss the target, and needs impact: how far to miss by",
            ));
        }
        Ok(push)
    }
}

impl Thermalize {
    pub const FIELDS: &'static [Field] = &[
        Field::required(
            "temperature",
            <Temperature>::KIND,
            "the temperature the velocities are given at, exactly, without drift",
        ),
        Field::required(
            "seed",
            Kind::Count,
            "the same seed gives the same velocities",
        ),
        Field::optional(
            "what",
            Kind::Defined(&SELECTOR),
            "the atoms that get velocities; not written: all of them",
        ),
    ];

    fn from_fields(fields: &Fields) -> Result<Thermalize> {
        Ok(Thermalize {
            temperature: fields.required("temperature")?,
            seed: fields.required("seed")?,
            what: fields.optional("what")?,
        })
    }
}

impl Shake {
    pub const FIELDS: &'static [Field] = &[
        Field::required(
            "molecules",
            Kind::List(&Kind::Defined(&SELECTOR)),
            "the molecules to shake: a list, and each item is one molecule, shaken on its own \
             and laid back onto its place",
        ),
        Field::required(
            "temperature",
            <Temperature>::KIND,
            "the temperature they are shaken at",
        ),
        Field::required(
            "duration",
            <Duration>::KIND,
            "how long each molecule is shaken; zero: nothing happens",
        ),
        Field::required("seed", Kind::Count, "the same seed gives the same shaking"),
        Field::optional(
            "tau",
            <Duration>::KIND,
            "how quickly the thermostat acts while shaking; not written: as the model's",
        ),
        Field::optional(
            "charges",
            Kind::List(&Kind::Integer),
            "the charge of each molecule on its own, in the order of `molecules`; not written: \
             the charge each has in the world, which costs up to one calculation",
        ),
        Field::optional(
            "unpaired",
            Kind::List(&Kind::Integer),
            "the unpaired electrons of each molecule on its own; not written: the fewest its \
             electrons allow",
        ),
    ];

    fn from_fields(fields: &Fields) -> Result<Shake> {
        Ok(Shake {
            molecules: fields.required_with("molecules", molecules_to_shake)?,
            temperature: fields.required("temperature")?,
            duration: fields.required("duration")?,
            seed: fields.required("seed")?,
            tau: fields.optional("tau")?,
            charges: fields.optional("charges")?,
            unpaired: fields.optional("unpaired")?,
        })
    }
}

/// The molecules of `shake`: a list of selectors, one for each molecule.
fn molecules_to_shake(value: &Value, path: &str) -> Result<Vec<Selector>> {
    let not_a_list = || {
        Error::action(format!(
            "{path} is a list with one item for each molecule, like [{{ \"fragment_of\": \"N1\" }}, {{ \"fragment_of\": \"B1\" }}], \
             not {value}"
        ))
    };
    let items = value.as_array().ok_or_else(not_a_list)?;
    if items.is_empty() {
        return Err(not_a_list());
    }
    let mut molecules = Vec::new();
    for (number, item) in items.iter().enumerate() {
        let molecule = Selector::from_json(item)
            .map_err(|error| Error::action(format!("{path}[{number}]: {}", error.message)))?;
        molecules.push(molecule);
    }
    Ok(molecules)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// A molecule of one atom at the origin, as it is written.
    pub(crate) fn one_atom(element: &str, charge: i64) -> Value {
        json!({
            "charge": charge,
            "elements": [element],
            "positions": { "unit": "A", "amount": [[0.0, 0.0, 0.0]] }
        })
    }

    /// A length in ångström, as it is written.
    pub(crate) fn angstrom(amount: impl Serialize) -> Value {
        json!({ "unit": "A", "amount": amount })
    }

    fn refusal(action: Value) -> String {
        Action::from_json(&action).unwrap_err().message
    }

    #[test]
    fn actions_are_read_by_their_op() {
        let place = Action::from_json(&json!({
            "action": "place", "what": { "fragment_of": "B1" }, "anchor": "B1",
            "at": { "from": "N1", "along": { "lone_pair_of": "N1" }, "distance": angstrom(3) }
        }))
        .unwrap();
        let Action::Place(place) = place else {
            panic!("not a place");
        };
        assert_eq!(
            place.anchor,
            Some(PointSpec::Centroid(Selector::Named("B1".into())))
        );
        assert_eq!(
            place.at,
            PlaceTarget::FromPoint {
                from: PointSpec::Centroid(Selector::Named("N1".into())),
                distance: Length::angstrom(3.0),
                along: Some(Direction::Axis(AxisSpec::LonePair {
                    atom: Selector::Named("N1".into())
                })),
            }
        );

        let to_a_position = Action::from_json(&json!({
            "action": "place", "what": { "fragment_of": "B1" }, "at": { "unit": "bohr", "amount": [1, 2, 3] }
        }));
        assert!(matches!(
            to_a_position,
            Ok(Action::Place(Place {
                at: PlaceTarget::Position(_),
                ..
            }))
        ));
    }

    #[test]
    fn every_amount_comes_with_its_unit_and_a_wrong_one_is_named() {
        let push = |energy: Value| {
            let mut push = json!({ "action": "push", "what": { "fragment_of": "N1" }, "toward": { "fragment_of": "B1" } });
            push["energy"] = energy;
            push
        };
        assert!(Action::from_json(&push(json!({ "unit": "eV", "amount": 0.2 }))).is_ok());

        let bare = refusal(push(json!(5)));
        assert!(
            bare.starts_with("push: energy: an energy is written with its unit"),
            "{bare}"
        );
        let wrong_unit = refusal(push(json!({ "unit": "kcal", "amount": 5 })));
        assert_eq!(
            wrong_unit,
            "push: energy: \"kcal\" is not a unit of energy; use one of: kcal_mol, kJ_mol, eV, Eh"
        );
        let wrong_kind = refusal(json!({
            "action": "place", "what": { "fragment_of": "B1" },
            "at": { "from": "N1", "distance": { "unit": "K", "amount": 3 } }
        }));
        assert!(wrong_kind.starts_with("place: at.distance: \"K\" is not a unit of length"));
    }

    #[test]
    fn a_wrong_or_missing_field_is_refused_by_name() {
        let old_name = refusal(json!({
            "action": "push", "what": { "fragment_of": "N1" }, "toward": { "fragment_of": "B1" }, "energy_kcal_mol": 5
        }));
        assert!(
            old_name.starts_with("push: unknown field `energy_kcal_mol`"),
            "{old_name}"
        );
        assert!(old_name.contains("it may have: what, toward, energy, impact, side"));

        // No action is written in two forms: `remove` takes `what`, and a list of atoms is
        // refused as the field it is, not read as something else.
        let atoms_for_what = refusal(json!({ "action": "remove", "atoms": ["H1"], "charge": 0 }));
        assert_eq!(
            atoms_for_what,
            "remove: unknown field `atoms`; it may have: what, charge, unpaired"
        );
        let side_alone = refusal(json!({
            "action": "push", "what": { "fragment_of": "N1" }, "toward": { "fragment_of": "B1" },
            "energy": { "unit": "kcal_mol", "amount": 5 }, "side": "H4"
        }));
        assert!(
            side_alone.starts_with("push: side says which way to miss"),
            "{side_alone}"
        );

        let missing = refusal(
            json!({ "action": "push", "what": { "fragment_of": "N1" }, "toward": { "fragment_of": "B1" } }),
        );
        assert_eq!(missing, "push: missing field `energy`");

        let wrong_type = refusal(json!({
            "action": "thermalize", "temperature": { "unit": "K", "amount": 300 }, "seed": "seven"
        }));
        assert!(
            wrong_type.starts_with("thermalize: seed: invalid type"),
            "{wrong_type}"
        );

        let selector = refusal(json!({
            "action": "remove", "what": { "bonded_too": "H1" }, "charge": 0
        }));
        assert!(
            selector.starts_with("remove: what: {\"bonded_too\":\"H1\"} is not a selector"),
            "{selector}"
        );

        let nested = refusal(json!({
            "action": "orient", "what": { "fragment_of": "N1" }, "axis": { "lone_pair_of": "N1" }, "toward": "B1",
            "roll": { "atom": "H1", "towards": "B1" }
        }));
        assert!(
            nested.starts_with("orient: unknown field `roll.towards`"),
            "{nested}"
        );
    }

    #[test]
    fn a_direction_is_an_axis_or_a_point_to_head_for() {
        let read = |along: Value| Direction::from_json(&along, "at.along");
        assert!(matches!(
            read(json!({ "normal_of": { "fragment_of": "B1" } })),
            Ok(Direction::Axis(_))
        ));
        assert!(matches!(
            read(json!({ "from": "N1", "to": "H1" })),
            Ok(Direction::Axis(_))
        ));
        assert!(matches!(read(json!("B1")), Ok(Direction::Toward(_))));
        assert!(matches!(
            read(angstrom([0, 0, 1])),
            Ok(Direction::Toward(_))
        ));
    }

    #[test]
    fn a_list_as_a_direction_is_refused_with_advice() {
        let message = refusal(json!({
            "action": "place", "what": "f",
            "at": { "from": "C1", "along": ["Cl1", "C1"], "distance": angstrom(3.5) }
        }));
        assert!(message.starts_with("place: at.along is an axis or one point, not a list"));
        assert!(message.contains("\"from\""), "{message}");
    }

    #[test]
    fn an_unknown_action_lists_the_known_ones() {
        let message = refusal(json!({ "action": "explode" }));
        assert!(message.contains("unknown action \"explode\""), "{message}");
        assert!(message.contains("thermalize"), "{message}");
        assert!(Action::from_json(&json!("push")).is_err());
    }

    #[test]
    fn add_and_remove_are_resolved_when_they_list_their_atoms() {
        let resolved = Action::from_json(&json!({
            "action": "remove_atoms", "atoms": ["H1"], "world_charge": 0, "world_unpaired": 1
        }))
        .unwrap();
        assert!(matches!(
            resolved,
            Action::Resolved(ResolvedAction::Remove { .. })
        ));

        let interpreted = Action::from_json(
            &json!({ "action": "remove", "what": { "fragment_of": "N1" }, "charge": 0 }),
        )
        .unwrap();
        assert!(matches!(interpreted, Action::Remove(_)));
    }

    #[test]
    fn add_takes_the_molecule_itself() {
        let add = |molecule: Value| {
            Action::from_json(&json!({
                "action": "add", "molecule": molecule, "center": angstrom([0, 0, 0])
            }))
        };
        assert!(matches!(add(one_atom("O", 0)), Ok(Action::Add(_))));

        let message = add(one_atom("Qq", 0)).unwrap_err().message;
        assert!(message.starts_with("add: molecule: "), "{message}");
        assert!(message.contains("unknown element"), "{message}");

        // A name is for the scenario to replace; the action itself does not know names.
        assert!(add(json!("h2o")).is_err());
    }
}

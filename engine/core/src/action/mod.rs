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
//! `mark` names a moment of a run. It changes nothing in the world and is handled by the
//! session, which keeps the run.
//!
//! Every amount in an action is a quantity with its unit (see [`crate::quantity`]), and a
//! field that is wrong is refused by name: `push: energy: "kcal" is not a unit of energy`.

mod perform;
mod resolved;

pub use perform::{perform, Outcome, Placement, Report};
pub use resolved::{apply_resolved, ModelPatch, ResolvedAction, ResolvedAtom};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::quantity::{Duration, Energy, Length, Temperature};
use crate::select::{AxisSpec, PointSpec, Selector};
use crate::units::Element;
use crate::vector::Vec3;

/// The actions that are interpreted, as they are written.
pub const ACTION_NAMES: [&str; 9] = [
    "add",
    "remove",
    "place",
    "orient",
    "push",
    "thermalize",
    "shake",
    "set",
    "mark",
];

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
    Mark(Mark),
    /// An action that is resolved already, as a journal has it.
    Resolved(ResolvedAction),
}

/// Adds a molecule as a new fragment.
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
    /// The name of the fragment: the atoms this action brings (`as`). Default: the name of
    /// the molecule, or its formula in small letters, with a number: `nh3_1`, then `nh3_2`.
    pub fragment_name: Option<String>,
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
    /// What the molecule is called. The fragment it is added as takes this name if the action
    /// gives none.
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
/// They leave with the fewest unpaired electrons they can have, and the world keeps the rest.
/// The report says how many it has then; `set` with `world_unpaired` changes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Remove {
    pub what: Selector,
    /// The charge the atoms take with them. The charge of the world falls by this much. The
    /// engine cannot know it (the electrons belong to the whole world); the query `part`
    /// gives an estimate.
    pub charge: i64,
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
    /// own. An item is a selector like any other, usually a fragment name; it may itself be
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
    /// does), which costs one calculation of the whole world. The report says what was
    /// taken.
    pub charges: Option<Vec<i64>>,
    /// The unpaired electrons of each molecule on its own. Default: the fewest its electrons
    /// allow.
    pub unpaired: Option<Vec<i64>>,
}

/// Names a moment of the run.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub name: String,
}

impl Action {
    /// Reads an action. A refusal starts with the name of the action and names the field.
    pub fn from_json(value: &Value) -> Result<Action> {
        let not_an_action =
            || Error::action(format!("an action is an object with \"op\", not {value}"));
        let object = value.as_object().ok_or_else(not_an_action)?;
        let op = object
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(not_an_action)?;

        let mut written = object.clone();
        written.remove("op");

        let fields = |known: &[&str]| Fields::of_map(&written, "", known);
        let read = || -> Result<Action> {
            Ok(match op {
                "add" => Action::Add(Add::from_fields(&fields(&Add::FIELDS)?)?),
                "remove" => Action::Remove(Remove::from_fields(&fields(&Remove::FIELDS)?)?),
                "place" => Action::Place(Place::from_fields(&fields(&Place::FIELDS)?)?),
                "orient" => Action::Orient(Orient::from_fields(&fields(&Orient::FIELDS)?)?),
                "push" => Action::Push(Push::from_fields(&fields(&Push::FIELDS)?)?),
                "thermalize" => {
                    Action::Thermalize(Thermalize::from_fields(&fields(&Thermalize::FIELDS)?)?)
                }
                "shake" => Action::Shake(Shake::from_fields(&fields(&Shake::FIELDS)?)?),
                "set" => Action::Set(ModelPatch::from_json(&Value::Object(written.clone()))?),
                "mark" => Action::Mark(Mark {
                    name: fields(&["name"])?.required("name")?,
                }),
                _ => unreachable!("the op was checked to be one of these"),
            })
        };

        match op {
            "add_atoms" | "remove_atoms" | "translate" | "rotate" | "set_state" => {
                Ok(Action::Resolved(ResolvedAction::from_json(value)?))
            }
            _ if ACTION_NAMES.contains(&op) => read().map_err(|error| error.in_context(op)),
            _ => Err(Error::action(format!(
                "unknown action \"{op}\"; known: {}, and the resolved {}",
                ACTION_NAMES.join(", "),
                RESOLVED_NAMES.join(", ")
            ))),
        }
    }

    /// The names of atoms and fragments the action refers to: what it acts on and what it
    /// aims at. Not the names it gives: those are new.
    pub fn names(&self) -> Vec<&str> {
        let mut names = Vec::new();
        match self {
            Action::Add(_) | Action::Set(_) | Action::Mark(_) | Action::Resolved(_) => {}
            Action::Remove(remove) => remove.what.collect_names(&mut names),
            Action::Place(place) => {
                place.what.collect_names(&mut names);
                if let Some(anchor) = &place.anchor {
                    anchor.collect_names(&mut names);
                }
                if let PlaceTarget::FromPoint { from, along, .. } = &place.at {
                    from.collect_names(&mut names);
                    match along {
                        Some(Direction::Axis(axis)) => axis.collect_names(&mut names),
                        Some(Direction::Toward(point)) => point.collect_names(&mut names),
                        None => {}
                    }
                }
            }
            Action::Orient(orient) => {
                orient.what.collect_names(&mut names);
                orient.axis.collect_names(&mut names);
                orient.toward.collect_names(&mut names);
                if let Some(roll) = &orient.roll {
                    roll.atom.collect_names(&mut names);
                    roll.toward.collect_names(&mut names);
                }
            }
            Action::Push(push) => {
                push.what.collect_names(&mut names);
                push.toward.collect_names(&mut names);
                if let Some(side) = &push.side {
                    side.collect_names(&mut names);
                }
            }
            Action::Thermalize(thermalize) => {
                if let Some(what) = &thermalize.what {
                    what.collect_names(&mut names);
                }
            }
            Action::Shake(shake) => {
                for molecule in &shake.molecules {
                    molecule.collect_names(&mut names);
                }
            }
        }
        names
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
            Action::Mark(_) => "mark",
            Action::Resolved(resolved) => resolved.name(),
        }
    }
}

impl Add {
    const FIELDS: [&'static str; 4] = ["molecule", "as", "center", "may_bond"];

    fn from_fields(fields: &Fields) -> Result<Add> {
        Ok(Add {
            molecule: fields.required("molecule")?,
            fragment_name: fields.optional("as")?,
            center: fields.required("center")?,
            may_bond: fields.or_default("may_bond")?,
        })
    }
}

impl Remove {
    const FIELDS: [&'static str; 2] = ["what", "charge"];

    fn from_fields(fields: &Fields) -> Result<Remove> {
        Ok(Remove {
            what: fields.required("what")?,
            charge: fields.required("charge")?,
        })
    }
}

impl Place {
    const FIELDS: [&'static str; 4] = ["what", "anchor", "at", "may_bond"];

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
    fn from_json(value: &Value, path: &str) -> Result<PlaceTarget> {
        let is_a_position = value.get("unit").is_some();
        if is_a_position {
            let position = serde_json::from_value(value.clone())
                .map_err(|error| Error::action(format!("{path}: {error}")))?;
            return Ok(PlaceTarget::Position(position));
        }
        let fields = Fields::of(value, path, &["from", "distance", "along"]).map_err(|error| {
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
            Value::Object(fields) if fields.contains_key("from") => {
                Ok(Direction::Axis(AxisSpec::from_json(value).map_err(named)?))
            }
            Value::String(text) if text.ends_with(".lp") || text.ends_with(".normal") => {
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
    const FIELDS: [&'static str; 5] = ["what", "axis", "toward", "roll", "may_bond"];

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
    fn from_json(value: &Value, path: &str) -> Result<Roll> {
        let fields = Fields::of(value, path, &["atom", "toward"])?;
        Ok(Roll {
            atom: fields.required("atom")?,
            toward: fields.required("toward")?,
        })
    }
}

impl Push {
    const FIELDS: [&'static str; 5] = ["what", "toward", "energy", "impact", "side"];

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
    const FIELDS: [&'static str; 3] = ["temperature", "seed", "what"];

    fn from_fields(fields: &Fields) -> Result<Thermalize> {
        Ok(Thermalize {
            temperature: fields.required("temperature")?,
            seed: fields.required("seed")?,
            what: fields.optional("what")?,
        })
    }
}

impl Shake {
    const FIELDS: [&'static str; 7] = [
        "molecules",
        "temperature",
        "duration",
        "seed",
        "tau",
        "charges",
        "unpaired",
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
            "{path} is a list with one item for each molecule, like [\"nh3\", \"bh3\"], not \
             {value}"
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
            "op": "place", "what": "bh3", "anchor": "B1",
            "at": { "from": "N1", "along": "nh3.lp", "distance": angstrom(3) }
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
                    fragment: "nh3".into()
                })),
            }
        );

        let to_a_position = Action::from_json(&json!({
            "op": "place", "what": "bh3", "at": { "unit": "bohr", "amount": [1, 2, 3] }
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
            let mut push = json!({ "op": "push", "what": "nh3", "toward": "bh3" });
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
            "op": "place", "what": "bh3",
            "at": { "from": "N1", "distance": { "unit": "K", "amount": 3 } }
        }));
        assert!(wrong_kind.starts_with("place: at.distance: \"K\" is not a unit of length"));
    }

    #[test]
    fn a_wrong_or_missing_field_is_refused_by_name() {
        let old_name = refusal(json!({
            "op": "push", "what": "nh3", "toward": "bh3", "energy_kcal_mol": 5
        }));
        assert!(
            old_name.starts_with("push: unknown field `energy_kcal_mol`"),
            "{old_name}"
        );
        assert!(old_name.contains("it may have: what, toward, energy, impact, side"));

        // No action is written in two forms: `remove` takes `what`, and a list of atoms is
        // refused as the field it is, not read as something else.
        let atoms_for_what = refusal(json!({ "op": "remove", "atoms": ["H1"], "charge": 0 }));
        assert_eq!(
            atoms_for_what,
            "remove: unknown field `atoms`; it may have: what, charge"
        );
        let side_alone = refusal(json!({
            "op": "push", "what": "nh3", "toward": "bh3",
            "energy": { "unit": "kcal_mol", "amount": 5 }, "side": "H4"
        }));
        assert!(
            side_alone.starts_with("push: side says which way to miss"),
            "{side_alone}"
        );

        let missing = refusal(json!({ "op": "push", "what": "nh3", "toward": "bh3" }));
        assert_eq!(missing, "push: missing field `energy`");

        let wrong_type = refusal(json!({
            "op": "thermalize", "temperature": { "unit": "K", "amount": 300 }, "seed": "seven"
        }));
        assert!(
            wrong_type.starts_with("thermalize: seed: invalid type"),
            "{wrong_type}"
        );

        let selector = refusal(json!({
            "op": "remove", "what": "bonded too H1", "charge": 0
        }));
        assert!(
            selector.starts_with("remove: what: unknown selector"),
            "{selector}"
        );

        let nested = refusal(json!({
            "op": "orient", "what": "nh3", "axis": "nh3.lp", "toward": "B1",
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
        assert!(matches!(read(json!("bh3.normal")), Ok(Direction::Axis(_))));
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
            "op": "place", "what": "f",
            "at": { "from": "C1", "along": ["Cl1", "C1"], "distance": angstrom(3.5) }
        }));
        assert!(message.starts_with("place: at.along is an axis or one point, not a list"));
        assert!(message.contains("\"from\""), "{message}");
    }

    #[test]
    fn an_unknown_action_lists_the_known_ones() {
        let message = refusal(json!({ "op": "explode" }));
        assert!(message.contains("unknown action \"explode\""), "{message}");
        assert!(message.contains("thermalize"), "{message}");
        assert!(Action::from_json(&json!("push")).is_err());
    }

    #[test]
    fn add_and_remove_are_resolved_when_they_list_their_atoms() {
        let resolved = Action::from_json(&json!({
            "op": "remove_atoms", "atoms": ["H1"], "world_charge": 0, "world_unpaired": 1
        }))
        .unwrap();
        assert!(matches!(
            resolved,
            Action::Resolved(ResolvedAction::Remove { .. })
        ));

        let interpreted =
            Action::from_json(&json!({ "op": "remove", "what": "nh3", "charge": 0 })).unwrap();
        assert!(matches!(interpreted, Action::Remove(_)));
    }

    #[test]
    fn add_takes_the_molecule_itself() {
        let add = |molecule: Value| {
            Action::from_json(&json!({
                "op": "add", "molecule": molecule, "as": "w", "center": angstrom([0, 0, 0])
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

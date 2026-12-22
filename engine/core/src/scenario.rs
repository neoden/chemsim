//! A scenario: the document a session is started from, and the documents a session writes.
//!
//! Reading has three stages, and each refuses what it cannot make sense of:
//!
//! 1. The parameters are given their values, and every `{ "$param": name }` is replaced.
//! 2. Named molecules are put in where `add` refers to them.
//! 3. The model, the world or its building, the events and the journal to replay are read
//!    into their types.
//!
//! What comes out is a [`Scenario`]: everything in it has been checked as far as it can be
//! without a world. A session writes two kinds of scenario back, a saved world and a journal;
//! both are [`WrittenScenario`]s.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::action::{Action, Molecule, ResolvedAction, ACTION};
use crate::error::{Error, Result};
use crate::events::{events_from_json, NamedEvent};
use crate::fields::Fields;
use crate::model::Model;
use crate::molecules::{put_in_named_molecules, NamedMolecules};
use crate::parameters::{parameter_values, substitute, ParameterValues};
use crate::quantity::{Duration, Energy};
use crate::shape::{Definition, Described, Field, Kind};
use crate::world::WorldSection;

/// The format of scenarios this engine reads and writes.
pub const FORMAT: &str = "chemsim-scenario/1";

/// A scenario, read and checked, ready to be started.
#[derive(Clone, Debug, PartialEq)]
pub struct Scenario {
    pub model: Model,
    pub beginning: WrittenBeginning,
    /// What to look for in the run (see [`crate::events`]).
    pub events: Vec<NamedEvent>,
    /// The journal of a run, to be done again: resolved actions at their times.
    pub replay: Vec<ReplayStep>,
    /// The molecules a live `add` may name, as the scenario's own actions could.
    pub molecules: NamedMolecules,
    /// The values the parameters were given.
    pub parameters: ParameterValues,
    /// The parameters as the scenario declares them: each with its own value, unit, limits
    /// and what it is. `null` for a scenario that has none.
    pub declared_parameters: Value,
    /// What the scenario records about itself, to be compared with what the engine finds.
    pub record: Record,
    /// Every parameter has the value the scenario declares for it.
    pub at_default_values: bool,
}

/// Where the world of a scenario comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum WrittenBeginning {
    /// A ready world, taken as it is.
    World(WorldSection),
    /// Actions that build the world from nothing.
    Setup(Vec<Action>),
}

/// One entry of a journal that is replayed: what one action came to, when it was done,
/// counted from the start of the run, and by whom.
///
/// Only a journal has actions at times. It is exact: its actions name their atoms and
/// their amounts, and were resolved in the very world the replay passes through. Whoever
/// wants something done in the middle of a run that is not a replay looks at the world
/// there (an event can pause the run) and acts on what is seen.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplayStep {
    pub at_fs: f64,
    /// What is done: always resolved actions.
    pub actions: Vec<Action>,
    /// The action these came from, as it was asked for. It is carried, and not read.
    pub asked: Option<Value>,
    pub by: String,
}

/// What a scenario records about the world it describes (`meta.check`).
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    /// The build of the engine that made the scenario.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_build: Option<String>,
    /// The energy of the initial world, for a scenario that starts from a world.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_energy: Option<Energy>,
    /// The energy of the built world with every parameter at its own value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_energy_at_defaults: Option<Energy>,
}

/// A scenario as it is written, before its parameters are put in.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: Option<String>,
    parameters: Option<Value>,
    model: Value,
    molecules: Option<NamedMolecules>,
    setup: Option<Vec<Value>>,
    world: Option<WorldSection>,
    events: Option<Value>,
    replay: Option<Value>,
    /// Sets of runs to compare. The engine runs one scenario at a time and does not read them.
    #[allow(dead_code)]
    studies: Option<Value>,
    meta: Option<Value>,
}

fn sections_of_a_scenario() -> Kind {
    Kind::Object(Scenario::FIELDS)
}

/// How a scenario is written.
pub const SCENARIO: Definition = Definition {
    name: "scenario",
    about: "A scenario: the document a world is started from. It says how the world is \
            computed, how it is built, and what the run looks for.",
    kind: sections_of_a_scenario,
};

/// How a parameter of a scenario is declared.
pub const PARAMETER: &[Field] = &[
    Field::required(
        "value",
        Kind::Number,
        "the value it has unless a run is given another",
    ),
    Field::optional(
        "unit",
        Kind::Text,
        "the unit of the value, for a parameter that is a quantity: { \"$param\": name } then \
         stands for the whole quantity",
    ),
    Field::optional(
        "range",
        Kind::ListOf(&Kind::Number, 2),
        "[low, high]: a value outside is refused",
    ),
    Field::optional(
        "kind",
        Kind::OneOf(&["seed"]),
        "\"seed\": a whole number from 0 to 2^32 - 1, the start of a stream of random numbers",
    ),
    Field::optional("about", Kind::Text, "what the parameter is"),
];

impl Scenario {
    /// The sections of a scenario.
    pub const FIELDS: &'static [Field] = &[
        Field::required("format", Kind::OneOf(&[FORMAT]), "the format of the document"),
        Field::optional(
            "parameters",
            Kind::Map(&Kind::Object(PARAMETER)),
            "named numbers of the scenario, each with its value and limits. Anywhere in the \
             model, the setup and the events an amount may be written { \"$param\": name }",
        ),
        Field::required("model", Kind::Object(Model::FIELDS), "how the world is computed"),
        Field::optional(
            "molecules",
            Kind::Map(&Kind::Object(Molecule::FIELDS)),
            "molecules by name, which an `add` may name instead of giving a geometry",
        ),
        Field::optional(
            "setup",
            Kind::List(&Kind::Defined(&ACTION)),
            "the actions that build the world from nothing, in order. A scenario has `setup` or \
             `world`, not both",
        ),
        Field::optional(
            "world",
            Kind::Anything,
            "a ready world, as `save_world` writes it, instead of `setup`",
        ),
        Field::optional(
            "events",
            Kind::List(&Kind::Object(NamedEvent::FIELDS)),
            "what the run looks for. A scenario does nothing to the world after its start: it \
             looks, and may pause the run for whoever drives it to act",
        ),
        Field::optional(
            "replay",
            Kind::List(&Kind::Object(REPLAY_ENTRY)),
            "a journal to do again, as `journal` writes it: what was done at its times, \
             resolved, each with the action it was asked for as",
        ),
        Field::optional(
            "studies",
            Kind::Anything,
            "sets of runs to compare; the engine runs one scenario at a time and does not read them",
        ),
        Field::optional(
            "meta",
            Kind::Anything,
            "notes; `meta.check` records the energy of the world, to be compared at the start",
        ),
    ];

    /// The JSON Schema of a scenario.
    pub fn schema() -> Value {
        crate::shape::with_parameters(crate::shape::schema_of(Scenario::FIELDS))
    }

    /// Reads a scenario, with values for some of its parameters.
    pub fn from_json(written: &Value, given: &ParameterValues) -> Result<Scenario> {
        let document: Document = serde_json::from_value(written.clone())
            .map_err(|error| Error::scenario(format!("scenario: {error}")))?;
        if document.format.as_deref() != Some(FORMAT) {
            let found = serde_json::json!(document.format);
            return Err(Error::scenario(format!(
                "format must be \"{FORMAT}\", not {found}"
            )));
        }

        let declared = document.parameters.as_ref();
        let parameters = parameter_values(declared, given)?;
        let at_default_values = given.iter().all(|(name, value)| {
            let declared = document
                .parameters
                .as_ref()
                .and_then(|all| all[name]["value"].as_f64());
            declared == Some(*value)
        });
        let model = Model::from_json(&substitute(&document.model, &parameters, declared)?)?;

        let written_setup = document.setup.unwrap_or_default();
        // `molecules` goes with either: it is what an `add` may name, in the setup or live.
        if document.world.is_some() && !written_setup.is_empty() {
            return Err(Error::scenario(
                "a scenario starts from \"world\" or builds one with \"setup\", not both",
            ));
        }
        let molecules = document.molecules.unwrap_or_default();

        // Everything that holds actions has its parameters and named molecules put in first.
        let prepare = |written: &Value| -> Result<Value> {
            put_in_named_molecules(&substitute(written, &parameters, declared)?, &molecules)
        };
        let beginning = match document.world {
            Some(world) => WrittenBeginning::World(world),
            None => {
                let mut setup = Vec::new();
                for (number, written) in written_setup.iter().enumerate() {
                    let action = prepare(written)
                        .and_then(|written| Action::from_json(&written))
                        .map_err(|error| {
                            error
                                .in_context(&format!("setup[{number}]"))
                                .as_scenario_error()
                        })?;
                    setup.push(action);
                }
                WrittenBeginning::Setup(setup)
            }
        };
        let events = match &document.events {
            Some(written) => {
                let written = substitute(written, &parameters, declared)
                    .map_err(|error| error.in_context("events").as_scenario_error())?;
                events_from_json(&written)?
            }
            None => Vec::new(),
        };
        let replay = match &document.replay {
            Some(written) => replay_from_json(written)?,
            None => Vec::new(),
        };

        let record = match document.meta.as_ref().and_then(|meta| meta.get("check")) {
            Some(check) => serde_json::from_value(check.clone())
                .map_err(|error| Error::scenario(format!("meta.check: {error}")))?,
            None => Record::default(),
        };

        Ok(Scenario {
            model,
            beginning,
            events,
            replay,
            molecules,
            parameters,
            declared_parameters: document.parameters.clone().unwrap_or(Value::Null),
            record,
            at_default_values,
        })
    }
}

/// The fields of one entry of a journal that is replayed.
pub const REPLAY_ENTRY: &[Field] = &[
    Field::required(
        "at",
        <Duration>::KIND,
        "when it was done, counted from the start of the run",
    ),
    Field::required(
        "do",
        Kind::List(&Kind::Defined(&ACTION)),
        "what is done: the resolved actions that were applied, in their order",
    ),
    Field::required("by", Kind::Text, "who did it"),
    Field::optional(
        "asked",
        Kind::Anything,
        "the action these came from, as it was asked for (a push with an energy, where `do` \
         has the velocity of every atom). It tells what was meant; the replay does `do` and \
         never reads it",
    ),
];

/// Reads the journal a scenario replays: resolved actions, in the order of their times.
fn replay_from_json(written: &Value) -> Result<Vec<ReplayStep>> {
    let list = written
        .as_array()
        .ok_or_else(|| Error::scenario("replay is a list: [{ at, do, by }, ...]"))?;
    let mut steps: Vec<ReplayStep> = Vec::new();
    for (number, item) in list.iter().enumerate() {
        let place = format!("replay[{number}]");
        let object = item
            .as_object()
            .ok_or_else(|| {
                Error::scenario(format!("{place}: an entry is {{ at, do, by, asked }}"))
            })?;
        let fields = Fields::of_map(object, &place, REPLAY_ENTRY)
            .map_err(|error| error.as_scenario_error())?;
        let at: Duration = fields
            .required("at")
            .map_err(|error| error.as_scenario_error())?;
        let written_actions: Vec<Value> = fields
            .required_with("do", |written, _| {
                written.as_array().cloned().ok_or_else(|| {
                    Error::scenario(format!(
                        "{place}.do is a list of resolved actions: what one action came to"
                    ))
                })
            })
            .map_err(|error| error.as_scenario_error())?;
        let by: String = fields
            .required("by")
            .map_err(|error| error.as_scenario_error())?;
        let asked: Option<Value> = fields
            .optional_with("asked", |written, _| Ok(written.clone()))
            .map_err(|error| error.as_scenario_error())?;

        let at_fs = at.in_femtoseconds();
        if !(at_fs.is_finite() && at_fs >= 0.0) {
            return Err(Error::scenario(format!("{place}.at must not be negative")));
        }
        let earlier_than_the_last = steps.last().is_some_and(|last| at_fs < last.at_fs);
        if earlier_than_the_last {
            return Err(Error::scenario(format!(
                "{place}.at is earlier than the entry before it: a journal is in the order \
                 things were done"
            )));
        }
        let mut actions = Vec::new();
        for (part, written_action) in written_actions.iter().enumerate() {
            let action = Action::from_json(written_action).map_err(|error| {
                error
                    .in_context(&format!("{place}.do[{part}]"))
                    .as_scenario_error()
            })?;
            // What is interpreted against the world (a selector, a named molecule) is not
            // for a journal: it would be read again, in a world nobody has looked at.
            let is_resolved = matches!(action, Action::Resolved(_) | Action::Set(_));
            if !is_resolved {
                return Err(Error::scenario(format!(
                    "{place}.do[{part}]: a journal has resolved actions ({}), not \"{}\". \
                     To act in the middle of a run, pause it with an event and act on what \
                     is there",
                    crate::action::RESOLVED_NAMES.join(", "),
                    action.name()
                )));
            }
            actions.push(action);
        }
        steps.push(ReplayStep {
            at_fs,
            actions,
            asked,
            by,
        });
    }
    Ok(steps)
}

/// A scenario as a session writes it: a saved world, or the journal of a run.
///
/// Everything in it is explicit: there are no parameters left and no selectors, only resolved
/// actions at their times. Reading it back gives the same world or the same run.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WrittenScenario {
    pub format: &'static str,
    /// Always empty: the values are put in already.
    pub parameters: BTreeMap<String, Value>,
    pub model: Model,
    /// The molecules an `add` may name, so that a saved world can still be added to by name.
    #[serde(skip_serializing_if = "NamedMolecules::is_empty")]
    pub molecules: NamedMolecules,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub world: Option<WorldSection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup: Option<Vec<ResolvedAction>>,
    /// What a run of it looks for. A journal has one: where the run it tells of stood.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<WrittenEvent>,
    /// For a journal: what was done at its times, as it was asked for and resolved.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replay: Vec<WrittenStep>,
    pub meta: WrittenMeta,
}

/// An event that happens when the run has gone on for a time, and pauses it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WrittenEvent {
    pub name: String,
    pub when: WrittenElapsed,
    pub pause: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WrittenElapsed {
    pub elapsed: Duration,
}

/// Something done at a time, counted from the start of the run, and by whom: what was
/// asked for, if the journal has it, and what it came to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WrittenStep {
    pub at: Duration,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked: Option<Value>,
    #[serde(rename = "do")]
    pub actions: Vec<ResolvedAction>,
    pub by: String,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize)]
pub struct WrittenMeta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<&'static str>,
    /// The values of the parameters the run was made with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameters: Option<ParameterValues>,
    pub check: Record,
}

impl WrittenScenario {
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).expect("a scenario is plain data")
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::events::{Condition, Test};
    use crate::model::tests::example_model_json;
    use crate::quantity::written::{angstrom, fs, kelvin};
    use crate::quantity::Length;
    use serde_json::json;

    /// Two hydrogen molecules side by side, built by a setup, with a gap that is a parameter.
    pub(crate) fn two_hydrogens() -> Value {
        let h2 = json!({
            "charge": 0,
            "elements": ["H", "H"],
            "positions": angstrom([[0.0, 0.0, 0.0], [0.74, 0.0, 0.0]])
        });
        json!({
            "format": FORMAT,
            "parameters": {
                "gap": { "value": 3.0, "unit": "A", "range": [2.0, 5.0] },
                "seed_noise": { "value": 1, "kind": "seed" }
            },
            "model": {
                "calculator": example_model_json()["calculator"],
                "dynamics": {
                    "integrator": "BAOAB", "dt": fs(0.5),
                    "thermostat": {
                        "type": "langevin", "temperature": kelvin(300), "tau": fs(100),
                        "remove_drift": true, "seed": { "$param": "seed_noise" }
                    }
                },
                "wall": null,
                "rng": { "algorithm": "mulberry32" }
            },
            "molecules": { "h2": h2 },
            "setup": [
                { "action": "add", "molecule": "h2", "center": angstrom([0, 0, 0]) },
                {
                    "action": "add", "molecule": "h2",
                    "center": { "unit": "A", "amount": [0, { "$param": "gap" }, 0] }
                },
                { "action": "thermalize", "temperature": kelvin(300), "seed": 7 }
            ],
            "events": [{ "name": "time is up", "when": { "elapsed": fs(20) }, "pause": true }]
        })
    }

    fn read(written: &Value) -> Result<Scenario> {
        Scenario::from_json(written, &ParameterValues::new())
    }

    fn refusal(written: &Value) -> String {
        read(written).unwrap_err().message
    }

    #[test]
    fn a_scenario_is_read_with_its_parameters_and_molecules_put_in() {
        let given: ParameterValues = [("gap".to_string(), 4.5)].into();
        let scenario = Scenario::from_json(&two_hydrogens(), &given).unwrap();
        assert_eq!(scenario.parameters["gap"], 4.5);
        assert!(!scenario.at_default_values);

        let WrittenBeginning::Setup(setup) = &scenario.beginning else {
            panic!("the scenario builds its world");
        };
        let Action::Add(second) = &setup[1] else {
            panic!("the second action adds a molecule");
        };
        assert_eq!(second.center, Length::angstrom([0.0, 4.5, 0.0]));
        assert_eq!(
            second.molecule.elements.len(),
            2,
            "the name became the molecule"
        );
        assert_eq!(scenario.model.dynamics.thermostat.unwrap().seed, 1);
    }

    #[test]
    fn what_cannot_be_read_is_refused_with_the_place() {
        let mut unknown_key = two_hydrogens();
        unknown_key["evens"] = json!([]);
        assert!(refusal(&unknown_key).contains("evens"));
        // There is no program: nothing is done to a world nobody has looked at.
        let mut with_a_program = two_hydrogens();
        with_a_program["program"] = json!({ "steps": [] });
        assert!(refusal(&with_a_program).contains("unknown field `program`"));

        let mut wrong_format = two_hydrogens();
        wrong_format["format"] = json!("chemsim-scenario/2");
        assert!(refusal(&wrong_format).contains("format must be"));

        let mut misspelled_selector = two_hydrogens();
        misspelled_selector["setup"][2]["what"] = json!({ "bonded_too": "H1" });
        let message = refusal(&misspelled_selector);
        assert!(
            message.starts_with(
                "setup[2]: thermalize: what: {\"bonded_too\":\"H1\"} is not a selector"
            ),
            "{message}"
        );

        let mut unknown_molecule = two_hydrogens();
        unknown_molecule["setup"][0]["molecule"] = json!("water");
        assert!(refusal(&unknown_molecule).starts_with("setup[0]: add: no molecule \"water\""));
    }

    #[test]
    fn the_events_are_checked_when_the_scenario_is_read() {
        let with_event = |condition: Value| {
            let mut scenario = two_hydrogens();
            scenario["events"] = json!([{ "name": "close", "when": condition, "pause": true }]);
            scenario
        };
        let wrong_selector = with_event(json!({
            "ask": { "query": "distance", "from": { "fragment_of": "H1" }, "to": "nearest H right" }, "below": angstrom(1)
        }));
        assert!(refusal(&wrong_selector).contains("events[0].when"));

        // A limit may be a parameter of the scenario.
        let by_parameter = with_event(json!({
            "ask": { "query": "distance", "from": { "fragment_of": "H1" }, "to": { "fragment_of": "H3" } },
            "below": { "unit": "A", "amount": { "$param": "gap" } }
        }));
        let given: ParameterValues = [("gap".to_string(), 2.5)].into();
        let scenario = Scenario::from_json(&by_parameter, &given).unwrap();
        let Condition::Ask(question) = &scenario.events[0].condition else {
            panic!("the event asks a query");
        };
        let Test::Below(limit) = question.test else {
            panic!("the event compares with a limit");
        };
        assert!((limit.amount - Length::angstrom(2.5).in_bohr()).abs() < 1e-12);
    }

    #[test]
    fn a_journal_to_replay_has_resolved_actions_in_the_order_of_their_times() {
        let with_replay = |replay: Value| {
            let mut scenario = two_hydrogens();
            scenario["replay"] = replay;
            scenario
        };
        let translate = json!({
            "action": "translate", "atoms": ["H1"], "by": { "unit": "bohr", "amount": [0, 0, 1] }
        });
        let push = json!({
            "action": "push", "what": { "fragment_of": "H1" }, "toward": "H3",
            "energy": { "unit": "kcal_mol", "amount": 3 }
        });
        let scenario = read(&with_replay(json!([
            { "at": fs(1), "do": [translate, translate], "by": "ai", "asked": push },
            { "at": fs(1), "do": [{ "action": "set", "thermostat": null }], "by": "user" }
        ])))
        .unwrap();
        assert_eq!(scenario.replay.len(), 2);
        assert_eq!(scenario.replay[1].by, "user");
        // One entry is what one action came to, with the action as it was asked for. That
        // one is carried as it is written: nothing reads it against the world.
        assert_eq!(scenario.replay[0].actions.len(), 2);
        assert_eq!(scenario.replay[0].asked, Some(push));
        assert_eq!(scenario.replay[1].asked, None);

        // What would be read against the world again is not for a journal.
        let interpreted = refusal(&with_replay(json!([{
            "at": fs(1), "by": "ai",
            "do": [{ "action": "remove", "what": { "fragment_of": "H1" }, "charge": 0 }]
        }])));
        assert!(
            interpreted.starts_with("replay[0].do[0]: a journal has resolved actions"),
            "{interpreted}"
        );
        let not_a_list = refusal(&with_replay(json!([
            { "at": fs(1), "do": translate, "by": "ai" }
        ])));
        assert!(
            not_a_list.starts_with("replay[0].do is a list of resolved actions"),
            "{not_a_list}"
        );
        assert!(
            interpreted.contains("pause it with an event"),
            "{interpreted}"
        );

        let out_of_order = refusal(&with_replay(json!([
            { "at": fs(2), "do": [translate], "by": "ai" },
            { "at": fs(1), "do": [translate], "by": "ai" }
        ])));
        assert!(
            out_of_order.starts_with("replay[1].at is earlier than the entry before it"),
            "{out_of_order}"
        );
        let nobody = refusal(&with_replay(json!([{ "at": fs(2), "do": [translate] }])));
        assert!(nobody.contains("replay[0].by"), "{nobody}");
    }

    #[test]
    fn a_scenario_starts_from_a_world_or_builds_one() {
        let mut both = two_hydrogens();
        both["world"] = json!({
            "time": fs(0), "charge": 0, "unpaired": 0, "atoms": [],
            "positions": { "unit": "A", "amount": [] },
            "velocities": { "unit": "au", "amount": [] }
        });
        assert!(refusal(&both).contains("not both"));

        // The molecules an `add` may name go with a ready world as well as with a setup.
        let mut world_with_molecules = both.clone();
        world_with_molecules["setup"] = json!([]);
        let scenario = read(&world_with_molecules).unwrap();
        assert!(scenario.molecules.contains_key("h2"));
    }

    #[test]
    fn a_written_scenario_has_only_what_it_holds() {
        let scenario = read(&two_hydrogens()).unwrap();
        let written = WrittenScenario {
            format: FORMAT,
            parameters: BTreeMap::new(),
            model: scenario.model,
            molecules: NamedMolecules::new(),
            world: None,
            setup: Some(Vec::new()),
            events: vec![WrittenEvent {
                name: "the end".into(),
                when: WrittenElapsed {
                    elapsed: Duration::femtoseconds(5.0),
                },
                pause: true,
            }],
            replay: vec![WrittenStep {
                at: Duration::femtoseconds(2.0),
                asked: None,
                actions: vec![ResolvedAction::from_json(
                    &json!({ "action": "set", "thermostat": null }),
                )
                .unwrap()],
                by: "ai".into(),
            }],
            meta: WrittenMeta::default(),
        }
        .to_json();
        assert!(written.get("world").is_none());
        assert_eq!(
            written["replay"][0],
            json!({ "at": fs(2.0), "do": [{ "action": "set", "thermostat": null }], "by": "ai" })
        );
        assert_eq!(
            written["events"][0],
            json!({ "name": "the end", "when": { "elapsed": fs(5.0) }, "pause": true })
        );
        assert_eq!(written["meta"], json!({ "check": {} }));
        // What is written can be read.
        assert!(read(&written).is_ok());
    }
}

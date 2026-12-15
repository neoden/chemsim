//! A scenario: the document a session is started from, and the documents a session writes.
//!
//! Reading has three stages, and each refuses what it cannot make sense of:
//!
//! 1. The parameters are given their values, and every `{ "$param": name }` is replaced.
//! 2. Named molecules are put in where `add` refers to them.
//! 3. The model, the world or its building, and the program are read into their types.
//!
//! What comes out is a [`Scenario`]: everything in it has been checked as far as it can be
//! without a world. A session writes two kinds of scenario back, a saved world and a journal;
//! both are [`WrittenScenario`]s.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::action::{Action, ResolvedAction};
use crate::error::{Error, Result};
use crate::model::Model;
use crate::molecules::{put_in_named_molecules, NamedMolecules};
use crate::parameters::{parameter_values, substitute, ParameterValues};
use crate::program::Program;
use crate::quantity::{Duration, Energy};
use crate::world::WorldSection;

/// The format of scenarios this engine reads and writes.
pub const FORMAT: &str = "chemsim-scenario/1";

/// A scenario, read and checked, ready to be started.
#[derive(Clone, Debug, PartialEq)]
pub struct Scenario {
    pub model: Model,
    pub beginning: WrittenBeginning,
    pub program: Program,
    /// The molecules a live `add` may name, as the scenario's own actions could.
    pub molecules: NamedMolecules,
    /// The values the parameters were given.
    pub parameters: ParameterValues,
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
    program: Option<Value>,
    /// Sets of runs to compare. The engine runs one scenario at a time and does not read them.
    #[allow(dead_code)]
    studies: Option<Value>,
    meta: Option<Value>,
}

impl Scenario {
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
        // `molecules` goes with either: it is what an `add` may name, in the setup, in the
        // program, or live.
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
                        .and_then(|written| setup_action(&written))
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
        let program = match &document.program {
            Some(written) => {
                let written = prepare(written)
                    .map_err(|error| error.in_context("program").as_scenario_error())?;
                Program::from_json(&written)?
            }
            None => Program::default(),
        };

        let record = match document.meta.as_ref().and_then(|meta| meta.get("check")) {
            Some(check) => serde_json::from_value(check.clone())
                .map_err(|error| Error::scenario(format!("meta.check: {error}")))?,
            None => Record::default(),
        };

        Ok(Scenario {
            model,
            beginning,
            program,
            molecules,
            parameters,
            record,
            at_default_values,
        })
    }
}

/// Reads one action of `setup`, which builds the world and so cannot be a mark.
fn setup_action(written: &Value) -> Result<Action> {
    let action = Action::from_json(written)?;
    if matches!(action, Action::Mark(_)) {
        return Err(Error::scenario("marks belong to the program"));
    }
    Ok(action)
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
    pub program: WrittenProgram,
    pub meta: WrittenMeta,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize)]
pub struct WrittenProgram {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<WrittenEnd>,
    pub steps: Vec<WrittenStep>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WrittenEnd {
    pub at: Duration,
}

/// Something done at a time, counted from the start of the run, and by whom.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WrittenStep {
    pub at: Duration,
    #[serde(rename = "do")]
    pub action: WrittenAction,
    pub by: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum WrittenAction {
    Resolved(ResolvedAction),
    Mark(WrittenMark),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WrittenMark {
    /// Always `"mark"`.
    pub op: &'static str,
    pub name: String,
}

impl WrittenAction {
    pub fn mark(name: &str) -> WrittenAction {
        WrittenAction::Mark(WrittenMark {
            op: "mark",
            name: name.to_string(),
        })
    }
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
    use crate::model::tests::example_model_json;
    use crate::program::Trigger;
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
                "engine": example_model_json()["engine"],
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
                { "op": "add", "molecule": "h2", "as": "left", "center": angstrom([0, 0, 0]) },
                {
                    "op": "add", "molecule": "h2", "as": "right",
                    "center": { "unit": "A", "amount": [0, { "$param": "gap" }, 0] }
                },
                { "op": "thermalize", "temperature": kelvin(300), "seed": 7 }
            ],
            "program": { "steps": [], "end": { "at": fs(20) } }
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
        unknown_key["programme"] = json!({});
        assert!(refusal(&unknown_key).contains("programme"));

        let mut wrong_format = two_hydrogens();
        wrong_format["format"] = json!("chemsim-scenario/2");
        assert!(refusal(&wrong_format).contains("format must be"));

        let mut misspelled_selector = two_hydrogens();
        misspelled_selector["setup"][2]["what"] = json!("bonded too H1");
        let message = refusal(&misspelled_selector);
        assert!(message.starts_with("setup[2]: thermalize: "), "{message}");
        assert!(
            message.contains("unknown selector \"bonded too H1\""),
            "{message}"
        );

        let mut unknown_molecule = two_hydrogens();
        unknown_molecule["setup"][0]["molecule"] = json!("water");
        assert!(refusal(&unknown_molecule).starts_with("setup[0]: add: no molecule \"water\""));

        let mut mark_in_setup = two_hydrogens();
        mark_in_setup["setup"][2] = json!({ "op": "mark", "name": "x" });
        assert_eq!(
            refusal(&mark_in_setup),
            "setup[2]: marks belong to the program"
        );
    }

    #[test]
    fn the_program_is_checked_when_the_scenario_is_read() {
        let with_step = |step: Value| {
            let mut scenario = two_hydrogens();
            scenario["program"] = json!({ "steps": [step], "end": { "at": fs(20) } });
            scenario
        };
        let wrong_number =
            with_step(json!({ "at": fs(2), "do": { "op": "set", "dynamics": { "dt": "fast" } } }));
        let message = refusal(&wrong_number);
        assert!(
            message
                .contains("program.steps[0].do: set: dynamics.dt: a time is written with its unit"),
            "{message}"
        );

        let wrong_selector = with_step(json!({
            "when": { "ask": ["distance", "left", "nearest H right"], "below": angstrom(1) },
            "do": { "op": "mark", "name": "close" }
        }));
        assert!(refusal(&wrong_selector).contains("program.steps[0].when"));

        let named = with_step(json!({
            "at": fs(2),
            "do": {
                "op": "add", "molecule": "h2", "as": "third", "center": angstrom([0, 9, 0])
            }
        }));
        let scenario = read(&named).unwrap();
        assert!(matches!(
            scenario.program.steps[0].trigger,
            Trigger::AtTime { .. }
        ));
        assert!(matches!(
            scenario.program.steps[0].actions[0],
            Action::Add(_)
        ));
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
            program: WrittenProgram {
                end: Some(WrittenEnd {
                    at: Duration::femtoseconds(5.0),
                }),
                steps: vec![WrittenStep {
                    at: Duration::femtoseconds(2.0),
                    action: WrittenAction::mark("close"),
                    by: "ai".into(),
                }],
            },
            meta: WrittenMeta::default(),
        }
        .to_json();
        assert!(written.get("world").is_none());
        assert_eq!(
            written["program"]["steps"][0],
            json!({ "at": fs(2.0), "do": { "op": "mark", "name": "close" }, "by": "ai" })
        );
        assert_eq!(written["meta"], json!({ "check": {} }));
        // What is written can be read.
        assert!(read(&written).is_ok());
    }
}

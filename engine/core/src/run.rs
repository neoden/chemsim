//! A run: what has happened since a session started, and whether it goes on.
//!
//! The run keeps two records that must not be confused. The **events** are what the engine
//! noticed: a bond formed, the composition changed, an event somebody named happened. The
//! **journal** is what was done to the world, by whom: what was asked for, and what it came
//! to, resolved. Neither is part of the world.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use crate::action::ResolvedAction;
use crate::model::Model;
use crate::parameters::ParameterValues;
use crate::quantity::Energy;
use crate::shape::{Definition, Described, Field, Kind};
use crate::world::{Moment, WorldSection};

/// Whether a run goes on, and if not, why.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum RunState {
    /// The run can go on: the next boundary can be taken. It says nothing of whether time is
    /// passing now: a run stands still between two calls and is ready all the same.
    Ready,
    /// Events that pause the run have happened: it is paused on these, by their names. The
    /// world stands at the boundary they happened at, to be looked at and acted on; the run
    /// goes on when it is told to (`Session::resume`).
    Paused { on: Vec<String> },
    /// The calculator failed on a step. The world stands at its last boundary. The same step
    /// can be tried again, usually after something has been changed (a higher electronic
    /// temperature, say): see `Session::retry_after_stall`.
    Stalled { failure: String },
    /// The run cannot go on: an action of the journal it replays does not fit the world, or
    /// an event asks what cannot be asked of this world.
    Failed { failure: String },
}

impl RunState {
    pub fn is_ready(&self) -> bool {
        matches!(self, RunState::Ready)
    }
}

/// How the state of a run is written: `state`, and what goes with it.
pub const STATE: &[Field] = &[
    Field::required(
        "state",
        Kind::OneOf(&["ready", "paused", "stalled", "failed"]),
        "ready: nothing stops the run, and `run` lets it go on. paused: events that pause the run happened; `resume`, \
         then `run`. stalled: the calculator failed on a step; `set` a setting of the \
         calculator, `retry`, then `run`. failed: the run cannot go on",
    ),
    Field::optional(
        "on",
        Kind::List(&Kind::Text),
        "with paused: the names of the events the run paused on",
    ),
    Field::optional(
        "failure",
        Kind::Text,
        "with stalled and failed: what went wrong",
    ),
];

const AT_ABOUT: &str = "the boundary it was noticed at";
const BONDED_ATOMS: Kind = Kind::ListOf(&Kind::Text, 2);

const BOND_FORMED: &[Field] = &[
    Field::required("at", Moment::KIND, AT_ABOUT),
    Field::required("type", Kind::OneOf(&["bond-formed"]), "a bond formed"),
    Field::required("atoms", BONDED_ATOMS, "the ids of the two atoms"),
];

const BOND_BROKEN: &[Field] = &[
    Field::required("at", Moment::KIND, AT_ABOUT),
    Field::required("type", Kind::OneOf(&["bond-broken"]), "a bond broke"),
    Field::required("atoms", BONDED_ATOMS, "the ids of the two atoms"),
];

const COMPOSITION_CHANGED: &[Field] = &[
    Field::required("at", Moment::KIND, AT_ABOUT),
    Field::required(
        "type",
        Kind::OneOf(&["composition"]),
        "the molecules of the world are not what they were",
    ),
    Field::required(
        "from",
        Kind::Text,
        "the composition before, like \"H3N + BH3\"",
    ),
    Field::required("to", Kind::Text, "the composition now"),
];

const NAMED_EVENT_HAPPENED: &[Field] = &[
    Field::required("at", Moment::KIND, AT_ABOUT),
    Field::required(
        "type",
        Kind::OneOf(&["named"]),
        "an event that was watched for happened: its condition came true",
    ),
    Field::required("name", Kind::Text, "the name of the event"),
    Field::optional(
        "held_since",
        Moment::KIND,
        "for a condition that had to hold for a while: since when it had held",
    ),
];

const ENGINE_FAILED: &[Field] = &[
    Field::required("at", Moment::KIND, AT_ABOUT),
    Field::required(
        "type",
        Kind::OneOf(&["engine-failed"]),
        "the calculator failed and the world stayed at its last boundary",
    ),
    Field::required("error", Kind::Text, "what the calculator said"),
    Field::required(
        "converged",
        Kind::YesNo,
        "false: the electrons did not converge, and other settings of the calculator may help",
    ),
];

const ELECTRONS_RESTARTED: &[Field] = &[
    Field::required("at", Moment::KIND, AT_ABOUT),
    Field::required(
        "type",
        Kind::OneOf(&["electrons-restarted"]),
        "the energy of a step changed by more than the forces explain: the calculator had \
         gone over to another solution for the electrons. The step was computed again from \
         scratch and the run goes on with that; what was run before it may have been run on \
         the wrong solution",
    ),
    Field::required(
        "jump",
        <Energy>::KIND,
        "how far the change of the energy was from what the forces say",
    ),
    Field::required(
        "agrees_now",
        Kind::YesNo,
        "whether the energy computed from scratch agrees with the forces. false: it was the \
         solution before this step that was the odd one, or the energy itself jumps here",
    ),
];

fn forms_of_an_event() -> Kind {
    Kind::Either(&[
        Kind::Object(BOND_FORMED),
        Kind::Object(BOND_BROKEN),
        Kind::Object(COMPOSITION_CHANGED),
        Kind::Object(NAMED_EVENT_HAPPENED),
        Kind::Object(ELECTRONS_RESTARTED),
        Kind::Object(ENGINE_FAILED),
    ])
}

/// How something the engine noticed is written.
pub const EVENT: Definition = Definition {
    name: "event",
    about: "Something the engine noticed on a step or after an action: `type` says what.",
    kind: forms_of_an_event,
};

/// How an entry of the journal is written.
pub const JOURNAL_ENTRY: &[Field] = &[
    Field::required("at", Moment::KIND, "the boundary it was done at"),
    Field::required("by", Kind::Text, "who did it"),
    Field::optional(
        "asked",
        Kind::Anything,
        "the action as it was asked for, as it was written: a push with an energy, where          `do` has the velocity of every atom. It tells what was meant; it is not done again",
    ),
    Field::required(
        "do",
        Kind::List(&Kind::Defined(&crate::action::ACTION)),
        "what it came to: resolved actions, with explicit atoms and amounts, in their order",
    ),
];

/// Something the engine noticed on a step.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Event {
    pub at: Moment,
    #[serde(flatten)]
    pub kind: EventKind,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum EventKind {
    BondFormed {
        atoms: [String; 2],
    },
    BondBroken {
        atoms: [String; 2],
    },
    /// The fragments of the world are not what they were.
    Composition {
        from: String,
        to: String,
    },
    /// An event somebody named (see [`crate::events`]) happened: its condition came true.
    Named {
        name: String,
        /// For a condition that had to hold for a while: since when it had held.
        #[serde(skip_serializing_if = "Option::is_none")]
        held_since: Option<Moment>,
    },
    /// The energy of a step changed by more than the forces explain: the calculator had gone
    /// over to another solution for the electrons. The step was computed again from scratch,
    /// and the run goes on with that.
    ElectronsRestarted {
        /// How far the change of the energy was from what the forces say.
        jump: Energy,
        /// Whether the energy computed from scratch agrees with the forces.
        agrees_now: bool,
    },
    /// The calculator failed and the world stayed at its last boundary.
    EngineFailed {
        error: String,
        /// `false`: the electronic problem did not converge.
        converged: bool,
    },
}

/// One thing done to the world: what was asked for, and what it came to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct JournalEntry {
    pub at: Moment,
    /// Who did it: `scenario`, `user`, `ai`, or a client's name.
    pub by: String,
    /// The action as it was asked for, as it was written. It tells what was meant (a push
    /// with an energy) and is never done again: a replay does `actions`. `None` where
    /// nothing says: the building of a world by its scenario, and the entries of a replayed
    /// journal that does not have it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked: Option<Value>,
    /// What it came to: the resolved actions that changed the world, in their order.
    #[serde(rename = "do")]
    pub actions: Vec<ResolvedAction>,
}

/// What happened at one boundary between two steps.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Boundary {
    pub at: Moment,
    /// What the engine noticed: on the step that led here, from what was replayed here, and
    /// the named events that happened here.
    pub events: Vec<Event>,
    /// What was done here by the journal the run replays.
    pub applied: Vec<JournalEntry>,
    /// What could not be told here, and the run goes on all the same: a question of an
    /// event that the calculator failed on, or that has no answer in the world as it is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    /// The state of the run after this boundary.
    #[serde(flatten)]
    pub run: RunState,
}

/// What a run began with: enough to tell its whole history as a scenario.
#[derive(Clone, Debug, PartialEq)]
pub struct Beginning {
    pub model: Model,
    /// The world it started from, if the scenario gave one.
    pub world: Option<WorldSection>,
    /// Otherwise the building of the world, resolved.
    pub setup: Vec<ResolvedAction>,
    pub parameters: ParameterValues,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub(crate) beginning: Beginning,
    pub(crate) started_at: Moment,
    /// The named events that have happened, each with its moment.
    pub(crate) happened: BTreeMap<String, Moment>,
    pub(crate) events: Vec<Event>,
    pub(crate) journal: Vec<JournalEntry>,
    pub(crate) state: RunState,
}

impl Run {
    pub(crate) fn new(beginning: Beginning, started_at: Moment) -> Run {
        let journal = beginning
            .setup
            .iter()
            .map(|resolved| JournalEntry {
                at: started_at,
                by: "scenario".into(),
                asked: None,
                actions: vec![resolved.clone()],
            })
            .collect();
        Run {
            beginning,
            started_at,
            happened: BTreeMap::new(),
            events: Vec::new(),
            journal,
            state: RunState::Ready,
        }
    }

    pub fn state(&self) -> &RunState {
        &self.state
    }

    /// The named events that have happened, each with its moment.
    pub fn happened(&self) -> &BTreeMap<String, Moment> {
        &self.happened
    }

    /// Everything the engine has noticed, in order.
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// Everything done to the world, the building of it first.
    pub fn journal(&self) -> &[JournalEntry] {
        &self.journal
    }

    /// The journal entries made after the world was built.
    pub fn entries_after_setup(&self) -> &[JournalEntry] {
        &self.journal[self.beginning.setup.len()..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quantity::written::fs;
    use serde_json::json;

    #[test]
    fn events_are_written_flat() {
        let at = Moment {
            step: 4,
            time_fs: 2.0,
        };
        let event = Event {
            at,
            kind: EventKind::BondFormed {
                atoms: ["N1".into(), "B1".into()],
            },
        };
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            json!({
                "at": { "step": 4, "time": fs(2.0) },
                "type": "bond-formed",
                "atoms": ["N1", "B1"]
            })
        );

        let named = Event {
            at,
            kind: EventKind::Named {
                name: "bonded".into(),
                held_since: None,
            },
        };
        assert_eq!(
            serde_json::to_value(&named).unwrap(),
            json!({ "at": { "step": 4, "time": fs(2.0) }, "type": "named", "name": "bonded" })
        );
    }

    #[test]
    fn the_state_of_a_run_says_why_it_stopped() {
        assert_eq!(
            serde_json::to_value(RunState::Ready).unwrap(),
            json!({ "state": "ready" })
        );
        let stalled = RunState::Stalled {
            failure: "did not converge".into(),
        };
        assert_eq!(
            serde_json::to_value(&stalled).unwrap(),
            json!({ "state": "stalled", "failure": "did not converge" })
        );
        assert!(!stalled.is_ready());
        let paused = RunState::Paused {
            on: vec!["bonded".into()],
        };
        assert_eq!(
            serde_json::to_value(&paused).unwrap(),
            json!({ "state": "paused", "on": ["bonded"] })
        );
        assert!(!paused.is_ready());
    }
}

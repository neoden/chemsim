//! A run: how far the program of a scenario has got, and what has happened.
//!
//! The run keeps two records that must not be confused. The **events** are what the engine
//! noticed: a bond formed, the composition changed. The **journal** is what was done to the
//! world, by whom, resolved. The program is the intention of an experiment; the journal is
//! what actually happened. Neither is part of the world.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::action::ResolvedAction;
use crate::model::Model;
use crate::parameters::ParameterValues;
use crate::program::StepState;
use crate::world::{Moment, WorldSection};

/// Whether a run goes on, and if not, why.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum RunState {
    /// The next boundary can be taken.
    Running,
    /// The end the program names has come.
    Ended,
    /// The calculator failed on a step. The world stands at its last boundary. The same step
    /// can be tried again, usually after something has been changed (a higher electronic
    /// temperature, say): see `Session::retry_after_stall`.
    Stalled { failure: String },
    /// An action of the program could not be carried out. The run cannot go on.
    Failed { failure: String },
}

impl RunState {
    pub fn is_running(&self) -> bool {
        matches!(self, RunState::Running)
    }
}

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
    /// The pieces of the world are not what they were.
    Composition {
        from: String,
        to: String,
    },
    /// The calculator failed and the world stayed at its last boundary.
    EngineFailed {
        error: String,
        /// `false`: the electronic problem did not converge.
        converged: bool,
    },
}

/// One thing done to the world, or one mark made.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct JournalEntry {
    pub at: Moment,
    /// Who did it: `scenario`, `user`, `ai`, or a client's name.
    pub by: String,
    #[serde(flatten)]
    pub done: Done,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Done {
    #[serde(rename = "do")]
    Action(ResolvedAction),
    #[serde(rename = "mark")]
    Mark(String),
}

/// A step of the program whose condition came true, or whose deadline passed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Triggered {
    /// The number of the step in the program.
    pub condition: usize,
    /// For a condition that had to hold for a while: when it began to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub began_at: Option<Moment>,
    /// The deadline passed and `else` was done.
    #[serde(rename = "else", skip_serializing_if = "is_false")]
    pub deadline_passed: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// What happened at one boundary between two steps.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Boundary {
    pub at: Moment,
    /// What the engine noticed: on the step that led here, and from what the program did here.
    pub events: Vec<Event>,
    pub triggered: Vec<Triggered>,
    /// What the program did here.
    pub applied: Vec<JournalEntry>,
    /// What the program could not do or tell here, and the run goes on all the same: a
    /// question the calculator failed on, an action that was left out because the world is
    /// not as it was planned (a mark made already, an atom that has left).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    /// The state of the run after this boundary.
    #[serde(flatten)]
    pub run: RunState,
}

/// How far one step of the program has got.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct StepProgress {
    /// Where the step stands (see [`crate::program::after_a_look`]).
    pub state: StepState,
    /// Since when each question of its condition has held (see `Condition::look`).
    pub since: BTreeMap<String, Moment>,
    /// What could not be asked or told at the last boundary. It is reported when it
    /// changes, not at every boundary it lasts.
    pub troubles: Vec<String>,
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
    /// One for each step of the program.
    pub(crate) progress: Vec<StepProgress>,
    pub(crate) marks: BTreeMap<String, Moment>,
    pub(crate) events: Vec<Event>,
    pub(crate) journal: Vec<JournalEntry>,
    /// The run was told to go on after the end its program names came. The end no longer
    /// counts.
    pub(crate) past_the_end: bool,
    pub(crate) state: RunState,
}

impl Run {
    pub(crate) fn new(beginning: Beginning, program_steps: usize, started_at: Moment) -> Run {
        let journal = beginning
            .setup
            .iter()
            .map(|resolved| JournalEntry {
                at: started_at,
                by: "scenario".into(),
                done: Done::Action(resolved.clone()),
            })
            .collect();
        Run {
            beginning,
            started_at,
            progress: vec![StepProgress::default(); program_steps],
            marks: BTreeMap::new(),
            events: Vec::new(),
            journal,
            past_the_end: false,
            state: RunState::Running,
        }
    }

    pub fn state(&self) -> &RunState {
        &self.state
    }

    /// The marks made so far, each at the first moment it was made.
    pub fn marks(&self) -> &BTreeMap<String, Moment> {
        &self.marks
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
    fn events_and_journal_entries_are_written_flat() {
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

        let mark = JournalEntry {
            at,
            by: "ai".into(),
            done: Done::Mark("bonded".into()),
        };
        assert_eq!(
            serde_json::to_value(&mark).unwrap(),
            json!({ "at": { "step": 4, "time": fs(2.0) }, "by": "ai", "mark": "bonded" })
        );
    }

    #[test]
    fn the_state_of_a_run_says_why_it_stopped() {
        assert_eq!(
            serde_json::to_value(RunState::Running).unwrap(),
            json!({ "state": "running" })
        );
        let stalled = RunState::Stalled {
            failure: "did not converge".into(),
        };
        assert_eq!(
            serde_json::to_value(&stalled).unwrap(),
            json!({ "state": "stalled", "failure": "did not converge" })
        );
        assert!(!stalled.is_running());
    }
}

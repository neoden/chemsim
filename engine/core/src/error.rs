//! What the engine says when it refuses something.

use std::fmt;

/// Where a refusal comes from. The engine treats them alike; the kind is for whoever reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The scenario itself is wrong: its format, model, parameters or events.
    Scenario,
    /// An action could not be carried out on the world as it is.
    Action,
    /// A selector, a point or an axis names nothing, or more than it may.
    Selector,
    /// The calculator failed.
    Calculator,
}

/// What a refusal means for whoever was refused. Where it came from ([`ErrorKind`]) does not
/// tell that, and it is what decides what to do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consequence {
    /// What was asked is wrong, and will be as wrong the next time: a name the world never
    /// had, a field that does not exist, a unit of another kind. The author must change it.
    Mistake,
    /// What was asked is well formed, and cannot be done as the world is now: the atom it
    /// names has left, a placement would bond what was not meant to. Nobody wrote anything wrong.
    NotNow,
    /// The engine could not compute. The same request may be answered the next time.
    EngineFailed,
}

/// A refusal: what is wrong, in words meant for the one who asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub kind: ErrorKind,
    pub consequence: Consequence,
    pub message: String,
    /// The atoms a selector matched where exactly one was needed.
    pub candidates: Vec<String>,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    fn new(kind: ErrorKind, message: impl Into<String>) -> Error {
        // What the calculator could not do it may do the next time; everything else is a
        // mistake unless the place that refuses says otherwise (see `not_now`).
        let consequence = match kind {
            ErrorKind::Calculator => Consequence::EngineFailed,
            _ => Consequence::Mistake,
        };
        Error {
            kind,
            consequence,
            message: message.into(),
            candidates: Vec::new(),
        }
    }

    pub fn scenario(message: impl Into<String>) -> Error {
        Error::new(ErrorKind::Scenario, message)
    }

    pub fn action(message: impl Into<String>) -> Error {
        Error::new(ErrorKind::Action, message)
    }

    pub fn selector(message: impl Into<String>) -> Error {
        Error::new(ErrorKind::Selector, message)
    }

    pub fn calculator(message: impl Into<String>) -> Error {
        Error::new(ErrorKind::Calculator, message)
    }

    pub fn with_candidates(mut self, candidates: Vec<String>) -> Error {
        self.candidates = candidates;
        self
    }

    /// The same refusal, as one of something that cannot be done as the world is now.
    pub fn not_now(mut self) -> Error {
        self.consequence = Consequence::NotNow;
        self
    }

    /// The same refusal with words in front of it that say where it happened.
    pub fn in_context(mut self, context: &str) -> Error {
        self.message = format!("{context}: {}", self.message);
        self
    }

    /// The same refusal as one of a scenario (its setup, its events).
    pub fn as_scenario_error(mut self) -> Error {
        self.kind = ErrorKind::Scenario;
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

/// A refusal of what is well formed and does not fit the world as it stands: a selector that
/// matches no atom now, a placement that would bond. Whether it fits depends on where the
/// atoms are, so nobody wrote anything wrong ([`Consequence::NotNow`]).
pub fn as_the_world_is(message: impl Into<String>) -> Error {
    Error::selector(message).not_now()
}

/// As [`require`], for a condition that depends on the world as it stands.
pub fn require_of_the_world(condition: bool, message: impl FnOnce() -> String) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::action(message()).not_now())
    }
}

/// Refuses with an action error unless the condition holds.
pub fn require(condition: bool, message: impl FnOnce() -> String) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::action(message()))
    }
}

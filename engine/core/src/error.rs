//! What the engine says when it refuses something.

use std::fmt;

/// Where a refusal comes from. The engine treats them alike; the kind is for whoever reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The scenario itself is wrong: its format, model, parameters or program.
    Scenario,
    /// An action could not be carried out on the world as it is.
    Action,
    /// A selector, a point or an axis names nothing, or more than it may.
    Selector,
    /// The calculator failed.
    Calculator,
}

/// A refusal: what is wrong, in words meant for the one who asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
    /// The atoms a selector matched where exactly one was needed.
    pub candidates: Vec<String>,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    fn new(kind: ErrorKind, message: impl Into<String>) -> Error {
        Error {
            kind,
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

    /// The same refusal with words in front of it that say where it happened.
    pub fn in_context(mut self, context: &str) -> Error {
        self.message = format!("{context}: {}", self.message);
        self
    }

    /// The same refusal as one of a scenario (its setup, its program).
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

/// Refuses with an action error unless the condition holds.
pub fn require(condition: bool, message: impl FnOnce() -> String) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::action(message()))
    }
}

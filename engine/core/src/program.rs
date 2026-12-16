//! The program of a scenario: what happens after the start.
//!
//! A program is a list of steps and, optionally, an end. Each step says when it happens and
//! what to do then:
//!
//! - `at`: at a time;
//! - `after_mark` + `plus`: some time after a mark was made;
//! - `when`: once a condition holds. It happens a single time; with `repeat` it happens
//!   every time the condition becomes true again. With `within` there is a deadline for it
//!   to become true the first time; if it has not by then, `else` is done instead and the
//!   step is over.
//!
//! Every time is a quantity, `{ "unit": "fs", "amount": 40 }`, and **every time in a program
//! is counted from the start of the run**: `at`, `within` and the `at` of the end. A program
//! is the plan of an experiment from the moment it begins, and
//! what the clock of the world shows then (a world may be loaded with hours behind it) is none
//! of its business.
//!
//! A step may say who did it (`by`). The journal of a run is written with it, so that a
//! replayed run keeps the authors of its actions; a step that does not say is the scenario's.
//!
//! A condition asks the engine a query and compares the answer (`is`, `below`, `above`),
//! optionally requiring it to hold for `hold` without a break. The limit of `below` and
//! `above` is a quantity where the answer is one, in any unit of its kind: a distance may be
//! compared to `{ "unit": "bohr", "amount": 5 }`. Conditions combine with
//! `all`, `any` and `not`.
//!
//! The program is checked once, at the start: a program that exists can be run.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::action::Action;
use crate::bonds::pieces_of_composition;
use crate::calculator::Calculators;
use crate::error::{Consequence, Error, Result};
use crate::fields::{field_name, Fields};
use crate::integrate::Calculation;
use crate::quantity::{self, Duration};
use crate::query::{ask, Fact, Part, Query, Shape};
use crate::world::{Moment, World};

/// Times in a program are met at the first boundary not earlier than them; this much slack,
/// in femtoseconds, absorbs the rounding of the world's clock.
const TIME_SLACK_FS: f64 = 1e-6;

/// Whether the world's time has reached a time of the program.
pub fn time_has_come(now_fs: f64, wanted_fs: f64) -> bool {
    now_fs >= wanted_fs - TIME_SLACK_FS
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Program {
    pub steps: Vec<ProgramStep>,
    pub end: Option<End>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProgramStep {
    pub trigger: Trigger,
    pub actions: Vec<Action>,
    /// Who the actions are by, if the step says: they go into the journal under this name.
    pub by: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trigger {
    /// This long after the start of the run.
    AtTime {
        at_fs: f64,
    },
    AfterMark {
        mark: String,
        plus_fs: f64,
    },
    When {
        condition: Condition,
        /// Happen a single time, rather than every time the condition becomes true again.
        /// Written the other way round: `"repeat": true` is `once: false`.
        once: bool,
        deadline: Option<Deadline>,
    },
}

/// A time, from the start of the run, by which a condition must have come true at least
/// once. If it has, the deadline is met and nothing more comes of it; the step goes on as it
/// would without one. If it has not, `else` is done and the step is over.
#[derive(Clone, Debug, PartialEq)]
pub struct Deadline {
    pub within_fs: f64,
    /// What to do if it has not.
    pub otherwise: Vec<Action>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
    Ask(Question),
}

/// A query with what its answer is compared to.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub query: Query,
    /// The query as it was written, for messages.
    pub written: Value,
    /// Compare this field of the answer rather than the answer itself.
    pub field: Option<String>,
    pub test: Test,
    /// The test must hold this long without a break.
    pub hold_fs: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Test {
    /// Yes, or no: `"is": true`.
    IsYes(bool),
    /// This plain number: `"is": 1` for a charge.
    IsNumber(f64),
    /// This text.
    IsText(String),
    /// The same composition as this, however either is written: how many pieces of each
    /// formula. `"NH3 + BH3"` is the composition the engine writes `"H3N + BH3"`.
    IsComposition(BTreeMap<String, usize>),
    Below(Limit),
    Above(Limit),
}

/// What an answer is compared to: an amount of some kind, or a plain number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    /// What it measures (`"a length"`), or `None` for a plain number such as a charge.
    pub measures: Option<&'static str>,
    /// The amount in the engine's own unit of that kind.
    pub amount: f64,
}

/// What a condition compares: the answer of its query, or the field of the answer it names.
/// It is known before the query is asked. A field the answer does not have is refused.
fn compared_part(query: &Query, field: Option<&str>) -> std::result::Result<Part, String> {
    let kind = query.kind();
    match (query.shape(), field) {
        (Shape::NotForConditions, _) => Err(format!(
            "a condition cannot ask for \"{kind}\": it is about the session, not the world"
        )),
        (Shape::One(part), None) => Ok(part),
        (Shape::One(_), Some(field)) => Err(format!(
            "the answer to \"{kind}\" has no fields, and no \"{field}\""
        )),
        // The whole object: nothing can be compared with it.
        (Shape::Fields(_) | Shape::ByAtom(_), None) => Ok(Part::Other),
        (Shape::ByAtom(part), Some(_)) => Ok(part),
        (Shape::Fields(fields), Some(field)) => {
            let found = fields.iter().find(|(name, _)| *name == field);
            match found {
                Some((_, part)) => Ok(*part),
                None => {
                    let names: Vec<&str> = fields.iter().map(|(name, _)| *name).collect();
                    Err(format!(
                        "the answer to \"{kind}\" has no field \"{field}\"; it has: {}",
                        names.join(", ")
                    ))
                }
            }
        }
    }
}

/// What a part of an answer is, in words for a refusal.
fn name_of_part(part: Part) -> &'static str {
    match part {
        Part::Quantity(measures) => measures,
        Part::Number => "a plain number",
        Part::YesNo => "yes or no",
        Part::Text => "a text",
        Part::Other => "a list or an object",
    }
}

impl Limit {
    /// Reads a quantity, or a plain number.
    fn of(written: &Value) -> Option<Limit> {
        if let Some((measures, amount)) = quantity::in_engine_units(written) {
            return Some(Limit {
                measures: Some(measures),
                amount,
            });
        }
        let amount = written.as_f64().filter(|number| number.is_finite())?;
        Some(Limit {
            measures: None,
            amount,
        })
    }

    fn kind(&self) -> &'static str {
        self.measures.unwrap_or("a plain number")
    }
}

impl Test {
    /// Reads the test of a condition against what the condition compares. A test that
    /// could never hold for that (a text for a yes or no, a length for an energy) is
    /// refused here, when the program is read.
    fn from_json(
        fields: &Written,
        query: &Query,
        compared: Part,
    ) -> std::result::Result<Test, String> {
        let tests_given = ["is", "below", "above"]
            .iter()
            .filter(|key| fields.contains_key(**key))
            .count();
        if tests_given != 1 {
            return Err("a condition has exactly one of is, below, above".into());
        }
        let what = name_of_part(compared);
        let kind = query.kind();

        if let Some(expected) = fields.get("is") {
            let wrong = |takes: &str| {
                format!(
                    "what \"{kind}\" gives here is {what}: \"is\" takes {takes}, not {expected}"
                )
            };
            return match compared {
                Part::YesNo => match expected {
                    Value::Bool(yes) => Ok(Test::IsYes(*yes)),
                    _ => Err(wrong("true or false")),
                },
                Part::Number => match expected.as_f64() {
                    Some(number) => Ok(Test::IsNumber(number)),
                    None => Err(wrong("a number")),
                },
                Part::Text if matches!(query, Query::Composition) => {
                    // Formulas are compared by what they say, so one that is no formula is
                    // told at once instead of never matching.
                    let pieces = expected.as_str().and_then(pieces_of_composition);
                    pieces.map(Test::IsComposition).ok_or_else(|| {
                        format!(
                            "{expected} is not a composition: write formulas joined by \" + \", \
                             like \"NH3 + BH3\" or \"2 H2O\""
                        )
                    })
                }
                Part::Text => match expected {
                    Value::String(text) => Ok(Test::IsText(text.clone())),
                    _ => Err(wrong("a text")),
                },
                Part::Quantity(_) => Err(format!(
                    "what \"{kind}\" gives here is {what}, and two amounts are never exactly \
                     equal: use below or above"
                )),
                Part::Other => Err(format!(
                    "what \"{kind}\" gives here is {what}, which cannot be compared: name a \
                     field of it with \"field\""
                )),
            };
        }

        let key = if fields.contains_key("below") {
            "below"
        } else {
            "above"
        };
        let limit = Limit::of(&fields[key]).ok_or_else(|| {
            format!(
                "{key} takes a quantity, {{ \"unit\": \"A\", \"amount\": 2.5 }}, or a plain \
                 number where the answer is one"
            )
        })?;
        let fits = match compared {
            Part::Quantity(measures) => limit.measures == Some(measures),
            Part::Number => limit.measures.is_none(),
            Part::YesNo | Part::Text | Part::Other => false,
        };
        if !fits {
            // A whole object has amounts in it: say which one is meant.
            let advice = match compared {
                Part::Other => ": name a field of it with \"field\"",
                _ => "",
            };
            return Err(format!(
                "{key} is {} and what \"{kind}\" gives here is {what}{advice}",
                limit.kind()
            ));
        }
        if key == "below" {
            Ok(Test::Below(limit))
        } else {
            Ok(Test::Above(limit))
        }
    }

    /// Whether what was found passes the test. A value that is not there is not for this
    /// function: it neither passes nor fails (see `Question::look`).
    fn passes(&self, found: &Fact) -> std::result::Result<bool, String> {
        let not_what_was_read = || format!("the answer is {found:?}, not what the test is for");
        match (self, found) {
            (Test::IsYes(expected), Fact::YesNo(yes)) => Ok(yes == expected),
            (Test::IsNumber(expected), Fact::Number(number)) => Ok(number == expected),
            (Test::IsText(expected), Fact::Text(text)) => Ok(text == expected),
            (Test::IsComposition(expected), Fact::Text(text)) => {
                Ok(pieces_of_composition(text).as_ref() == Some(expected))
            }
            (Test::Below(limit), Fact::Quantity { measures, amount })
                if limit.measures == Some(*measures) =>
            {
                Ok(*amount < limit.amount)
            }
            (Test::Above(limit), Fact::Quantity { measures, amount })
                if limit.measures == Some(*measures) =>
            {
                Ok(*amount > limit.amount)
            }
            (Test::Below(limit), Fact::Number(number)) if limit.measures.is_none() => {
                Ok(*number < limit.amount)
            }
            (Test::Above(limit), Fact::Number(number)) if limit.measures.is_none() => {
                Ok(*number > limit.amount)
            }
            _ => Err(not_what_was_read()),
        }
    }
}

/// What looking at a condition gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Holds,
    DoesNot,
    /// It cannot be told: the calculator failed on a question, or the question has no
    /// answer in the world as it is (an atom it asks about has left, a value it compares is
    /// not there). It is neither a yes nor a no, and nothing may treat it as either: `not`
    /// of it is unknown too, a step does not fire on it, an `else` is not done for it.
    Unknown,
}

/// How far a step of the program has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    /// Its condition was not holding when it was last known. `has_come`: it has held
    /// before, so its deadline, if it has one, is met for good.
    Waiting { has_come: bool },
    /// Its condition was holding when it was last known, and the step was done for that.
    /// Only a step that repeats is ever here: it waits for the condition to stop holding.
    Holding,
    /// It will not happen again.
    Over,
}

impl Default for StepState {
    fn default() -> StepState {
        StepState::Waiting { has_come: false }
    }
}

/// What a step of the program is to do at a boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Nothing,
    /// Its `do`.
    TheStep,
    /// Its `else`: the deadline passed and the condition never came.
    TheElse,
}

/// What a step becomes, and what it is to do, after one look at its condition.
///
/// This is the whole of how a `when` step behaves, and it has no other inputs:
///
/// - Not knowing changes nothing. A step that cannot tell stays as it is and does nothing,
///   deadline or no deadline: its `else` is for a condition known not to have come.
/// - The step is done when its condition is found holding after not holding.
/// - Then a step that repeats waits for the condition to stop holding; another is over.
/// - The `else` is done when the deadline has passed and the condition is known not to hold
///   and has never held. Then the step is over.
pub fn after_a_look(
    state: StepState,
    seen: Seen,
    repeats: bool,
    deadline_has_passed: bool,
) -> (StepState, Due) {
    match (state, seen) {
        (StepState::Over, _) => (StepState::Over, Due::Nothing),
        (state, Seen::Unknown) => (state, Due::Nothing),

        (StepState::Waiting { .. }, Seen::Holds) if repeats => (StepState::Holding, Due::TheStep),
        (StepState::Waiting { .. }, Seen::Holds) => (StepState::Over, Due::TheStep),
        (StepState::Waiting { has_come: false }, Seen::DoesNot) if deadline_has_passed => {
            (StepState::Over, Due::TheElse)
        }
        (StepState::Waiting { has_come }, Seen::DoesNot) => {
            (StepState::Waiting { has_come }, Due::Nothing)
        }

        (StepState::Holding, Seen::Holds) => (StepState::Holding, Due::Nothing),
        (StepState::Holding, Seen::DoesNot) => {
            (StepState::Waiting { has_come: true }, Due::Nothing)
        }
    }
}

/// When a run is over. Its time is counted from the start of the run.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    AtTime {
        fs: f64,
    },
    AfterMark {
        mark: String,
        plus_fs: f64,
    },
    /// Whichever comes first.
    Any(Vec<End>),
}

impl Program {
    /// Every action the program may do: those of the steps and those of their `else`.
    fn actions(&self) -> impl Iterator<Item = &Action> {
        self.steps.iter().flat_map(|step| {
            let otherwise: &[Action] = match &step.trigger {
                Trigger::When {
                    deadline: Some(deadline),
                    ..
                } => &deadline.otherwise,
                _ => &[],
            };
            step.actions.iter().chain(otherwise)
        })
    }

    /// Checks every name the program refers to against the world it starts in.
    ///
    /// A name must be an atom or a fragment the world has at the start, or a fragment the
    /// program itself adds, under the name it gives with `as`. Anything else is refused
    /// here, before a step is taken: a slip of the pen, or an atom the program expects one
    /// of its own `add`s to bring. The engine names new atoms by what the world has had, so
    /// the program cannot know those names if anybody else adds atoms too; it names what it
    /// adds through the fragment (`"H from third"`).
    pub fn check_names(&self, world: &World) -> Result<()> {
        for (number, step) in self.steps.iter().enumerate() {
            let place = format!("program.steps[{number}]");
            let mut names: Vec<(String, &str)> = Vec::new();
            for action in &step.actions {
                for name in action.names() {
                    names.push((format!("{place}.do"), name));
                }
            }
            if let Trigger::When {
                condition,
                deadline,
                ..
            } = &step.trigger
            {
                for name in condition.names() {
                    names.push((format!("{place}.when"), name));
                }
                for action in deadline.iter().flat_map(|deadline| &deadline.otherwise) {
                    for name in action.names() {
                        names.push((format!("{place}.else"), name));
                    }
                }
            }
            for (place, name) in names {
                let is_in_the_world = world.name_like(name) == Some(name);
                if is_in_the_world || self.names_fragment_exactly(name) {
                    continue;
                }
                let advice = match world.name_like(name) {
                    Some(known) => format!(" The world has {known}."),
                    None => String::new(),
                };
                return Err(Error::scenario(format!(
                    "{place}: \"{name}\" is neither an atom nor a fragment of the world at the \
                     start, nor a fragment the program adds.{advice} Atoms the program adds \
                     are named through their fragment, like \"H from third\""
                )));
            }
        }
        Ok(())
    }

    fn names_fragment_exactly(&self, name: &str) -> bool {
        self.actions().any(|action| match action {
            Action::Add(add) => add.fragment_name.as_deref() == Some(name),
            _ => false,
        })
    }

    /// Whether the program makes a mark of this name. The names a program gives are its
    /// own: whoever else acts on the world is refused them, so that the program is not
    /// the one to find them taken.
    pub fn makes_mark(&self, name: &str) -> bool {
        self.actions()
            .any(|action| matches!(action, Action::Mark(mark) if mark.name == name))
    }

    /// Whether the program adds a fragment under this name, or one that differs only by
    /// case.
    pub fn names_fragment(&self, name: &str) -> bool {
        self.actions().any(|action| match action {
            Action::Add(add) => add
                .fragment_name
                .as_ref()
                .is_some_and(|given| given.eq_ignore_ascii_case(name)),
            _ => false,
        })
    }

    pub fn from_json(value: &Value) -> Result<Program> {
        let wrong_shape = || Error::scenario("program is { steps: [...], end? }");
        let fields = value.as_object().ok_or_else(wrong_shape)?;
        refuse_unknown_keys(fields, &["steps", "end"], "program")?;

        let no_steps = Vec::new();
        let written_steps = match fields.get("steps") {
            None => &no_steps,
            Some(Value::Array(steps)) => steps,
            Some(_) => return Err(wrong_shape()),
        };
        let mut steps = Vec::new();
        for (number, written) in written_steps.iter().enumerate() {
            let place = format!("program.steps[{number}]");
            steps.push(ProgramStep::from_json(written, &place)?);
        }

        let end = match fields.get("end") {
            None => None,
            Some(written) => {
                let end = End::from_json(written, "program.end")?;
                if !end.has_time_limit() {
                    return Err(Error::scenario(
                        "program.end must include a limit in time: { at } on its own or within \
                         \"any\"",
                    ));
                }
                Some(end)
            }
        };
        Ok(Program { steps, end })
    }
}

/// An object of a program as it is written.
type Written = serde_json::Map<String, Value>;

/// Refuses a field the object may not have, in the words every refusal of a field has:
/// ``unknown field `program.steps[0].onse`; it may have: at, after_mark, ...``.
fn refuse_unknown_keys(fields: &Written, known: &[&str], place: &str) -> Result<()> {
    match Fields::of_map(fields, place, known) {
        Ok(_) => Ok(()),
        Err(error) => Err(error.as_scenario_error()),
    }
}

/// A time that must be written, in femtoseconds.
fn time_field(fields: &Written, key: &str, place: &str) -> Result<f64> {
    let name = field_name(place, key);
    let written = fields
        .get(key)
        .ok_or_else(|| Error::scenario(format!("missing field `{name}`")))?;
    let time: Duration = serde_json::from_value(written.clone())
        .map_err(|error| Error::scenario(format!("{name}: {error}")))?;
    let femtoseconds = time.in_femtoseconds();
    if femtoseconds.is_finite() && femtoseconds >= 0.0 {
        Ok(femtoseconds)
    } else {
        Err(Error::scenario(format!("{name} must not be negative")))
    }
}

/// The actions of `do` or `else`: one action, or a list of them.
fn actions_from_json(written: &Value, place: &str) -> Result<Vec<Action>> {
    let list: Vec<&Value> = match written {
        Value::Array(items) => items.iter().collect(),
        one => vec![one],
    };
    list.into_iter()
        .map(|action| {
            Action::from_json(action).map_err(|error| error.in_context(place).as_scenario_error())
        })
        .collect()
}

/// In a program an `add` says what its fragment is called. The name the engine would give
/// depends on what else the world has had, and a program that counted on `h2_1` would act on
/// somebody else's molecule if another came first.
fn refuse_adds_without_a_name(actions: &[Action], place: &str) -> Result<()> {
    let unnamed = actions
        .iter()
        .any(|action| matches!(action, Action::Add(add) if add.fragment_name.is_none()));
    if unnamed {
        return Err(Error::scenario(format!(
            "{place}: an add in a program names its fragment with \"as\": the name the engine \
             would give depends on what else is in the world by then"
        )));
    }
    Ok(())
}

impl ProgramStep {
    fn from_json(value: &Value, place: &str) -> Result<ProgramStep> {
        let refuse = |message: &str| Error::scenario(format!("{place}: {message}"));
        let fields = value
            .as_object()
            .ok_or_else(|| refuse("a step is an object"))?;
        refuse_unknown_keys(
            fields,
            &[
                "at",
                "after_mark",
                "plus",
                "when",
                "repeat",
                "within",
                "else",
                "do",
                "by",
            ],
            place,
        )?;

        let kinds_given = ["at", "after_mark", "when"]
            .iter()
            .filter(|key| fields.contains_key(**key))
            .count();
        if kinds_given != 1 {
            return Err(refuse("a step has exactly one of at, after_mark, when"));
        }
        let written_actions = fields
            .get("do")
            .ok_or_else(|| refuse("a step has \"do\": an action or a list of them"))?;
        let actions = actions_from_json(written_actions, &format!("{place}.do"))?;
        refuse_adds_without_a_name(&actions, &format!("{place}.do"))?;

        if fields.contains_key("else") && !fields.contains_key("within") {
            return Err(refuse("\"else\" needs \"within\""));
        }
        if fields.contains_key("within") && !fields.contains_key("when") {
            return Err(refuse("\"within\" belongs to a step with \"when\""));
        }
        if fields.contains_key("plus") && !fields.contains_key("after_mark") {
            return Err(refuse("\"plus\" belongs to a step with \"after_mark\""));
        }

        let trigger = if fields.contains_key("at") {
            Trigger::AtTime {
                at_fs: time_field(fields, "at", place)?,
            }
        } else if let Some(mark) = fields.get("after_mark") {
            let mark = mark
                .as_str()
                .ok_or_else(|| refuse("after_mark is the name of a mark"))?;
            Trigger::AfterMark {
                mark: mark.to_string(),
                plus_fs: time_field(fields, "plus", place)?,
            }
        } else {
            let condition = Condition::from_json(&fields["when"], &format!("{place}.when"))?;
            // A step happens once unless it says otherwise: "when the bond forms, heat up" is
            // meant once far more often than every time.
            let repeat = match fields.get("repeat") {
                None => false,
                Some(Value::Bool(repeat)) => *repeat,
                Some(_) => return Err(refuse("repeat is true or false")),
            };
            let once = !repeat;
            // A mark is made once. A step that happens again would make it again.
            let makes_a_mark = actions
                .iter()
                .any(|action| matches!(action, Action::Mark(_)));
            if makes_a_mark && repeat {
                return Err(refuse(
                    "a step that makes a mark cannot repeat: a mark is made once",
                ));
            }
            let deadline = match fields.get("within") {
                None => None,
                Some(_) => {
                    let within_fs = time_field(fields, "within", place)?;
                    let otherwise = match fields.get("else") {
                        Some(written) => actions_from_json(written, &format!("{place}.else"))?,
                        None => Vec::new(),
                    };
                    refuse_adds_without_a_name(&otherwise, &format!("{place}.else"))?;
                    Some(Deadline {
                        within_fs,
                        otherwise,
                    })
                }
            };
            Trigger::When {
                condition,
                once,
                deadline,
            }
        };
        let by = match fields.get("by") {
            None => None,
            Some(Value::String(author)) => Some(author.clone()),
            Some(_) => return Err(refuse("by is a name: who did it")),
        };
        Ok(ProgramStep {
            trigger,
            actions,
            by,
        })
    }
}

impl Condition {
    /// The names of atoms and fragments the condition asks about, the field of an answer
    /// by atom included.
    fn names(&self) -> Vec<&str> {
        match self {
            Condition::All(parts) | Condition::Any(parts) => {
                parts.iter().flat_map(Condition::names).collect()
            }
            Condition::Not(inner) => inner.names(),
            Condition::Ask(question) => {
                let mut names = question.query.names();
                let is_by_atom = matches!(question.query.shape(), Shape::ByAtom(_));
                if let (true, Some(atom)) = (is_by_atom, &question.field) {
                    names.push(atom);
                }
                names
            }
        }
    }

    fn from_json(value: &Value, place: &str) -> Result<Condition> {
        let refuse = |message: &str| Error::scenario(format!("{place}: {message}"));
        let fields = value
            .as_object()
            .ok_or_else(|| refuse("a condition is an object"))?;

        for (key, combine) in [
            ("all", Condition::All as fn(Vec<Condition>) -> Condition),
            ("any", Condition::Any),
        ] {
            let Some(written) = fields.get(key) else {
                continue;
            };
            refuse_unknown_keys(fields, &[key], place)?;
            let list = written
                .as_array()
                .filter(|list| !list.is_empty())
                .ok_or_else(|| refuse("\"all\" and \"any\" take a list of conditions"))?;
            let mut conditions = Vec::new();
            for (number, item) in list.iter().enumerate() {
                conditions.push(Condition::from_json(
                    item,
                    &format!("{place}.{key}[{number}]"),
                )?);
            }
            return Ok(combine(conditions));
        }
        if let Some(inner) = fields.get("not") {
            refuse_unknown_keys(fields, &["not"], place)?;
            let inner = Condition::from_json(inner, &format!("{place}.not"))?;
            return Ok(Condition::Not(Box::new(inner)));
        }

        refuse_unknown_keys(
            fields,
            &["ask", "field", "is", "below", "above", "hold"],
            place,
        )?;
        let written = fields.get("ask").ok_or_else(|| {
            refuse("a condition asks a query: { ask: [kind, ...], is | below | above }")
        })?;
        let query = Query::from_json(written)
            .map_err(|error| error.in_context(place).as_scenario_error())?;
        let field = match fields.get("field") {
            None => None,
            Some(Value::String(name)) => Some(name.clone()),
            Some(_) => return Err(refuse("field is the name of a field of the answer")),
        };
        // What is compared: the answer, or the field of it that the condition names. What
        // a query answers is known before it is asked, so the test is read against it.
        let compared = compared_part(&query, field.as_deref()).map_err(|why| refuse(&why))?;
        let test = Test::from_json(fields, &query, compared).map_err(|why| refuse(&why))?;

        let hold_fs = match fields.get("hold") {
            None => None,
            Some(_) => Some(time_field(fields, "hold", place)?),
        };
        Ok(Condition::Ask(Question {
            query,
            written: written.clone(),
            field,
            test,
            hold_fs,
        }))
    }

    /// Looks at the condition at this boundary. `calculation` is what was computed for the
    /// world as it stands, if anything was (see [`ask`]).
    ///
    /// - `Ok(Seen::Holds)` and `Ok(Seen::DoesNot)`: it holds, or it does not.
    /// - `Ok(Seen::Unknown)`: it cannot be told (see [`Seen::Unknown`]).
    /// - `Err`: a question cannot be asked of this world at all (a name it never had). That
    ///   is a mistake of the program, and no boundary will mend it.
    ///
    /// What could not be asked or told is reported in `troubles`. `since` remembers, for
    /// every question with `hold`, since when its test has held; the questions are told
    /// apart by their `path` in the condition.
    pub fn look(
        &self,
        world: &World,
        calculation: Option<&Calculation>,
        calculators: &mut Calculators,
        since: &mut BTreeMap<String, Moment>,
        path: &str,
        troubles: &mut Vec<String>,
    ) -> Result<Seen> {
        match self {
            // Every part is asked, also after the outcome is known, so that each keeps its
            // own record of how long it has held.
            Condition::All(parts) => {
                let mut one_does_not = false;
                let mut one_is_unknown = false;
                for (number, part) in parts.iter().enumerate() {
                    let part_path = format!("{path}a{number}");
                    match part.look(world, calculation, calculators, since, &part_path, troubles)? {
                        Seen::Holds => {}
                        Seen::DoesNot => one_does_not = true,
                        Seen::Unknown => one_is_unknown = true,
                    }
                }
                // One that does not hold settles it, whatever the unknown ones are.
                if one_does_not {
                    Ok(Seen::DoesNot)
                } else if one_is_unknown {
                    Ok(Seen::Unknown)
                } else {
                    Ok(Seen::Holds)
                }
            }
            Condition::Any(parts) => {
                let mut one_holds = false;
                let mut one_is_unknown = false;
                for (number, part) in parts.iter().enumerate() {
                    let part_path = format!("{path}o{number}");
                    match part.look(world, calculation, calculators, since, &part_path, troubles)? {
                        Seen::Holds => one_holds = true,
                        Seen::DoesNot => {}
                        Seen::Unknown => one_is_unknown = true,
                    }
                }
                if one_holds {
                    Ok(Seen::Holds)
                } else if one_is_unknown {
                    Ok(Seen::Unknown)
                } else {
                    Ok(Seen::DoesNot)
                }
            }
            Condition::Not(inner) => {
                let inner_path = format!("{path}n");
                let inner_seen = inner.look(
                    world,
                    calculation,
                    calculators,
                    since,
                    &inner_path,
                    troubles,
                )?;
                Ok(match inner_seen {
                    Seen::Holds => Seen::DoesNot,
                    Seen::DoesNot => Seen::Holds,
                    Seen::Unknown => Seen::Unknown,
                })
            }
            Condition::Ask(question) => {
                question.look(world, calculation, calculators, since, path, troubles)
            }
        }
    }
}

impl Question {
    fn look(
        &self,
        world: &World,
        calculation: Option<&Calculation>,
        calculators: &mut Calculators,
        since: &mut BTreeMap<String, Moment>,
        path: &str,
        troubles: &mut Vec<String>,
    ) -> Result<Seen> {
        let in_words = |message: &str| format!("{}: {message}", self.written);

        let answer = match ask(world, calculation, calculators, &self.query) {
            Ok(answer) => answer,
            Err(error) => {
                return match error.consequence {
                    // What the program wrote cannot be asked of this world.
                    Consequence::Mistake => Err(Error::scenario(in_words(&error.message))),
                    // Nothing is known, and what was known is left as it was.
                    Consequence::EngineFailed => {
                        troubles.push(in_words(&error.message));
                        Ok(Seen::Unknown)
                    }
                    // The question has no answer in the world as it is: the atom it asks
                    // about has left, its selector matches nothing. That is neither a yes
                    // nor a no, and `not` makes neither of it. What had held holds no more.
                    Consequence::NotNow => {
                        troubles.push(in_words(&error.message));
                        since.remove(path);
                        Ok(Seen::Unknown)
                    }
                };
            }
        };
        let found = answer
            .answer
            .fact(self.field.as_deref())
            .map_err(|why| Error::scenario(in_words(&why)))?;
        if found == Fact::Absent {
            // There is no such value now. A test of it is neither passed nor failed.
            troubles.push(in_words("there is no such value now"));
            since.remove(path);
            return Ok(Seen::Unknown);
        }
        let passes = self
            .test
            .passes(&found)
            .map_err(|why| Error::scenario(in_words(&why)))?;

        if !passes {
            since.remove(path);
            return Ok(Seen::DoesNot);
        }
        let hold_fs = self.hold_fs.unwrap_or(0.0);
        if hold_fs == 0.0 {
            return Ok(Seen::Holds);
        }
        let began = *since
            .entry(path.to_string())
            .or_insert_with(|| world.moment());
        if time_has_come(world.time_fs - began.time_fs, hold_fs) {
            Ok(Seen::Holds)
        } else {
            Ok(Seen::DoesNot)
        }
    }
}

impl End {
    fn from_json(value: &Value, place: &str) -> Result<End> {
        let refuse = |message: &str| Error::scenario(format!("{place}: {message}"));
        let wrong_shape = "the end is { at }, { after_mark, plus } or { any: [...] }";
        let fields = value.as_object().ok_or_else(|| refuse(wrong_shape))?;

        if let Some(written) = fields.get("any") {
            let list = written
                .as_array()
                .filter(|list| !list.is_empty())
                .ok_or_else(|| refuse("\"any\" takes a list"))?;
            let mut ends = Vec::new();
            for (number, item) in list.iter().enumerate() {
                ends.push(End::from_json(item, &format!("{place}.any[{number}]"))?);
            }
            return Ok(End::Any(ends));
        }
        if fields.contains_key("at") {
            refuse_unknown_keys(fields, &["at"], place)?;
            return Ok(End::AtTime {
                fs: time_field(fields, "at", place)?,
            });
        }
        if let Some(mark) = fields.get("after_mark") {
            refuse_unknown_keys(fields, &["after_mark", "plus"], place)?;
            let mark = mark
                .as_str()
                .ok_or_else(|| refuse("after_mark is the name of a mark"))?;
            return Ok(End::AfterMark {
                mark: mark.to_string(),
                plus_fs: time_field(fields, "plus", place)?,
            });
        }
        Err(refuse(wrong_shape))
    }

    /// Whether the end is sure to come: it has a time of its own, or one among its choices.
    fn has_time_limit(&self) -> bool {
        match self {
            End::AtTime { .. } => true,
            End::AfterMark { .. } => false,
            End::Any(ends) => ends.iter().any(End::has_time_limit),
        }
    }

    /// Whether the end has come for a run that started at `started_fs` on the clock of the
    /// world, which now shows `now_fs`.
    pub fn is_reached(
        &self,
        marks: &BTreeMap<String, Moment>,
        started_fs: f64,
        now_fs: f64,
    ) -> bool {
        match self {
            End::AtTime { fs } => time_has_come(now_fs - started_fs, *fs),
            End::AfterMark { mark, plus_fs } => marks
                .get(mark)
                .is_some_and(|made| time_has_come(now_fs - made.time_fs, *plus_fs)),
            End::Any(ends) => ends
                .iter()
                .any(|end| end.is_reached(marks, started_fs, now_fs)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calculator::{Calculator, Computed, Failure, Request};
    use crate::integrate::tests::Springs;
    use crate::quantity::written::{angstrom, fs, kcal_mol, kelvin};
    use crate::select::tests::ammonia_and_borane;
    use serde_json::json;

    fn refused(program: Value) -> String {
        Program::from_json(&program).unwrap_err().message
    }

    #[test]
    fn a_program_is_read_with_its_steps_and_end() {
        let program = Program::from_json(&json!({
            "end": { "any": [{ "after_mark": "bonded", "plus": fs(300) }, { "at": fs(2000) }] },
            "steps": [
                {
                    "when": { "ask": ["bond", "N1", "B1"], "is": true, "hold": fs(100) },
                    "do": { "op": "mark", "name": "bonded" }
                },
                {
                    "after_mark": "bonded", "plus": fs(200),
                    "do": { "op": "set", "thermostat": { "temperature": kelvin(600) } }
                },
                {
                    "at": fs(40), "by": "AI",
                    "do": [{ "op": "mark", "name": "a" }, { "op": "mark", "name": "b" }]
                }
            ]
        }))
        .unwrap();
        assert_eq!(program.steps.len(), 3);
        assert!(matches!(
            program.steps[0].trigger,
            Trigger::When {
                once: true,
                deadline: None,
                ..
            }
        ));
        assert_eq!(program.steps[2].actions.len(), 2);
        assert!(matches!(program.end, Some(End::Any(_))));
    }

    #[test]
    fn a_wrong_program_is_refused_with_the_place() {
        assert!(
            refused(json!({ "steps": [{ "do": { "op": "mark", "name": "x" } }] }))
                .contains("program.steps[0]: a step has exactly one of")
        );
        assert!(refused(json!({ "steps": [{ "at": fs(1) }] })).contains("a step has \"do\""));
        assert!(
            refused(json!({ "steps": [{ "at": fs(1), "do": { "op": "fly" } }] }))
                .contains("program.steps[0].do: unknown action \"fly\"")
        );
        assert!(
            refused(json!({ "steps": [], "end": { "after_mark": "x", "plus": fs(1) } }))
                .contains("limit in time")
        );
        let nested = refused(json!({ "steps": [{
            "when": { "all": [
                { "ask": ["composition"], "is": "H2" },
                { "ask": ["weight"], "below": 1 }
            ] },
            "do": { "op": "mark", "name": "x" }
        }] }));
        assert!(
            nested.contains("program.steps[0].when.all[1]: unknown query"),
            "{nested}"
        );
        let repeated_mark = refused(json!({ "steps": [{
            "when": { "ask": ["bond", "N1", "B1"], "is": true }, "repeat": true,
            "do": { "op": "mark", "name": "bonded" }
        }] }));
        assert!(repeated_mark.contains("a step that makes a mark cannot repeat"));
        let asks_the_run = refused(json!({ "steps": [{
            "when": { "ask": ["run"], "field": "state", "is": "running" }, "do": []
        }] }));
        assert!(
            asks_the_run.contains("a condition cannot ask for \"run\""),
            "{asks_the_run}"
        );
        // What a query answers is known before it is asked. So a field its answer does not
        // have, and a limit of another kind, are refused when the program is read.
        let when =
            |condition: Value| refused(json!({ "steps": [{ "when": condition, "do": [] }] }));
        let no_such_field = when(json!({ "ask": ["energy"], "field": "kinetik", "is": 0 }));
        assert!(
            no_such_field.contains(
                "the answer to \"energy\" has no field \"kinetik\"; it has: potential, kinetic, \
                 total"
            ),
            "{no_such_field}"
        );
        let wrong_kind = when(json!({
            "ask": ["energy"], "field": "kinetic", "below": { "unit": "A", "amount": 3 }
        }));
        assert!(
            wrong_kind.contains("below is a length and what \"energy\" gives here is an energy"),
            "{wrong_kind}"
        );
        let whole_object = when(json!({
            "ask": ["collision", "nh3", "bh3"], "below": { "unit": "A", "amount": 3 }
        }));
        assert!(
            whole_object.contains("is a list or an object: name a field of it with \"field\""),
            "{whole_object}"
        );
        let no_fields = when(json!({ "ask": ["distance", "N1", "B1"], "field": "x", "is": 0 }));
        assert!(no_fields.contains("has no fields"), "{no_fields}");
        // `is` is read against what is compared, as `below` and `above` are.
        let text_for_yes = when(json!({ "ask": ["bond", "N1", "B1"], "is": "true" }));
        assert!(
            text_for_yes.contains("is yes or no: \"is\" takes true or false, not \"true\""),
            "{text_for_yes}"
        );
        let equal_amounts = when(json!({ "ask": ["distance", "N1", "B1"], "is": 0.74 }));
        assert!(
            equal_amounts.contains("use below or above"),
            "{equal_amounts}"
        );
        let a_list = when(json!({ "ask": ["bonds"], "is": [] }));
        assert!(a_list.contains("cannot be compared"), "{a_list}");
        let number_for_text = when(json!({
            "ask": ["interaction", "nh3", "bh3"], "field": "force_in_words", "is": 1
        }));
        assert!(
            number_for_text.contains("\"is\" takes a text"),
            "{number_for_text}"
        );

        // A charge is a plain number, by the id of its atom.
        assert!(Program::from_json(&json!({ "steps": [{
            "when": { "ask": ["charges", "N1"], "field": "N1", "below": -0.5 }, "do": []
        }] }))
        .is_ok());

        // A field that is wrong is refused in the same words everywhere.
        let misspelled =
            refused(json!({ "steps": [{ "att": { "unit": "fs", "amount": 1 }, "do": [] }] }));
        assert!(
            misspelled.starts_with("unknown field `program.steps[0].att`; it may have: at, "),
            "{misspelled}"
        );
        let bare_time = refused(json!({ "steps": [{ "at": 1, "do": [] }] }));
        assert!(
            bare_time.starts_with("program.steps[0].at: a time is written with its unit"),
            "{bare_time}"
        );
        let not_a_formula = refused(json!({ "steps": [{
            "when": { "ask": ["composition"], "is": "ammonia + borane" }, "do": []
        }] }));
        assert!(
            not_a_formula.contains("is not a composition"),
            "{not_a_formula}"
        );
        assert!(refused(
            json!({ "steps": [{ "when": { "ask": ["energy"], "is": 1, "below": 2 }, "do": [] }] })
        )
        .contains("exactly one of is, below, above"));
        assert!(
            refused(json!({ "steps": [{ "at": fs(1), "else": [], "do": [] }] }))
                .contains("\"else\" needs \"within\"")
        );
    }

    fn holds(condition: Value, world: &mut World, since: &mut BTreeMap<String, Moment>) -> bool {
        let condition = Condition::from_json(&condition, "when").unwrap();
        let mut calculators = Calculators::from_factory(&|| Box::new(Springs::new()));
        let mut errors = Vec::new();
        let seen = condition.look(world, None, &mut calculators, since, "", &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        match seen.unwrap() {
            Seen::Holds => true,
            Seen::DoesNot => false,
            Seen::Unknown => panic!("springs always answer"),
        }
    }

    fn mistake(condition: Value) -> String {
        let world = ammonia_and_borane();
        let condition = Condition::from_json(&condition, "when").unwrap();
        let mut calculators = Calculators::from_factory(&|| Box::new(Springs::new()));
        let mut since = BTreeMap::new();
        let mut errors = Vec::new();
        let seen = condition.look(&world, None, &mut calculators, &mut since, "", &mut errors);
        seen.unwrap_err().message
    }

    #[test]
    fn conditions_compare_answers() {
        let mut world = ammonia_and_borane();
        let mut since = BTreeMap::new();
        assert!(holds(
            json!({ "ask": ["distance", "N1", "B1"], "below": angstrom(3.3) }),
            &mut world,
            &mut since
        ));
        assert!(!holds(
            json!({ "ask": ["distance", "N1", "B1"], "above": angstrom(3.3) }),
            &mut world,
            &mut since
        ));
        assert!(holds(
            json!({ "ask": ["bond", "N1", "B1"], "is": false }),
            &mut world,
            &mut since
        ));
        // A composition is the same however its formulas and its pieces are ordered.
        for written in ["H3N + BH3", "NH3 + BH3", "BH3 + NH3", "H3B+H3N"] {
            assert!(
                holds(
                    json!({ "ask": ["composition"], "is": written }),
                    &mut world,
                    &mut since
                ),
                "{written}"
            );
        }
        assert!(!holds(
            json!({ "ask": ["composition"], "is": "BH6N" }),
            &mut world,
            &mut since
        ));
        assert!(!holds(
            json!({ "ask": ["composition"], "is": "2 NH3 + BH3" }),
            &mut world,
            &mut since
        ));
        assert!(holds(
            json!({ "ask": ["energy"], "field": "kinetic", "below": kcal_mol(0.001) }),
            &mut world,
            &mut since
        ));
        assert!(holds(
            json!({ "not": { "ask": ["bond", "N1", "B1"], "is": true } }),
            &mut world,
            &mut since
        ));
        assert!(holds(
            json!({ "any": [
                { "ask": ["bond", "N1", "B1"], "is": true },
                { "ask": ["bond", "N1", "H1"], "is": true }
            ] }),
            &mut world,
            &mut since
        ));
        assert!(!holds(
            json!({ "all": [
                { "ask": ["bond", "N1", "B1"], "is": true },
                { "ask": ["bond", "N1", "H1"], "is": true }
            ] }),
            &mut world,
            &mut since
        ));
    }

    #[test]
    fn a_condition_must_hold_without_a_break() {
        let mut world = ammonia_and_borane();
        let mut since = BTreeMap::new();
        let close =
            json!({ "ask": ["distance", "N1", "B1"], "below": angstrom(3.3), "hold": fs(10) });

        assert!(
            !holds(close.clone(), &mut world, &mut since),
            "it has only just begun"
        );
        world.time_fs = 6.0;
        assert!(!holds(close.clone(), &mut world, &mut since));
        world.time_fs = 10.0;
        assert!(holds(close.clone(), &mut world, &mut since));

        // A break starts the count again.
        world.positions[4][0] += 5.0;
        world.judge_bonds_afresh();
        assert!(!holds(close.clone(), &mut world, &mut since));
        assert!(since.is_empty());
        world.positions[4][0] -= 5.0;
        world.time_fs = 15.0;
        assert!(!holds(close, &mut world, &mut since));
    }

    #[test]
    fn a_question_that_cannot_be_asked_of_the_world_is_a_mistake_and_not_a_no() {
        let unknown_atom = json!({ "ask": ["distance", "N1", "Xe9"], "below": angstrom(3) });
        let message = mistake(unknown_atom.clone());
        assert!(
            message.starts_with("[\"distance\",\"N1\",\"Xe9\"]: "),
            "{message}"
        );
        assert!(
            message.contains("neither an atom nor a fragment"),
            "{message}"
        );

        // Least of all does `not` make a yes of it.
        let negated = mistake(json!({ "not": { "ask": ["bond", "N1", "Xe9"], "is": true } }));
        assert!(
            negated.contains("neither an atom nor a fragment"),
            "{negated}"
        );
        let in_a_list = mistake(json!({ "any": [
            { "ask": ["bond", "N1", "H1"], "is": true },
            unknown_atom
        ] }));
        assert!(
            in_a_list.contains("Xe9"),
            "it is a mistake even beside a part that holds"
        );
    }

    /// A calculator that never manages.
    struct Broken;

    impl Calculator for Broken {
        fn compute(&mut self, _: &Request) -> std::result::Result<Computed, Failure> {
            Err(Failure {
                message: "no luck".into(),
                converged: false,
            })
        }
    }

    #[test]
    fn what_the_calculator_could_not_tell_is_unknown_and_not_makes_no_yes_of_it() {
        let world = ammonia_and_borane();
        let mut calculators = Calculators::from_factory(&|| Box::new(Broken));
        let mut verdict = |condition: Value| {
            let condition = Condition::from_json(&condition, "when").unwrap();
            let mut since = BTreeMap::new();
            let mut errors = Vec::new();
            let seen = condition.look(&world, None, &mut calculators, &mut since, "", &mut errors);
            (seen.unwrap(), errors)
        };
        // The charges need the calculator; the bonds do not.
        let charges = json!({ "ask": ["charges", "N1"], "field": "N1", "below": 0 });
        let bonded = json!({ "ask": ["bond", "N1", "H1"], "is": true });
        let apart = json!({ "ask": ["bond", "N1", "B1"], "is": true });

        let (unknown, errors) = verdict(charges.clone());
        assert_eq!(unknown, Seen::Unknown);
        assert!(errors[0].contains("no luck"), "{errors:?}");
        assert_eq!(verdict(json!({ "not": charges })).0, Seen::Unknown);

        // What is known settles it where it can.
        assert_eq!(verdict(json!({ "any": [charges, bonded] })).0, Seen::Holds);
        assert_eq!(verdict(json!({ "all": [charges, apart] })).0, Seen::DoesNot);
        assert_eq!(
            verdict(json!({ "all": [charges, bonded] })).0,
            Seen::Unknown
        );
        assert_eq!(verdict(json!({ "any": [charges, apart] })).0, Seen::Unknown);
    }

    #[test]
    fn the_end_comes_at_its_time_or_after_its_mark() {
        let end = End::from_json(
            &json!({ "any": [{ "after_mark": "bonded", "plus": fs(30) }, { "at": fs(100) }] }),
            "end",
        )
        .unwrap();
        let mut marks = BTreeMap::new();
        assert!(!end.is_reached(&marks, 0.0, 50.0));
        assert!(end.is_reached(&marks, 0.0, 100.0));
        // The time of the end is counted from the start of the run, not from the world's zero.
        assert!(!end.is_reached(&marks, 500.0, 550.0));
        assert!(end.is_reached(&marks, 500.0, 600.0));
        marks.insert(
            "bonded".to_string(),
            Moment {
                step: 20,
                time_fs: 10.0,
            },
        );
        assert!(!end.is_reached(&marks, 0.0, 39.0));
        assert!(end.is_reached(&marks, 0.0, 40.0));
    }

    #[test]
    fn a_step_goes_from_state_to_state_by_one_rule_for_every_case() {
        let waiting = StepState::Waiting { has_come: false };
        let waiting_again = StepState::Waiting { has_come: true };
        let states = [waiting, waiting_again, StepState::Holding, StepState::Over];
        let looks = [Seen::Holds, Seen::DoesNot, Seen::Unknown];

        // Every state, every look, repeating or not, deadline passed or not: 48 cases.
        for state in states {
            for seen in looks {
                for repeats in [false, true] {
                    for deadline_has_passed in [false, true] {
                        let (next, due) = after_a_look(state, seen, repeats, deadline_has_passed);
                        let case = format!(
                            "{state:?}, {seen:?}, repeats: {repeats}, deadline passed: \
                             {deadline_has_passed}"
                        );
                        let expected = match (state, seen) {
                            // A step that is over stays over.
                            (StepState::Over, _) => (StepState::Over, Due::Nothing),
                            // Not knowing changes nothing and does nothing, whatever the
                            // deadline: neither the step nor its else.
                            (_, Seen::Unknown) => (state, Due::Nothing),
                            // The condition is found holding after not holding: the step.
                            (StepState::Waiting { .. }, Seen::Holds) => {
                                let after = if repeats {
                                    StepState::Holding
                                } else {
                                    StepState::Over
                                };
                                (after, Due::TheStep)
                            }
                            // It never came and the time is up: the else, once.
                            (StepState::Waiting { has_come: false }, Seen::DoesNot)
                                if deadline_has_passed =>
                            {
                                (StepState::Over, Due::TheElse)
                            }
                            // Otherwise a step that waits goes on waiting. One that has
                            // come before has met its deadline for good.
                            (StepState::Waiting { .. }, Seen::DoesNot) => (state, Due::Nothing),
                            // Still holding: the step was done for this already.
                            (StepState::Holding, Seen::Holds) => (StepState::Holding, Due::Nothing),
                            // It stopped holding: wait for it to hold again.
                            (StepState::Holding, Seen::DoesNot) => (waiting_again, Due::Nothing),
                        };
                        assert_eq!((next, due), expected, "{case}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_step_that_repeats_is_not_done_twice_for_one_holding_through_a_failure() {
        // The condition holds all along; in the middle the calculator fails once.
        let looks = [
            Seen::Holds,
            Seen::Holds,
            Seen::Unknown,
            Seen::Holds,
            Seen::Holds,
        ];
        let mut state = StepState::default();
        let mut times_done = 0;
        for seen in looks {
            let (next, due) = after_a_look(state, seen, true, false);
            state = next;
            if due == Due::TheStep {
                times_done += 1;
            }
        }
        assert_eq!(times_done, 1);
    }

    #[test]
    fn a_deadline_does_not_do_its_else_while_the_condition_cannot_be_told() {
        // Unknown until after the deadline, then found holding: the step, never the else.
        let looks = [
            (Seen::Unknown, false),
            (Seen::Unknown, true),
            (Seen::Holds, true),
        ];
        let mut state = StepState::default();
        let mut done = Vec::new();
        for (seen, deadline_has_passed) in looks {
            let (next, due) = after_a_look(state, seen, false, deadline_has_passed);
            state = next;
            done.push(due);
        }
        assert_eq!(done, [Due::Nothing, Due::Nothing, Due::TheStep]);

        // Unknown until after the deadline, then found not holding: the else, then.
        let mut state = StepState::default();
        let (next, due) = after_a_look(state, Seen::Unknown, false, true);
        assert_eq!(due, Due::Nothing);
        state = next;
        let (_, due) = after_a_look(state, Seen::DoesNot, false, true);
        assert_eq!(due, Due::TheElse);
    }
}

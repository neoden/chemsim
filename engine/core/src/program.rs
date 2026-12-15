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
use crate::error::{Error, ErrorKind, Result};
use crate::fields::{field_name, Fields};
use crate::integrate::Calculation;
use crate::quantity::{self, Duration};
use crate::query::{ask, Part, Query, Shape};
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
    /// Equal to this, as JSON.
    Is(Value),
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
/// `None`: not told beforehand. A field the answer does not have is refused.
fn compared_part(query: &Query, field: Option<&str>) -> std::result::Result<Option<Part>, String> {
    let kind = query.kind();
    match (query.shape(), field) {
        (Shape::Unknown, _) => Ok(None),
        (Shape::One(part), None) => Ok(Some(part)),
        (Shape::One(_), Some(field)) => Err(format!(
            "the answer to \"{kind}\" has no fields, and no \"{field}\""
        )),
        // The whole object: it can be compared with `is`, and with nothing else.
        (Shape::Fields(_) | Shape::ByAtom(_), None) => Ok(Some(Part::Other)),
        (Shape::ByAtom(part), Some(_)) => Ok(Some(part)),
        (Shape::Fields(fields), Some(field)) => {
            let found = fields.iter().find(|(name, _)| *name == field);
            match found {
                Some((_, part)) => Ok(Some(*part)),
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
        if matches!(query, Query::Run) {
            return Err(refuse(
                "a condition cannot ask the run; for a mark use a step with \"after_mark\"",
            ));
        }

        let tests_given = ["is", "below", "above"]
            .iter()
            .filter(|key| fields.contains_key(**key))
            .count();
        if tests_given != 1 {
            return Err(refuse("a condition has exactly one of is, below, above"));
        }
        let field = match fields.get("field") {
            None => None,
            Some(Value::String(name)) => Some(name.clone()),
            Some(_) => return Err(refuse("field is the name of a field of the answer")),
        };
        // What is compared: the answer, or the field of it that the condition names. What
        // a query answers is known beforehand, so a field it does not have is refused here.
        let compared = compared_part(&query, field.as_deref()).map_err(|why| refuse(&why))?;
        let limit = |key: &str| -> Result<Limit> {
            let limit = Limit::of(&fields[key]).ok_or_else(|| {
                refuse(&format!(
                    "{key} takes a quantity, {{ \"unit\": \"A\", \"amount\": 2.5 }}, or a plain \
                     number where the answer is one"
                ))
            })?;
            // And so is a limit of another kind than what is compared.
            let fits = match compared {
                None => true,
                Some(Part::Quantity(measures)) => limit.measures == Some(measures),
                Some(Part::Number) => limit.measures.is_none(),
                Some(Part::Other) => false,
            };
            if fits {
                return Ok(limit);
            }
            let what_is_compared = match (compared, &field) {
                (Some(Part::Quantity(measures)), _) => measures,
                (Some(Part::Number), _) => "a plain number",
                (_, Some(_)) => "not an amount: say which amount with another \"field\"",
                (_, None) => "not an amount: say which amount of it with \"field\"",
            };
            Err(refuse(&format!(
                "{key} is {} and what the query \"{}\" gives here is {what_is_compared}",
                limit.kind(),
                query.kind()
            )))
        };
        let test = if let Some(expected) = fields.get("is") {
            let asks_the_composition = matches!(query, Query::Composition) && field.is_none();
            if asks_the_composition {
                // Formulas are compared by what they say, so a wrong one is told at once
                // instead of never matching.
                let pieces = expected.as_str().and_then(pieces_of_composition);
                Test::IsComposition(pieces.ok_or_else(|| {
                    refuse(&format!(
                        "{expected} is not a composition: write formulas joined by \" + \", \
                         like \"NH3 + BH3\" or \"2 H2O\""
                    ))
                })?)
            } else {
                Test::Is(expected.clone())
            }
        } else if fields.contains_key("below") {
            Test::Below(limit("below")?)
        } else {
            Test::Above(limit("above")?)
        };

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

    /// Whether the condition holds at this boundary. `calculation` is what was computed for
    /// the world as it stands, if anything was (see [`ask`]).
    ///
    /// There are three answers and a refusal:
    ///
    /// - `Ok(Some(true))` and `Ok(Some(false))`: it holds, or it does not.
    /// - `Ok(None)`: it cannot be told now, because the calculator failed on a question. It
    ///   may be told at the next boundary. The failure is reported in `errors`. Nothing
    ///   turns "cannot be told" into "yes": `not` of it cannot be told either.
    /// - `Err`: a question cannot be asked of this world at all (a name it does not have, a
    ///   limit of the wrong kind). That is a mistake of the program, as it would be in an
    ///   action, and no boundary will mend it.
    ///
    /// `since` remembers, for every question with `hold`, since when its test has held; the
    /// questions are told apart by their `path` in the condition.
    pub fn holds(
        &self,
        world: &World,
        calculation: Option<&Calculation>,
        calculators: &mut Calculators,
        since: &mut BTreeMap<String, Moment>,
        path: &str,
        errors: &mut Vec<String>,
    ) -> Result<Option<bool>> {
        match self {
            // Every part is asked, also after the outcome is known, so that each keeps its
            // own record of how long it has held.
            Condition::All(parts) => {
                let mut one_does_not = false;
                let mut one_is_unknown = false;
                for (number, part) in parts.iter().enumerate() {
                    let part_path = format!("{path}a{number}");
                    match part.holds(world, calculation, calculators, since, &part_path, errors)? {
                        Some(true) => {}
                        Some(false) => one_does_not = true,
                        None => one_is_unknown = true,
                    }
                }
                // One that does not hold settles it, whatever the unknown ones are.
                if one_does_not {
                    Ok(Some(false))
                } else if one_is_unknown {
                    Ok(None)
                } else {
                    Ok(Some(true))
                }
            }
            Condition::Any(parts) => {
                let mut one_holds = false;
                let mut one_is_unknown = false;
                for (number, part) in parts.iter().enumerate() {
                    let part_path = format!("{path}o{number}");
                    match part.holds(world, calculation, calculators, since, &part_path, errors)? {
                        Some(true) => one_holds = true,
                        Some(false) => {}
                        None => one_is_unknown = true,
                    }
                }
                if one_holds {
                    Ok(Some(true))
                } else if one_is_unknown {
                    Ok(None)
                } else {
                    Ok(Some(false))
                }
            }
            Condition::Not(inner) => {
                let inner_path = format!("{path}n");
                let inner_holds =
                    inner.holds(world, calculation, calculators, since, &inner_path, errors)?;
                Ok(inner_holds.map(|holds| !holds))
            }
            Condition::Ask(question) => {
                question.holds(world, calculation, calculators, since, path, errors)
            }
        }
    }
}

impl Question {
    fn holds(
        &self,
        world: &World,
        calculation: Option<&Calculation>,
        calculators: &mut Calculators,
        since: &mut BTreeMap<String, Moment>,
        path: &str,
        errors: &mut Vec<String>,
    ) -> Result<Option<bool>> {
        let mistake = |message: String| Error::scenario(format!("{}: {message}", self.written));

        let answer = match ask(world, calculation, calculators, &self.query) {
            Ok(answer) => answer,
            Err(error) if error.kind == ErrorKind::Calculator => {
                // The calculator may manage at the next boundary. Until then nothing is
                // known, and whatever held so far is no longer known to hold.
                errors.push(format!("{}: {}", self.written, error.message));
                since.remove(path);
                return Ok(None);
            }
            Err(error) => return Err(mistake(error.message)),
        };
        let value = match &self.field {
            None => answer.answer,
            Some(field) => match answer.answer.get(field) {
                Some(value) => value.clone(),
                None => {
                    return Err(mistake(format!(
                        "the answer has no field \"{field}\": {}",
                        answer.answer
                    )))
                }
            },
        };
        let passes = self.test.passes(&value).map_err(mistake)?;

        let hold_fs = self.hold_fs.unwrap_or(0.0);
        if hold_fs == 0.0 {
            return Ok(Some(passes));
        }
        if !passes {
            since.remove(path);
            return Ok(Some(false));
        }
        let began = *since
            .entry(path.to_string())
            .or_insert_with(|| world.moment());
        Ok(Some(time_has_come(world.time_fs - began.time_fs, hold_fs)))
    }
}

impl Test {
    /// Whether an answer passes the test. An answer that cannot be compared to the limit
    /// (a length to a temperature, a word to a number) is a mistake of the program, and is
    /// said so rather than taken as "no".
    fn passes(&self, answer: &Value) -> std::result::Result<bool, String> {
        let (limit, wants_below) = match self {
            Test::Is(expected) => return Ok(json_equal(answer, expected)),
            Test::IsComposition(expected) => {
                let found = answer.as_str().and_then(pieces_of_composition);
                return Ok(found.as_ref() == Some(expected));
            }
            Test::Below(limit) => (limit, true),
            Test::Above(limit) => (limit, false),
        };
        let answered = Limit::of(answer)
            .ok_or_else(|| format!("the answer, {answer}, is not an amount to compare"))?;
        if answered.measures != limit.measures {
            return Err(format!(
                "the answer is {} and the limit is {}",
                answered.kind(),
                limit.kind()
            ));
        }
        if wants_below {
            Ok(answered.amount < limit.amount)
        } else {
            Ok(answered.amount > limit.amount)
        }
    }
}

/// Whether two JSON values are equal. Numbers are compared as numbers: 1 equals 1.0.
fn json_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| json_equal(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, x)| b.get(key).is_some_and(|y| json_equal(x, y)))
        }
        _ => left == right,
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
            asks_the_run.contains("a condition cannot ask the run"),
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
            wrong_kind.contains(
                "below is a length and what the query \"energy\" gives here is an energy"
            ),
            "{wrong_kind}"
        );
        let whole_object = when(json!({
            "ask": ["collision", "nh3", "bh3"], "below": { "unit": "A", "amount": 3 }
        }));
        assert!(
            whole_object.contains("say which amount of it with \"field\""),
            "{whole_object}"
        );
        let no_fields = when(json!({ "ask": ["distance", "N1", "B1"], "field": "x", "is": 0 }));
        assert!(no_fields.contains("has no fields"), "{no_fields}");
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
        let result = condition.holds(world, None, &mut calculators, since, "", &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        result.unwrap().expect("springs always answer")
    }

    fn mistake(condition: Value) -> String {
        let mut world = ammonia_and_borane();
        let condition = Condition::from_json(&condition, "when").unwrap();
        let mut calculators = Calculators::from_factory(&|| Box::new(Springs::new()));
        let mut since = BTreeMap::new();
        let mut errors = Vec::new();
        let result = condition.holds(
            &mut world,
            None,
            &mut calculators,
            &mut since,
            "",
            &mut errors,
        );
        result.unwrap_err().message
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
        let mut world = ammonia_and_borane();
        let mut calculators = Calculators::from_factory(&|| Box::new(Broken));
        let mut verdict = |condition: Value| {
            let condition = Condition::from_json(&condition, "when").unwrap();
            let mut since = BTreeMap::new();
            let mut errors = Vec::new();
            let result = condition
                .holds(
                    &mut world,
                    None,
                    &mut calculators,
                    &mut since,
                    "",
                    &mut errors,
                )
                .unwrap();
            (result, errors)
        };
        // The charges need the calculator; the bonds do not.
        let charges = json!({ "ask": ["charges", "N1"], "field": "N1", "below": 0 });
        let bonded = json!({ "ask": ["bond", "N1", "H1"], "is": true });
        let apart = json!({ "ask": ["bond", "N1", "B1"], "is": true });

        let (unknown, errors) = verdict(charges.clone());
        assert_eq!(unknown, None);
        assert!(errors[0].contains("no luck"), "{errors:?}");
        assert_eq!(verdict(json!({ "not": charges })).0, None);

        // What is known settles it where it can.
        assert_eq!(verdict(json!({ "any": [charges, bonded] })).0, Some(true));
        assert_eq!(verdict(json!({ "all": [charges, apart] })).0, Some(false));
        assert_eq!(verdict(json!({ "all": [charges, bonded] })).0, None);
        assert_eq!(verdict(json!({ "any": [charges, apart] })).0, None);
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
    fn numbers_are_equal_however_they_are_written() {
        assert!(json_equal(&json!(1), &json!(1.0)));
        assert!(json_equal(&json!([1, "a"]), &json!([1.0, "a"])));
        assert!(!json_equal(&json!(true), &json!(1)));
    }
}

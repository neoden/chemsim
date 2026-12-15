//! The program of a scenario: what happens after the start.
//!
//! A program is a list of steps and, optionally, an end. Each step says when it happens and
//! what to do then:
//!
//! - `at`: at a time;
//! - `after_mark` + `plus`: some time after a mark was made;
//! - `when`: once a condition holds. With `once` it happens a single time; otherwise every
//!   time the condition becomes true again. With `within` there is a deadline for it to become
//!   true the first time; if it has not by then, `else` is done instead and the step is over.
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
use crate::calculator::Calculators;
use crate::error::{Error, Result};
use crate::integrate::Calculation;
use crate::quantity::{self, Duration};
use crate::query::{ask, Query};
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

type Fields = serde_json::Map<String, Value>;

fn refuse_unknown_keys(fields: &Fields, known: &[&str], place: &str) -> Result<()> {
    let unknown: Vec<&str> = fields
        .keys()
        .map(String::as_str)
        .filter(|key| !known.contains(key))
        .collect();
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(Error::scenario(format!(
            "{place}: unknown fields {}",
            unknown.join(", ")
        )))
    }
}

/// A time that must be written, in femtoseconds.
fn time_field(fields: &Fields, key: &str, place: &str) -> Result<f64> {
    let written = fields
        .get(key)
        .ok_or_else(|| Error::scenario(format!("{place}: missing field `{key}`")))?;
    let time: Duration = serde_json::from_value(written.clone())
        .map_err(|error| Error::scenario(format!("{place}: {key}: {error}")))?;
    let femtoseconds = time.in_femtoseconds();
    if femtoseconds.is_finite() && femtoseconds >= 0.0 {
        Ok(femtoseconds)
    } else {
        Err(Error::scenario(format!(
            "{place}: {key} must not be negative"
        )))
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
                "once",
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
            let once = match fields.get("once") {
                None => false,
                Some(Value::Bool(once)) => *once,
                Some(_) => return Err(refuse("once is true or false")),
            };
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
        let limit = |key: &str| -> Result<Limit> {
            let limit = Limit::of(&fields[key]).ok_or_else(|| {
                refuse(&format!(
                    "{key} takes a quantity, {{ \"unit\": \"A\", \"amount\": 2.5 }}, or a plain \
                     number where the answer is one"
                ))
            })?;
            // What some queries answer is known beforehand, and so is a limit of another kind.
            let answered = query.measures().filter(|_| field.is_none());
            match answered {
                Some(answered) if limit.measures != Some(answered) => Err(refuse(&format!(
                    "{key} is {} and the answer to \"{}\" is {answered}",
                    limit.kind(),
                    query.kind()
                ))),
                _ => Ok(limit),
            }
        };
        let test = if let Some(expected) = fields.get("is") {
            Test::Is(expected.clone())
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
    /// `since` remembers, for every question with `hold`, since when its test has held; the
    /// questions are told apart by their `path` in the condition. Queries that could not be
    /// answered count as not holding and are reported in `errors`.
    pub fn holds(
        &self,
        world: &mut World,
        calculation: Option<&Calculation>,
        calculators: &mut Calculators,
        since: &mut BTreeMap<String, Moment>,
        path: &str,
        errors: &mut Vec<String>,
    ) -> bool {
        match self {
            // Every part is asked, also after the outcome is known, so that each keeps its
            // own record of how long it has held.
            Condition::All(parts) => {
                let mut all_hold = true;
                for (number, part) in parts.iter().enumerate() {
                    let part_path = format!("{path}a{number}");
                    all_hold &=
                        part.holds(world, calculation, calculators, since, &part_path, errors);
                }
                all_hold
            }
            Condition::Any(parts) => {
                let mut any_holds = false;
                for (number, part) in parts.iter().enumerate() {
                    let part_path = format!("{path}o{number}");
                    any_holds |=
                        part.holds(world, calculation, calculators, since, &part_path, errors);
                }
                any_holds
            }
            Condition::Not(inner) => {
                let inner_path = format!("{path}n");
                !inner.holds(world, calculation, calculators, since, &inner_path, errors)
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
        world: &mut World,
        calculation: Option<&Calculation>,
        calculators: &mut Calculators,
        since: &mut BTreeMap<String, Moment>,
        path: &str,
        errors: &mut Vec<String>,
    ) -> bool {
        let passes = match ask(world, calculation, calculators, &self.query) {
            Err(error) => {
                errors.push(format!("{}: {}", self.written, error.message));
                false
            }
            Ok(answer) => {
                let value = match &self.field {
                    Some(field) => answer.answer.get(field).cloned().unwrap_or(Value::Null),
                    None => answer.answer,
                };
                match self.test.passes(&value) {
                    Ok(passes) => passes,
                    Err(why_not) => {
                        errors.push(format!("{}: {why_not}", self.written));
                        false
                    }
                }
            }
        };

        let hold_fs = self.hold_fs.unwrap_or(0.0);
        if hold_fs == 0.0 {
            return passes;
        }
        if !passes {
            since.remove(path);
            return false;
        }
        let began = *since
            .entry(path.to_string())
            .or_insert_with(|| world.moment());
        time_has_come(world.time_fs - began.time_fs, hold_fs)
    }
}

impl Test {
    /// Whether an answer passes the test. An answer that cannot be compared to the limit
    /// (a length to a temperature, a word to a number) is a mistake of the program, and is
    /// said so rather than taken as "no".
    fn passes(&self, answer: &Value) -> std::result::Result<bool, String> {
        let (limit, wants_below) = match self {
            Test::Is(expected) => return Ok(json_equal(answer, expected)),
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
                    "once": true,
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
        result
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
        assert!(holds(
            json!({ "ask": ["composition"], "is": "H3N + BH3" }),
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
        world.bonds = None;
        assert!(!holds(close.clone(), &mut world, &mut since));
        assert!(since.is_empty());
        world.positions[4][0] -= 5.0;
        world.time_fs = 15.0;
        assert!(!holds(close, &mut world, &mut since));
    }

    #[test]
    fn a_query_that_cannot_be_answered_does_not_hold_and_is_reported() {
        let mut world = ammonia_and_borane();
        let condition = Condition::from_json(
            &json!({ "ask": ["distance", "N1", "Xe9"], "below": angstrom(3) }),
            "when",
        )
        .unwrap();
        let mut calculators = Calculators::from_factory(&|| Box::new(Springs::new()));
        let mut errors = Vec::new();
        let result = condition.holds(
            &mut world,
            None,
            &mut calculators,
            &mut BTreeMap::new(),
            "",
            &mut errors,
        );
        assert!(!result);
        assert_eq!(errors.len(), 1);
        assert!(
            errors[0].contains("neither an atom nor a fragment"),
            "{}",
            errors[0]
        );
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

//! The events of a run: what a scenario, or whoever drives the run, wants to be told about.
//!
//! An event has a name and a condition. The engine looks at the condition at every boundary.
//! The first time it holds, the event has happened: it is recorded with its moment, and, if
//! the event says `"pause": true`, the run pauses there, for whoever drives it to look at the
//! world, act on it, and let the run go on.
//!
//! ```json
//! { "name": "bonded", "pause": true,
//!   "when": { "ask": { "query": "bond", "between": ["N1", "B1"] }, "is": true,
//!             "hold": { "unit": "fs", "amount": 100 } } }
//! ```
//!
//! An event happens once. Nothing is done to the world when it does: a program that acted on
//! a world it cannot see could only guess. Acting is for the one who looks.
//!
//! A condition is one of:
//!
//! - `ask`: a query to the engine and what its answer is compared to (`is`, `below`,
//!   `above`), optionally required to hold for `hold` without a break. The limit of `below`
//!   and `above` is a quantity where the answer is one, in any unit of its kind.
//! - `elapsed`: the run has gone on for this long, counted from its start (not by the clock
//!   of the world, which may have hours behind it).
//! - `after` + `plus`: this long has passed since another event happened.
//! - `all`, `any`, `not` of conditions.
//!
//! Every time is a quantity, `{ "unit": "fs", "amount": 40 }`.
//!
//! The events are checked when they are read, and their names against the world when the
//! run starts: an event that exists can be looked for.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::bonds::fragments_of_composition;
use crate::calculator::Calculators;
use crate::error::{Consequence, Error, Result};
use crate::fields::{field_name, Fields};
use crate::integrate::Calculation;
use crate::quantity::{self, Duration};
use crate::query::{ask, fact_of, Fact, Part, Query, Shape, QUERY};
use crate::select::NO_GROUP_NAMES;
use crate::shape::{Definition, Described, Field, Kind};
use crate::world::{Moment, World};

/// Times in a condition are met at the first boundary not earlier than them; this much slack,
/// in femtoseconds, absorbs the rounding of the world's clock.
const TIME_SLACK_FS: f64 = 1e-6;

/// Whether this much time has passed, by the clock of the world.
pub fn time_has_come(now_fs: f64, wanted_fs: f64) -> bool {
    now_fs >= wanted_fs - TIME_SLACK_FS
}

const ASK: &[Field] = &[
    Field::required(
        "ask",
        Kind::Defined(&QUERY),
        "the query whose answer is compared",
    ),
    Field::optional(
        "field",
        Kind::Text,
        "compare this field of an answer that has several: `potential` of `energy`; for \
         `charges`, the id of an atom",
    ),
    Field::optional(
        "is",
        Kind::Anything,
        "the answer is this: true or false, a number, a text, a composition like \"NH3 + BH3\". \
         Exactly one of is, below, above is written",
    ),
    Field::optional(
        "below",
        Kind::Anything,
        "the answer is less than this: a quantity of the kind the answer is, in any unit of \
         that kind, or a plain number where the answer is one",
    ),
    Field::optional(
        "above",
        Kind::Anything,
        "the answer is more than this; as `below`",
    ),
    Field::optional(
        "hold",
        <Duration>::KIND,
        "the test must hold this long without a break",
    ),
];

const ELAPSED: &[Field] = &[Field::required(
    "elapsed",
    <Duration>::KIND,
    "the run has gone on for this long, counted from its start",
)];

const AFTER: &[Field] = &[
    Field::required(
        "after",
        Kind::Text,
        "the name of another event of the run, given before this one",
    ),
    Field::required(
        "plus",
        <Duration>::KIND,
        "this long has passed since that event happened",
    ),
];

const ALL: &[Field] = &[Field::required(
    "all",
    Kind::List(&Kind::Defined(&CONDITION)),
    "every one of these holds",
)];

const ANY: &[Field] = &[Field::required(
    "any",
    Kind::List(&Kind::Defined(&CONDITION)),
    "one of these holds",
)];

const NOT: &[Field] = &[Field::required(
    "not",
    Kind::Defined(&CONDITION),
    "this does not hold",
)];

/// How a condition is written.
pub const CONDITION: Definition = Definition {
    name: "condition",
    about: "What an event waits for. It is looked at at every boundary of the run.",
    kind: forms_of_a_condition,
};

fn forms_of_a_condition() -> Kind {
    Kind::Either(&[
        Kind::Object(ASK),
        Kind::Object(ELAPSED),
        Kind::Object(AFTER),
        Kind::Object(ALL),
        Kind::Object(ANY),
        Kind::Object(NOT),
    ])
}

impl Described for Condition {
    const KIND: Kind = Kind::Defined(&CONDITION);
}

impl NamedEvent {
    /// The fields of an event.
    pub const FIELDS: &'static [Field] = &[
        Field::required(
            "name",
            Kind::Text,
            "what the event is called. No two events of a run have one name",
        ),
        Field::required(
            "when",
            Kind::Defined(&CONDITION),
            "the condition it happens on",
        ),
        Field::required(
            "pause",
            Kind::YesNo,
            "whether the run pauses when the event happens. Always written: there is no default",
        ),
    ];
}

/// Something to look for in a run.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedEvent {
    pub name: String,
    pub condition: Condition,
    /// The run pauses when the event happens.
    pub pauses: bool,
}

/// What a condition is looked at against, besides the world: the run so far.
pub struct RunSoFar<'a> {
    /// What the clock of the world showed when the run started.
    pub started_fs: f64,
    /// The events that have happened, each with its moment.
    pub happened: &'a BTreeMap<String, Moment>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
    Ask(Question),
    /// The run has gone on for this long.
    Elapsed {
        fs: f64,
    },
    /// This long has passed since another event happened.
    After {
        event: String,
        plus_fs: f64,
    },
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
    /// The same composition as this, however either is written: how many fragments of each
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
    /// refused here, when the event is read.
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
                    let fragments = expected.as_str().and_then(fragments_of_composition);
                    fragments.map(Test::IsComposition).ok_or_else(|| {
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
                Ok(fragments_of_composition(text).as_ref() == Some(expected))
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
    /// of it is unknown too, and an event does not happen on it.
    Unknown,
}
impl NamedEvent {
    /// Reads an event. `known` are the names of the events there are already: an event may
    /// wait for one of them with `after`, and may not take the name of one.
    pub fn from_json(value: &Value, place: &str, known: &[&str]) -> Result<NamedEvent> {
        let refuse = |message: &str| Error::scenario(format!("{place}: {message}"));
        let fields = value
            .as_object()
            .ok_or_else(|| refuse("an event is an object: { name, when, pause }"))?;
        refuse_unknown_keys(fields, NamedEvent::FIELDS, place)?;

        let name = match fields.get("name") {
            Some(Value::String(name)) if !name.trim().is_empty() => name.clone(),
            _ => {
                return Err(refuse(
                    "an event has a \"name\": what it is called when it happens",
                ))
            }
        };
        if known.contains(&name.as_str()) {
            return Err(refuse(&format!(
                "there is an event called \"{name}\" already: a name tells one moment of the run"
            )));
        }
        let written_condition = fields
            .get("when")
            .ok_or_else(|| refuse("an event has \"when\": the condition it happens on"))?;
        let condition = Condition::from_json(written_condition, &format!("{place}.when"))?;
        // Whether the run stops is too much to leave to a default: an event that was meant
        // to pause and does not is a run that went past what its author wanted to see.
        let pauses = match fields.get("pause") {
            Some(Value::Bool(pauses)) => *pauses,
            _ => {
                return Err(refuse(
                    "an event says whether the run pauses when it happens: \"pause\": true or \
                     false",
                ))
            }
        };

        for waited_for in condition.events_waited_for() {
            if waited_for == name {
                return Err(refuse(&format!("\"{name}\" cannot wait for itself")));
            }
            if !known.contains(&waited_for) {
                let advice = if known.is_empty() {
                    "there are no events before this one".to_string()
                } else {
                    format!("the events before this one are: {}", known.join(", "))
                };
                return Err(refuse(&format!(
                    "\"after\" names an event that is there already, and \"{waited_for}\" is \
                     not: {advice}"
                )));
            }
        }
        Ok(NamedEvent {
            name,
            condition,
            pauses,
        })
    }

    /// Checks every atom the event names against the world: each must be one the world has. A slip of the pen is refused here, and not found out by an event
    /// that never happens.
    pub fn check_names(&self, world: &World, place: &str) -> Result<()> {
        for name in self.condition.names() {
            if world.name_like(name) == Some(name) {
                continue;
            }
            let advice = match world.name_like(name) {
                Some(known) => format!(" The world has {known}."),
                None => String::new(),
            };
            return Err(Error::scenario(format!(
                "{place}.when: \"{name}\" is not an atom of the world.{advice} {NO_GROUP_NAMES}"
            )));
        }
        Ok(())
    }

    /// Whether the event is sure to happen, whatever the atoms do: its condition comes
    /// true with time alone.
    pub fn is_sure_to_happen(&self) -> bool {
        self.condition.comes_with_time_alone()
    }
}

/// Reads the events of a scenario: a list, each with a name of its own.
pub fn events_from_json(written: &Value) -> Result<Vec<NamedEvent>> {
    let list = written
        .as_array()
        .ok_or_else(|| Error::scenario("events is a list: [{ name, when, pause }, ...]"))?;
    let mut events: Vec<NamedEvent> = Vec::new();
    for (number, item) in list.iter().enumerate() {
        let known: Vec<&str> = events.iter().map(|event| event.name.as_str()).collect();
        let event = NamedEvent::from_json(item, &format!("events[{number}]"), &known)?;
        events.push(event);
    }
    Ok(events)
}

/// An object of an event as it is written.
type Written = serde_json::Map<String, Value>;

/// Refuses a field the object may not have, in the words every refusal of a field has:
/// ``unknown field `events[0].paus`; it may have: name, when, pause``.
fn refuse_unknown_keys(fields: &Written, table: &'static [Field], place: &str) -> Result<()> {
    match Fields::of_map(fields, place, table) {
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

impl Condition {
    /// The ids of atoms the condition names, the field of an answer by atom included.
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
            Condition::Elapsed { .. } | Condition::After { .. } => Vec::new(),
        }
    }

    /// The names of the events the condition waits for with `after`.
    pub fn events_waited_for(&self) -> Vec<&str> {
        match self {
            Condition::All(parts) | Condition::Any(parts) => parts
                .iter()
                .flat_map(Condition::events_waited_for)
                .collect(),
            Condition::Not(inner) => inner.events_waited_for(),
            Condition::After { event, .. } => vec![event.as_str()],
            Condition::Ask(_) | Condition::Elapsed { .. } => Vec::new(),
        }
    }

    /// Whether the condition is sure to come true as time passes, whatever the atoms do.
    fn comes_with_time_alone(&self) -> bool {
        match self {
            Condition::Elapsed { .. } => true,
            Condition::Any(parts) => parts.iter().any(Condition::comes_with_time_alone),
            Condition::All(parts) => parts.iter().all(Condition::comes_with_time_alone),
            Condition::Not(_) | Condition::Ask(_) | Condition::After { .. } => false,
        }
    }

    fn from_json(value: &Value, place: &str) -> Result<Condition> {
        let refuse = |message: &str| Error::scenario(format!("{place}: {message}"));
        let fields = value
            .as_object()
            .ok_or_else(|| refuse("a condition is an object"))?;

        for (key, table, combine) in [
            (
                "all",
                ALL,
                Condition::All as fn(Vec<Condition>) -> Condition,
            ),
            ("any", ANY, Condition::Any),
        ] {
            let Some(written) = fields.get(key) else {
                continue;
            };
            refuse_unknown_keys(fields, table, place)?;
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
            refuse_unknown_keys(fields, NOT, place)?;
            let inner = Condition::from_json(inner, &format!("{place}.not"))?;
            return Ok(Condition::Not(Box::new(inner)));
        }
        if fields.contains_key("elapsed") {
            refuse_unknown_keys(fields, ELAPSED, place)?;
            return Ok(Condition::Elapsed {
                fs: time_field(fields, "elapsed", place)?,
            });
        }
        if let Some(event) = fields.get("after") {
            refuse_unknown_keys(fields, AFTER, place)?;
            let event = event
                .as_str()
                .ok_or_else(|| refuse("after is the name of an event"))?;
            return Ok(Condition::After {
                event: event.to_string(),
                plus_fs: time_field(fields, "plus", place)?,
            });
        }

        refuse_unknown_keys(fields, ASK, place)?;
        let written = fields.get("ask").ok_or_else(|| {
            refuse(
                "a condition is one of: { ask: { query, ... }, is | below | above }, { elapsed }, \
                 { after, plus }, { all }, { any }, { not }",
            )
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
    ///   is a mistake of whoever wrote the event, and no boundary will mend it.
    ///
    /// What could not be asked or told is reported in `troubles`. `since` remembers, for
    /// every question with `hold`, since when its test has held; the questions are told
    /// apart by their `path` in the condition.
    pub fn look(
        &self,
        world: &World,
        run: &RunSoFar,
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
                    match part.look(
                        world,
                        run,
                        calculation,
                        calculators,
                        since,
                        &part_path,
                        troubles,
                    )? {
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
                    match part.look(
                        world,
                        run,
                        calculation,
                        calculators,
                        since,
                        &part_path,
                        troubles,
                    )? {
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
                    run,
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
            Condition::Elapsed { fs } => {
                let elapsed_fs = world.time_fs - run.started_fs;
                Ok(seen_if(time_has_come(elapsed_fs, *fs)))
            }
            // An event that has not happened is known not to have: that is a no.
            Condition::After { event, plus_fs } => {
                let long_enough_since = run.happened.get(event).is_some_and(|happened| {
                    time_has_come(world.time_fs - happened.time_fs, *plus_fs)
                });
                Ok(seen_if(long_enough_since))
            }
        }
    }
}

fn seen_if(holds: bool) -> Seen {
    if holds {
        Seen::Holds
    } else {
        Seen::DoesNot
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
                    // What was written cannot be asked of this world.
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
        let kind_of_answer = self.query.described().answer_kind;
        let found = fact_of(&answer.written(), &kind_of_answer, self.field.as_deref())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calculator::{Calculator, Computed, Failure, Request};
    use crate::integrate::tests::Springs;
    use crate::quantity::written::{angstrom, fs, kcal_mol};
    use crate::select::tests::ammonia_and_borane;
    use serde_json::json;

    fn refused(events: Value) -> String {
        events_from_json(&events).unwrap_err().message
    }

    /// The refusal of one event with this condition.
    fn refused_when(condition: Value) -> String {
        refused(json!([{ "name": "x", "when": condition, "pause": true }]))
    }

    /// A run that started when the clock of the world showed zero.
    fn at_the_start(happened: &BTreeMap<String, Moment>) -> RunSoFar<'_> {
        RunSoFar {
            started_fs: 0.0,
            happened,
        }
    }

    #[test]
    fn events_are_read_with_their_conditions() {
        let events = events_from_json(&json!([
            {
                "name": "bonded", "pause": false,
                "when": { "ask": { "query": "bond", "between": ["N1", "B1"] }, "is": true, "hold": fs(100) }
            },
            { "name": "settled", "pause": true, "when": { "after": "bonded", "plus": fs(300) } },
            {
                "name": "time is up", "pause": true,
                "when": { "any": [{ "elapsed": fs(2000) }, { "after": "settled", "plus": fs(0) }] }
            }
        ]))
        .unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].name, "bonded");
        assert!(!events[0].pauses && events[1].pauses);
        assert_eq!(
            events[1].condition,
            Condition::After {
                event: "bonded".into(),
                plus_fs: 300.0
            }
        );
        assert_eq!(events[2].condition.events_waited_for(), ["settled"]);

        // Only what comes with time alone is sure to happen.
        let sure: Vec<bool> = events.iter().map(NamedEvent::is_sure_to_happen).collect();
        assert_eq!(sure, [false, false, true]);
    }

    #[test]
    fn a_wrong_event_is_refused_with_the_place() {
        let bonded = json!({ "ask": { "query": "bond", "between": ["N1", "B1"] }, "is": true });
        assert_eq!(
            refused(json!({ "bonded": { "when": bonded } })),
            "events is a list: [{ name, when, pause }, ...]"
        );
        assert!(refused(json!([{ "when": bonded, "pause": true }]))
            .starts_with("events[0]: an event has a \"name\""));
        assert!(refused(json!([{ "name": "x", "pause": true }]))
            .starts_with("events[0]: an event has \"when\""));
        // Whether the run pauses is said, not guessed.
        let silent = refused(json!([{ "name": "x", "when": bonded }]));
        assert!(
            silent.contains("says whether the run pauses when it happens"),
            "{silent}"
        );
        let misspelled = refused(json!([{ "name": "x", "when": bonded, "paus": true }]));
        assert!(
            misspelled
                .starts_with("unknown field `events[0].paus`; it may have: name, when, pause"),
            "{misspelled}"
        );
        // Nothing is done when an event happens: there is no place to write an action.
        let with_an_action = refused(json!([{
            "name": "x", "when": bonded, "pause": true, "do": { "action": "set", "thermostat": null }
        }]));
        assert!(
            with_an_action.starts_with("unknown field `events[0].do`"),
            "{with_an_action}"
        );

        let twice = refused(json!([
            { "name": "x", "when": bonded, "pause": true },
            { "name": "x", "when": bonded, "pause": false }
        ]));
        assert!(
            twice.starts_with("events[1]: there is an event called \"x\" already"),
            "{twice}"
        );
    }

    #[test]
    fn an_event_waits_only_for_one_that_is_there_before_it() {
        let after_nothing = refused_when(json!({ "after": "bonded", "plus": fs(1) }));
        assert!(
            after_nothing.contains("\"bonded\" is not: there are no events before this one"),
            "{after_nothing}"
        );
        let itself = refused_when(json!({ "after": "x", "plus": fs(1) }));
        assert!(itself.contains("\"x\" cannot wait for itself"), "{itself}");
        // So no two events can wait for each other.
        let later = refused(json!([
            { "name": "first", "pause": true, "when": { "after": "second", "plus": fs(1) } },
            { "name": "second", "pause": true, "when": { "elapsed": fs(1) } }
        ]));
        assert!(
            later.starts_with("events[0]: \"after\" names an event"),
            "{later}"
        );
        let without_plus = refused_when(json!({ "after": "x" }));
        assert!(
            without_plus.contains("missing field `events[0].when.plus`"),
            "{without_plus}"
        );
    }

    #[test]
    fn a_wrong_condition_is_refused_with_the_place() {
        let nested = refused_when(json!({ "all": [
            { "ask": { "query": "composition" }, "is": "H2" },
            { "ask": { "query": "weight" }, "below": 1 }
        ] }));
        assert!(
            nested.contains("events[0].when.all[1]: unknown query"),
            "{nested}"
        );
        let nothing_known = refused_when(json!({ "at": fs(100) }));
        assert!(
            nothing_known.starts_with("unknown field `events[0].when.at`"),
            "{nothing_known}"
        );
        let empty = refused_when(json!({}));
        assert!(empty.contains("a condition is one of: { ask"), "{empty}");
        let asks_the_run =
            refused_when(json!({ "ask": { "query": "status" }, "field": "state", "is": "ready" }));
        assert!(
            asks_the_run.contains("a condition cannot ask for \"status\""),
            "{asks_the_run}"
        );
        // What a query answers is known before it is asked. So a field its answer does not
        // have, and a limit of another kind, are refused when the event is read.
        let no_such_field =
            refused_when(json!({ "ask": { "query": "energy" }, "field": "kinetik", "is": 0 }));
        assert!(
            no_such_field.contains(
                "the answer to \"energy\" has no field \"kinetik\"; it has: potential, kinetic, \
                 total"
            ),
            "{no_such_field}"
        );
        let wrong_kind = refused_when(json!({
            "ask": { "query": "energy" }, "field": "kinetic", "below": { "unit": "A", "amount": 3 }
        }));
        assert!(
            wrong_kind.contains("below is a length and what \"energy\" gives here is an energy"),
            "{wrong_kind}"
        );
        let whole_object = refused_when(json!({
            "ask": { "query": "collision", "of": { "fragment_of": "N1" }, "with": { "fragment_of": "B1" } }, "below": { "unit": "A", "amount": 3 }
        }));
        assert!(
            whole_object.contains("is a list or an object: name a field of it with \"field\""),
            "{whole_object}"
        );
        let no_fields = refused_when(
            json!({ "ask": { "query": "distance", "from": "N1", "to": "B1" }, "field": "x", "is": 0 }),
        );
        assert!(no_fields.contains("has no fields"), "{no_fields}");
        // `is` is read against what is compared, as `below` and `above` are.
        let text_for_yes = refused_when(
            json!({ "ask": { "query": "bond", "between": ["N1", "B1"] }, "is": "true" }),
        );
        assert!(
            text_for_yes.contains("is yes or no: \"is\" takes true or false, not \"true\""),
            "{text_for_yes}"
        );
        let equal_amounts = refused_when(
            json!({ "ask": { "query": "distance", "from": "N1", "to": "B1" }, "is": 0.74 }),
        );
        assert!(
            equal_amounts.contains("use below or above"),
            "{equal_amounts}"
        );
        let a_list = refused_when(json!({ "ask": { "query": "bonds" }, "is": [] }));
        assert!(a_list.contains("cannot be compared"), "{a_list}");
        let number_for_text = refused_when(json!({
            "ask": { "query": "interaction", "of": { "fragment_of": "N1" }, "with": { "fragment_of": "B1" } }, "field": "force_in_words", "is": 1
        }));
        assert!(
            number_for_text.contains("\"is\" takes a text"),
            "{number_for_text}"
        );

        // A charge is a plain number, by the id of its atom.
        assert!(events_from_json(&json!([{
            "name": "negative", "pause": true,
            "when": { "ask": { "query": "charges", "of": "N1" }, "field": "N1", "below": -0.5 }
        }]))
        .is_ok());

        let bare_time = refused_when(json!({ "elapsed": 1 }));
        assert!(
            bare_time.starts_with("events[0].when.elapsed: a time is written with its unit"),
            "{bare_time}"
        );
        let not_a_formula =
            refused_when(json!({ "ask": { "query": "composition" }, "is": "ammonia + borane" }));
        assert!(
            not_a_formula.contains("is not a composition"),
            "{not_a_formula}"
        );
        assert!(
            refused_when(json!({ "ask": { "query": "energy" }, "is": 1, "below": 2 }))
                .contains("exactly one of is, below, above")
        );
    }

    #[test]
    fn the_names_an_event_asks_about_are_checked_against_the_world() {
        let world = ammonia_and_borane();
        let event = |condition: Value| {
            let written = json!({ "name": "close", "when": condition, "pause": true });
            NamedEvent::from_json(&written, "events[0]", &[]).unwrap()
        };
        let known = event(
            json!({ "ask": { "query": "distance", "from": "N1", "to": { "fragment_of": "B1" } }, "below": angstrom(2) }),
        );
        assert!(known.check_names(&world, "events[0]").is_ok());

        let slip = event(
            json!({ "not": { "ask": { "query": "distance", "from": "N1", "to": "bh33" }, "below": angstrom(2) } }),
        );
        let refusal = slip.check_names(&world, "events[0]").unwrap_err().message;
        assert!(
            refusal.starts_with(
                "events[0].when: \"bh33\" is not an atom of the world. Atoms are named by"
            ),
            "{refusal}"
        );
    }

    #[test]
    fn time_conditions_go_by_the_run_and_by_the_events_that_happened() {
        let mut world = ammonia_and_borane();
        let mut calculators = Calculators::from_factory(|| Box::new(Springs::new()));
        let mut seen = |condition: Value, world: &World, run: &RunSoFar| {
            let condition = Condition::from_json(&condition, "when").unwrap();
            let mut since = BTreeMap::new();
            let mut troubles = Vec::new();
            condition
                .look(
                    world,
                    run,
                    None,
                    &mut calculators,
                    &mut since,
                    "",
                    &mut troubles,
                )
                .unwrap()
        };
        let mut happened = BTreeMap::new();

        // The run started when the clock of the world showed 500 fs.
        world.time_fs = 550.0;
        let run = RunSoFar {
            started_fs: 500.0,
            happened: &happened,
        };
        assert_eq!(
            seen(json!({ "elapsed": fs(100) }), &world, &run),
            Seen::DoesNot
        );
        assert_eq!(
            seen(json!({ "elapsed": fs(50) }), &world, &run),
            Seen::Holds
        );
        // An event that has not happened is known not to have: a no, and `not` makes a yes.
        let after_bonded = json!({ "after": "bonded", "plus": fs(30) });
        assert_eq!(seen(after_bonded.clone(), &world, &run), Seen::DoesNot);
        assert_eq!(
            seen(json!({ "not": after_bonded.clone() }), &world, &run),
            Seen::Holds
        );

        happened.insert(
            "bonded".to_string(),
            Moment {
                step: 20,
                time_fs: 530.0,
            },
        );
        let run = RunSoFar {
            started_fs: 500.0,
            happened: &happened,
        };
        assert_eq!(seen(after_bonded.clone(), &world, &run), Seen::DoesNot);
        world.time_fs = 560.0;
        assert_eq!(seen(after_bonded, &world, &run), Seen::Holds);
    }

    fn holds(condition: Value, world: &mut World, since: &mut BTreeMap<String, Moment>) -> bool {
        let condition = Condition::from_json(&condition, "when").unwrap();
        let mut calculators = Calculators::from_factory(|| Box::new(Springs::new()));
        let happened = BTreeMap::new();
        let mut errors = Vec::new();
        let seen = condition.look(
            world,
            &at_the_start(&happened),
            None,
            &mut calculators,
            since,
            "",
            &mut errors,
        );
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
        let mut calculators = Calculators::from_factory(|| Box::new(Springs::new()));
        let happened = BTreeMap::new();
        let mut since = BTreeMap::new();
        let mut errors = Vec::new();
        let seen = condition.look(
            &world,
            &at_the_start(&happened),
            None,
            &mut calculators,
            &mut since,
            "",
            &mut errors,
        );
        seen.unwrap_err().message
    }

    #[test]
    fn conditions_compare_answers() {
        let mut world = ammonia_and_borane();
        let mut since = BTreeMap::new();
        assert!(holds(
            json!({ "ask": { "query": "distance", "from": "N1", "to": "B1" }, "below": angstrom(3.3) }),
            &mut world,
            &mut since
        ));
        assert!(!holds(
            json!({ "ask": { "query": "distance", "from": "N1", "to": "B1" }, "above": angstrom(3.3) }),
            &mut world,
            &mut since
        ));
        assert!(holds(
            json!({ "ask": { "query": "bond", "between": ["N1", "B1"] }, "is": false }),
            &mut world,
            &mut since
        ));
        // A composition is the same however its formulas and its fragments are ordered.
        for written in ["H3N + BH3", "NH3 + BH3", "BH3 + NH3", "H3B+H3N"] {
            assert!(
                holds(
                    json!({ "ask": { "query": "composition" }, "is": written }),
                    &mut world,
                    &mut since
                ),
                "{written}"
            );
        }
        assert!(!holds(
            json!({ "ask": { "query": "composition" }, "is": "BH6N" }),
            &mut world,
            &mut since
        ));
        assert!(!holds(
            json!({ "ask": { "query": "composition" }, "is": "2 NH3 + BH3" }),
            &mut world,
            &mut since
        ));
        assert!(holds(
            json!({ "ask": { "query": "energy" }, "field": "kinetic", "below": kcal_mol(0.001) }),
            &mut world,
            &mut since
        ));
        assert!(holds(
            json!({ "not": { "ask": { "query": "bond", "between": ["N1", "B1"] }, "is": true } }),
            &mut world,
            &mut since
        ));
        assert!(holds(
            json!({ "any": [
                { "ask": { "query": "bond", "between": ["N1", "B1"] }, "is": true },
                { "ask": { "query": "bond", "between": ["N1", "H1"] }, "is": true }
            ] }),
            &mut world,
            &mut since
        ));
        assert!(!holds(
            json!({ "all": [
                { "ask": { "query": "bond", "between": ["N1", "B1"] }, "is": true },
                { "ask": { "query": "bond", "between": ["N1", "H1"] }, "is": true }
            ] }),
            &mut world,
            &mut since
        ));
    }

    #[test]
    fn a_condition_must_hold_without_a_break() {
        let mut world = ammonia_and_borane();
        let mut since = BTreeMap::new();
        let close = json!({ "ask": { "query": "distance", "from": "N1", "to": "B1" }, "below": angstrom(3.3), "hold": fs(10) });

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
        let unknown_atom = json!({ "ask": { "query": "distance", "from": "N1", "to": "Xe9" }, "below": angstrom(3) });
        let message = mistake(unknown_atom.clone());
        assert!(
            message.starts_with(r#"{"query":"distance","from":"N1","to":"Xe9"}: "#),
            "{message}"
        );
        assert!(
            message.contains("is not an atom of this world"),
            "{message}"
        );

        // Least of all does `not` make a yes of it.
        let negated = mistake(
            json!({ "not": { "ask": { "query": "bond", "between": ["N1", "Xe9"] }, "is": true } }),
        );
        assert!(
            negated.contains("is not an atom of this world"),
            "{negated}"
        );
        let in_a_list = mistake(json!({ "any": [
            { "ask": { "query": "bond", "between": ["N1", "H1"] }, "is": true },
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
        let mut calculators = Calculators::from_factory(|| Box::new(Broken));
        let happened = BTreeMap::new();
        let mut verdict = |condition: Value| {
            let condition = Condition::from_json(&condition, "when").unwrap();
            let mut since = BTreeMap::new();
            let mut errors = Vec::new();
            let seen = condition.look(
                &world,
                &at_the_start(&happened),
                None,
                &mut calculators,
                &mut since,
                "",
                &mut errors,
            );
            (seen.unwrap(), errors)
        };
        // The charges need the calculator; the bonds do not.
        let charges =
            json!({ "ask": { "query": "charges", "of": "N1" }, "field": "N1", "below": 0 });
        let bonded = json!({ "ask": { "query": "bond", "between": ["N1", "H1"] }, "is": true });
        let apart = json!({ "ask": { "query": "bond", "between": ["N1", "B1"] }, "is": true });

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
}

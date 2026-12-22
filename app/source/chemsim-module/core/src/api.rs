//! The engine as a host sees it: a few tools, each with its description and the schema of
//! its arguments, and one way to call them.
//!
//! ```text
//! let mut host = Host::new(Engine::new());
//! host.call("ai", "start", &json!({ "path": "scenario.json" }));
//! host.call("ai", "query", &json!({ "ask": { "query": "distance", "from": "N1", "to": "B1" } }));
//! host.call("ai", "act", &json!({ "do": { "action": "push", "what": { "fragment_of": "N1" }, ... } }));
//! host.call("ai", "run", &json!({ "for": { "unit": "fs", "amount": 100 } }));
//! ```
//!
//! This is the shape of a tool server (the Model Context Protocol's `tools/list` and
//! `tools/call`), without a transport: `chemsim mcp` puts one around it, and a page can put
//! another.
//!
//! **There are thirteen tools, and a host is shown no more than that at first.** The world
//! is asked about with one tool, `query`, and acted on with one, `act`. There are many
//! kinds of query and several actions; each is written whole, as a scenario writes it,
//! `{ "query": "distance", ... }`, `{ "action": "push", ... }`, and handed to the tool as
//! one argument: `ask` for a query, as the condition of an event has it, and `do` for an
//! action, as an entry of a journal has it. What each kind takes and
//! answers is told by the tool `describe`, for the kinds that are named, when they are
//! wanted. So a host sees what it can do in a few lines and loads the rest as it needs it.
//!
//! Nothing is described here a second time. A kind of query is described by
//! [`crate::query::QUERIES`], an action by [`crate::action::ACTIONS`]: the same tables they
//! are read by.
//!
//! Every answer is JSON, at the boundary the world stands at. Whatever is refused has one
//! shape:
//!
//! ```json
//! {
//!   "at": { "step": 12, "time": { "unit": "fs", "amount": 6.0 } },
//!   "error": "...",
//!   "kind": "selector",
//!   "consequence": "mistake",
//!   "candidates": ["H1", "H2"]
//! }
//! ```
//!
//! `consequence` says what to do about it: `mistake` (what was asked is wrong: change it),
//! `not_now` (it cannot be done as the world is now: nothing was written wrong) or
//! `engine_failed` (the same request may be answered the next time). `candidates` is there
//! only when a selector matched several atoms where one was needed.

use std::sync::LazyLock;

use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::action::{written_fields, Action, ActionKind, ACTION, ACTIONS};
use crate::error::{Consequence, Error, ErrorKind, Result};
use crate::events::{NamedEvent, CONDITION};
use crate::fields::Fields;
use crate::molecules::put_in_named_molecules;
use crate::parameters::ParameterValues;
use crate::quantity::{Duration, Length};
use crate::query::{Query, QueryKind, QUERIES, QUERY, STATUS, WORLD};
use crate::run::{EVENT, JOURNAL_ENTRY, STATE};
use crate::scenario::{Scenario, PARAMETER, SCENARIO};
use crate::select::{AXIS, POINT, SELECTOR};
use crate::session::{Engine, Session, FRAME};
use crate::shape::{
    define, fits, fits_fields, keep_what_is_referred_to, leave_out, schema_into, schema_narrowing,
    with_parameters, Definition, Described, Field, Kind,
};
use crate::world::{Moment, MOMENT};

/// What a tool is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Loads a world from a scenario and begins a run.
    Begin,
    /// Asks about the world. Changes nothing.
    Ask,
    /// Does something to the world. It goes into the journal.
    Act,
    /// Lets time pass, or lets a run that stopped go on.
    Run,
    /// Says what the run looks for.
    Events,
    /// Gives a document: the journal, the world, a frame.
    Documents,
    /// Says how the tools are used. Needs no world.
    Find,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Begin => "Begin",
            Group::Ask => "Ask about the world",
            Group::Act => "Act on the world",
            Group::Run => "Let the run go",
            Group::Events => "Say what to look for",
            Group::Documents => "Take a document",
            Group::Find => "Find out how",
        }
    }
}

/// One tool: one thing a host can do with the engine.
pub struct Method {
    pub name: &'static str,
    pub group: Group,
    /// What it does, in words for whoever chooses a tool.
    pub about: &'static str,
    /// For a tool that is written in many kinds (`query`, `act`): the kinds, each with a
    /// line on what it is. Empty for the others.
    pub kinds: Vec<(&'static str, String)>,
    /// What comes back, in words.
    pub answer: &'static str,
    /// The arguments it takes.
    pub arguments: Vec<Field>,
    /// What comes back, field by field: the reply to a call that is not refused.
    pub reply: Vec<Field>,
    /// Arguments that make sense in a world of ammonia (`nh3`) and borane (`bh3`), as JSON.
    pub example: &'static str,
}

/// The families a description only names: a selector, a point, an axis and the others that
/// most of what is described refers to. Written out with every description they would be
/// most of every answer; `describe` writes one out when it is asked about by its name.
fn leave_out_the_families(definitions: &mut Map<String, Value>) {
    leave_out_what_is_large(definitions);
    for family in [&SELECTOR, &POINT, &AXIS, &CONDITION, &EVENT, &MOMENT] {
        let found_at = format!("ask `describe` about \"{}\"", family.name);
        leave_out(family, &found_at, definitions);
    }
}

/// The kinds that are large and seldom needed whole. A schema names them and says where
/// each is written out; `describe` writes one out when it is asked about by its name.
fn leave_out_what_is_large(definitions: &mut Map<String, Value>) {
    leave_out(
        &QUERY,
        "a query is written as the tool `query` takes it, { \"query\": kind, ... }; ask \
         `describe` about a kind, or about \"query\" for all of them",
        definitions,
    );
    leave_out(
        &ACTION,
        "ask `describe` about an action by its name, or about \"action\" for all of them",
        definitions,
    );
    leave_out(&SCENARIO, "ask `describe` about \"scenario\"", definitions);
}

impl Method {
    /// The arguments as a JSON Schema, for a list of the tools: what is large is named and
    /// not written out.
    pub fn schema(&self) -> Value {
        let mut definitions = Map::new();
        leave_out_what_is_large(&mut definitions);
        let mut schema = self.schema_into(&mut definitions);
        keep_what_is_referred_to(&[&schema], &mut definitions, &[]);
        if !definitions.is_empty() {
            schema["$defs"] = Value::Object(definitions);
        }
        // A scenario may write an amount as one of its parameters.
        if self.group == Group::Begin {
            schema = with_parameters(schema);
        }
        schema
    }

    /// The schema of the arguments, for a document that keeps the definitions of several
    /// schemas in one place.
    pub fn schema_into(&self, definitions: &mut Map<String, Value>) -> Value {
        schema_into(&self.arguments, definitions)
    }

    /// The schema of the reply, for a document that keeps the definitions of several
    /// schemas in one place.
    pub fn reply_schema_into(&self, definitions: &mut Map<String, Value>) -> Value {
        schema_into(&self.reply, definitions)
    }

    /// Whether calling it changes nothing: neither the world nor the run.
    pub fn only_reads(&self) -> bool {
        matches!(self.group, Group::Find | Group::Ask | Group::Documents)
    }
}

const AT: Field = Field::required(
    "at",
    Moment::KIND,
    "the boundary the world stood at when this was answered",
);

const WAITING_FOR: Field = Field::required(
    "waiting_for",
    Kind::List(&Kind::Text),
    "the names of the events looked for now",
);

const A_SCENARIO: Field = Field::required(
    "scenario",
    Kind::Defined(&SCENARIO),
    "the document: a scenario, to save and to `start` from",
);

const START: &[Field] = &[
    Field::optional(
        "scenario",
        Kind::Defined(&SCENARIO),
        "the scenario itself. Exactly one of `scenario` and `path` is written",
    ),
    Field::optional(
        "path",
        Kind::Text,
        "the path of a file with a scenario, on the machine the engine runs on",
    ),
    Field::optional(
        "parameters",
        Kind::Map(&Kind::Number),
        "values for parameters of the scenario, by name, each in the unit the scenario \
         declares for it; the others keep their own. The answer lists the parameters there \
         are, with their limits: start once to see them, and again with other values",
    ),
];

/// The reply to `start`.
const STARTED: &[Field] = &[
    AT,
    Field::required(
        "started",
        Kind::True,
        "the world is loaded and its run has begun",
    ),
    Field::required(
        "warnings",
        Kind::List(&Kind::Text),
        "what was noticed and is no error: an energy that differs from what the scenario records",
    ),
    Field::required(
        "parameters",
        Kind::Map(&Kind::Object(PARAMETER)),
        "the parameters of the scenario, by name, each as declared and with the value this \
         run was started with",
    ),
    Field::required(
        "world",
        Kind::Object(WORLD),
        "what the world has, as the query `world` answers",
    ),
    Field::required(
        "status",
        Kind::Object(STATUS),
        "the state of the run, as the query `status` answers",
    ),
];

/// What every reply to a query has: the answer, and what goes with it.
const ANSWERED: &[Field] = &[
    Field::required(
        "answer",
        Kind::Anything,
        "what was asked for; each kind of query says what its answer is",
    ),
    Field::optional(
        "rule",
        Kind::Text,
        "the rule the engine read the world by, where it had to: what counts as a bond, \
         where a lone pair points",
    ),
    Field::optional(
        "distance",
        <Length>::KIND,
        "with the query `bond`: how far apart the two atoms are",
    ),
    Field::optional(
        "warning",
        Kind::Text,
        "what the engine thinks you should know",
    ),
    AT,
];

fn reply_to_any_query() -> Kind {
    Kind::Object(ANSWERED)
}

/// How the reply to a query is written, whatever the query.
pub const ANSWER: Definition = Definition {
    name: "answer",
    about: "The reply to a query: the answer, by what rule the engine read the world where \
            it had to, and the boundary it was given at.",
    kind: reply_to_any_query,
};

/// What every reply to an action has: what the action came to, and what it left behind.
const ACTED: &[Field] = &[
    AT,
    Field::required(
        "resolved",
        Kind::List(&Kind::Defined(&ACTION)),
        "what the action came to: resolved actions with explicit atoms and amounts, which \
         is what changed the world and what the journal keeps",
    ),
    Field::required(
        "events",
        Kind::List(&Kind::Defined(&EVENT)),
        "the bonds the action made or broke and the change of composition",
    ),
    Field::required(
        "report",
        Kind::Anything,
        "what the action left behind; each action says what its report is. null: no report \
         was asked for, or the action has none",
    ),
];

fn reply_to_any_action() -> Kind {
    Kind::Object(ACTED)
}

/// How the reply to an action is written, whatever the action.
pub const DONE: Definition = Definition {
    name: "done",
    about: "The reply to an action: what it came to, what the engine noticed, and what it \
            left behind.",
    kind: reply_to_any_action,
};

/// The reply to a query of a kind: what every reply to a query has, with its own answer.
pub fn reply_to_a_query(kind: &'static QueryKind) -> Vec<Field> {
    let mut reply = vec![Field::required("answer", kind.answer_kind, kind.answer)];
    reply.extend_from_slice(&ANSWERED[1..]);
    reply
}

/// The reply to an action: what every reply to an action has, with its own report.
pub fn reply_to_an_action(kind: &'static ActionKind) -> Vec<Field> {
    let mut reply = ACTED[..3].to_vec();
    let report = Field::required("report", Kind::OrNull(&kind.report_kind), kind.report);
    reply.push(report);
    reply
}

/// The reply to `run`.
fn reply_to_run() -> Vec<Field> {
    let mut reply = vec![
        Field::required("from", Moment::KIND, "where the world stood before"),
        Field::required("at", Moment::KIND, "where it stands now"),
        Field::required("steps", Kind::Count, "how many steps were taken"),
        Field::required(
            "events",
            Kind::List(&Kind::Defined(&EVENT)),
            "everything the engine noticed on the way, in order",
        ),
        Field::optional(
            "applied",
            Kind::List(&Kind::Object(JOURNAL_ENTRY)),
            "what a replayed journal did on the way",
        ),
        Field::optional(
            "errors",
            Kind::List(&Kind::Text),
            "what could not be told on the way",
        ),
    ];
    reply.extend_from_slice(STATE);
    reply
}

/// The reply of a tool that says only how the run stands.
fn reply_with_the_state() -> Vec<Field> {
    let mut reply = STATE.to_vec();
    reply.push(AT);
    reply
}

const REPORT: Field = Field::optional(
    "report",
    Kind::YesNo,
    "false: do not work out what the action left behind. Not written, the answer has a \
     report; for an action that moves atoms into place it costs up to four calculations",
);

const RUN: &[Field] = &[Field::required(
    "for",
    <Duration>::KIND,
    "how long to run at most, in time of the world, counted from now. The run comes back \
     sooner if an event pauses it or the calculator fails",
)];

const STOP_WATCHING: &[Field] = &[Field::required(
    "name",
    Kind::Text,
    "the name of an event that has not happened",
)];

/// The kinds of value that have a name of their own, which `describe` can be asked about.
const NAMED_KINDS: [&Definition; 8] = [
    &SELECTOR, &POINT, &AXIS, &CONDITION, &QUERY, &ACTION, &EVENT, &MOMENT,
];

const DESCRIBE: &[Field] = &[
    Field::optional(
        "names",
        Kind::List(&Kind::Text),
        "what to describe, a list of names (a name alone is taken as a list of one): kinds of query (\"distance\"), actions (\"push\"), tools (\"run\"), \
         or a family by its name, which is then written out whole: \"selector\", \"point\", \
         \"axis\", \"condition\", \"event\", \"moment\", \"query\", \"action\", \"scenario\". Not \
         written: the names there are",
    ),
    Field::optional(
        "reply",
        Kind::YesNo,
        "true: with the JSON Schema of what each answers. Not written: how each is written, \
         and what it answers in a sentence",
    ),
];

const HELP: &[Field] = &[Field::optional(
    "topic",
    Kind::OneOf(&["run", "names", "quantities"]),
    "which topic to read. Not written: the introduction, and the topics there are",
)];

const DESCRIBED_ONE: &[Field] = &[
    Field::required("name", Kind::Text, "what it is called"),
    Field::required(
        "is",
        Kind::Text,
        "what it is: a kind of query, an action, or a tool",
    ),
    Field::required("about", Kind::Text, "what it does"),
    Field::required(
        "written",
        Kind::Anything,
        "the JSON Schema of how it is written: for a kind of query, the `ask` of the tool \
         `query`; for an action, the `do` of the tool `act`; for a tool, its arguments. A \
         `$ref` in it points into `$defs` of this reply; a family is named there and written \
         out when `describe` is asked about it by its name",
    ),
    Field::required(
        "example",
        Kind::Anything,
        "arguments of the right form, written for a world of ammonia (`N1` and three \
         hydrogens) and borane (`B1` and three more). The ids of the atoms of your world are \
         in the query `world`",
    ),
    Field::required("answers", Kind::Text, "what it answers, in a sentence"),
    Field::optional(
        "reply",
        Kind::Anything,
        "the JSON Schema of what it answers, when `describe` was asked with `reply`",
    ),
];

const NAMES_THERE_ARE: &[Field] = &[
    Field::required(
        "queries",
        Kind::List(&Kind::Text),
        "the kinds of query, for the tool `query`",
    ),
    Field::required(
        "actions",
        Kind::List(&Kind::Text),
        "the actions, for the tool `act`",
    ),
    Field::required("tools", Kind::List(&Kind::Text), "the tools"),
    Field::required(
        "families",
        Kind::List(&Kind::Text),
        "the kinds of value that have a name, each of which is described whole",
    ),
];

const DESCRIBED: &[Field] = &[
    Field::required(
        "described",
        Kind::List(&Kind::Object(DESCRIBED_ONE)),
        "what was asked about, in the order it was named",
    ),
    Field::optional(
        "names",
        Kind::Object(NAMES_THERE_ARE),
        "when nothing was named: the names there are to ask about",
    ),
    Field::optional(
        "scenario",
        Kind::Anything,
        "the JSON Schema of a scenario, when `scenario` was asked about",
    ),
    Field::required(
        "$defs",
        Kind::Map(&Kind::Anything),
        "the kinds the schemas refer to, each once. The families (a selector, a point, an \
         axis, an event) are only named, with where to find them, unless asked about by name",
    ),
];

const TOPIC_LISTED: &[Field] = &[
    Field::required("topic", Kind::Text, "the name to ask `help` for"),
    Field::required("title", Kind::Text, "what it is about"),
];

const HELP_READ: &[Field] = &[
    Field::optional("topic", Kind::Text, "the topic that was asked for"),
    Field::optional("title", Kind::Text, "what the topic is about"),
    Field::required(
        "text",
        Kind::Text,
        "the text of the topic; with no topic asked for, the introduction",
    ),
    Field::optional(
        "topics",
        Kind::List(&Kind::Object(TOPIC_LISTED)),
        "with no topic asked for: the topics there are",
    ),
];

/// The names of the kinds of query, kept for as long as the program runs.
static QUERY_NAMES: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| QUERIES.iter().map(|kind| kind.name).collect());

/// The names of the actions, kept for as long as the program runs.
static ACTION_NAMES: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| ACTIONS.iter().map(|kind| kind.name).collect());

/// The first sentence of a description, on one line.
fn first_sentence(text: &str) -> String {
    let on_one_line = in_one_line(text);
    match on_one_line.split_once(". ") {
        Some((first, _)) => format!("{first}."),
        None => on_one_line,
    }
}

/// A text that was broken over lines for the source, on one line.
fn in_one_line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ")
}

/// Every tool there is, in the order a host is shown them.
pub fn methods() -> Vec<Method> {
    let kinds_of_query = QUERIES
        .iter()
        .map(|kind| (kind.name, first_sentence(kind.about)))
        .collect();
    let actions = ACTIONS
        .iter()
        .map(|kind| (kind.name, first_sentence(kind.about)))
        .collect();
    vec![
        Method {
            name: "start",
            group: Group::Begin,
            about: "Loads a scenario: builds the world it describes and begins a run of it, \
                    at its first boundary, before any step. The world that was loaded before, \
                    if any, is let go of. A scenario is started again, with other values for \
                    its parameters, the same way.",
            kinds: Vec::new(),
            answer: "what there is to work with: the world, the state of the run, the parameters",
            arguments: START.to_vec(),
            reply: STARTED.to_vec(),
            example: r#"{ "path": "examples/bh3-nh3.json", "parameters": { "distance": 2.8, "energy": 5 } }"#,
        },
        Method {
            name: "query",
            group: Group::Ask,
            about: "Asks about the world as it stands. It changes nothing, and costs nothing \
                    or a calculation. What is asked is one of the kinds of query.",
            kinds: kinds_of_query,
            answer: "the answer, and the boundary it was given at",
            arguments: vec![Field::required(
                "ask",
                Kind::Defined(&QUERY),
                "the query, written whole: { \"query\": kind, ...the arguments of that kind }. \
                 `describe` says what a kind takes. It is written the same way as `ask` in \
                 the condition of an event",
            )],
            reply: ANSWERED.to_vec(),
            example: r#"{ "ask": { "query": "distance", "from": "N1", "to": "B1" } }"#,
        },
        Method {
            name: "act",
            group: Group::Act,
            about: "Does something to the world as it stands, at once. It goes into the \
                    journal. What is done is one of the actions. An action that is refused \
                    changes nothing.",
            kinds: actions,
            answer: "what the action came to, what the engine noticed, and what it left behind",
            arguments: vec![
                Field::required(
                    "do",
                    Kind::Defined(&ACTION),
                    "the action, written whole: { \"action\": name, ...the fields of that \
                     action }. `describe` says what an action takes. It is written the same \
                     way in the setup of a scenario",
                ),
                REPORT,
            ],
            reply: ACTED.to_vec(),
            example: r#"{ "do": { "action": "push", "what": { "fragment_of": "N1" }, "toward": { "fragment_of": "B1" }, "energy": { "unit": "kcal_mol", "amount": 3 } } }"#,
        },
        Method {
            name: "run",
            group: Group::Run,
            about: "Lets the run go on for a time, or until it stops by itself, whichever \
                    comes first. This is how time passes. It always comes back: a run that no \
                    event pauses stops when the time is up.",
            kinds: Vec::new(),
            answer:
                "where the world stands now, what was noticed on the way, and why the run came back",
            arguments: RUN.to_vec(),
            reply: reply_to_run(),
            example: r#"{ "for": { "unit": "fs", "amount": 20 } }"#,
        },
        Method {
            name: "resume",
            group: Group::Run,
            about: "Lets a run that is paused on an event go on. The events it paused on have \
                    happened and do not happen again. Then `run`.",
            kinds: Vec::new(),
            answer: "the state of the run: ready",
            arguments: Vec::new(),
            reply: reply_with_the_state(),
            example: "{}",
        },
        Method {
            name: "retry",
            group: Group::Run,
            about: "Lets a run that stalled on the calculator try the same step again: after \
                    a setting of the calculator was changed with the action `set`, usually. \
                    Then `run`.",
            kinds: Vec::new(),
            answer: "the state of the run: ready",
            arguments: Vec::new(),
            reply: reply_with_the_state(),
            example: "{}",
        },
        Method {
            name: "watch",
            group: Group::Events,
            about: "Begins to look for an event: a condition on the world that is recorded \
                    when it comes true and, if the event says so, pauses the run there. It is \
                    first looked at at the next step taken. An event happens once.",
            kinds: Vec::new(),
            answer: "the events looked for now",
            arguments: NamedEvent::FIELDS.to_vec(),
            reply: vec![WAITING_FOR, AT],
            example: r#"{ "name": "close", "when": { "ask": { "query": "distance", "from": "N1", "to": "B1" }, "below": { "unit": "A", "amount": 2 } }, "pause": true }"#,
        },
        Method {
            name: "stop_watching",
            group: Group::Events,
            about: "Stops looking for an event that has not happened.",
            kinds: Vec::new(),
            answer: "the events looked for now",
            arguments: STOP_WATCHING.to_vec(),
            reply: vec![WAITING_FOR, AT],
            example: r#"{ "name": "close" }"#,
        },
        Method {
            name: "journal",
            group: Group::Documents,
            about: "The run so far as a scenario that replays it to the bit: what it began \
                    with and everything done since, at its time and with its author, as it \
                    was asked for (`asked`) and resolved (`do`).",
            kinds: Vec::new(),
            answer: "the journal, as a scenario with a `replay` section",
            arguments: Vec::new(),
            reply: vec![A_SCENARIO, AT],
            example: "{}",
        },
        Method {
            name: "save_world",
            group: Group::Documents,
            about: "The world as it stands, as a scenario to start from again.",
            kinds: Vec::new(),
            answer: "the world, as a scenario with a `world` section",
            arguments: Vec::new(),
            reply: vec![A_SCENARIO, AT],
            example: "{}",
        },
        Method {
            name: "frame",
            group: Group::Documents,
            about: "What a viewer draws: every atom the world has had, where each is, and \
                    which are in the world now. With the charge, the unpaired electrons and \
                    the calculator, so that a viewer can compute what it draws by itself.",
            kinds: Vec::new(),
            answer: "the frame",
            arguments: Vec::new(),
            reply: FRAME.to_vec(),
            example: "{}",
        },
        Method {
            name: "describe",
            group: Group::Find,
            about: "Describes what is named: a kind of query, an action, a tool. For each: \
                    what it does, how it is written, an example, and what it answers. Ask \
                    about the few you are about to use. A whole family is described by its \
                    name (\"query\", \"action\", \"condition\", \"scenario\"); \"query\" is \
                    also a tool, and is described as both. With nothing named, it lists the \
                    names there are.",
            kinds: Vec::new(),
            answer: "the description and the schemas of what was named",
            arguments: DESCRIBE.to_vec(),
            reply: DESCRIBED.to_vec(),
            example: r#"{ "names": ["distance", "push"] }"#,
        },
        Method {
            name: "help",
            group: Group::Find,
            about: "The help, to find your way: with nothing asked for, what this is and the \
                    topics there are; with a topic, its text: how a run goes, how atoms are \
                    named, how amounts are written. For how exactly something is written, \
                    `describe` it.",
            kinds: Vec::new(),
            answer: "the introduction and the topics, or the text of a topic",
            arguments: HELP.to_vec(),
            reply: HELP_READ.to_vec(),
            example: r#"{ "topic": "run" }"#,
        },
    ]
}

/// Calls a tool by its name, with its arguments, as `caller`: the name actions go into the
/// journal under (`user`, `ai`, a client's name). The answer is JSON; a refusal has the
/// shape every refusal has.
pub fn call(session: &mut Session, caller: &str, name: &str, arguments: &Value) -> Value {
    let at = session.moment();
    match answer(session, caller, name, arguments) {
        Ok(mut answer) => {
            // What is about the tools and not about the world has no boundary to say.
            let is_about_the_world = methods()
                .iter()
                .any(|method| method.name == name && method.group != Group::Find);
            if is_about_the_world && answer.get("at").is_none() {
                answer["at"] = json!(at);
            }
            hold_to_its_table(name, arguments, &answer);
            answer
        }
        Err(error) => refusal(Some(at), &error),
    }
}

/// The table a reply is described by: for a query or an action, that of its kind.
fn table_of_the_reply(name: &str, arguments: &Value) -> Vec<Field> {
    let kind_named = |argument: &str, field: &str| {
        let written = arguments.get(argument)?;
        written.get(field)?.as_str()
    };
    if name == "query" {
        let asked = kind_named("ask", "query");
        let kind = QUERIES.iter().find(|kind| Some(kind.name) == asked);
        if let Some(kind) = kind {
            return reply_to_a_query(kind);
        }
    }
    if name == "act" {
        let done = kind_named("do", "action");
        let kind = ACTIONS.iter().find(|kind| Some(kind.name) == done);
        if let Some(kind) = kind {
            return reply_to_an_action(kind);
        }
    }
    let methods = methods();
    let method = methods.iter().find(|method| method.name == name);
    method
        .map(|method| method.reply.clone())
        .unwrap_or_default()
}

/// Holds a reply to the table that describes it, where the engine is built for testing:
/// the schema an agent is shown of a reply is made from that table, so a reply that does
/// not fit it is a description that is wrong.
fn hold_to_its_table(name: &str, arguments: &Value, reply: &Value) {
    if !cfg!(debug_assertions) {
        return;
    }
    let table = table_of_the_reply(name, arguments);
    let fitted = fits_fields(reply, &table, name);
    assert!(
        fitted.is_ok(),
        "the reply of {name} is not what its table says: {fitted:?}\n{reply}"
    );
}

/// Whether a call was refused.
pub fn is_refusal(answer: &Value) -> bool {
    answer.get("error").is_some()
}

/// The refusal of arguments that are no object, with an example of the tool's own to go by.
fn not_an_object(name: &str, arguments: &Value) -> Error {
    let methods = methods();
    let example = methods
        .iter()
        .find(|method| method.name == name)
        .map_or("{}", |method| method.example);
    Error::action(format!(
        "{name}: the arguments are an object, like {example}, not {arguments}"
    ))
}

/// What was asked of `describe` or `help`, as the tool reads it.
///
/// These two are where an agent finds its way before it knows how anything is written, so
/// they take what an agent is likely to write first: a name alone for the list of names
/// (`"orient"`), a list where the object with the list is meant (`["orient", "push"]`), a
/// topic alone (`"run"`), nothing at all.
fn as_asked(name: &str, arguments: &Value) -> Result<Map<String, Value>> {
    let mut asked = Map::new();
    match (name, arguments) {
        (_, Value::Null) => {}
        (_, Value::Object(written)) => asked = written.clone(),
        ("describe", Value::String(_)) | ("describe", Value::Array(_)) => {
            asked.insert("names".into(), arguments.clone());
        }
        ("help", Value::String(_)) => {
            asked.insert("topic".into(), arguments.clone());
        }
        _ => return Err(not_an_object(name, arguments)),
    }
    Ok(asked)
}

/// The names `describe` was asked about: one name, or a list of them.
fn names_asked_about(written: &Value, path: &str) -> Result<Vec<String>> {
    let not_names = || {
        Error::action(format!(
            "{path} is a name or a list of names, like \"orient\" or [\"orient\", \"push\"], \
             not {written}"
        ))
    };
    match written {
        Value::String(one) => Ok(vec![one.clone()]),
        Value::Array(several) => several
            .iter()
            .map(|name| name.as_str().map(str::to_string).ok_or_else(not_names))
            .collect(),
        _ => Err(not_names()),
    }
}

fn answer(session: &mut Session, caller: &str, name: &str, arguments: &Value) -> Result<Value> {
    let Value::Object(written) = arguments else {
        return Err(not_an_object(name, arguments));
    };
    match name {
        "query" => ask(session, written),
        "act" => act(session, caller, written),
        "run" | "resume" | "retry" => run(session, name, written),
        "watch" | "stop_watching" => events(session, name, written),
        "journal" | "save_world" | "frame" => document(session, name, written),
        "describe" | "help" => find(name, written),
        "start" => Err(Error::action(
            "start loads a world: it is called on a host (api::Host), not on a world that is \
             loaded already",
        )),
        _ => {
            let names: Vec<&str> = methods().iter().map(|method| method.name).collect();
            Err(Error::action(format!(
                "no tool \"{name}\"; there are: {}",
                names.join(", ")
            )))
        }
    }
}

const ASK: &[Field] = &[Field::required(
    "ask",
    Kind::Defined(&QUERY),
    "the query, written whole",
)];

const DO: &[Field] = &[
    Field::required("do", Kind::Defined(&ACTION), "the action, written whole"),
    REPORT,
];

fn ask(session: &mut Session, arguments: &Map<String, Value>) -> Result<Value> {
    let in_tool = |error: Error| error.in_context("query");
    let fields = Fields::of_map(arguments, "", ASK).map_err(in_tool)?;
    let written = fields.written("ask").ok_or_else(|| {
        Error::action(
            "query: say what is asked: { \"ask\": { \"query\": kind, ...its arguments } }",
        )
    })?;
    let query = Query::from_json(written)?;
    // What a reader accepted, the description must accept: the schema an agent is shown is
    // made from the same tables, and this holds the two together wherever a call is made.
    let fitted = fits(written, &Query::KIND, "query");
    debug_assert!(
        fitted.is_ok(),
        "a query was read that its table refuses: {fitted:?}"
    );
    let answer = session.observe(&query)?;
    Ok(to_json(&answer))
}

fn act(session: &mut Session, caller: &str, arguments: &Map<String, Value>) -> Result<Value> {
    let in_tool = |error: Error| error.in_context("act");
    let fields = Fields::of_map(arguments, "", DO).map_err(in_tool)?;
    let written = fields.written("do").ok_or_else(|| {
        Error::action("act: say what is done: { \"do\": { \"action\": name, ...its fields } }")
    })?;
    let without_report: Option<bool> = fields.optional("report").map_err(in_tool)?;
    let want_report = without_report.unwrap_or(true);
    let action = read_action(session, written)?;
    let done = session.intervene(&action, Some(written), caller, want_report)?;
    Ok(to_json(&done))
}

fn run(session: &mut Session, name: &str, arguments: &Map<String, Value>) -> Result<Value> {
    let in_tool = |error: Error| error.in_context(name);
    match name {
        "run" => {
            let fields = Fields::of_map(arguments, "", RUN).map_err(in_tool)?;
            let duration: Duration = fields.required("for").map_err(in_tool)?;
            let report = session.run_for(duration)?;
            Ok(to_json(&report))
        }
        "resume" => {
            Fields::of_map(arguments, "", &[]).map_err(in_tool)?;
            if !session.resume() {
                let not_paused = Error::action(format!(
                    "resume: the run is not paused: it is {}",
                    state_in_a_word(session)
                ));
                return Err(not_paused.not_now());
            }
            Ok(to_json(session.state()))
        }
        "retry" => {
            Fields::of_map(arguments, "", &[]).map_err(in_tool)?;
            if !session.retry_after_stall() {
                let not_stalled = Error::action(format!(
                    "retry: the run has not stalled: it is {}",
                    state_in_a_word(session)
                ));
                return Err(not_stalled.not_now());
            }
            Ok(to_json(session.state()))
        }
        other => unreachable!("the tool \"{other}\" is not one that lets the run go"),
    }
}

fn state_in_a_word(session: &Session) -> String {
    let state = to_json(session.state());
    state["state"].as_str().unwrap_or("unknown").to_string()
}

fn events(session: &mut Session, name: &str, arguments: &Map<String, Value>) -> Result<Value> {
    match name {
        "watch" => {
            let event = read_event(session, &Value::Object(arguments.clone()))?;
            session.watch(event)?;
        }
        "stop_watching" => {
            let fields = Fields::of_map(arguments, "", STOP_WATCHING)
                .map_err(|error| error.in_context(name))?;
            let event: String = fields
                .required("name")
                .map_err(|error| error.in_context(name))?;
            session.stop_watching(&event)?;
        }
        other => unreachable!("the tool \"{other}\" is not one about events"),
    }
    Ok(json!({ "waiting_for": session.names_waited_for() }))
}

fn document(session: &mut Session, name: &str, arguments: &Map<String, Value>) -> Result<Value> {
    let in_tool = |error: Error| error.in_context(name);
    match name {
        "journal" => {
            Fields::of_map(arguments, "", &[]).map_err(in_tool)?;
            Ok(json!({ "scenario": session.journal().to_json() }))
        }
        "save_world" => {
            Fields::of_map(arguments, "", &[]).map_err(in_tool)?;
            Ok(json!({ "scenario": session.save_world().to_json() }))
        }
        "frame" => {
            Fields::of_map(arguments, "", &[]).map_err(in_tool)?;
            Ok(to_json(&session.frame()))
        }
        other => unreachable!("the tool \"{other}\" is not one that gives a document"),
    }
}

/// Answers the tools that say how the tools are used, which need no world.
fn find(name: &str, arguments: &Map<String, Value>) -> Result<Value> {
    let in_tool = |error: Error| error.in_context(name);
    match name {
        "describe" => {
            let fields = Fields::of_map(arguments, "", DESCRIBE).map_err(in_tool)?;
            let names = fields
                .optional_with("names", names_asked_about)
                .map_err(in_tool)?;
            let with_reply: bool = fields.or_default("reply").map_err(in_tool)?;
            description_of(&names.unwrap_or_default(), with_reply)
        }
        "help" => {
            let fields = Fields::of_map(arguments, "", HELP).map_err(in_tool)?;
            let Some(wanted) = fields.written("topic") else {
                let topics: Vec<Value> = HELP_TOPICS
                    .iter()
                    .map(|topic| json!({ "topic": topic.name, "title": topic.title }))
                    .collect();
                return Ok(json!({ "text": INTRODUCTION, "topics": topics }));
            };
            let topic = HELP_TOPICS
                .iter()
                .find(|topic| Some(topic.name) == wanted.as_str());
            let topic = topic.ok_or_else(|| {
                let names: Vec<&str> = HELP_TOPICS.iter().map(|topic| topic.name).collect();
                Error::action(format!("help: topic is one of: {}", names.join(", ")))
            })?;
            Ok(json!({ "topic": topic.name, "title": topic.title, "text": topic.text }))
        }
        other => unreachable!("the tool \"{other}\" is not one that says how"),
    }
}

/// The names there are to ask `describe` about.
fn names_there_are() -> Value {
    let tools: Vec<&str> = methods().iter().map(|method| method.name).collect();
    let mut families: Vec<&str> = NAMED_KINDS.iter().map(|kind| kind.name).collect();
    families.push("scenario");
    json!({
        "queries": QUERY_NAMES.as_slice(),
        "actions": ACTION_NAMES.as_slice(),
        "tools": tools,
        "families": families
    })
}

/// A query of a kind as it is written whole, from the arguments of its example.
fn written_whole(named_by: &str, name: &str, example: &str) -> Value {
    let mut written = json!({ named_by: name });
    let of_the_kind: Value = serde_json::from_str(example).expect("an example is JSON");
    if let (Some(whole), Value::Object(fields)) = (written.as_object_mut(), of_the_kind) {
        whole.extend(fields);
    }
    written
}

/// The description of one kind of query. `with_reply`: with the schema of what it answers.
fn described_query(
    kind: &'static QueryKind,
    with_reply: bool,
    definitions: &mut Map<String, Value>,
) -> Value {
    let mut described = json!({
        "name": kind.name,
        "is": "a kind of query: it is the `ask` of the tool `query`, and of the condition \
               of an event",
        "about": in_one_line(kind.about),
        "written": schema_into(kind.fields, definitions),
        "example": json!({ "ask": written_whole("query", kind.name, kind.example) }),
        "answers": kind.answer
    });
    if with_reply {
        let reply = reply_to_a_query(kind);
        described["reply"] = schema_narrowing(&ANSWER, &reply[..1], definitions);
    }
    described
}

/// The description of one action. `with_reply`: with the schema of what it answers.
fn described_action(
    kind: &'static ActionKind,
    with_reply: bool,
    definitions: &mut Map<String, Value>,
) -> Value {
    let fields = written_fields(kind.name).expect("an action in the list is written");
    let mut described = json!({
        "name": kind.name,
        "is": "an action: it is the `do` of the tool `act`, and an item of the setup of a \
               scenario",
        "about": in_one_line(kind.about),
        "written": schema_into(fields, definitions),
        "example": json!({ "do": written_whole("action", kind.name, kind.example) }),
        "answers": kind.report
    });
    if with_reply {
        let reply = reply_to_an_action(kind);
        described["reply"] = schema_narrowing(&DONE, &reply[3..], definitions);
    }
    described
}

/// The description of one tool. `with_reply`: with the schema of what it answers.
fn described_tool(
    method: &Method,
    with_reply: bool,
    definitions: &mut Map<String, Value>,
) -> Value {
    let example: Value = serde_json::from_str(method.example).expect("an example is JSON");
    let mut described = json!({
        "name": method.name,
        "is": "a tool",
        "about": in_one_line(method.about),
        "written": method.schema_into(definitions),
        "example": example,
        "answers": method.answer
    });
    if with_reply {
        described["reply"] = method.reply_schema_into(definitions);
    }
    described
}

/// The answer of `describe`: what was named, with the schemas, which share one set of
/// definitions.
fn description_of(names: &[String], with_reply: bool) -> Result<Value> {
    let methods = methods();
    let mut definitions = Map::new();
    leave_out_the_families(&mut definitions);

    let mut described = Vec::new();
    let mut families_asked_about: Vec<&str> = Vec::new();
    let mut scenario_is_asked_about = false;
    for name in names {
        if name == "scenario" {
            scenario_is_asked_about = true;
            continue;
        }
        // A name may be a family and a tool at once ("query"): then both are described,
        // the tool with how it is called and the family with what is written in it.
        let family = NAMED_KINDS.iter().find(|kind| kind.name == name);
        if let Some(family) = family {
            define(family, &mut definitions);
            families_asked_about.push(family.name);
        }
        if let Some(kind) = QUERIES.iter().find(|kind| kind.name == name) {
            described.push(described_query(kind, with_reply, &mut definitions));
        } else if let Some(kind) = ACTIONS.iter().find(|kind| kind.name == name) {
            described.push(described_action(kind, with_reply, &mut definitions));
        } else if let Some(method) = methods.iter().find(|method| method.name == name) {
            described.push(described_tool(method, with_reply, &mut definitions));
        } else if family.is_none() {
            return Err(Error::action(format!(
                "describe: nothing is called \"{name}\". There are the kinds of query ({}), \
                 the actions ({}), the tools ({}), and the families query, action, \
                 condition, event, selector, point, axis, moment, scenario",
                QUERY_NAMES.join(", "),
                ACTION_NAMES.join(", "),
                methods
                    .iter()
                    .map(|method| method.name)
                    .collect::<Vec<&str>>()
                    .join(", ")
            )));
        }
    }

    let schemas: Vec<&Value> = described.iter().collect();
    keep_what_is_referred_to(&schemas, &mut definitions, &families_asked_about);
    let mut answer = json!({ "described": described, "$defs": definitions });
    if names.is_empty() {
        answer["names"] = names_there_are();
    }
    if scenario_is_asked_about {
        answer["scenario"] = Scenario::schema();
    }
    Ok(answer)
}

/// An engine and the world it holds, if one is loaded: what the tools are called on by a
/// host that begins with nothing, such as a tool server.
pub struct Host {
    engine: Engine,
    session: Option<Session>,
}

impl Host {
    pub fn new(engine: Engine) -> Host {
        Host {
            engine,
            session: None,
        }
    }

    /// The world that is loaded and the run around it, if there is one.
    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }

    /// Loads a scenario: the world of the host is the one it describes. A world that was
    /// loaded before is let go of, unless the scenario is refused: then it stays.
    pub fn start(&mut self, scenario: &Value, parameters: &ParameterValues) -> Result<()> {
        let scenario = Scenario::from_json(scenario, parameters)?;
        self.session = Some(self.engine.start(scenario)?);
        Ok(())
    }

    /// Calls a tool by its name, with its arguments, as `caller`. `start` loads a world;
    /// `describe` and `help` need none; every other tool is called on the world that is
    /// loaded, and says so if none is.
    pub fn call(&mut self, caller: &str, name: &str, arguments: &Value) -> Value {
        if name == "describe" || name == "help" {
            let found = as_asked(name, arguments).and_then(|asked| find(name, &asked));
            return match found {
                Ok(found) => {
                    hold_to_its_table(name, arguments, &found);
                    found
                }
                Err(error) => refusal(None, &error),
            };
        }
        if name == "start" {
            return match self.start_as_written(arguments) {
                Ok(()) => {
                    let started = self.what_was_started(caller);
                    hold_to_its_table("start", arguments, &started);
                    started
                }
                // There may be no world, and so no boundary the refusal was given at.
                Err(error) => refusal(None, &error),
            };
        }
        match &mut self.session {
            Some(session) => call(session, caller, name, arguments),
            None => {
                let nothing_loaded = Error::action(format!(
                    "{name}: no world is loaded: call `start` with a scenario first"
                ));
                refusal(None, &nothing_loaded.not_now())
            }
        }
    }

    fn start_as_written(&mut self, arguments: &Value) -> Result<()> {
        let in_start = |error: Error| error.in_context("start");
        let fields = Fields::of(arguments, "", START).map_err(in_start)?;
        let scenario = match (fields.written("scenario"), fields.written("path")) {
            (Some(scenario), None) => scenario.clone(),
            (None, Some(Value::String(path))) => read_scenario_file(path)?,
            _ => {
                return Err(Error::action(
                    "start: write exactly one of `scenario` (the scenario itself) and `path` \
                     (a file with one)",
                ))
            }
        };
        let parameters: ParameterValues = match fields.written("parameters") {
            None => ParameterValues::new(),
            Some(written) => serde_json::from_value(written.clone()).map_err(|error| {
                Error::action(format!("start: parameters: names with numbers: {error}"))
            })?,
        };
        self.start(&scenario, &parameters)
    }

    /// The answer of `start`: what there is to work with now.
    fn what_was_started(&mut self, caller: &str) -> Value {
        let session = self
            .session
            .as_mut()
            .expect("a scenario that started has a session");
        let world = call(
            session,
            caller,
            "query",
            &json!({ "ask": { "query": "world" } }),
        );
        let status = call(
            session,
            caller,
            "query",
            &json!({ "ask": { "query": "status" } }),
        );
        json!({
            "at": session.moment(),
            "started": true,
            "warnings": session.warnings(),
            "parameters": session.parameters(),
            "world": world["answer"],
            "status": status["answer"]
        })
    }
}

fn read_scenario_file(path: &str) -> Result<Value> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| Error::action(format!("start: {path}: {error}")))?;
    serde_json::from_str(&text).map_err(|error| Error::action(format!("start: {path}: {error}")))
}

/// Reads an action as a host writes it. An `add` that names one of the scenario's molecules
/// has the molecule put in.
pub fn read_action(session: &Session, written: &Value) -> Result<Action> {
    let written = put_in_named_molecules(written, session.molecules())?;
    Action::from_json(&written)
}

/// Reads an event as a host writes it, against the events the run of the session has: the
/// name must be a new one, and `after` must name one of them.
pub fn read_event(session: &Session, written: &Value) -> Result<NamedEvent> {
    let names = session.event_names();
    let known: Vec<&str> = names.iter().map(String::as_str).collect();
    NamedEvent::from_json(written, "event", &known)
}

/// A refusal as JSON, at the boundary it was given at if there is a world.
pub fn refusal(at: Option<Moment>, error: &Error) -> Value {
    let kind = match error.kind {
        ErrorKind::Scenario => "scenario",
        ErrorKind::Action => "action",
        ErrorKind::Selector => "selector",
        ErrorKind::Calculator => "calculator",
    };
    let consequence = match error.consequence {
        Consequence::Mistake => "mistake",
        Consequence::NotNow => "not_now",
        Consequence::EngineFailed => "engine_failed",
    };
    let mut written = json!({
        "error": error.message, "kind": kind, "consequence": consequence
    });
    if let Some(at) = at {
        written["at"] = json!(at);
    }
    if !error.candidates.is_empty() {
        written["candidates"] = json!(error.candidates);
    }
    written
}

fn to_json<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("what the engine gives is plain data")
}

/// What `help` says when no topic is asked for: what the engine is and how to find the rest.
/// An agent over MCP is sent the same text when it connects.
pub const INTRODUCTION: &str = "\
chemsim runs quantum molecular dynamics of one small world of atoms. A world is loaded with \
`start`. You ask about it with `query`, act on it with `act`, and let time pass with `run`: \
it does not run by itself.

`describe` is the reference. With nothing named it lists every name there is: the kinds of \
query, the actions, the tools. For a name it says exactly how that is written, with an \
example, and what it answers. Describe a kind of query or an action before you use it for \
the first time. The examples are written for a world of ammonia and borane (`N1`, \
`B1`): they show the form, and the ids of your atoms are in the query `world`.

Every amount is written with its unit: { \"unit\": \"A\", \"amount\": 3.2 }. Whatever is \
refused says what is wrong and has `consequence`: `mistake` (change the request), `not_now` \
(the world is not in a state for it) or `engine_failed` (the calculator failed).

`help` with a topic says what no reference does.";

/// A topic of `help`: a text about the engine that no schema says.
pub struct HelpTopic {
    pub name: &'static str,
    pub title: &'static str,
    pub text: &'static str,
}

/// The topics of `help`: what a host should read before it begins.
pub const HELP_TOPICS: &[HelpTopic] = &[
    HelpTopic {
        name: "run",
        title: "How a run goes",
        text: "\
The engine holds one world: atoms that move by quantum-chemical forces. It does not run by
itself. Time passes only when `run` is called, and `run` says for how long.

Everything happens at a boundary between two steps: asking, acting, pausing. Every answer
says the boundary it was given at, `at: { step, time }`.

A run is in one of four states (the query `status` says which):

- `ready`: nothing stops it, and `run` lets it go on. This is also what a run that came
  back because its time was up says: ready does not mean that time is passing.
- `paused`, with `on`: events that pause the run have happened. The world stands where they
  happened. Look at it, act on it if you want, then `resume` and `run`.
- `stalled`, with `failure`: the calculator failed on a step. The world stands at its last
  boundary. Change a setting of the calculator with the action `set` (the query `calculator`
  says which there are), then `retry` and `run`.
- `failed`, with `failure`: the run cannot go on.

To be told when something happens, `watch` for it: an event is a name and a condition on
the world. When the condition comes true the event has happened, is in the `events` of the
run with its moment, and pauses the run if it says so. Nothing is done to the world when an
event happens: you look and you decide.

The usual way: the query `world` to learn the names; `watch` for what you are after, with
`\"pause\": true`; `run` for a while; read why it came back.",
    },
    HelpTopic {
        name: "names",
        title: "How atoms are named",
        text: "\
An atom has an id: the symbol of its element and a number, `N1`, `H3`. An id always means
the same atom. An atom that was removed stays listed as gone and its id is never given
again.

Nothing else in the world has a name: no molecule, no group of atoms. What the atoms are
gathered into is read from the bonds as they are now. A fragment is the atoms that bonds
join together: a molecule, an ion, a radical, or an atom on its own. The fragment an atom is
in now is `{ \"fragment_of\": \"N1\" }`, and after a reaction the same words mean what the
atom is in then. The query `fragments` lists them all, each with its formula and its atoms.

`add` reports the ids it gave the new atoms. Keep one of them: it is how you name what you
added, as `{ \"fragment_of\": that atom }`.

Where atoms are wanted, a selector is written: the id of an atom, or an object that picks
atoms by what they are now, or a list of these. Where a place is wanted, a point; where a
direction, an axis. `describe` says which a query or an action takes, and how each is
written.

The query `world` lists the atoms there are.",
    },
    HelpTopic {
        name: "quantities",
        title: "How amounts are written",
        text: "\
Every amount is written with its unit: `{ \"unit\": \"A\", \"amount\": 3.2 }`. A bare
number where an amount is wanted is refused.

- length: `A` (angstrom), `bohr`
- energy: `kcal_mol`, `kJ_mol`, `eV`, `Eh` (hartree)
- time: `fs`, `ps`
- temperature: `K`
- angle: `deg`, `rad`
- velocity: `A_fs`, `A_ps`, `au`
- force: `kcal_mol_A`, `Eh_bohr`
- stiffness: `kcal_mol_A2`, `Eh_bohr2`
- dipole moment: `D`, `e_bohr`

A position is a length whose amount is `[x, y, z]`.

Counts are plain numbers: charges, unpaired electrons, seeds, step numbers.

The engine answers in `A`, `deg`, `kcal_mol`, `K` and `A_ps`, and the energy of the world
in `Eh`.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::electron_queries::tests::SpringsWithOrbitals;
    use crate::model::tests::example_model_json;
    use crate::quantity::written::{angstrom, fs, kcal_mol, kelvin};
    use crate::scenario::tests::two_hydrogens;
    use crate::scenario::FORMAT;
    use crate::shape::references_to_nowhere;

    /// Ammonia and borane 3.2 Å apart, on springs: the world the examples are written for.
    fn ammonia_and_borane() -> Value {
        let ammonia = json!({
            "charge": 0,
            "elements": ["N", "H", "H", "H"],
            "positions": angstrom([
                [0.0, 0.0, 0.0], [-0.37, 0.82, 0.47], [-0.37, -0.82, 0.47], [-0.37, 0.0, -0.94]
            ])
        });
        let borane = json!({
            "charge": 0,
            "elements": ["B", "H", "H", "H"],
            "positions": angstrom([
                [0.0, 0.0, 0.0], [0.0, 0.0, 1.16], [0.0, -1.01, -0.58], [0.0, 1.01, -0.58]
            ])
        });
        json!({
            "format": FORMAT,
            "model": example_model_json(),
            "molecules": { "nh3": ammonia, "bh3": borane },
            "setup": [
                { "action": "add", "molecule": "nh3", "center": angstrom([0, 0, 0]) },
                {
                    "action": "add", "molecule": "bh3",
                    "center": angstrom([3.2, 0.0, 0.0])
                },
                { "action": "thermalize", "temperature": kelvin(300), "seed": 7 }
            ]
        })
    }

    fn engine() -> Engine {
        // Springs that tell orbitals too, so that every kind of query has an answer.
        crate::session::tests::engine_on(|| Box::new(SpringsWithOrbitals::new()))
    }

    fn session() -> Session {
        let scenario = Scenario::from_json(&ammonia_and_borane(), &ParameterValues::new());
        engine().start(scenario.unwrap()).unwrap()
    }

    /// A host with the world of ammonia and borane loaded.
    fn host() -> Host {
        let mut host = Host::new(engine());
        host.start(&ammonia_and_borane(), &ParameterValues::new())
            .unwrap();
        host
    }

    fn query(session: &mut Session, written: Value) -> Value {
        call(session, "ai", "query", &json!({ "ask": written }))
    }

    fn act(session: &mut Session, written: Value) -> Value {
        call(session, "ai", "act", &json!({ "do": written }))
    }

    fn message(answer: &Value) -> String {
        answer["error"].as_str().unwrap_or_default().to_string()
    }

    #[test]
    fn there_are_thirteen_tools_and_each_says_what_it_does() {
        let methods = methods();
        let names: Vec<&str> = methods.iter().map(|method| method.name).collect();
        assert_eq!(
            names,
            [
                "start",
                "query",
                "act",
                "run",
                "resume",
                "retry",
                "watch",
                "stop_watching",
                "journal",
                "save_world",
                "frame",
                "describe",
                "help"
            ]
        );
        for method in &methods {
            let name = method.name;
            assert!(
                !method.about.is_empty() && !method.answer.is_empty(),
                "{name}"
            );
            assert!(!method.reply.is_empty(), "{name}");
            for field in method.arguments.iter().chain(&method.reply) {
                assert!(!field.about.is_empty(), "{name}.{}", field.name);
            }
            // A reply about the world says the boundary it was given at.
            let says_the_boundary = method.reply.iter().any(|field| field.name == "at");
            assert_eq!(says_the_boundary, method.group != Group::Find, "{name}");

            let schema = method.schema();
            assert_eq!(schema["type"], json!("object"), "{name}");
            let missing = references_to_nowhere(&schema);
            assert!(missing.is_empty(), "{name} refers to {missing:?}");
            // The example is what the schema says, as far as the schema goes.
            let example: Value = serde_json::from_str(method.example).unwrap();
            for field in &method.arguments {
                if let Some(written) = example.get(field.name) {
                    assert_eq!(fits(written, &field.kind, field.name), Ok(()), "{name}");
                }
            }
        }
        // The two tools that are written in many kinds say which kinds, a line each.
        let query = &methods[1];
        assert_eq!(query.kinds.len(), QUERIES.len());
        assert_eq!(query.kinds[2].0, "distance");
        assert_eq!(query.kinds[2].1, "The distance between two points.");
        // What is asked is one argument, said to be an object: so a client hands it over
        // as it is written, lists and all.
        let schema = query.schema();
        assert_eq!(schema["required"], json!(["ask"]));
        assert_eq!(schema["properties"]["ask"]["type"], json!("object"));
        assert_eq!(schema["additionalProperties"], json!(false));
        let act = methods[2].schema();
        assert_eq!(act["properties"]["do"]["type"], json!("object"));
        assert_eq!(methods[2].kinds.len(), ACTIONS.len());

        // What a host reads before it has asked for anything is small.
        let everything: usize = methods
            .iter()
            .map(|method| method.schema().to_string().len() + method.about.len())
            .sum();
        assert!(everything < 12_000, "the tools are {everything} bytes");
    }

    #[test]
    fn every_kind_of_query_and_every_action_can_be_called_as_its_example_is_written() {
        for kind in QUERIES {
            let mut session = session();
            let written = written_whole("query", kind.name, kind.example);
            let answer = query(&mut session, written.clone());
            assert!(!is_refusal(&answer), "{written}: {answer}");
            assert!(answer["at"]["step"].is_number(), "{written}: {answer}");
        }
        for kind in ACTIONS {
            let mut session = session();
            let written = written_whole("action", kind.name, kind.example);
            let done = act(&mut session, written.clone());
            assert!(!is_refusal(&done), "{written}: {done}");
        }
    }

    #[test]
    fn every_tool_can_be_called_as_its_example_is_written() {
        for method in methods() {
            let example: Value = serde_json::from_str(method.example).unwrap();
            let mut host = host();
            if method.name == "resume" {
                let now = json!({ "name": "now", "when": { "elapsed": fs(0) }, "pause": true });
                host.call("ai", "watch", &now);
                host.call("ai", "run", &json!({ "for": fs(1) }));
            }
            if method.name == "stop_watching" {
                let watch: Value = serde_json::from_str(methods()[6].example).unwrap();
                host.call("ai", "watch", &watch);
            }
            // `start` reads a file that is beside the crate.
            if method.name == "start" {
                continue;
            }
            let answer = host.call("ai", method.name, &example);
            // `retry` has nothing to retry here, and says so: nothing was written wrong.
            if method.name == "retry" {
                assert_eq!(answer["consequence"], json!("not_now"), "{answer}");
                continue;
            }
            assert!(!is_refusal(&answer), "{}: {answer}", method.name);
        }
    }

    #[test]
    fn a_query_and_an_action_are_written_whole_as_a_scenario_writes_them() {
        let mut session = session();
        let distance = query(
            &mut session,
            json!({ "query": "distance", "from": { "fragment_of": "N1" }, "to": { "fragment_of": "B1" } }),
        );
        assert_eq!(distance["at"], json!({ "step": 0, "time": fs(0.0) }));
        assert_eq!(distance["answer"]["unit"], json!("A"));
        assert!((distance["answer"]["amount"].as_f64().unwrap() - 3.2).abs() < 1e-9);

        let push = json!({
            "action": "push", "what": { "fragment_of": "N1" }, "toward": { "fragment_of": "B1" }, "energy": kcal_mol(3)
        });
        let done = act(&mut session, push);
        assert_eq!(done["resolved"][0]["action"], json!("set_state"));
        assert!(done["report"]["collision"]["kinetic"]["amount"].is_number());
        assert_eq!(session.run().journal().last().unwrap().by, "ai");

        // Without a report, when it is not wanted.
        let turn = json!({
            "action": "orient", "what": { "fragment_of": "B1" }, "axis": { "normal_of": { "fragment_of": "B1" } }, "toward": "N1"
        });
        let without_report = json!({ "do": turn, "report": false });
        let turned = call(&mut session, "user", "act", &without_report);
        assert!(turned["report"].is_null(), "{turned}");
        assert_eq!(session.run().journal().last().unwrap().by, "user");

        // An `add` may name a molecule of the scenario.
        let add = json!({
            "action": "add", "molecule": "nh3", "center": angstrom([0, 9, 0])
        });
        let added = act(&mut session, add);
        assert_eq!(added["report"]["atoms"], json!(["N2", "H7", "H8", "H9"]));

        // What a condition of an event asks is the same query, written the same way.
        let close = json!({
            "name": "close", "pause": true,
            "when": {
                "ask": { "query": "distance", "from": { "fragment_of": "N1" }, "to": { "fragment_of": "B1" } },
                "below": angstrom(1)
            }
        });
        let watching = call(&mut session, "ai", "watch", &close);
        assert_eq!(watching["waiting_for"], json!(["close"]));
    }

    #[test]
    fn every_refusal_has_the_same_shape_and_names_what_is_wrong() {
        let mut session = session();
        let no_tool = call(&mut session, "ai", "weigh", &json!({}));
        assert!(
            message(&no_tool).starts_with("no tool \"weigh\"; there are: start, query, act, "),
            "{no_tool}"
        );
        assert_eq!(no_tool["consequence"], json!("mistake"));
        assert_eq!(no_tool["at"], json!({ "step": 0, "time": fs(0.0) }));

        let no_kind = query(
            &mut session,
            json!({ "query": "weight", "of": { "fragment_of": "N1" } }),
        );
        assert!(message(&no_kind).starts_with("unknown query \"weight\"; known: world, "));
        let unnamed = query(&mut session, json!({ "from": "N1", "to": "B1" }));
        assert!(message(&unnamed).starts_with("a query is an object, { \"query\": kind"));
        let misspelled = query(
            &mut session,
            json!({ "query": "distance", "from": "N1", "too": "B1" }),
        );
        assert_eq!(
            message(&misspelled),
            "distance: unknown field `too`; it may have: query, from, to"
        );
        let not_an_object = call(
            &mut session,
            "ai",
            "query",
            &json!(["distance", "N1", "B1"]),
        );
        assert_eq!(
            message(&not_an_object),
            "query: the arguments are an object, like { \"ask\": { \"query\": \"distance\", \
             \"from\": \"N1\", \"to\": \"B1\" } }, not [\"distance\",\"N1\",\"B1\"]"
        );

        let ambiguous = query(
            &mut session,
            json!({ "query": "bond", "between": [{ "bonded_to": "N1" }, "B1"] }),
        );
        assert_eq!(ambiguous["candidates"], json!(["H1", "H2", "H3"]));
        assert_eq!(ambiguous["kind"], json!("selector"));

        let no_action = act(&mut session, json!({ "action": "fly" }));
        assert!(message(&no_action).starts_with("unknown action \"fly\"; known: add, "));
        let wrong_unit = act(
            &mut session,
            json!({ "action": "push", "what": { "fragment_of": "N1" }, "toward": { "fragment_of": "B1" }, "energy": angstrom(3) }),
        );
        assert!(
            message(&wrong_unit).starts_with("push: energy: \"A\" is not a unit of energy"),
            "{wrong_unit}"
        );
        assert!(wrong_unit.get("resolved").is_none());

        let nobody = act(
            &mut session,
            json!({ "action": "remove", "what": { "bonded_to": { "fragment_of": "N1" } }, "charge": 0 }),
        );
        assert_eq!(nobody["consequence"], json!("not_now"), "{nobody}");
    }

    #[test]
    fn a_host_loads_a_world_and_then_the_tools_work_on_it() {
        let mut host = Host::new(engine());
        // Before a world is loaded a tool says what to do, and nothing was written wrong.
        let early = host.call("ai", "query", &json!({ "ask": { "query": "world" } }));
        assert_eq!(
            early["error"],
            json!("query: no world is loaded: call `start` with a scenario first")
        );
        assert_eq!(early["consequence"], json!("not_now"));
        assert!(early.get("at").is_none(), "there is no boundary yet");
        // What says how the tools are used needs no world.
        let topic = host.call("ai", "help", &json!({ "topic": "run" }));
        assert!(topic["text"]
            .as_str()
            .unwrap()
            .contains("A run is in one of four states"));

        let started = host.call(
            "ai",
            "start",
            &json!({ "scenario": two_hydrogens(), "parameters": { "gap": 4.0 } }),
        );
        assert_eq!(started["started"], json!(true), "{started}");
        assert_eq!(started["at"]["step"], json!(0));
        assert_eq!(started["world"]["atoms"][0]["id"], json!("H1"));
        assert!(started["world"].get("fragments").is_none(), "{started}");
        assert_eq!(started["status"]["waiting_for"], json!(["time is up"]));
        // The parameters there are, as declared, with the values this run has.
        assert_eq!(
            started["parameters"]["gap"],
            json!({ "value": 4.0, "unit": "A", "range": [2.0, 5.0] })
        );
        assert_eq!(started["parameters"]["seed_noise"]["value"], json!(1));

        let between = json!({ "ask": { "query": "distance", "from": { "fragment_of": "H1" }, "to": { "fragment_of": "H3" } } });
        let distance = host.call("ai", "query", &between);
        assert!((distance["answer"]["amount"].as_f64().unwrap() - 4.0).abs() < 1e-9);
        host.call("ai", "run", &json!({ "for": fs(3) }));
        assert_eq!(host.session().unwrap().world().time_fs(), 3.0);

        // Started again, with another value: a new world at its first boundary.
        let again = host.call(
            "ai",
            "start",
            &json!({ "scenario": two_hydrogens(), "parameters": { "gap": 2.5 } }),
        );
        assert_eq!(again["parameters"]["gap"]["value"], json!(2.5));
        assert_eq!(host.session().unwrap().world().time_fs(), 0.0);

        // A scenario that is refused says where, and the world that was loaded stays.
        let mut wrong = two_hydrogens();
        wrong["model"]["calculator"]["name"] = json!("GFN9");
        let refused = host.call("ai", "start", &json!({ "scenario": wrong }));
        assert!(
            message(&refused).starts_with("model: calculator.name: no calculator \"GFN9\""),
            "{refused}"
        );
        let out_of_range = host.call(
            "ai",
            "start",
            &json!({ "scenario": two_hydrogens(), "parameters": { "gap": 9.0 } }),
        );
        assert!(message(&out_of_range).contains("outside its range"));
        let still = host.call("ai", "query", &between);
        assert!((still["answer"]["amount"].as_f64().unwrap() - 2.5).abs() < 1e-9);

        let neither = host.call("ai", "start", &json!({}));
        assert!(message(&neither).contains("exactly one of `scenario`"));
        let no_file = host.call("ai", "start", &json!({ "path": "/nowhere/scenario.json" }));
        assert!(message(&no_file).starts_with("start: /nowhere/scenario.json: "));

        // On a world that a program started itself there is nothing to load into.
        let mut session = session();
        let on_a_session = call(&mut session, "ai", "start", &json!({ "path": "x.json" }));
        assert!(message(&on_a_session).contains("it is called on a host"));
    }

    #[test]
    fn a_run_goes_for_a_time_and_comes_back_when_an_event_pauses_it() {
        let mut session = session();
        // The model's step is 0.5 fs.
        let ran = call(&mut session, "ai", "run", &json!({ "for": fs(5) }));
        assert_eq!(ran["steps"], json!(10));
        assert_eq!(ran["state"], json!("ready"));
        assert_eq!(ran["from"]["time"], json!(fs(0.0)));
        assert_eq!(ran["at"]["time"], json!(fs(5.0)));

        // How long is always said: a run that nothing pauses must still come back.
        let without = call(&mut session, "ai", "run", &json!({}));
        assert_eq!(without["error"], json!("run: missing field `for`"));
        let backwards = call(&mut session, "ai", "run", &json!({ "for": fs(0) }));
        assert_eq!(
            backwards["error"],
            json!("run: `for` must be a positive time")
        );

        let soon = json!({ "name": "soon", "when": { "elapsed": fs(7) }, "pause": true });
        let watching = call(&mut session, "ai", "watch", &soon);
        assert_eq!(watching["waiting_for"], json!(["soon"]));

        let paused = call(&mut session, "ai", "run", &json!({ "for": fs(100) }));
        assert_eq!(paused["state"], json!("paused"));
        assert_eq!(paused["on"], json!(["soon"]));
        assert_eq!(paused["at"]["time"], json!(fs(7.0)));
        let last_event = paused["events"].as_array().unwrap().last().unwrap();
        assert_eq!(last_event["type"], json!("named"));
        assert_eq!(last_event["name"], json!("soon"));

        // Paused, it does not go on until it is told to: and says what to do.
        let still = call(&mut session, "ai", "run", &json!({ "for": fs(5) }));
        assert_eq!(still["consequence"], json!("not_now"));
        let told = message(&still);
        assert!(
            told.contains("paused on soon") && told.contains("`resume`"),
            "{told}"
        );
        assert_eq!(session.world().time_fs(), 7.0);

        let resumed = call(&mut session, "ai", "resume", &json!({}));
        assert_eq!(resumed["state"], json!("ready"));
        let again = call(&mut session, "ai", "resume", &json!({}));
        assert_eq!(
            again["error"],
            json!("resume: the run is not paused: it is ready")
        );
        let on = call(&mut session, "ai", "run", &json!({ "for": fs(3) }));
        assert_eq!(on["at"]["time"], json!(fs(10.0)));

        let status = query(&mut session, json!({ "query": "status" }));
        assert_eq!(status["answer"]["happened"]["soon"]["time"], json!(fs(7.0)));
    }

    #[test]
    fn events_are_given_and_given_up() {
        let mut session = session();
        let close = json!({
            "name": "close", "pause": true,
            "when": {
                "ask": { "query": "distance", "from": { "fragment_of": "N1" }, "to": { "fragment_of": "B1" } },
                "below": angstrom(1)
            }
        });
        let watched = call(&mut session, "ai", "watch", &close);
        assert_eq!(watched["waiting_for"], json!(["close"]));

        let twice = call(&mut session, "ai", "watch", &close);
        assert!(message(&twice).contains("already"), "{twice}");
        let mut no_pause = close.clone();
        no_pause["name"] = json!("other");
        no_pause.as_object_mut().unwrap().remove("pause");
        let refused = call(&mut session, "ai", "watch", &no_pause);
        assert!(
            message(&refused).contains("\"pause\": true or false"),
            "{refused}"
        );

        let named = json!({ "name": "close" });
        let given_up = call(&mut session, "ai", "stop_watching", &named);
        assert_eq!(given_up["waiting_for"], json!([]));
        let unknown = call(&mut session, "ai", "stop_watching", &named);
        assert!(message(&unknown).contains("no event is called"));
    }

    #[test]
    fn documents_are_given_as_they_are() {
        let mut session = session();
        let journal = call(&mut session, "ai", "journal", &json!({}));
        assert_eq!(journal["scenario"]["format"], json!(FORMAT));
        assert!(journal["at"]["step"].is_number());
        let world = call(&mut session, "ai", "save_world", &json!({}));
        let atoms = world["scenario"]["world"]["atoms"].as_array().unwrap();
        assert_eq!(atoms.len(), 8);
        let frame = call(&mut session, "ai", "frame", &json!({}));
        assert_eq!(frame["ids"].as_array().unwrap().len(), 8);
        // A frame is complete: what a viewer needs to compute the orbitals for itself.
        assert_eq!(frame["charge"], json!(0));
        assert_eq!(frame["unpaired"], json!(0));
        assert_eq!(frame["calculator"]["name"], json!("springs"));
        assert!(frame["calculator"]["settings"].is_object());
        let with_orbitals = call(&mut session, "ai", "frame", &json!({ "orbitals": true }));
        assert_eq!(
            with_orbitals["error"],
            json!("frame: unknown field `orbitals`; nothing may be written here")
        );

        let extra = call(&mut session, "ai", "journal", &json!({ "pretty": true }));
        assert_eq!(
            extra["error"],
            json!("journal: unknown field `pretty`; nothing may be written here")
        );
    }

    #[test]
    fn what_is_named_is_described_with_how_it_is_written_and_what_it_answers() {
        // `describe` needs no world, and a host that has none answers it.
        let ask = |asked: Value| {
            let answer = Host::new(engine()).call("ai", "describe", &asked);
            assert!(!is_refusal(&answer), "{answer}");
            answer
        };
        let describe = |names: Value| ask(json!({ "names": names }));
        let describe_with_replies = |names: Value| ask(json!({ "names": names, "reply": true }));

        // `describe` is where an agent finds its way, so it takes what an agent writes first:
        // a name alone, a list of names, the object with either, or nothing.
        let written_out = ask(json!({ "names": ["orient", "push"] }));
        assert_eq!(ask(json!(["orient", "push"])), written_out);
        let one = ask(json!({ "names": ["orient"] }));
        assert_eq!(ask(json!("orient")), one);
        assert_eq!(ask(json!({ "names": "orient" })), one);
        assert_eq!(ask(Value::Null), ask(json!({})));
        // What is none of these is refused with the forms there are.
        let refused = |asked: Value| {
            let answer = Host::new(engine()).call("ai", "describe", &asked);
            message(&answer).to_string()
        };
        assert_eq!(
            refused(json!(7)),
            "describe: the arguments are an object, like { \"names\": [\"distance\", \"push\"] }, \
             not 7"
        );
        assert_eq!(
            refused(json!({ "names": [7] })),
            "describe: names is a name or a list of names, like \"orient\" or [\"orient\", \
             \"push\"], not [7]"
        );

        // A kind of query: how it is written, an example, and what it answers in a sentence.
        let found = describe(json!(["distance"]));
        let distance = &found["described"][0];
        assert_eq!(distance["name"], json!("distance"));
        assert!(distance["is"]
            .as_str()
            .unwrap()
            .starts_with("a kind of query"));
        assert_eq!(
            distance["written"]["required"],
            json!(["query", "from", "to"])
        );
        assert_eq!(
            distance["written"]["properties"]["query"]["enum"],
            json!(["distance"])
        );
        assert_eq!(
            distance["example"],
            json!({ "ask": { "query": "distance", "from": "N1", "to": "B1" } })
        );
        assert_eq!(distance["answers"], json!("the distance, in A"));
        // The schema of the reply is not there unless it is asked for, nor what only it needs.
        assert!(distance.get("reply").is_none());
        assert!(found["$defs"].get("answer").is_none());

        // A family the description refers to is named, with where to find it, and not
        // written out: it would be most of every answer.
        let point = &found["$defs"]["point"];
        let where_to_find_it = point["description"].as_str().unwrap();
        assert!(
            where_to_find_it.ends_with("ask `describe` about \"point\"."),
            "{where_to_find_it}"
        );
        assert!(point.get("anyOf").is_none());
        // Asked about by its name, it is written out; what it refers to in turn is named.
        let found = describe(json!(["point"]));
        assert!(found["$defs"]["point"]["anyOf"].is_array());
        assert!(found["$defs"]["selector"].get("anyOf").is_none());
        let found = describe(json!(["distance", "point", "selector"]));
        assert!(found["$defs"]["point"]["anyOf"].is_array());
        assert!(found["$defs"]["selector"]["anyOf"].is_array());

        // With `reply`, the reply to any query is there, written once, with its own answer.
        let found = describe_with_replies(json!(["distance"]));
        let distance = &found["described"][0];
        assert_eq!(distance["reply"]["$ref"], json!("#/$defs/answer"));
        let answer = &distance["reply"]["properties"]["answer"];
        assert_eq!(answer["allOf"][0], json!({ "$ref": "#/$defs/length" }));
        assert_eq!(
            found["$defs"]["answer"]["required"],
            json!(["answer", "at"])
        );

        // An action: its fields; with `reply`, the reply to any action with its own report.
        let found = describe(json!(["push"]));
        let push = &found["described"][0];
        assert!(push["is"].as_str().unwrap().starts_with("an action"));
        assert_eq!(
            push["written"]["required"],
            json!(["action", "what", "toward", "energy"])
        );
        assert_eq!(push["example"]["do"]["action"], json!("push"));
        assert_eq!(push["answers"], json!("how the two move now"));
        assert!(push.get("reply").is_none());
        // What a field is written as, where it is no family, is there: an energy.
        assert!(found["$defs"]["energy"]["properties"]["unit"].is_object());
        let found = describe_with_replies(json!(["push"]));
        let push = &found["described"][0];
        assert_eq!(push["reply"]["$ref"], json!("#/$defs/done"));
        let report = &push["reply"]["properties"]["report"];
        assert!(report["anyOf"][0]["properties"]["collision"].is_object());
        // The events of a reply are a family too: named, not written out.
        assert!(found["$defs"]["event"].get("anyOf").is_none());

        // A tool: what it takes; with `reply`, what it answers.
        let found = describe(json!(["run", "watch"]));
        assert_eq!(found["described"][0]["is"], json!("a tool"));
        assert_eq!(found["described"][0]["written"]["required"], json!(["for"]));
        assert!(found["$defs"]["condition"].get("anyOf").is_none(), "named");
        assert!(found["$defs"]["query"].get("anyOf").is_none(), "named");
        let found = describe_with_replies(json!(["run"]));
        assert!(found["described"][0]["reply"]["properties"]["steps"].is_object());

        // An answer about one thing is short: it can be read whole by a client that cuts
        // long answers off.
        for name in QUERY_NAMES.iter().chain(ACTION_NAMES.iter()) {
            let found = describe(json!([name]));
            let length = found.to_string().len();
            assert!(length < 6000, "describe {name} is {length} characters");
        }

        // A family whole, by its name; and the scenario. ("query" is a tool as well: the
        // test below.)
        let found = describe(json!(["query", "scenario"]));
        let kinds = found["$defs"]["query"]["anyOf"].as_array().unwrap();
        assert_eq!(kinds.len(), QUERIES.len());
        assert_eq!(found["scenario"]["required"], json!(["format", "model"]));
        let found = describe(json!(["condition", "scenario"]));
        assert_eq!(found["described"], json!([]));

        // Nothing in a description points to nowhere: what it refers to is written out or
        // named, with or without the replies.
        let everything: Vec<&str> = QUERY_NAMES
            .iter()
            .chain(ACTION_NAMES.iter())
            .copied()
            .collect();
        let found = describe(json!(everything));
        assert_eq!(
            found["described"].as_array().unwrap().len(),
            everything.len()
        );
        let missing = references_to_nowhere(&found);
        assert!(missing.is_empty(), "{missing:?}");
        let found = describe_with_replies(json!(everything));
        let missing = references_to_nowhere(&found);
        assert!(missing.is_empty(), "{missing:?}");

        // No name means two things: a kind of query is never called as a family is.
        for family in NAMED_KINDS.iter() {
            assert!(!QUERY_NAMES.contains(&family.name), "{}", family.name);
            assert!(!ACTION_NAMES.contains(&family.name), "{}", family.name);
        }
    }

    #[test]
    fn a_name_that_is_a_tool_and_a_family_is_described_as_both() {
        // "query" is the tool that asks and the family of what can be asked. An agent that
        // asks about it before its first question has to learn how the tool is called: that
        // the question goes into `ask`.
        let answer = Host::new(engine()).call("ai", "describe", &json!({ "names": ["query"] }));
        assert!(!is_refusal(&answer), "{answer}");
        let tool = &answer["described"][0];
        assert_eq!(tool["name"], json!("query"));
        assert_eq!(tool["is"], json!("a tool"));
        assert_eq!(tool["written"]["required"], json!(["ask"]));
        assert!(tool["example"]["ask"]["query"].is_string(), "{tool}");
        // The family is written out whole beside it: the kinds of query there are.
        let family = &answer["$defs"]["query"];
        assert_eq!(family["anyOf"].as_array().unwrap().len(), QUERIES.len());

        // A family that is no tool is described as before, and so is a tool that is no family.
        let family_alone = Host::new(engine()).call("ai", "describe", &json!({ "names": ["action"] }));
        assert_eq!(family_alone["described"], json!([]));
        assert!(family_alone["$defs"].get("action").is_some());
        let tool_alone = Host::new(engine()).call("ai", "describe", &json!({ "names": ["act"] }));
        assert_eq!(tool_alone["described"][0]["name"], json!("act"));
    }

    #[test]
    fn with_nothing_named_describe_lists_the_names_there_are() {
        let mut host = Host::new(engine());
        let found = host.call("ai", "describe", &json!({}));
        assert_eq!(found["described"], json!([]));
        assert_eq!(
            found["names"]["queries"].as_array().unwrap().len(),
            QUERIES.len()
        );
        assert_eq!(found["names"]["actions"][4], json!("push"));
        assert_eq!(found["names"]["tools"][1], json!("query"));
        assert!(found["names"]["families"]
            .as_array()
            .unwrap()
            .contains(&json!("scenario")));

        let unknown = host.call("ai", "describe", &json!({ "names": ["weigh"] }));
        assert!(
            message(&unknown).starts_with("describe: nothing is called \"weigh\". There are"),
            "{unknown}"
        );
        assert!(unknown.get("at").is_none());
    }

    #[test]
    fn a_reply_is_held_to_the_table_that_describes_it() {
        // Every call in these tests is held to its table as it is made. Here, that the
        // table would catch a reply that is wrong.
        let mut session = session();
        let energy = query(&mut session, json!({ "query": "energy" }));
        let asked = json!({ "ask": { "query": "energy" } });
        let table = table_of_the_reply("query", &asked);
        assert_eq!(fits_fields(&energy, &table, "energy"), Ok(()));
        let mut spoiled = energy.clone();
        spoiled["answer"]["total"] = json!(1.5);
        assert!(fits_fields(&spoiled, &table, "energy").is_err());
        let mut with_more = energy.clone();
        with_more["extra"] = json!(1);
        assert!(fits_fields(&with_more, &table, "energy").is_err());

        // The fields a condition may name are the fields of the answer, from the same table.
        let fields: Vec<&str> = match table[0].kind {
            Kind::Object(fields) => fields.iter().map(|field| field.name).collect(),
            _ => Vec::new(),
        };
        assert_eq!(fields, ["potential", "kinetic", "total"]);
    }

    #[test]
    fn the_calculator_says_what_can_be_set() {
        let mut session = session();
        let calculator = query(&mut session, json!({ "query": "calculator" }));
        let found = &calculator["answer"];
        assert_eq!(found["name"], json!("springs"));
        assert_eq!(found["settings"], json!({}));
        assert_eq!(found["may_be_set"]["type"], json!("object"));
        assert!(found["engine_has"]
            .as_array()
            .unwrap()
            .contains(&json!("springs")));
    }

    #[test]
    fn help_is_found_from_nothing_and_leads_to_its_topics() {
        let mut host = Host::new(Engine::new());
        // Asked for nothing, it says what this is and the topics there are.
        let first = host.call("ai", "help", &json!({}));
        assert_eq!(first["text"], json!(INTRODUCTION));
        let listed: Vec<&str> = first["topics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|topic| topic["topic"].as_str().unwrap())
            .collect();
        assert_eq!(listed, ["run", "names", "quantities"]);
        // The introduction sends on to the reference and to the topics.
        assert!(INTRODUCTION.contains("`describe` is the reference"));
        assert!(INTRODUCTION.contains("`help` with a topic"));
        // It does not promise that an example can be sent unchanged: the names in one are
        // those of the world the examples are written for.
        assert!(!INTRODUCTION.contains("as it is"));
        assert!(INTRODUCTION.contains("the ids of your atoms are in the query `world`"));

        // Every topic it lists can be read, by the name it was listed under.
        for listed in first["topics"].as_array().unwrap() {
            let read = host.call("ai", "help", &json!({ "topic": listed["topic"] }));
            assert_eq!(read["topic"], listed["topic"]);
            assert_eq!(read["title"], listed["title"]);
            assert!(!read["text"].as_str().unwrap().is_empty());
        }

        let unknown = host.call("ai", "help", &json!({ "topic": "everything" }));
        assert!(
            message(&unknown).contains("run, names, quantities"),
            "{unknown}"
        );
        // A topic alone is taken for the topic.
        let alone = host.call("ai", "help", &json!("run"));
        assert_eq!(alone["title"], json!("How a run goes"));
        let nothing = host.call("ai", "help", &Value::Null);
        assert_eq!(nothing["text"], json!(INTRODUCTION));
        let number = host.call("ai", "help", &json!(7));
        assert_eq!(
            number["error"],
            json!("help: the arguments are an object, like { \"topic\": \"run\" }, not 7")
        );

        let misspelled = host.call("ai", "help", &json!({ "name": "run" }));
        assert_eq!(
            misspelled["error"],
            json!("help: unknown field `name`; it may have: topic")
        );
    }
}

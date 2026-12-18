//! The reference of the engine's API, written from the same tables the engine reads by.
//!
//! `chemsim reference` prints it, and `API.md` beside this crate is that output: a test
//! holds the file to what is printed, so the document cannot say what the engine does not
//! do.

use crate::action::{written_fields, ACTIONS};
use crate::api::{self, Group, Method};
use crate::events::{NamedEvent, CONDITION};
use crate::model::Model;
use crate::query::QUERIES;
use crate::run::EVENT;
use crate::scenario::{Scenario, REPLAY_ENTRY};
use crate::select::{AXIS, POINT, SELECTOR};
use crate::session::Engine;
use crate::shape::{AmountShape, Definition, Field, Kind};
use crate::world::MOMENT;

const INTRODUCTION: &str = "\
# The API of the engine

What a host of the engine can do, and what it gets back. A host is whatever drives a run: an
agent, a page, the command line.

**This file is written by the engine** (`chemsim reference > API.md`) from the tables it
reads its input by. Do not edit it: change the description where the thing is defined.

There is one way in: thirteen tools, each with a description and the schema of its
arguments, called by name. The world is asked about with the tool `query` and acted on with
the tool `act`. Each takes one of several kinds, written whole as a scenario writes it and
handed over as one argument: `{ \"ask\": { \"query\": \"distance\", ... } }`,
`{ \"do\": { \"action\": \"push\", ... } }`. The kinds are listed below under [the kinds of
query](#the-kinds-of-query) and [the actions](#the-actions).

- **An agent** connects to `chemsim mcp`, a Model Context Protocol server, and sees the
  thirteen tools. It is not shown this whole document: the descriptions of `query` and `act`
  list their kinds, a line each, and the tool `describe` gives what a kind takes and answers
  when the agent asks about it (see [the command line](#the-command-line)).
- **A program in Rust** calls `api::methods()` for the tools and
  `host.call(caller, name, &arguments)` to call one (see [from Rust](#from-rust)).

Every answer is JSON and says the boundary it was given at, `at: { step, time }`.
";

const REFUSALS: &str = "\
## Refusals

Whatever is refused has one shape:

```json
{ \"at\": { \"step\": 2, \"time\": { \"unit\": \"fs\", \"amount\": 1.0 } },
  \"error\": \"{\\\"bonded_to\\\":\\\"N1\\\",\\\"element\\\":\\\"H\\\"} is ambiguous: H1, H2, H3\",
  \"kind\": \"selector\",
  \"consequence\": \"mistake\",
  \"candidates\": [\"H1\", \"H2\", \"H3\"] }
```

`consequence` says what to do next:

| `consequence` | Meaning | Do |
|---|---|---|
| `mistake` | what was asked is wrong and will be as wrong the next time: a name the world never had, a field that does not exist, a unit of another kind | change the request |
| `not_now` | well formed, and cannot be done as the world is now: the atom has left, the selector matches nothing, the placement would bond, the run is paused | look at the world and ask for something else |
| `engine_failed` | the calculator could not compute | the same request may be answered the next time |

`kind` says where it came from: `scenario`, `action`, `selector`, `calculator`. `candidates`
is there when a selector matched several atoms where one was needed. An unknown field is
always refused, with the fields there are.
";

const COMMAND_LINE: &str = "\
## The command line

```sh
chemsim mcp [--as NAME]
chemsim run scenario.json [name=value ...] [--for FS] [--until EVENT]
            [--ask '<query>'] [--journal FILE] [--save FILE] [--frame FILE]
chemsim reference
chemsim schema
```

**`chemsim mcp`** is a Model Context Protocol server on its standard input and output. Its
tools are the thirteen above. An agent sees what there is in a few lines, with the kinds of
query and the actions listed by name, and loads what a kind takes and answers with
`describe` when it is about to use it. It is connected without a scenario: it begins with no world,
and the agent loads one with the tool `start`, from a file or written out, as often as it
likes. `--as NAME` is the name the agent's actions go into the journal under (default `ai`).
To connect Claude Code:

```sh
claude mcp add chemsim -- /path/to/chemsim mcp
```

**`chemsim run`** runs a scenario and prints what happened.

| | |
|---|---|
| `name=value` | sets a parameter, in the unit the scenario declares |
| `--for FS` | stops after this many femtoseconds of the world |
| `--until EVENT` | goes on through the pauses before this event, and stops when it has happened |
| `--ask` | asks a query where the run stopped, written whole: `{ \"query\": kind, ... }`; may be repeated |
| `--journal`, `--save`, `--frame` | write the journal, the world, the last frame |

Without `--until` the run stops at the first event that pauses it. The command refuses to
start a run that nothing is sure to stop: such a scenario needs `--for`, or an event with
`elapsed` that pauses. It fails when the run stalled or failed, after writing what it was
asked to write.

**`chemsim reference`** prints this document. **`chemsim schema`** prints the JSON Schema of
a scenario.
";

const FROM_RUST: &str = "\
## From Rust

```rust
let engine = Engine::new();
let scenario = Scenario::from_json(&written, &ParameterValues::new())?;
let mut session = engine.start(scenario)?;

let asked = json!({ \"ask\": { \"query\": \"distance\", \"from\": \"N1\", \"to\": \"B1\" } });
let answer = api::call(&mut session, \"ai\", \"query\", &asked);
let ran = api::call(&mut session, \"ai\", \"run\", &json!({ \"for\": { \"unit\": \"fs\", \"amount\": 100 } }));
```

A host that begins with no world holds an `api::Host` instead, and loads one with the tool
`start`:

```rust
let mut host = api::Host::new(Engine::new());
host.call(\"ai\", \"start\", &json!({ \"path\": \"scenario.json\" }));
host.call(\"ai\", \"query\", &json!({ \"ask\": { \"query\": \"world\" } }));
```

`api::methods()` gives every tool with its name, description, arguments and `schema()`;
`query::QUERIES` and `action::ACTIONS` are the kinds of query and the actions. Beneath `api` is `Session`, which takes and gives types: `session.observe`,
`session.intervene`, `session.run_for`, and `session.next_boundary()` for a host that takes
every step itself, as a page that draws each frame does.

A calculator of your own is a `CalculatorKind`: its name, the table of its settings, and
how one is made with them. `engine.register_calculator(kind)` lets scenarios name it.
";

/// The whole reference, as Markdown.
pub fn reference(engine: &Engine) -> String {
    let mut text = String::from(INTRODUCTION);

    text.push_str("\n## Before you begin\n");
    for topic in api::HELP_TOPICS {
        text.push_str(&format!("\n### {}\n\n{}\n", topic.title, topic.text));
    }

    text.push_str("\n## The tools\n");
    let methods = api::methods();
    let groups = [
        Group::Begin,
        Group::Ask,
        Group::Act,
        Group::Run,
        Group::Events,
        Group::Documents,
        Group::Find,
    ];
    for group in groups {
        text.push_str(&format!("\n### {}\n", group.title()));
        for method in methods.iter().filter(|method| method.group == group) {
            text.push_str(&method_text(method));
        }
    }

    text.push_str(
        "\n## The kinds of query\n\nEach is the `ask` of the tool `query`, and of the condition \
         of an event: `query` says which it is. The reply to every query is `{ \
         answer, rule?, warning?, at }`; below, `answer` is what each kind answers.\n",
    );
    for kind in QUERIES {
        text.push_str(&format!(
            "\n### `{}`\n\n{}\n\n",
            kind.name,
            in_one_line(kind.about)
        ));
        text.push_str(&table_of(kind.fields));
        let example = written_whole("query", kind.name, kind.example);
        text.push_str(&format!("\nExample: `query {{ \"ask\": {example} }}`\n\n"));
        text.push_str(&format!("Answers {}:\n\n", kind.answer));
        text.push_str(&table_of(&api::reply_to_a_query(kind)[..1]));
    }

    text.push_str(
        "\n## The actions\n\nEach is the `do` of the tool `act`, and an item of the setup of a \
         scenario: `action` says which it is. Beside `do`, `report: false` leaves out the \
         report. The reply to every action is `{ at, resolved, events, report }`; below, \
         `report` is what each action reports.\n",
    );
    for kind in ACTIONS {
        text.push_str(&format!(
            "\n### `{}`\n\n{}\n\n",
            kind.name,
            in_one_line(kind.about)
        ));
        let fields = written_fields(kind.name).expect("an action in the list is written");
        text.push_str(&table_of(fields));
        let example = written_whole("action", kind.name, kind.example);
        text.push_str(&format!("\nExample: `act {{ \"do\": {example} }}`\n\n"));
        text.push_str(&format!("Reports {}:\n\n", kind.report));
        text.push_str(&table_of(&api::reply_to_an_action(kind)[3..]));
    }

    text.push_str("\n## How things are written\n");
    for definition in [&SELECTOR, &POINT, &AXIS, &CONDITION, &EVENT, &MOMENT] {
        text.push_str(&definition_text(definition));
    }
    text.push_str("\n## The scenario\n\nThe document a world is started from.\n\n");
    text.push_str(&table_of(Scenario::FIELDS));
    text.push_str("\n### model\n\n");
    text.push_str(&table_of(Model::FIELDS));
    text.push_str("\n### An event\n\n");
    text.push_str(&table_of(NamedEvent::FIELDS));
    text.push_str("\n### An entry of `replay`\n\n");
    text.push_str(&table_of(REPLAY_ENTRY));

    text.push_str(
        "\n## Calculators\n\nA scenario names its calculator in `model.calculator.name` and \
         gives it all its settings in `model.calculator.settings`. In a run the settings are \
         changed with `set`, and the method `calculator` says how they stand.\n",
    );
    for kind in engine.calculators() {
        text.push_str(&format!("\n### {}\n\n{}.\n\n", kind.name(), kind.about()));
        if kind.settings().is_empty() {
            text.push_str("It has no settings: `\"settings\": {}`.\n");
        } else {
            text.push_str(&table_of(kind.settings()));
        }
    }

    text.push('\n');
    text.push_str(REFUSALS);
    text.push('\n');
    text.push_str(COMMAND_LINE);
    text.push('\n');
    text.push_str(FROM_RUST);
    text
}

/// A kind of query or an action as it is written whole, from the arguments of its example.
fn written_whole(named_by: &str, name: &str, example: &str) -> serde_json::Value {
    let mut written = serde_json::json!({ named_by: name });
    let of_the_kind: serde_json::Value = serde_json::from_str(example).expect("an example is JSON");
    if let (Some(whole), serde_json::Value::Object(fields)) = (written.as_object_mut(), of_the_kind)
    {
        whole.extend(fields);
    }
    written
}

fn method_text(method: &Method) -> String {
    let mut text = format!(
        "\n#### `{}`\n\n{}\n\n",
        method.name,
        in_one_line(method.about)
    );
    if method.arguments.is_empty() {
        text.push_str("It takes no arguments.\n\n");
    } else {
        text.push_str(&table_of(&method.arguments));
        text.push('\n');
    }
    text.push_str(&format!("Example: `{}`\n\n", method.example));
    text.push_str(&format!("Answers {}:\n\n", in_one_line(method.answer)));
    text.push_str(&table_of(&method.reply));
    text
}

fn definition_text(definition: &Definition) -> String {
    let mut text = format!("\n### {}\n\n{}\n\n", definition.name, definition.about);
    let kind = (definition.kind)();
    let forms = match kind {
        Kind::Either(forms) => forms,
        Kind::Object(fields) => {
            text.push_str(&table_of(fields));
            return text;
        }
        other => {
            text.push_str(&format!("{}\n", words(&other)));
            return text;
        }
    };
    text.push_str("| Written | |\n|---|---|\n");
    for form in forms {
        match form {
            Kind::Object(fields) => {
                let meaning: Vec<String> = fields
                    .iter()
                    .map(|field| format!("`{}`: {}", field.name, in_one_line(field.about)))
                    .collect();
                text.push_str(&format!(
                    "| {} | {} |\n",
                    in_a_cell(&words(form)),
                    meaning.join("; ")
                ));
            }
            other => text.push_str(&format!("| {} | |\n", in_a_cell(&words(other)))),
        }
    }
    text
}

/// The fields of an object as a table. The fields of an object inside are listed under it,
/// by their path.
fn table_of(fields: &[Field]) -> String {
    let mut text = String::from("| Field | | Takes | Meaning |\n|---|---|---|---|\n");
    add_rows(&mut text, fields, "");
    text
}

fn add_rows(text: &mut String, fields: &[Field], path: &str) {
    for field in fields {
        let name = format!("{path}{}", field.name);
        let required = if field.required { "required" } else { "" };
        text.push_str(&format!(
            "| `{name}` | {required} | {} | {} |\n",
            in_a_cell(&words(&field.kind)),
            in_one_line(field.about)
        ));
        for inner in objects_within(&field.kind) {
            add_rows(text, inner, &format!("{name}."));
        }
    }
}

/// The tables of the objects a kind is written with directly, for listing their fields.
fn objects_within(kind: &Kind) -> Vec<&'static [Field]> {
    match kind {
        Kind::Object(fields) => vec![*fields],
        Kind::OrNull(inner) | Kind::List(inner) | Kind::ListOf(inner, _) | Kind::Map(inner) => {
            objects_within(inner)
        }
        Kind::Either(kinds) => kinds.iter().flat_map(objects_within).collect(),
        _ => Vec::new(),
    }
}

/// A kind in words, for the column that says what a field takes.
fn words(kind: &Kind) -> String {
    match kind {
        Kind::Text => "text".to_string(),
        Kind::YesNo => "`true` or `false`".to_string(),
        Kind::True => "`true`".to_string(),
        Kind::Integer => "whole number".to_string(),
        Kind::Count => "whole number, not negative".to_string(),
        Kind::Number => "number".to_string(),
        Kind::Element => "the symbol of an element".to_string(),
        Kind::Quantity {
            measures,
            units,
            amount,
        } => {
            let shape = match amount {
                AmountShape::Number => "",
                AmountShape::Numbers => " with a list of numbers",
                AmountShape::Vector => " with `[x, y, z]`",
                AmountShape::Vectors => " with `[x, y, z]` for each atom",
                AmountShape::VectorByAtom => " with `{ id: [x, y, z] }`",
            };
            format!("{measures}{shape} (`{}`)", units().join("`, `"))
        }
        Kind::OneOf(words) => {
            let quoted: Vec<String> = words.iter().map(|word| format!("`\"{word}\"`")).collect();
            quoted.join(" or ")
        }
        Kind::Object(fields) => {
            let names: Vec<String> = fields
                .iter()
                .map(|field| {
                    let optional = if field.required { "" } else { "?" };
                    format!("{}{optional}", field.name)
                })
                .collect();
            format!("`{{ {} }}`", names.join(", "))
        }
        Kind::List(item) => format!("list of: {}", words(item)),
        Kind::ListOf(item, count) => format!("list of {count}: {}", words(item)),
        Kind::Either(kinds) => {
            let each: Vec<String> = kinds.iter().map(words).collect();
            each.join(", or ")
        }
        Kind::OneObjectOf(_) => "one of them".to_string(),
        Kind::OrNull(inner) => format!("{}, or `null`", words(inner)),
        Kind::Map(inner) => format!("by name: {}", words(inner)),
        Kind::Defined(definition) => format!("[{0}](#{0})", definition.name),
        Kind::Nothing => "`null`".to_string(),
        Kind::Anything => "as described".to_string(),
    }
}

/// A text that was broken over lines for the source, on one line.
fn in_one_line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ")
}

/// A text that may stand in a cell of a table.
fn in_a_cell(text: &str) -> String {
    text.replace('|', "\\|")
}

#[cfg(all(test, feature = "axtb"))]
mod tests {
    use super::*;

    #[test]
    fn the_document_beside_the_crate_is_what_the_engine_writes() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/API.md");
        let on_disk = std::fs::read_to_string(path).expect("API.md is beside the crate");
        let written = reference(&Engine::new());
        assert!(
            on_disk == written,
            "API.md is not what the engine writes now. Write it again:\n\n    \
             cargo run --release -- reference > API.md\n"
        );
    }
}

#[cfg(test)]
mod shape_of_the_reference {
    use super::*;

    #[test]
    fn every_method_and_every_topic_of_the_help_is_in_the_reference() {
        let written = reference(&Engine::new());
        for method in api::methods() {
            assert!(
                written.contains(&format!("#### `{}`", method.name)),
                "{}",
                method.name
            );
        }
        for kind in QUERIES {
            assert!(
                written.contains(&format!("\n### `{}`\n", kind.name)),
                "{}",
                kind.name
            );
        }
        for kind in ACTIONS {
            assert!(
                written.contains(&format!("\n### `{}`\n", kind.name)),
                "{}",
                kind.name
            );
        }
        for topic in api::HELP_TOPICS {
            assert!(written.contains(&format!("### {}", topic.title)));
        }
        for name in ["selector", "point", "axis", "condition"] {
            assert!(written.contains(&format!("\n### {name}\n")), "{name}");
        }
    }
}

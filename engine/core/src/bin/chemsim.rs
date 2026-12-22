//! The engine from the command line.
//!
//! ```text
//! chemsim mcp [--as NAME]
//! chemsim run scenario.json [name=value ...] [--for FS] [--until EVENT] [--ask '<query>']
//!             [--journal FILE] [--save FILE] [--frame FILE]
//! chemsim reference
//! chemsim schema
//! ```
//!
//! `mcp` serves the methods of the engine as tools of a Model Context Protocol server, on
//! its standard input and output. It begins with no world: the agent loads a scenario with
//! the method `start`. `reference` prints the document of the API, `schema` the
//! JSON Schema of a scenario. `run` runs a scenario and prints what happened:
//!
//! - `name=value` sets a parameter of the scenario.
//! - `--for FS` stops the run after this much time of the world. A scenario that is not sure
//!   to pause by itself, such as a saved world, needs it.
//! - `--until EVENT` goes on through the pauses before the event of this name, and stops
//!   when it has happened.
//! - `--ask '{"query":"distance","from":"N1","to":"B1"}'` asks a query where the run
//!   stopped. May be repeated.
//! - `--journal FILE` writes the history of the run as a scenario that replays it.
//! - `--save FILE` writes the final world as a scenario to start from.
//!
//! Without `--until` the run goes until an event of the scenario pauses it, and stops there:
//! what is written out is the world at the pause.

use std::io::{BufRead, Write};
use std::process::ExitCode;

use chemsim_engine::api;
use chemsim_engine::parameters::ParameterValues;
use chemsim_engine::run::{Boundary, EventKind, RunState};
use chemsim_engine::scenario::Scenario;
use chemsim_engine::session::{Engine, Session};
use serde_json::Value;

const USAGE: &str = "usage:
  chemsim mcp [--as NAME]
  chemsim run <scenario.json> [name=value ...] [--for FS] [--until EVENT] [--ask '<query>']
              [--journal FILE] [--save FILE] [--frame FILE]
  chemsim reference
  chemsim schema";

/// What the command line asked for.
struct Arguments {
    scenario_path: String,
    parameters: ParameterValues,
    queries: Vec<Value>,
    journal_path: Option<String>,
    save_path: Option<String>,
    /// Where to write the last frame.
    frame_path: Option<String>,
    /// How long to run, in femtoseconds of the world, if the command line says.
    run_for_fs: Option<f64>,
    /// The event to run until, through the pauses before it, if the command line says.
    until_event: Option<String>,
}

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let done = match words.first().map(String::as_str) {
        Some("run") => run_from_command_line(words),
        Some("mcp") => serve(&words[1..]),
        Some("reference") => {
            print!("{}", chemsim_engine::reference::reference(&engine()));
            Ok(())
        }
        Some("schema") => {
            let schema = Scenario::schema();
            let text = serde_json::to_string_pretty(&schema).expect("a schema is plain data");
            println!("{text}");
            Ok(())
        }
        _ => Err(USAGE.to_string()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("chemsim: {message}");
            ExitCode::FAILURE
        }
    }
}

/// The engine of this build, which says its name in what it writes.
fn engine() -> Engine {
    let build_name = format!("chemsim-engine {}", env!("CARGO_PKG_VERSION"));
    Engine::new().with_build_name(build_name)
}

/// Serves the engine as a Model Context Protocol server: one message a line on the standard
/// input, one reply a line on the standard output, until the input ends. It begins with no
/// world: the agent loads one with the method `start`.
fn serve(words: &[String]) -> Result<(), String> {
    let mut caller = "ai".to_string();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if word == "--as" {
            caller = words.next().ok_or("--as needs a name")?.clone();
        } else {
            return Err(format!(
                "unknown argument {word}: a scenario is not given here, the agent loads one \
                 with the method `start`\n{USAGE}"
            ));
        }
    }
    let mut server = chemsim_engine::mcp::Server::new(engine(), caller);

    // Nothing but replies goes to the standard output: it is the channel of the protocol.
    let input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    for line in input.lines() {
        let line = line.map_err(|error| error.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = server.handle_line(&line) {
            writeln!(output, "{reply}").map_err(|error| error.to_string())?;
            output.flush().map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn run_from_command_line(words: Vec<String>) -> Result<(), String> {
    let arguments = parse_arguments(words)?;
    let scenario = read_json(&arguments.scenario_path)?;

    let engine = engine();
    let mut session =
        start(&engine, &scenario, &arguments.parameters).map_err(|error| error.message)?;
    for warning in session.warnings() {
        println!("warning: {warning}");
    }
    println!("start: {}", describe_world(&mut session));

    if !session.is_sure_to_pause() && arguments.run_for_fs.is_none() {
        return Err(
            "nothing in this scenario is sure to stop the run: say how long to run with --for \
             FS, or give the scenario an event that pauses when a time has passed, { \"name\": \
             ..., \"when\": { \"elapsed\": ... }, \"pause\": true }"
                .into(),
        );
    }
    let stop_at_fs = arguments
        .run_for_fs
        .map(|duration| session.world().time_fs() + duration);

    if let Some(name) = &arguments.until_event {
        let names = session.event_names();
        if !names.contains(name) {
            return Err(format!(
                "--until {name}: the scenario has no event of this name; it has: {}",
                names.join(", ")
            ));
        }
    }
    let has_happened = |session: &Session, name: &Option<String>| match name {
        Some(name) => session.run().happened().contains_key(name),
        None => false,
    };

    print_boundary(session.boundary_at_start());
    loop {
        // This loop ends when the run does not go on, whatever the reason; the state says
        // which it was.
        let mut time_is_up = false;
        while let Some(boundary) = session.next_boundary() {
            print_boundary(&boundary);
            time_is_up = stop_at_fs.is_some_and(|stop| boundary.at.time_fs >= stop);
            if time_is_up || has_happened(&session, &arguments.until_event) {
                break;
            }
        }
        // A pause before the event that was asked for is passed, as long as something is
        // still sure to stop the run.
        let wants_more = arguments.until_event.is_some()
            && !has_happened(&session, &arguments.until_event)
            && !time_is_up;
        let something_stops_it = session.is_sure_to_pause() || stop_at_fs.is_some();
        let goes_on = wants_more && something_stops_it && session.resume();
        if !goes_on {
            break;
        }
    }
    // A run that did not get to where it was going is a failure of the command too, once
    // what it did get to has been written out.
    let trouble = match session.state() {
        RunState::Ready => None,
        RunState::Paused { on } => {
            println!("paused on: {}", on.join(", "));
            None
        }
        RunState::Stalled { failure } => {
            Some(format!("the run stalled on the calculator: {failure}"))
        }
        RunState::Failed { failure } => Some(format!("the run failed: {failure}")),
    };
    println!("end:   {}", describe_world(&mut session));

    for query in &arguments.queries {
        println!("{query} -> {}", ask(&mut session, query));
    }
    if let Some(path) = &arguments.journal_path {
        write_json(path, &session.journal().to_json())?;
    }
    if let Some(path) = &arguments.save_path {
        write_json(path, &session.save_world().to_json())?;
    }
    if let Some(path) = &arguments.frame_path {
        let no_arguments = serde_json::json!({});
        write_json(
            path,
            &api::call(&mut session, CALLER, "frame", &no_arguments),
        )?;
    }
    match trouble {
        None => Ok(()),
        Some(message) => Err(message),
    }
}

/// Reads the scenario with the parameters of the command line and starts a session from it.
fn start(
    engine: &Engine,
    written: &Value,
    parameters: &ParameterValues,
) -> chemsim_engine::Result<Session> {
    let scenario = Scenario::from_json(written, parameters)?;
    engine.start(scenario)
}

/// Who the command line is, where the engine asks.
const CALLER: &str = "command line";

/// Asks a query, written whole: `{ "query": kind, ...its arguments }`.
fn ask(session: &mut Session, query: &Value) -> Value {
    api::call(
        session,
        CALLER,
        "query",
        &serde_json::json!({ "ask": query }),
    )
}

fn parse_arguments(words: Vec<String>) -> Result<Arguments, String> {
    let mut words = words.into_iter();
    if words.next().as_deref() != Some("run") {
        return Err(USAGE.into());
    }
    let scenario_path = words.next().ok_or(USAGE)?;

    let mut arguments = Arguments {
        scenario_path,
        parameters: ParameterValues::new(),
        queries: Vec::new(),
        journal_path: None,
        save_path: None,
        frame_path: None,
        run_for_fs: None,
        until_event: None,
    };
    while let Some(word) = words.next() {
        let mut value_of = |option: &str| words.next().ok_or(format!("{option} needs a value"));
        match word.as_str() {
            "--ask" => {
                let text = value_of("--ask")?;
                let query = serde_json::from_str(&text)
                    .map_err(|error| format!("--ask {text}: {error}"))?;
                arguments.queries.push(query);
            }
            "--journal" => arguments.journal_path = Some(value_of("--journal")?),
            "--save" => arguments.save_path = Some(value_of("--save")?),
            "--frame" => arguments.frame_path = Some(value_of("--frame")?),
            "--until" => arguments.until_event = Some(value_of("--until")?),
            "--for" => {
                let text = value_of("--for")?;
                let duration: f64 = text
                    .parse()
                    .map_err(|_| format!("--for {text}: not a number of femtoseconds"))?;
                arguments.run_for_fs = Some(duration);
            }
            _ => {
                let (name, value) = word
                    .split_once('=')
                    .ok_or(format!("unknown argument {word}\n{USAGE}"))?;
                let value: f64 = value
                    .parse()
                    .map_err(|_| format!("parameter {name}: {value} is not a number"))?;
                arguments.parameters.insert(name.to_string(), value);
            }
        }
    }
    Ok(arguments)
}

fn read_json(path: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    serde_json::from_str(&text).map_err(|error| format!("{path}: {error}"))
}

fn write_json(path: &str, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    std::fs::write(path, text + "\n").map_err(|error| format!("{path}: {error}"))?;
    println!("wrote {path}");
    Ok(())
}

/// The time, the composition and the energy of the world, in one line.
fn describe_world(session: &mut Session) -> String {
    let mut answer_to =
        |kind: &str| ask(session, &serde_json::json!({ "query": kind }))["answer"].take();
    let composition = answer_to("composition");
    let energy = answer_to("energy");
    let temperature = answer_to("temperature");
    format!(
        "{} fs, {}, total energy {} Eh, {:.0} K",
        session.world().time_fs(),
        composition.as_str().unwrap_or("nothing"),
        energy["total"]["amount"],
        temperature["amount"].as_f64().unwrap_or(0.0),
    )
}

/// Prints what happened at a boundary; nothing, if nothing did.
fn print_boundary(boundary: &Boundary) {
    let time = boundary.at.time_fs;
    for event in &boundary.events {
        let what = match &event.kind {
            EventKind::BondFormed { atoms } => format!("bond {}-{} formed", atoms[0], atoms[1]),
            EventKind::BondBroken { atoms } => format!("bond {}-{} broke", atoms[0], atoms[1]),
            EventKind::Composition { from, to } => format!("{from} -> {to}"),
            EventKind::EngineFailed { error, .. } => format!("the calculator failed: {error}"),
            EventKind::ElectronsRestarted { jump, .. } => format!(
                "the electrons were started again: the energy was {:.1} kcal/mol from what the \
                 forces say",
                jump.amount
            ),
            EventKind::Named { name, .. } => format!("event \"{name}\""),
        };
        println!("{time:>8} fs  {what}");
    }
    for entry in &boundary.applied {
        // What was asked for says it shortest; a journal without it has what it came to.
        match &entry.asked {
            Some(asked) => println!("{time:>8} fs  {}: {asked}", entry.by),
            None => {
                for action in &entry.actions {
                    println!("{time:>8} fs  {}: {}", entry.by, action.to_json());
                }
            }
        }
    }
    for error in &boundary.errors {
        println!("{time:>8} fs  error: {error}");
    }
}

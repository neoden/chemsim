//! Runs a scenario from the command line and prints what happened.
//!
//! ```text
//! chemsim run scenario.json [name=value ...] [--for FS] [--ask '<query>']
//!             [--journal FILE] [--save FILE]
//! ```
//!
//! - `name=value` sets a parameter of the scenario.
//! - `--for FS` stops the run after this much time of the world. A scenario whose program has
//!   no end, such as a saved world, needs it.
//! - `--ask '["distance","N1","B1"]'` asks a query at the end of the run. May be repeated.
//! - `--journal FILE` writes the history of the run as a scenario that replays it.
//! - `--save FILE` writes the final world as a scenario to start from.

use std::process::ExitCode;

use chemsim_engine::axtb_calculator::AxtbCalculator;
use chemsim_engine::json;
use chemsim_engine::parameters::ParameterValues;
use chemsim_engine::run::{Boundary, Done, EventKind, RunState};
use chemsim_engine::session::{Engine, Session};
use serde_json::Value;

const USAGE: &str = "usage: chemsim run <scenario.json> [name=value ...] [--for FS] \
                     [--ask '<query>'] [--journal FILE] [--save FILE] [--frame FILE]";

/// What the command line asked for.
struct Arguments {
    scenario_path: String,
    parameters: ParameterValues,
    queries: Vec<Value>,
    journal_path: Option<String>,
    save_path: Option<String>,
    /// Where to write the last frame, with its orbitals.
    frame_path: Option<String>,
    /// How long to run, in femtoseconds of the world, if the command line says.
    run_for_fs: Option<f64>,
}

fn main() -> ExitCode {
    match run_from_command_line() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("chemsim: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run_from_command_line() -> Result<(), String> {
    let arguments = parse_arguments(std::env::args().skip(1).collect())?;
    let scenario = read_json(&arguments.scenario_path)?;

    let build_name = format!("chemsim-engine {}", env!("CARGO_PKG_VERSION"));
    let engine = Engine::new(|| Box::new(AxtbCalculator::new())).with_build_name(build_name);
    let mut session =
        json::start(&engine, &scenario, &arguments.parameters).map_err(|error| error.message)?;
    for warning in session.warnings() {
        println!("warning: {warning}");
    }
    println!("start: {}", describe_world(&mut session));

    if !session.has_an_end() && arguments.run_for_fs.is_none() {
        return Err(
            "the program of this scenario has no end: say how long to run with --for FS".into(),
        );
    }
    let stop_at_fs = arguments
        .run_for_fs
        .map(|duration| session.world().time_fs() + duration);

    print_boundary(session.boundary_at_start());
    // The loop ends when the run does, whatever the reason; the state says which it was.
    while let Some(boundary) = session.next_boundary() {
        print_boundary(&boundary);
        if stop_at_fs.is_some_and(|stop| boundary.at.time_fs >= stop) {
            break;
        }
    }
    // A run that did not get to where it was going is a failure of the command too, once
    // what it did get to has been written out.
    let trouble = match session.state() {
        RunState::Running | RunState::Ended => None,
        RunState::Stalled { failure } => {
            Some(format!("the run stalled on the calculator: {failure}"))
        }
        RunState::Failed { failure } => Some(format!("the run failed: {failure}")),
    };
    println!("end:   {}", describe_world(&mut session));
    for (name, made) in session.run().marks() {
        println!("mark \"{name}\" at {} fs", made.time_fs);
    }

    for query in &arguments.queries {
        println!("{query} -> {}", json::observe(&mut session, query));
    }
    if let Some(path) = &arguments.journal_path {
        write_json(path, &session.journal().to_json())?;
    }
    if let Some(path) = &arguments.save_path {
        write_json(path, &session.save_world().to_json())?;
    }
    if let Some(path) = &arguments.frame_path {
        write_json(path, &json::frame(&mut session, true))?;
    }
    match trouble {
        None => Ok(()),
        Some(message) => Err(message),
    }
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
        |kind: &str| json::observe(session, &serde_json::json!([kind]))["answer"].take();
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
        };
        println!("{time:>8} fs  {what}");
    }
    for entry in &boundary.applied {
        let what = match &entry.done {
            Done::Mark(name) => format!("mark \"{name}\""),
            Done::Action(resolved) => resolved.to_json().to_string(),
        };
        println!("{time:>8} fs  {}: {what}", entry.by);
    }
    for error in &boundary.errors {
        println!("{time:>8} fs  error: {error}");
    }
}

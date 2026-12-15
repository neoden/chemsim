//! The engine through JSON: for hosts that send and receive text.
//!
//! The engine itself works with types ([`crate::session`]). A page, an agent or another
//! program on the far side of a boundary speaks JSON instead. This layer reads what they
//! send into the engine's types, calls the session, and writes the result back.
//!
//! Whatever is refused has one shape, at the boundary where it was refused:
//!
//! ```json
//! {
//!   "at": { "step": 12, "time": { "unit": "fs", "amount": 6.0 } },
//!   "error": "...",
//!   "candidates": ["H1", "H2"]
//! }
//! ```
//!
//! `candidates` is there only when a selector matched several atoms where one was needed.

use serde::Serialize;
use serde_json::{json, Value};

use crate::action::Action;
use crate::error::{Consequence, Error, ErrorKind, Result};
use crate::molecules::put_in_named_molecules;
use crate::parameters::ParameterValues;
use crate::query::Query;
use crate::run::Boundary;
use crate::scenario::Scenario;
use crate::session::{Engine, Session};
use crate::world::Moment;

/// Starts a session from a scenario as it is written, with values for some parameters.
pub fn start(engine: &Engine, scenario: &Value, given: &ParameterValues) -> Result<Session> {
    engine.start(Scenario::from_json(scenario, given)?)
}

/// Answers a query written as `[kind, ...arguments]`: `{ at, answer, ... }`, or a refusal.
pub fn observe(session: &mut Session, query: &Value) -> Value {
    let at = session.moment();
    let answered = Query::from_json(query).and_then(|query| session.observe(&query));
    match answered {
        Ok(answer) => with_moment(at, &answer),
        Err(error) => refusal(at, &error),
    }
}

/// Applies an action written as `{ "op": ..., ... }`: `{ at, resolved, report }`, or a
/// refusal. An `add` may name one of the scenario's molecules.
pub fn intervene(session: &mut Session, action: &Value, by: &str, want_report: bool) -> Value {
    let at = session.moment();
    let done =
        read_action(session, action).and_then(|action| session.intervene(&action, by, want_report));
    match done {
        Ok(intervention) => to_json(&intervention),
        Err(error) => refusal(at, &error),
    }
}

/// A frame for a viewer, at the boundary the session stands at. With orbitals it costs a
/// calculation, which never touches the run.
pub fn frame(session: &mut Session, with_orbitals: bool) -> Value {
    if !with_orbitals {
        return to_json(&session.frame());
    }
    let at = session.world().moment();
    match session.frame_with_orbitals() {
        Ok(frame) => to_json(&frame),
        Err(error) => refusal(at, &error),
    }
}

/// Reads an action as a host writes it. An `add` that names one of the scenario's molecules
/// has the molecule put in.
pub fn read_action(session: &Session, written: &Value) -> Result<Action> {
    let written = put_in_named_molecules(written, session.molecules())?;
    Action::from_json(&written)
}

/// A boundary as JSON. `done` says in one word whether the run goes on; `state` says why not.
pub fn boundary(boundary: &Boundary) -> Value {
    let mut written = to_json(boundary);
    written["done"] = json!(!boundary.run.is_running());
    written
}

/// A refusal as JSON.
///
/// `consequence` says what to do about it: `mistake` (what was asked is wrong: change it),
/// `not_now` (it cannot be done as the world is now: nothing was written wrong) or
/// `engine_failed` (the same request may be answered the next time). `kind` says where the
/// refusal came from: `scenario`, `action`, `selector` or `calculator`.
fn refusal(at: Moment, error: &Error) -> Value {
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
        "at": at, "error": error.message, "kind": kind, "consequence": consequence
    });
    if !error.candidates.is_empty() {
        written["candidates"] = json!(error.candidates);
    }
    written
}

/// `value` as a JSON object, with the boundary it belongs to.
fn with_moment<T: Serialize>(at: Moment, value: &T) -> Value {
    let mut written = to_json(value);
    written["at"] = json!(at);
    written
}

fn to_json<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("what the engine gives is plain data")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrate::tests::Springs;
    use crate::quantity::written::{angstrom, fs, kcal_mol};
    use crate::scenario::tests::two_hydrogens;

    fn session() -> Session {
        let engine = Engine::new(|| Box::new(Springs::new()));
        start(&engine, &two_hydrogens(), &ParameterValues::new()).unwrap()
    }

    #[test]
    fn an_answer_comes_with_its_boundary() {
        let mut session = session();
        let answer = observe(&mut session, &json!(["distance", "left", "right"]));
        assert_eq!(answer["at"], json!({ "step": 0, "time": fs(0.0) }));
        assert_eq!(answer["answer"]["unit"], json!("A"));
        assert!((answer["answer"]["amount"].as_f64().unwrap() - 3.0).abs() < 1e-9);
    }

    #[test]
    fn every_refusal_has_the_same_shape() {
        let mut session = session();
        let unknown_query = observe(&mut session, &json!(["weight", "left"]));
        assert!(unknown_query["error"]
            .as_str()
            .unwrap()
            .contains("unknown query"));
        assert!(unknown_query.get("answer").is_none());

        let ambiguous = observe(&mut session, &json!(["bond", "from left", "H3"]));
        assert_eq!(ambiguous["candidates"], json!(["H1", "H2"]));
        assert_eq!(ambiguous["at"], json!({ "step": 0, "time": fs(0.0) }));
        // A refusal says whose it is: a mistake in what was asked, or the calculator's.
        assert_eq!(ambiguous["kind"], json!("selector"));
        assert_eq!(ambiguous["consequence"], json!("mistake"));

        let unknown_action = intervene(&mut session, &json!({ "op": "fly" }), "ai", true);
        assert!(unknown_action["error"]
            .as_str()
            .unwrap()
            .contains("unknown action"));
        let wrong_field = intervene(
            &mut session,
            &json!({ "op": "set", "dynamics": { "dt": "fast" } }),
            "ai",
            true,
        );
        let message = wrong_field["error"].as_str().unwrap();
        assert!(
            message.starts_with("set: dynamics.dt: a time is written"),
            "{message}"
        );
        assert!(wrong_field.get("resolved").is_none());
    }

    #[test]
    fn an_action_says_what_it_resolved_to() {
        let mut session = session();
        let push =
            json!({ "op": "push", "what": "left", "toward": "right", "energy": kcal_mol(3) });
        let done = intervene(&mut session, &push, "ai", true);
        assert_eq!(done["resolved"][0]["op"], json!("set_state"));
        assert!(done["report"]["collision"]["kinetic"]["amount"].is_number());
    }

    #[test]
    fn a_live_add_may_name_a_molecule_of_the_scenario() {
        let mut session = session();
        let add = json!({
            "op": "add", "molecule": "h2", "as": "third",
            "center": angstrom([0, 8, 0])
        });
        let done = intervene(&mut session, &add, "ai", false);
        assert_eq!(
            done["resolved"][0]["atoms"].as_array().unwrap().len(),
            2,
            "{done}"
        );
        assert_eq!(session.world().atom_count(), 6);
    }

    #[test]
    fn a_boundary_says_whether_the_run_goes_on() {
        let mut session = session();
        let first = boundary(&session.next_boundary().unwrap());
        assert_eq!(first["done"], json!(false));
        assert_eq!(first["state"], json!("running"));

        let mut last = first;
        while let Some(next) = session.next_boundary() {
            last = boundary(&next);
        }
        assert_eq!(last["done"], json!(true));
        assert_eq!(last["state"], json!("ended"));
    }
}

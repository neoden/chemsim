//! Calculations that are kept, on real quantum chemistry: an answer taken from what was kept
//! is, to the last digit, the answer that would be computed.
//!
//! One session is asked many questions: at rest, after some steps, and after a molecule was
//! moved by hand. Every answer it gives is compared with the answer of a session of its own,
//! which is brought to the same world and asked that one question before any other.
//!
//!     cargo test --test kept_calculations
#![cfg(feature = "axtb")]

use chemsim_engine::api;
use chemsim_engine::parameters::ParameterValues;
use chemsim_engine::scenario::Scenario;
use chemsim_engine::session::{Engine, Session};
use serde_json::{json, Value};

fn example() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/bh3-nh3.json");
    let text = std::fs::read_to_string(path).expect("the example scenario is in examples/");
    serde_json::from_str(&text).expect("the example scenario is JSON")
}

fn start() -> Session {
    let scenario = Scenario::from_json(&example(), &ParameterValues::new()).expect("it is read");
    Engine::new().start(scenario).expect("it starts")
}

fn ask(session: &mut Session, query: &Value) -> Value {
    let reply = api::call(session, "test", "query", &json!({ "ask": query }));
    assert!(reply.get("error").is_none(), "{query}: {reply}");
    reply
}

/// What is done to the world between the questions.
#[derive(Clone, Copy)]
enum Change {
    FiveSteps,
    /// Borane is put further from ammonia, with a report: the report needs calculations too.
    BoraneIsMoved,
}

/// Makes the change, and gives what the engine says of it.
fn make(session: &mut Session, change: Change) -> Value {
    match change {
        Change::FiveSteps => {
            for _ in 0..5 {
                session.next_boundary().expect("the run goes on");
            }
            Value::Null
        }
        Change::BoraneIsMoved => {
            let moved = json!({
                "action": "place", "what": { "fragment_of": "B1" }, "anchor": "B1",
                "at": {
                    "from": "N1", "along": { "lone_pair_of": "N1" },
                    "distance": { "unit": "A", "amount": 4 }
                }
            });
            let reply = api::call(
                session,
                "test",
                "act",
                &json!({ "do": moved, "report": true }),
            );
            assert!(reply.get("error").is_none(), "{reply}");
            reply["report"].clone()
        }
    }
}

/// A new session brought through these changes, with no question asked of it.
fn session_after(changes: &[Change]) -> Session {
    let mut session = start();
    for &change in changes {
        make(&mut session, change);
    }
    session
}

fn questions() -> Vec<Value> {
    let ammonia = json!({ "fragment_of": "N1" });
    let borane = json!({ "fragment_of": "B1" });
    vec![
        json!({ "query": "charges", "of": "N1" }),
        json!({ "query": "interaction", "of": ammonia, "with": borane }),
        json!({ "query": "part", "of": borane }),
        json!({ "query": "charges", "of": borane }),
        json!({ "query": "energy" }),
        // The questions that need the orbitals share another calculation of the world.
        json!({ "query": "levels" }),
        json!({ "query": "orbital", "level": "homo" }),
        json!({ "query": "bond_orders" }),
        json!({ "query": "bond_order", "between": ["N1", "B1"] }),
        json!({ "query": "spins" }),
        json!({ "query": "dipole" }),
        // Each molecule on its own, with its orbitals, is one more.
        json!({ "query": "levels", "of": ammonia }),
        json!({ "query": "orbital", "level": "lumo", "of": borane }),
        json!({ "query": "orbital", "level": "homo", "of": ammonia }),
        // The same again, in another order: by now all of it is kept.
        json!({ "query": "orbital", "level": "lumo" }),
        json!({ "query": "interaction", "of": borane, "with": ammonia }),
        json!({ "query": "interaction", "of": ammonia, "with": borane }),
        json!({ "query": "charges", "of": "N1" }),
    ]
}

#[test]
fn an_answer_from_what_is_kept_is_the_answer_that_would_be_computed() {
    let changes = [Change::FiveSteps, Change::BoraneIsMoved, Change::FiveSteps];
    let mut asked_all_along = start();

    for done in 0..=changes.len() {
        if done > 0 {
            let change = changes[done - 1];
            // What the engine reports of a change does not depend on what was asked before.
            let reported = make(&mut asked_all_along, change);
            let reported_unasked = make(&mut session_after(&changes[..done - 1]), change);
            assert_eq!(reported, reported_unasked, "the report of change {done}");
        }
        for question in questions() {
            let answered = ask(&mut asked_all_along, &question);
            let computed = ask(&mut session_after(&changes[..done]), &question);
            assert_eq!(answered, computed, "after {done} changes: {question}");
        }
    }
}

#[test]
fn asking_does_not_change_the_run() {
    let changes = [Change::FiveSteps, Change::BoraneIsMoved, Change::FiveSteps];
    let mut asked_all_along = start();
    for &change in &changes {
        for question in questions() {
            ask(&mut asked_all_along, &question);
        }
        make(&mut asked_all_along, change);
    }
    let never_asked = session_after(&changes);
    assert_eq!(
        asked_all_along.world().positions(),
        never_asked.world().positions()
    );
    assert_eq!(
        asked_all_along.world().velocities(),
        never_asked.world().velocities()
    );
}

//! Where the unpaired electrons of a world sit, on real quantum chemistry.
//!
//! A world of an oxygen molecule (two unpaired electrons) and a water molecule far from it.
//! The engine is asked what each would leave with, and then each is taken out of the world.
//!
//!     cargo test --test spin_of_parts
#![cfg(feature = "axtb")]

use chemsim_engine::api;
use chemsim_engine::parameters::ParameterValues;
use chemsim_engine::scenario::Scenario;
use chemsim_engine::session::{Engine, Session};
use serde_json::{json, Value};

/// Oxygen at the origin and water 8 Å away, at rest. `unpaired`: of the whole world.
fn oxygen_and_water(unpaired: i64) -> Value {
    json!({
        "format": "chemsim-scenario/1",
        "model": {
            "calculator": {
                "name": "GFN2-xTB",
                "settings": {
                    "scf_accuracy": 0.1,
                    "electronic_temperature": { "unit": "K", "amount": 300 },
                    "solvent": null
                }
            },
            "dynamics": { "integrator": "BAOAB", "dt": { "unit": "fs", "amount": 0.5 }, "thermostat": null },
            "wall": null,
            "rng": { "algorithm": "mulberry32" }
        },
        "world": {
            "time": { "unit": "fs", "amount": 0 },
            "step": 0,
            "charge": 0,
            "unpaired": unpaired,
            "atoms": [
                { "id": "O1", "element": "O" }, { "id": "O2", "element": "O" },
                { "id": "O3", "element": "O" }, { "id": "H1", "element": "H" }, { "id": "H2", "element": "H" }
            ],
            "positions": { "unit": "A", "amount": [
                [0.0, 0.0, 0.0], [1.21, 0.0, 0.0],
                [8.0, 0.0, 0.0], [8.59, 0.76, 0.0], [8.59, -0.76, 0.0]
            ] },
            "velocities": { "unit": "au", "amount": [[0, 0, 0], [0, 0, 0], [0, 0, 0], [0, 0, 0], [0, 0, 0]] }
        }
    })
}

fn start(scenario: &Value) -> Session {
    let scenario = Scenario::from_json(scenario, &ParameterValues::new()).expect("it is read");
    Engine::new().start(scenario).expect("it starts")
}

fn ask(session: &mut Session, query: Value) -> Value {
    let reply = api::call(session, "test", "query", &json!({ "ask": query }));
    assert!(reply.get("error").is_none(), "{reply}");
    reply["answer"].clone()
}

fn act(session: &mut Session, action: Value) -> Value {
    let reply = api::call(session, "test", "act", &json!({ "do": action }));
    assert!(reply.get("error").is_none(), "{reply}");
    reply
}

#[test]
fn a_part_is_told_the_unpaired_electrons_that_sit_on_it() {
    let mut session = start(&oxygen_and_water(2));
    // Both parts have an even number of electrons: by the parity alone each would have none.
    let oxygen = ask(
        &mut session,
        json!({ "query": "part", "of": { "fragment_of": "O1" } }),
    );
    assert_eq!(oxygen, json!({ "charge": 0, "unpaired": 2 }));
    let water = ask(
        &mut session,
        json!({ "query": "part", "of": { "fragment_of": "O3" } }),
    );
    assert_eq!(water, json!({ "charge": 0, "unpaired": 0 }));
}

#[test]
fn the_oxygen_leaves_with_its_two_and_the_water_stays_with_none() {
    let mut session = start(&oxygen_and_water(2));
    let part = ask(
        &mut session,
        json!({ "query": "part", "of": { "fragment_of": "O1" } }),
    );
    let removed = act(
        &mut session,
        json!({ "action": "remove", "what": { "fragment_of": "O1" }, "charge": part["charge"], "unpaired": part["unpaired"] }),
    );
    assert_eq!(removed["report"]["world_unpaired"], json!(0));
    // What is left can be computed as it is: the run goes on.
    let ran = api::call(
        &mut session,
        "test",
        "run",
        &json!({ "for": { "unit": "fs", "amount": 1 } }),
    );
    assert_eq!(ran["state"], json!("ready"), "{ran}");
}

#[test]
fn the_water_leaves_with_none_and_the_oxygen_keeps_its_two() {
    let mut session = start(&oxygen_and_water(2));
    let part = ask(
        &mut session,
        json!({ "query": "part", "of": { "fragment_of": "O3" } }),
    );
    let removed = act(
        &mut session,
        json!({ "action": "remove", "what": { "fragment_of": "O3" }, "charge": part["charge"], "unpaired": part["unpaired"] }),
    );
    assert_eq!(removed["report"]["world_unpaired"], json!(2));
    let ran = api::call(
        &mut session,
        "test",
        "run",
        &json!({ "for": { "unit": "fs", "amount": 1 } }),
    );
    assert_eq!(ran["state"], json!("ready"), "{ran}");
}

#[test]
fn a_world_without_unpaired_electrons_is_not_asked_for_its_spins() {
    // Water and a second water in place of the oxygen would do; the same atoms with all
    // electrons paired show the same thing: no part has any.
    let mut session = start(&oxygen_and_water(0));
    let oxygen = ask(
        &mut session,
        json!({ "query": "part", "of": { "fragment_of": "O1" } }),
    );
    assert_eq!(oxygen["unpaired"], json!(0));
}

#[test]
fn asking_about_the_parts_does_not_change_the_run() {
    let mut asked = start(&oxygen_and_water(2));
    let mut left_alone = start(&oxygen_and_water(2));
    let one_step = json!({ "for": { "unit": "fs", "amount": 0.5 } });
    for _ in 0..5 {
        ask(
            &mut asked,
            json!({ "query": "part", "of": { "fragment_of": "O1" } }),
        );
        api::call(&mut asked, "test", "run", &one_step);
        api::call(&mut left_alone, "test", "run", &one_step);
    }
    assert_eq!(asked.world().positions(), left_alone.world().positions());
    assert_eq!(asked.world().velocities(), left_alone.world().velocities());
}

#[test]
fn an_answer_about_a_radical_from_what_is_kept_is_the_answer_that_would_be_computed() {
    // A world with unpaired electrons is computed with its spins, which is another
    // calculation than the one without them: both kinds are kept, each for its own question.
    let oxygen = json!({ "fragment_of": "O1" });
    let water = json!({ "fragment_of": "O3" });
    let questions = [
        json!({ "query": "part", "of": oxygen }),
        json!({ "query": "charges", "of": "O1" }),
        json!({ "query": "interaction", "of": oxygen, "with": water }),
        json!({ "query": "part", "of": water }),
        json!({ "query": "interaction", "of": water, "with": oxygen }),
        json!({ "query": "charges", "of": "O1" }),
        json!({ "query": "part", "of": oxygen }),
    ];
    let mut asked_all_along = start(&oxygen_and_water(2));
    for question in questions {
        let answered = ask(&mut asked_all_along, question.clone());
        let computed = ask(&mut start(&oxygen_and_water(2)), question.clone());
        assert_eq!(answered, computed, "{question}");
    }
}

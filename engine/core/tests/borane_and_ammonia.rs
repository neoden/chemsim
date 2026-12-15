//! The engine on real quantum chemistry: the example scenario, borane meets ammonia.
//!
//! These checks speak to the engine as a host would, through JSON, and run GFN2-xTB, so they
//! need the `axtb` feature (on by default).
//!
//!     cargo test --test borane_and_ammonia
#![cfg(feature = "axtb")]

use chemsim_engine::axtb_calculator::AxtbCalculator;
use chemsim_engine::json;
use chemsim_engine::parameters::ParameterValues;
use chemsim_engine::run::{EventKind, RunState};
use chemsim_engine::session::{Engine, Session};
use serde_json::{json, Value};

fn fs(amount: impl serde::Serialize) -> Value {
    json!({ "unit": "fs", "amount": amount })
}

fn kelvin(amount: impl serde::Serialize) -> Value {
    json!({ "unit": "K", "amount": amount })
}

fn angstrom(amount: impl serde::Serialize) -> Value {
    json!({ "unit": "A", "amount": amount })
}

fn kcal_mol(amount: impl serde::Serialize) -> Value {
    json!({ "unit": "kcal_mol", "amount": amount })
}

fn example() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/bh3-nh3.json");
    let text = std::fs::read_to_string(path).expect("the example scenario is in examples/");
    serde_json::from_str(&text).expect("the example scenario is JSON")
}

fn try_to_start(scenario: &Value, given: &[(&str, f64)]) -> chemsim_engine::Result<Session> {
    let engine = Engine::new(|| Box::new(AxtbCalculator::new()));
    let given: ParameterValues = given
        .iter()
        .map(|(name, value)| (name.to_string(), *value))
        .collect();
    json::start(&engine, scenario, &given)
}

fn start(scenario: &Value, given: &[(&str, f64)]) -> Session {
    try_to_start(scenario, given).expect("the scenario starts")
}

fn refusal(scenario: &Value, given: &[(&str, f64)]) -> String {
    match try_to_start(scenario, given) {
        Ok(_) => panic!("the scenario was not refused"),
        Err(error) => error.message,
    }
}

fn number(session: &mut Session, query: Value) -> f64 {
    let observation = json::observe(session, &query);
    observation["answer"]["amount"]
        .as_f64()
        .unwrap_or_else(|| panic!("{query} gave {observation}"))
}

fn run_to_the_end(session: &mut Session) {
    while session.next_boundary().is_some() {}
}

#[test]
fn the_example_builds_the_world_it_describes() {
    let mut session = start(&example(), &[]);
    assert!(
        session.warnings().is_empty(),
        "the initial world has the energy the scenario records: {:?}",
        session.warnings()
    );
    assert_eq!(
        session.world().ids(),
        ["N1", "H1", "H2", "H3", "B1", "H4", "H5", "H6"]
    );

    // place and orient do what they say.
    assert!((number(&mut session, json!(["distance", "B1", "N1"])) - 3.2).abs() < 1e-9);
    assert!(number(&mut session, json!(["axis", "nh3.lp", "B1"])) < 1e-6);
    assert!(number(&mut session, json!(["axis", "bh3.normal", "N1"])) < 1e-6);

    // push with energy 0 sets the relative motion of the centres to zero.
    let collision = json::observe(&mut session, &json!(["collision", "nh3", "bh3"]));
    assert!(collision["answer"]["kinetic"]["amount"].as_f64().unwrap() < 1e-12);

    assert_eq!(
        json::observe(&mut session, &json!(["bonds", "N1"]))["answer"],
        json!([["N1", "H1"], ["N1", "H2"], ["N1", "H3"]])
    );
    assert_eq!(
        json::observe(&mut session, &json!(["composition"]))["answer"],
        json!("H3N + BH3")
    );
}

#[test]
fn questions_about_electrons_are_answered_by_the_calculator() {
    let mut session = start(&example(), &[]);
    let charges = json::observe(&mut session, &json!(["charges", "nh3"]));
    assert!(
        charges["answer"]["N1"].as_f64().unwrap() < 0.0,
        "nitrogen is negative"
    );
    assert!(
        charges["answer"]["H1"].as_f64().unwrap() > 0.0,
        "its hydrogens are positive"
    );

    let part = json::observe(&mut session, &json!(["part", "bh3"]));
    assert_eq!(part["answer"], json!({ "charge": 0, "unpaired": 0 }));

    // 3.2 Å apart along the lone pair the two already attract.
    let interaction = json::observe(&mut session, &json!(["interaction", "nh3", "bh3"]));
    assert!(
        interaction["answer"]["energy"]["amount"].as_f64().unwrap() < 0.0,
        "{interaction}"
    );
}

#[test]
fn a_query_that_needs_one_atom_lists_the_candidates() {
    let mut session = start(&example(), &[]);
    let ambiguous = json::observe(&mut session, &json!(["bond", "H bonded to N1", "B1"]));
    assert!(ambiguous["error"].as_str().unwrap().contains("ambiguous"));
    assert_eq!(ambiguous["candidates"], json!(["H1", "H2", "H3"]));

    let planar = json::observe(&mut session, &json!(["axis", "bh3.lp", "N1"]));
    assert!(
        planar["error"].as_str().unwrap().contains("planar"),
        "{planar}"
    );
}

#[test]
fn parameters_are_checked_and_used() {
    let scenario = example();
    assert!(refusal(&scenario, &[("distance", 5.0)]).contains("outside its range"));
    assert!(refusal(&scenario, &[("seed_noise", 1.5)]).contains("seed"));
    assert!(refusal(&scenario, &[("nope", 1.0)]).contains("no parameter \"nope\""));

    let mut session = start(
        &scenario,
        &[("distance", 2.8), ("energy", 5.0), ("impact", 0.5)],
    );
    assert!((number(&mut session, json!(["distance", "B1", "N1"])) - 2.8).abs() < 1e-9);
    let observation = json::observe(&mut session, &json!(["collision", "nh3", "bh3"]));
    let collision = &observation["answer"];
    assert!((collision["kinetic"]["amount"].as_f64().unwrap() - 5.0).abs() < 1e-9);
    assert!((collision["impact"]["amount"].as_f64().unwrap() - 0.5).abs() < 1e-9);
    assert!(
        collision["closing_speed"]["amount"].as_f64().unwrap() > 0.0,
        "they approach"
    );
}

#[test]
fn pushed_together_the_two_bond_and_the_program_marks_it() {
    let mut session = start(&example(), &[("distance", 2.8), ("energy", 5.0)]);
    run_to_the_end(&mut session);
    assert_eq!(session.state(), &RunState::Ended);

    let boron_nitrogen_bond_formed = EventKind::BondFormed {
        atoms: ["N1".to_string(), "B1".to_string()],
    };
    let first_bond = session
        .run()
        .events()
        .iter()
        .find(|event| event.kind == boron_nitrogen_bond_formed)
        .expect("the B-N bond forms");
    assert!(first_bond.at.time_fs < 100.0);

    // The mark needs the bond to have held for 100 fs, and the run ends 300 fs after it.
    let bonded = *session
        .run()
        .marks()
        .get("bonded")
        .expect("the program marks the bond");
    assert!(bonded.time_fs >= 100.0);
    assert!((session.world().time_fs() - (bonded.time_fs + 300.0)).abs() < 1e-9);
    assert_eq!(
        json::observe(&mut session, &json!(["composition"]))["answer"],
        json!("BH6N")
    );

    // 200 fs after the mark the program heats the adduct.
    let thermostat = session
        .world()
        .model()
        .dynamics
        .thermostat
        .as_ref()
        .unwrap();
    assert_eq!(thermostat.temperature_kelvin(), 600.0);
}

#[test]
fn a_frame_gives_the_orbitals_and_looking_at_them_does_not_change_the_run() {
    let mut looked_at = start(&example(), &[]);
    let mut left_alone = start(&example(), &[]);

    let frame = looked_at.frame_with_orbitals().unwrap();
    let orbitals = frame.orbitals.unwrap();
    // GFN2-xTB gives hydrogen one s function, nitrogen and boron an s and three p.
    let function_count = 4 + 4 + 6;
    assert_eq!(orbitals.energies.amount.len(), function_count);
    assert!(orbitals
        .coefficients
        .iter()
        .all(|orbital| orbital.len() == function_count));
    let shells_of_nitrogen: Vec<usize> = orbitals
        .shells
        .iter()
        .filter(|shell| shell.atom == 0)
        .map(|shell| shell.angular_momentum)
        .collect();
    assert_eq!(shells_of_nitrogen, [0, 1]);

    // Fourteen valence electrons, paired: seven orbitals with two each, lowest first.
    let electrons: f64 = orbitals.occupations.iter().sum();
    assert!((electrons - 14.0).abs() < 1e-6, "{electrons} electrons");
    assert!(orbitals.occupations[6] > 1.99 && orbitals.occupations[7] < 0.01);
    assert!((orbitals.occupations_up[6] - 1.0).abs() < 0.01);
    let energies = &orbitals.energies.amount;
    assert!(energies.windows(2).all(|pair| pair[0] <= pair[1]));

    for _ in 0..20 {
        looked_at.frame_with_orbitals().unwrap();
        looked_at.next_boundary().unwrap();
        left_alone.next_boundary().unwrap();
    }
    assert_eq!(
        looked_at.world().positions(),
        left_alone.world().positions()
    );
    assert_eq!(
        looked_at.world().velocities(),
        left_alone.world().velocities()
    );
}

#[test]
fn the_same_scenario_runs_the_same_twice_and_its_journal_replays_it() {
    let mut scenario = example();
    scenario["program"] = json!({
        "end": { "at": fs(120) },
        "steps": [
            { "at": fs(40), "do": { "op": "set", "thermostat": { "temperature": kelvin(500) } } },
            {
                "when": { "ask": ["distance", "B1", "N1"], "below": angstrom(3.0), "hold": fs(5) },
                "once": true,
                "do": { "op": "mark", "name": "close" }
            }
        ]
    });
    // A live action by an AI in the middle of the run.
    let run_with_a_push = || {
        let mut session = start(&scenario, &[]);
        while let Some(boundary) = session.next_boundary() {
            if boundary.at.time_fs == 60.0 {
                let push =
                    json!({ "op": "push", "what": "nh3", "toward": "bh3", "energy": kcal_mol(3) });
                let done = json::intervene(&mut session, &push, "ai", false);
                assert!(done.get("error").is_none(), "{done}");
            }
        }
        session
    };

    let first = run_with_a_push();
    let second = run_with_a_push();
    assert_eq!(first.world().positions(), second.world().positions());
    assert_eq!(first.world().velocities(), second.world().velocities());
    assert_eq!(first.run().events(), second.run().events());
    assert_eq!(first.run().journal(), second.run().journal());

    let journal = first.journal();
    let authors: Vec<&str> = journal
        .program
        .steps
        .iter()
        .map(|step| step.by.as_str())
        .collect();
    assert!(
        authors.contains(&"scenario") && authors.contains(&"ai"),
        "{authors:?}"
    );

    // The journal goes through text, as it would between programs, and is run as a scenario.
    let written = serde_json::to_string(&journal).unwrap();
    let mut replay = start(&serde_json::from_str(&written).unwrap(), &[]);
    run_to_the_end(&mut replay);
    assert_eq!(replay.world().time_fs(), first.world().time_fs());
    assert_eq!(
        replay.world().positions(),
        first.world().positions(),
        "to the bit"
    );
    assert_eq!(
        replay.world().velocities(),
        first.world().velocities(),
        "to the bit"
    );
}

#[test]
fn a_saved_world_loads_to_the_bit_and_goes_on_within_the_accuracy_of_the_calculator() {
    let mut session = start(&example(), &[]);
    for _ in 0..100 {
        session.next_boundary();
    }
    let written = serde_json::to_string(&session.save_world()).unwrap();
    let mut loaded = start(&serde_json::from_str(&written).unwrap(), &[]);
    assert_eq!(loaded.world().positions(), session.world().positions());
    assert_eq!(loaded.world().velocities(), session.world().velocities());
    assert_eq!(
        loaded.world().model(),
        session.world().model(),
        "the thermostat's stream goes on"
    );

    // The loaded session takes the boundary it starts at first; then both step alike. The
    // electrons the calculator starts each step from are not part of a saved world, so the
    // two runs part by as much as the calculator's own accuracy allows.
    loaded.next_boundary();
    for _ in 0..100 {
        session.next_boundary();
        loaded.next_boundary();
    }
    assert_eq!(loaded.world().time_fs(), session.world().time_fs());
    let mut largest = 0.0_f64;
    let pairs = session
        .world()
        .positions()
        .iter()
        .zip(loaded.world().positions());
    for (here, there) in pairs {
        for axis in 0..3 {
            largest = largest.max((here[axis] - there[axis]).abs());
        }
    }
    assert!(
        largest < 2e-4,
        "after 50 fs more the two differ by {largest} bohr"
    );
}

#[test]
fn shaking_gives_thermal_molecules_in_the_same_arrangement() {
    let mut rigid = start(&example(), &[]);
    let mut shaken = start(&example(), &[("shake", 200.0)]);

    assert!((number(&mut shaken, json!(["distance", "B1", "N1"])) - 3.2).abs() < 1e-9);
    assert!(number(&mut shaken, json!(["axis", "nh3.lp", "B1"])) < 1e-6);
    let bond_rigid = number(&mut rigid, json!(["distance", "N1", "H1"]));
    let bond_shaken = number(&mut shaken, json!(["distance", "N1", "H1"]));
    assert!(
        bond_rigid != bond_shaken,
        "the N-H bond is as long as before: {bond_rigid} A"
    );

    let again = start(&example(), &[("shake", 200.0)]);
    assert_eq!(
        again.world().positions(),
        shaken.world().positions(),
        "the same seed, the same geometry"
    );
}

#[test]
fn a_live_action_reports_what_it_left_behind() {
    let mut session = start(&example(), &[]);
    let turn = json!({
        "op": "orient", "what": "nh3",
        "axis": { "from": "N1", "to": "H1" }, "toward": "B1"
    });
    let turned = json::intervene(&mut session, &turn, "ai", true);
    assert_eq!(turned["resolved"][0]["op"], json!("rotate"));
    assert!(number(&mut session, json!(["angle", "H1", "N1", "B1"])) < 1e-6);
    assert_eq!(
        turned["report"]["contacts"][0]["atoms"],
        json!(["H1", "B1"])
    );
    assert!(
        turned["report"]["interaction"]["energy"]["amount"].is_number(),
        "{turned}"
    );

    // What cannot be read is refused, and the world stays as it was.
    let before = session.world().positions().to_vec();
    let a_list_as_a_direction = json!({
        "op": "place", "what": "bh3",
        "at": { "from": "N1", "along": ["H1", "N1"], "distance": angstrom(3) }
    });
    let refused = json::intervene(&mut session, &a_list_as_a_direction, "ai", true);
    assert!(refused["error"].as_str().unwrap().contains("not a list"));

    let a_misspelled_selector = json!({
        "op": "push", "what": "nh3", "toward": "bonded too N1", "energy": kcal_mol(3)
    });
    let refused = json::intervene(&mut session, &a_misspelled_selector, "ai", true);
    assert!(refused["error"]
        .as_str()
        .unwrap()
        .contains("unknown selector"));
    assert_eq!(session.world().positions(), before);
}

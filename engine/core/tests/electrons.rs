//! Questions about the electrons, on real quantum chemistry: the levels of water and what
//! each is made of, the unpaired electron of a methyl radical, and the bond that forms when
//! ammonia meets borane.
//!
//!     cargo test --test electrons
#![cfg(feature = "axtb")]

use chemsim_engine::api;
use chemsim_engine::parameters::ParameterValues;
use chemsim_engine::scenario::Scenario;
use chemsim_engine::session::{Engine, Session};
use serde_json::{json, Value};

/// A world at rest with these atoms (id, element, place in Å) and unpaired electrons.
fn world_of(atoms: &[(&str, &str, [f64; 3])], unpaired: i64) -> Value {
    let listed: Vec<Value> = atoms
        .iter()
        .map(|(id, element, _)| json!({ "id": id, "element": element }))
        .collect();
    let positions: Vec<[f64; 3]> = atoms.iter().map(|(_, _, position)| *position).collect();
    let at_rest = vec![[0.0; 3]; atoms.len()];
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
            "atoms": listed,
            "positions": { "unit": "A", "amount": positions },
            "velocities": { "unit": "au", "amount": at_rest }
        }
    })
}

fn start(scenario: &Value) -> Session {
    let scenario = Scenario::from_json(scenario, &ParameterValues::new()).expect("it is read");
    Engine::new().start(scenario).expect("it starts")
}

fn ask(session: &mut Session, query: Value) -> Value {
    let reply = api::call(session, "test", "query", &json!({ "ask": query }));
    assert!(reply.get("error").is_none(), "{query}: {reply}");
    reply["answer"].clone()
}

fn number(value: &Value) -> f64 {
    value
        .as_f64()
        .unwrap_or_else(|| panic!("{value} is not a number"))
}

/// Water in the yz plane.
fn water() -> Session {
    start(&world_of(
        &[
            ("O1", "O", [0.0, 0.0, 0.117]),
            ("H1", "H", [0.0, 0.757, -0.469]),
            ("H2", "H", [0.0, -0.757, -0.469]),
        ],
        0,
    ))
}

#[test]
fn the_levels_of_water_are_four_filled_and_two_empty() {
    let mut water = water();
    let found = ask(&mut water, json!({ "query": "levels" }));
    assert_eq!(found["homo"], json!(4));
    assert_eq!(found["lumo"], json!(5));
    let levels = found["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 6);
    let electrons: Vec<f64> = levels
        .iter()
        .map(|level| number(&level["electrons"]))
        .collect();
    for (level, expected) in electrons.iter().zip([2.0, 2.0, 2.0, 2.0, 0.0, 0.0]) {
        assert!((level - expected).abs() < 1e-6, "{electrons:?}");
    }
    // In eV: the highest filled level at -12.2, the lowest empty one at 2.5.
    assert_eq!(levels[3]["energy"]["unit"], json!("eV"));
    let homo = number(&levels[3]["energy"]["amount"]);
    let lumo = number(&levels[4]["energy"]["amount"]);
    assert!((homo + 12.18).abs() < 0.05, "{homo}");
    assert!((lumo - 2.47).abs() < 0.05, "{lumo}");
    let gap = number(&found["gap"]["amount"]);
    assert!((gap - (lumo - homo)).abs() < 1e-9);
}

#[test]
fn the_two_lone_pairs_of_water_are_not_alike_and_one_level_holds_its_bonds() {
    let mut water = water();

    // The highest filled level is a 2p function of oxygen alone, across the plane.
    let homo = ask(&mut water, json!({ "query": "orbital", "level": "homo" }));
    assert_eq!(homo["number"], json!(4));
    assert_eq!(homo["character"], json!("nonbonding"));
    let on_atoms = homo["on_atoms"].as_array().unwrap();
    assert_eq!(on_atoms.len(), 1, "{homo}");
    assert_eq!(on_atoms[0]["atom"], json!("O1"));
    assert!((number(&on_atoms[0]["shells"]["2p"]) - 1.0).abs() < 1e-3);
    assert_eq!(homo["between_atoms"], json!([]));

    // The pair below it has some 2s in it and a little of the hydrogens, and holds nothing
    // together either.
    let second_pair = ask(&mut water, json!({ "query": "orbital", "level": 3 }));
    assert_eq!(second_pair["character"], json!("nonbonding"));
    let oxygen = &second_pair["on_atoms"][0];
    assert_eq!(oxygen["atom"], json!("O1"));
    assert!(number(&oxygen["shells"]["2s"]) > 0.05, "{second_pair}");
    assert!(number(&oxygen["shells"]["2p"]) > 0.6, "{second_pair}");

    // The level that holds the hydrogens to the oxygen.
    let bonding = ask(&mut water, json!({ "query": "orbital", "level": 2 }));
    assert_eq!(bonding["character"], json!("bonding"));
    let pairs = bonding["between_atoms"].as_array().unwrap();
    assert_eq!(pairs.len(), 2, "{bonding}");
    for pair in pairs {
        assert_eq!(pair["atoms"][0], json!("O1"));
        assert!(number(&pair["overlap"]) > 0.1);
    }

    // The lowest empty level would push them from it: an electron put there weakens both
    // bonds. That it has the two hydrogens in common does not make it bonding.
    let lumo = ask(&mut water, json!({ "query": "orbital", "level": "lumo" }));
    assert_eq!(lumo["character"], json!("antibonding"));
    let strongest = &lumo["between_atoms"][0];
    assert_eq!(strongest["atoms"][0], json!("O1"));
    assert!(number(&strongest["overlap"]) < -0.5, "{lumo}");
}

#[test]
fn water_has_two_single_bonds_no_spin_and_a_dipole_towards_its_hydrogens() {
    let mut water = water();
    let orders = ask(&mut water, json!({ "query": "bond_orders" }));
    let orders = orders.as_array().unwrap();
    assert_eq!(orders.len(), 2, "the hydrogens share nothing: {orders:?}");
    assert_eq!(orders[0]["atoms"], json!(["O1", "H1"]));
    assert_eq!(orders[1]["atoms"], json!(["O1", "H2"]));
    assert!((number(&orders[0]["order"]) - 0.92).abs() < 0.05);
    let between_hydrogens = ask(
        &mut water,
        json!({ "query": "bond_order", "between": ["H1", "H2"] }),
    );
    assert!(number(&between_hydrogens) < 0.01);

    let spins = ask(&mut water, json!({ "query": "spins" }));
    assert_eq!(spins, json!({ "O1": 0.0, "H1": 0.0, "H2": 0.0 }));

    let dipole = ask(&mut water, json!({ "query": "dipole" }));
    assert_eq!(dipole["size"]["unit"], json!("D"));
    let size = number(&dipole["size"]["amount"]);
    assert!((size - 2.27).abs() < 0.1, "{size} D");
    // The oxygen is up the z axis from the hydrogens, and is the negative end.
    assert!(number(&dipole["moment"]["amount"][2]) < -2.0, "{dipole}");
}

#[test]
fn the_unpaired_electron_of_a_methyl_radical_is_a_p_function_of_its_carbon() {
    let mut methyl = start(&world_of(
        &[
            ("C1", "C", [0.0, 0.0, 0.0]),
            ("H1", "H", [1.079, 0.0, 0.0]),
            ("H2", "H", [-0.5395, 0.9344, 0.0]),
            ("H3", "H", [-0.5395, -0.9344, 0.0]),
        ],
        1,
    ));
    // One level has the one electron: the world gives it from there and takes one in there.
    let levels = ask(&mut methyl, json!({ "query": "levels" }));
    assert_eq!(levels["homo"], json!(4));
    assert_eq!(levels["lumo"], json!(4));
    assert_eq!(number(&levels["gap"]["amount"]), 0.0);
    let half_filled = &levels["levels"][3];
    assert!((number(&half_filled["electrons"]) - 1.0).abs() < 1e-6);
    assert!((number(&half_filled["unpaired"]) - 1.0).abs() < 1e-6);

    let orbital = ask(&mut methyl, json!({ "query": "orbital", "level": "homo" }));
    assert_eq!(orbital["character"], json!("nonbonding"));
    assert_eq!(orbital["on_atoms"][0]["atom"], json!("C1"));
    assert!((number(&orbital["on_atoms"][0]["shells"]["2p"]) - 1.0).abs() < 1e-3);

    let spins = ask(&mut methyl, json!({ "query": "spins" }));
    assert!((number(&spins["C1"]) - 1.0).abs() < 1e-3, "{spins}");
    assert!(number(&spins["H1"]).abs() < 1e-3);
    let of_carbon = ask(&mut methyl, json!({ "query": "spins", "of": "C1" }));
    assert_eq!(of_carbon.as_object().unwrap().len(), 1);
}

/// The example scenario: borane is pushed at ammonia.
fn example() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/bh3-nh3.json");
    let text = std::fs::read_to_string(path).expect("the example scenario is in examples/");
    serde_json::from_str(&text).expect("the example scenario is JSON")
}

#[test]
fn a_run_can_wait_for_two_atoms_to_share_electrons() {
    // An event may ask about the electrons as it may ask about anything else. Here the run
    // pauses when nitrogen and boron have half a bond between them, which is before the
    // rule of distances has seen their bond hold for 100 fs.
    let mut scenario = example();
    let between = json!({ "query": "bond_order", "between": ["N1", "B1"] });
    let events = scenario["events"].as_array_mut().unwrap();
    events.push(json!({
        "name": "shared", "pause": true,
        "when": { "ask": between, "above": 0.5 }
    }));
    let given: ParameterValues = [("distance", 2.8), ("energy", 5.0)]
        .iter()
        .map(|(name, value)| (name.to_string(), *value))
        .collect();
    let scenario = Scenario::from_json(&scenario, &given).expect("it is read");
    let mut session = Engine::new().start(scenario).expect("it starts");
    while session.next_boundary().is_some() {}

    let shared = session.run().happened()["shared"];
    assert!(shared.time_fs > 0.0 && shared.time_fs < 100.0, "{shared:?}");
    assert!(!session.run().happened().contains_key("bonded"));
    assert_eq!(session.world().time_fs(), shared.time_fs, "it stands there");
    let order = number(&ask(&mut session, between));
    assert!(order > 0.5, "{order}");
}

#[test]
fn the_bond_of_ammonia_and_borane_shows_in_the_electrons_as_they_come_together() {
    let mut session = start(&example());
    let between = json!({ "query": "bond_order", "between": ["N1", "B1"] });

    // 3.2 Å apart they share next to nothing.
    let apart = number(&ask(&mut session, between.clone()));
    assert!(apart < 0.1, "{apart}");

    // At the distance of the adduct there is a bond, and a level that holds the two together.
    let moved = json!({
        "action": "place", "what": { "fragment_of": "B1" }, "anchor": "B1", "may_bond": true,
        "at": {
            "from": "N1", "along": { "lone_pair_of": "N1" },
            "distance": { "unit": "A", "amount": 1.66 }
        }
    });
    let reply = api::call(&mut session, "test", "act", &json!({ "do": moved, "report": false }));
    assert!(reply.get("error").is_none(), "{reply}");
    let together = number(&ask(&mut session, between));
    assert!(together > 0.5, "{together}");

    let levels = ask(&mut session, json!({ "query": "levels" }));
    let level_count = levels["levels"].as_array().unwrap().len();
    let mut holds_the_two = false;
    for level in 1..=level_count {
        let orbital = ask(&mut session, json!({ "query": "orbital", "level": level }));
        if number(&orbital["electrons"]) < 1.5 {
            continue;
        }
        for pair in orbital["between_atoms"].as_array().unwrap() {
            let is_the_two = pair["atoms"] == json!(["N1", "B1"]);
            if is_the_two && number(&pair["overlap"]) > 0.1 {
                holds_the_two = true;
            }
        }
    }
    assert!(holds_the_two, "a filled level holds N1 and B1 together");
}

fn energy_of(level: &Value) -> f64 {
    number(&level["energy"]["amount"])
}

#[test]
fn each_of_two_molecules_has_levels_of_its_own_and_the_pair_has_them_mixed() {
    let mut session = start(&example());
    let ammonia = json!({ "fragment_of": "N1" });
    let borane = json!({ "fragment_of": "B1" });

    // Ammonia on its own has eight electrons in four of its seven levels, borane six in three.
    let of_ammonia = ask(&mut session, json!({ "query": "levels", "of": ammonia }));
    assert_eq!(of_ammonia["levels"].as_array().unwrap().len(), 7);
    assert_eq!(of_ammonia["homo"], json!(4));
    let of_borane = ask(&mut session, json!({ "query": "levels", "of": borane }));
    assert_eq!(of_borane["levels"].as_array().unwrap().len(), 7);
    assert_eq!(of_borane["homo"], json!(3));
    assert_eq!(of_borane["lumo"], json!(4));

    // The highest filled level of ammonia is on its nitrogen, the lowest empty one of borane
    // on its boron, and the second lies above the first: ammonia gives, borane takes.
    let gives = ask(
        &mut session,
        json!({ "query": "orbital", "level": "homo", "of": ammonia }),
    );
    assert_eq!(gives["on_atoms"][0]["atom"], json!("N1"));
    let takes = ask(
        &mut session,
        json!({ "query": "orbital", "level": "lumo", "of": borane }),
    );
    assert_eq!(takes["on_atoms"][0]["atom"], json!("B1"));
    assert!(number(&takes["on_atoms"][0]["share"]) > 0.9, "{takes}");
    assert!(energy_of(&takes) > energy_of(&gives));

    // 3.2 Å apart the two feel each other a little already. The levels of the world at its
    // gap are those two, moved apart: the filled one has gone down by a tenth of an eV, the
    // empty one up by half an eV. That is how a pair of electrons begins to be shared.
    let of_the_world = ask(&mut session, json!({ "query": "levels" }));
    let levels = of_the_world["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 14);
    let homo = number(&of_the_world["homo"]) as usize;
    let lumo = number(&of_the_world["lumo"]) as usize;
    let filled_went_down = energy_of(&gives) - energy_of(&levels[homo - 1]);
    let empty_went_up = energy_of(&levels[lumo - 1]) - energy_of(&takes);
    assert!(filled_went_down > 0.02 && filled_went_down < 0.5, "{filled_went_down}");
    assert!(empty_went_up > 0.2 && empty_went_up < 1.0, "{empty_went_up}");

    // Brought together they bond. What was ammonia is no fragment any more, and is asked
    // about by its atoms; the fragment of nitrogen is now the whole world.
    let moved = json!({
        "action": "place", "what": borane, "anchor": "B1", "may_bond": true,
        "at": {
            "from": "N1", "along": { "lone_pair_of": "N1" },
            "distance": { "unit": "A", "amount": 1.66 }
        }
    });
    let reply = api::call(&mut session, "test", "act", &json!({ "do": moved, "report": false }));
    assert!(reply.get("error").is_none(), "{reply}");
    let of_the_adduct = ask(&mut session, json!({ "query": "levels" }));
    let of_the_fragment = ask(&mut session, json!({ "query": "levels", "of": ammonia }));
    assert_eq!(of_the_fragment, of_the_adduct);

    let once_ammonia = json!(["N1", "H1", "H2", "H3"]);
    let pair_alone = ask(
        &mut session,
        json!({ "query": "orbital", "level": "homo", "of": once_ammonia }),
    );
    assert_eq!(pair_alone["on_atoms"][0]["atom"], json!("N1"));
    assert_eq!(pair_alone["between_atoms"], json!([]));

    // In the adduct that pair is shared with boron, in a level that lies lower.
    let level_count = of_the_adduct["levels"].as_array().unwrap().len();
    let mut shared = None;
    for level in 1..=level_count {
        let orbital = ask(&mut session, json!({ "query": "orbital", "level": level }));
        let is_filled = number(&orbital["electrons"]) > 1.5;
        let pairs = orbital["between_atoms"].as_array().unwrap();
        let holds_the_two = pairs.iter().any(|pair| {
            pair["atoms"] == json!(["N1", "B1"]) && number(&pair["overlap"]) > 0.1
        });
        if is_filled && holds_the_two {
            shared = Some(orbital);
        }
    }
    let shared = shared.expect("a filled level holds N1 and B1 together");
    assert!(energy_of(&shared) < energy_of(&pair_alone), "{shared}");
}

#[test]
fn one_atom_of_a_molecule_has_levels_of_its_own() {
    let mut session = start(&example());
    // Nitrogen out of ammonia, as an atom on its own: a 2s level and three 2p, five
    // electrons, one of them unpaired.
    let found = api::call(
        &mut session,
        "test",
        "query",
        &json!({ "ask": { "query": "levels", "of": "N1" } }),
    );
    assert!(found.get("error").is_none(), "{found}");
    let rule = found["rule"].as_str().unwrap();
    assert!(
        rule.contains("these atoms on their own, with charge 0 and 1 unpaired"),
        "{rule}"
    );
    let levels = found["answer"]["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 4);
    let electrons: f64 = levels.iter().map(|level| number(&level["electrons"])).sum();
    assert!((electrons - 5.0).abs() < 1e-6);

    let lowest = ask(
        &mut session,
        json!({ "query": "orbital", "level": 1, "of": "N1" }),
    );
    assert_eq!(lowest["on_atoms"][0]["atom"], json!("N1"));
    assert!(number(&lowest["on_atoms"][0]["shells"]["2s"]) > 0.99, "{lowest}");
}

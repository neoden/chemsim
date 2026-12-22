//! The g-xTB calculator, on real quantum chemistry: a world that names it is computed with
//! it, to the number the library itself gives; its levels where GFN2-xTB has them wrong; the
//! two spins of a radical with levels of their own; a spin state told from another by its
//! energy; a run whose energy follows its forces.
//!
//!     cargo test --test gxtb
#![cfg(feature = "gxtb")]

use chemsim_engine::api;
use chemsim_engine::parameters::ParameterValues;
use chemsim_engine::scenario::Scenario;
use chemsim_engine::session::{Engine, Session};
use serde_json::{json, Value};

/// The calculator of a world, as a scenario writes it.
fn calculator(name: &str) -> Value {
    if name == "g-xTB" {
        return json!({
            "name": "g-xTB",
            "settings": { "scf_accuracy": 1, "electronic_temperature": { "unit": "K", "amount": 0 } }
        });
    }
    json!({
        "name": "GFN2-xTB",
        "settings": {
            "scf_accuracy": 1,
            "electronic_temperature": { "unit": "K", "amount": 300 },
            "solvent": null
        }
    })
}

/// A world at rest with these atoms (id, element, place in Å) and unpaired electrons,
/// computed with the calculator of this name.
fn world_of(calculator_name: &str, atoms: &[(&str, &str, [f64; 3])], unpaired: i64) -> Value {
    let listed: Vec<Value> = atoms
        .iter()
        .map(|(id, element, _)| json!({ "id": id, "element": element }))
        .collect();
    let positions: Vec<[f64; 3]> = atoms.iter().map(|(_, _, position)| *position).collect();
    let at_rest = vec![[0.0; 3]; atoms.len()];
    json!({
        "format": "chemsim-scenario/1",
        "model": {
            "calculator": calculator(calculator_name),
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

fn try_to_start(scenario: &Value) -> chemsim_engine::Result<Session> {
    let scenario = Scenario::from_json(scenario, &ParameterValues::new())?;
    Engine::new().start(scenario)
}

fn start(scenario: &Value) -> Session {
    try_to_start(scenario).expect("it starts")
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

/// The potential energy of the world, hartree.
fn energy_of(session: &mut Session) -> f64 {
    let energies = ask(session, json!({ "query": "energy" }));
    assert_eq!(energies["potential"]["unit"], json!("Eh"));
    number(&energies["potential"]["amount"])
}

/// Ammonia and borane 3 Å apart, the lone pair of the nitrogen towards the boron: the scene
/// the two methods were compared on, with DFT beside them.
const AMMONIA_AND_BORANE: [(&str, &str, [f64; 3]); 8] = [
    ("N1", "N", [-0.275154, 0.0, 0.0]),
    (
        "H1",
        "H",
        [-0.6420259093922015, 0.817433, -0.47194507043502454],
    ),
    (
        "H2",
        "H",
        [-0.6420259093922015, -0.817433, -0.47194507043502454],
    ),
    ("H3", "H", [-0.6420261812155766, 0.0, 0.9438899295649495]),
    ("B1", "B", [2.724846, 0.0, 0.0]),
    ("H4", "H", [2.724846, 0.0, 1.16446]),
    ("H5", "H", [2.724846, -1.008452, -0.58223]),
    ("H6", "H", [2.724846, 1.008452, -0.58223]),
];

/// A methyl radical, flat, in the xy plane.
const METHYL: [(&str, &str, [f64; 3]); 4] = [
    ("C1", "C", [0.0, 0.0, 0.0]),
    ("H1", "H", [1.079, 0.0, 0.0]),
    ("H2", "H", [-0.5395, 0.9345, 0.0]),
    ("H3", "H", [-0.5395, -0.9345, 0.0]),
];

const OXYGEN: [(&str, &str, [f64; 3]); 2] =
    [("O1", "O", [0.0, 0.0, 0.0]), ("O2", "O", [0.0, 0.0, 1.208])];

#[test]
fn a_world_that_names_g_xtb_is_computed_with_it() {
    let mut world = start(&world_of("g-xTB", &AMMONIA_AND_BORANE, 0));

    let told = ask(&mut world, json!({ "query": "calculator" }));
    assert_eq!(told["name"], json!("g-xTB"));
    assert_eq!(told["engine_has"], json!(["GFN2-xTB", "g-xTB"]));

    // The library's own number for these nuclei, from its Python package (axtb 0.3.0,
    // `gxtb-v2.0.1`, its default settings: accuracy 1, no smearing, one thread).
    let energy = energy_of(&mut world);
    assert!((energy + 83.14106423312091).abs() < 1e-8, "{energy}");
}

#[test]
fn it_has_the_settings_it_has_and_no_others() {
    let mut with_a_solvent = world_of("g-xTB", &METHYL, 1);
    with_a_solvent["model"]["calculator"]["settings"]["solvent"] = json!("water");
    let refusal = try_to_start(&with_a_solvent)
        .err()
        .expect("a solvent is refused");
    assert!(refusal.message.contains("solvent"), "{}", refusal.message);

    let mut negative = world_of("g-xTB", &METHYL, 1);
    negative["model"]["calculator"]["settings"]["scf_accuracy"] = json!(-1);
    let refusal = try_to_start(&negative)
        .err()
        .expect("a negative accuracy is refused");
    assert!(
        refusal.message.contains("scf_accuracy"),
        "{}",
        refusal.message
    );
}

#[test]
fn its_levels_are_where_gfn2_xtb_has_them_wrong() {
    // Against DFT (wB97X/def2-TZVP, the same nuclei): the lowest empty level at +1.3 eV, the
    // deepest valence level at -27.0 eV. GFN2-xTB has -6.8 eV and -16.4 eV.
    let mut world = start(&world_of("g-xTB", &AMMONIA_AND_BORANE, 0));
    let found = ask(&mut world, json!({ "query": "levels" }));
    let levels = found["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 14);
    assert_eq!(found["homo"], json!(7));
    assert_eq!(found["lumo"], json!(8));
    let deepest = number(&levels[0]["energy"]["amount"]);
    let lowest_empty = number(&levels[7]["energy"]["amount"]);
    assert!((deepest + 25.67).abs() < 0.05, "{deepest}");
    assert!((lowest_empty - 0.23).abs() < 0.05, "{lowest_empty}");
    // Without unpaired electrons the two spins share their levels.
    for level in levels {
        assert_eq!(level["spin"], json!("both"), "{level}");
    }

    let mut with_gfn2 = start(&world_of("GFN2-xTB", &AMMONIA_AND_BORANE, 0));
    let found = ask(&mut with_gfn2, json!({ "query": "levels" }));
    let lowest_empty = number(&found["levels"][7]["energy"]["amount"]);
    assert!((lowest_empty + 6.80).abs() < 0.05, "{lowest_empty}");
    assert_eq!(found["levels"][7]["spin"], json!("both"));
}

#[test]
fn the_two_spins_of_a_radical_have_levels_of_their_own() {
    let mut methyl = start(&world_of("g-xTB", &METHYL, 1));
    let found = ask(&mut methyl, json!({ "query": "levels" }));
    let levels = found["levels"].as_array().unwrap();
    // Seven functions (2s and three 2p of the carbon, 1s of each hydrogen): seven levels of
    // spin up and seven of spin down, each for one electron.
    assert_eq!(levels.len(), 14);
    let mut up = 0.0;
    let mut down = 0.0;
    let mut before = f64::NEG_INFINITY;
    for level in levels {
        let electrons = number(&level["electrons"]);
        let unpaired = number(&level["unpaired"]);
        assert!((0.0..=1.0 + 1e-9).contains(&electrons), "{level}");
        match level["spin"].as_str().unwrap() {
            "up" => {
                up += electrons;
                assert!((unpaired - electrons).abs() < 1e-12, "{level}");
            }
            "down" => {
                down += electrons;
                assert!((unpaired + electrons).abs() < 1e-12, "{level}");
            }
            other => panic!("a level of spin {other} in a radical: {level}"),
        }
        let energy = number(&level["energy"]["amount"]);
        assert!(
            energy >= before,
            "the levels are not in the order of their energies"
        );
        before = energy;
    }
    // Seven valence electrons: four of spin up, three of spin down.
    assert!((up - 4.0).abs() < 1e-6, "{up}");
    assert!((down - 3.0).abs() < 1e-6, "{down}");

    // The highest level with an electron is the one of spin up that has no partner: a 2p
    // function of the carbon, across the plane of the molecule. The same level of spin down
    // is empty and lies higher.
    let homo = ask(&mut methyl, json!({ "query": "orbital", "level": "homo" }));
    assert_eq!(homo["spin"], json!("up"));
    assert!((number(&homo["electrons"]) - 1.0).abs() < 1e-6);
    assert_eq!(homo["on_atoms"][0]["atom"], json!("C1"));
    assert!(number(&homo["on_atoms"][0]["share"]) > 0.9, "{homo}");
    let lumo = ask(&mut methyl, json!({ "query": "orbital", "level": "lumo" }));
    assert_eq!(lumo["spin"], json!("down"));
    assert_eq!(lumo["on_atoms"][0]["atom"], json!("C1"));
    let apart = number(&lumo["energy"]["amount"]) - number(&homo["energy"]["amount"]);
    assert!(apart > 1.0, "the two are {apart} eV apart");

    // The spin is on the carbon, and all of it is somewhere.
    let spins = ask(&mut methyl, json!({ "query": "spins" }));
    let carbon = number(&spins["C1"]);
    let all: f64 = spins.as_object().unwrap().values().map(number).sum();
    assert!(carbon > 0.9, "{spins}");
    assert!((all - 1.0).abs() < 1e-6, "{spins}");
}

#[test]
fn it_tells_the_spin_state_of_oxygen_by_its_energy() {
    // The real molecule has two unpaired electrons, and the one without is 1.0 eV above.
    // g-xTB has 1.3 eV; GFN2-xTB cannot tell the two apart.
    const HARTREE_IN_EV: f64 = 27.211386245988;
    let mut with_two = start(&world_of("g-xTB", &OXYGEN, 2));
    let mut with_none = start(&world_of("g-xTB", &OXYGEN, 0));
    let above = (energy_of(&mut with_none) - energy_of(&mut with_two)) * HARTREE_IN_EV;
    assert!(above > 0.8 && above < 1.8, "{above} eV");

    let mut gfn2_with_two = start(&world_of("GFN2-xTB", &OXYGEN, 2));
    let mut gfn2_with_none = start(&world_of("GFN2-xTB", &OXYGEN, 0));
    let above = (energy_of(&mut gfn2_with_none) - energy_of(&mut gfn2_with_two)) * HARTREE_IN_EV;
    assert!(above.abs() < 0.2, "{above} eV");
}

#[test]
fn the_energy_of_a_run_follows_its_forces() {
    // Ammonia and borane fall towards each other for 100 fs with no thermostat and bond:
    // the total energy stays, and the run never has to start the electrons again.
    let mut world = start(&world_of("g-xTB", &AMMONIA_AND_BORANE, 0));
    let energies = ask(&mut world, json!({ "query": "energy" }));
    let at_first = number(&energies["total"]["amount"]);
    let potential_at_first = number(&energies["potential"]["amount"]);

    let reply = api::call(
        &mut world,
        "test",
        "run",
        &json!({ "for": { "unit": "fs", "amount": 100 } }),
    );
    assert!(reply.get("error").is_none(), "{reply}");
    assert_eq!(reply["steps"], json!(200));
    // On the way the two bond (an event of the world). What must not be there is the event
    // of a step whose energy did not follow its forces.
    let events = reply["events"].as_array().unwrap();
    let kinds: Vec<&str> = events
        .iter()
        .map(|event| event["type"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"bond-formed"), "{kinds:?}");
    assert!(!kinds.contains(&"electrons-restarted"), "{kinds:?}");
    assert!(!kinds.contains(&"engine-failed"), "{kinds:?}");

    let energies = ask(&mut world, json!({ "query": "energy" }));
    let at_last = number(&energies["total"]["amount"]);
    let potential_at_last = number(&energies["potential"]["amount"]);
    // (the atoms did move: the potential energy changed a hundred times more than the total)
    assert!((at_last - at_first).abs() < 2e-5, "{at_first} -> {at_last}");
    assert!(
        (potential_at_last - potential_at_first).abs() > 1e-3,
        "{potential_at_first} -> {potential_at_last}"
    );
}

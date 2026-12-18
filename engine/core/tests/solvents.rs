//! The solvent of a world, on real quantum chemistry.
//!
//! A solvent is a setting of the GFN2-xTB calculator: a continuous medium around the
//! molecules. These checks speak to the engine as a host would, through JSON.
//!
//!     cargo test --test solvents
#![cfg(feature = "axtb")]

use chemsim_engine::api;
use chemsim_engine::axtb_calculator::SOLVENTS;
use chemsim_engine::parameters::ParameterValues;
use chemsim_engine::run::EventKind;
use chemsim_engine::scenario::Scenario;
use chemsim_engine::session::{Engine, Session};
use serde_json::{json, Value};

/// A molecule at rest: its elements, where its atoms are in angstrom, its charge and its
/// unpaired electrons. The geometries are the minima of GFN2-xTB in vacuum, from the page's
/// library.
struct Molecule {
    elements: &'static [&'static str],
    positions: &'static [[f64; 3]],
    charge: i64,
    unpaired: i64,
}

const AMMONIA: Molecule = Molecule {
    elements: &["N", "H", "H", "H"],
    positions: &[
        [-0.275154, 0.0, 0.0],
        [0.091718, 0.817433, 0.471945],
        [0.091718, -0.817433, 0.471945],
        [0.091718, 0.0, -0.94389],
    ],
    charge: 0,
    unpaired: 0,
};

const HYDROGEN_CHLORIDE: Molecule = Molecule {
    elements: &["H", "Cl"],
    positions: &[[-0.638507, 0.0, 0.0], [0.638507, 0.0, 0.0]],
    charge: 0,
    unpaired: 0,
};

const AMMONIUM: Molecule = Molecule {
    elements: &["N", "H", "H", "H", "H"],
    positions: &[
        [0.0, 0.0, 0.0],
        [0.594403, 0.594403, 0.594403],
        [0.594403, -0.594403, -0.594403],
        [-0.594403, 0.594403, -0.594403],
        [-0.594403, -0.594403, 0.594403],
    ],
    charge: 1,
    unpaired: 0,
};

const CHLORIDE: Molecule = Molecule {
    elements: &["Cl"],
    positions: &[[0.0, 0.0, 0.0]],
    charge: -1,
    unpaired: 0,
};

const METHYL: Molecule = Molecule {
    elements: &["C", "H", "H", "H"],
    positions: &[
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.067443],
        [0.0, -0.924433, -0.533722],
        [0.0, 0.924433, -0.533722],
    ],
    charge: 0,
    unpaired: 1,
};

const WATER: Molecule = Molecule {
    elements: &["O", "H", "H"],
    positions: &[
        [0.0, 0.37937, 0.0],
        [0.772174, -0.189685, 0.0],
        [-0.772174, -0.189685, 0.0],
    ],
    charge: 0,
    unpaired: 0,
};

/// A world of one molecule at rest in a solvent (`Value::Null`: in vacuum), with no
/// thermostat and no wall.
fn world_of(molecule: &Molecule, solvent: Value) -> Value {
    let mut count_of_element = std::collections::BTreeMap::new();
    let mut atoms = Vec::new();
    for element in molecule.elements {
        let count = count_of_element.entry(*element).or_insert(0);
        *count += 1;
        atoms.push(json!({ "id": format!("{element}{count}"), "element": element }));
    }
    let at_rest = vec![[0.0, 0.0, 0.0]; molecule.elements.len()];
    json!({
        "format": "chemsim-scenario/1",
        "model": {
            "calculator": {
                "name": "GFN2-xTB",
                "settings": {
                    "scf_accuracy": 0.1,
                    "electronic_temperature": { "unit": "K", "amount": 300 },
                    "solvent": solvent
                }
            },
            "dynamics": { "integrator": "BAOAB", "dt": { "unit": "fs", "amount": 0.5 }, "thermostat": null },
            "wall": null,
            "rng": { "algorithm": "mulberry32" }
        },
        "world": {
            "time": { "unit": "fs", "amount": 0 },
            "step": 0,
            "charge": molecule.charge,
            "unpaired": molecule.unpaired,
            "atoms": atoms,
            "positions": { "unit": "A", "amount": molecule.positions },
            "velocities": { "unit": "au", "amount": at_rest }
        }
    })
}

/// The example scenario of the engine, borane meets ammonia, in a solvent and without its
/// thermostat: nothing but the forces changes the energy. What the example has for its
/// thermostat alone, and the energy it records for vacuum, are taken out with it.
fn borane_and_ammonia_on_their_own(solvent: Value) -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/bh3-nh3.json");
    let text = std::fs::read_to_string(path).expect("the example scenario is in examples/");
    let mut scenario: Value = serde_json::from_str(&text).expect("the example scenario is JSON");
    scenario["model"]["calculator"]["settings"]["solvent"] = solvent;
    scenario["model"]["dynamics"]["thermostat"] = Value::Null;
    let whole = scenario.as_object_mut().unwrap();
    whole.remove("studies");
    whole.remove("meta");
    let parameters = whole["parameters"].as_object_mut().unwrap();
    parameters.remove("tau");
    parameters.remove("seed_noise");
    scenario
}

fn try_to_start(scenario: &Value) -> chemsim_engine::Result<Session> {
    let scenario = Scenario::from_json(scenario, &ParameterValues::new())?;
    Engine::new().start(scenario)
}

fn start(scenario: &Value) -> Session {
    try_to_start(scenario).expect("the scenario starts")
}

fn refusal(scenario: &Value) -> String {
    match try_to_start(scenario) {
        Ok(_) => panic!("the scenario was not refused"),
        Err(error) => error.message,
    }
}

fn ask(session: &mut Session, query: Value) -> Value {
    let reply = api::call(session, "test", "query", &json!({ "ask": query }));
    assert!(reply.get("error").is_none(), "{reply}");
    reply["answer"].clone()
}

fn act(session: &mut Session, action: Value) -> Value {
    api::call(session, "test", "act", &json!({ "do": action }))
}

/// The energy of the world as the calculator gives it, in hartree.
fn potential_energy(session: &mut Session) -> f64 {
    let energy = ask(session, json!({ "query": "energy" }));
    energy["potential"]["amount"].as_f64().unwrap()
}

/// The energy of a molecule at rest in a solvent, in hartree.
fn energy_of(molecule: &Molecule, solvent: Value) -> f64 {
    potential_energy(&mut start(&world_of(molecule, solvent)))
}

fn the_solvent_of(session: &mut Session) -> Value {
    let model = ask(session, json!({ "query": "model" }));
    model["calculator"]["settings"]["solvent"].clone()
}

const KCAL_MOL_IN_A_HARTREE: f64 = 627.509474;

#[test]
fn every_solvent_the_setting_names_is_one_the_calculator_has() {
    assert_eq!(SOLVENTS.len(), 25);
    let in_vacuum = energy_of(&WATER, Value::Null);
    for solvent in SOLVENTS {
        let name = solvent.name();
        let in_it = energy_of(&WATER, json!(name));
        assert!(in_it.is_finite(), "water in {name}: {in_it} Eh");
        // The medium reached the calculation. By how much it steadies a water molecule is
        // another matter: hexadecane does by 0.000007 Eh, water by 0.014.
        let changed_by = (in_it - in_vacuum).abs();
        assert!(changed_by > 1e-6, "water in {name}: {in_it} Eh");
    }
}

#[test]
fn a_solvent_is_written_by_its_one_name_or_refused_with_the_names_there_are() {
    // Other names of the same solvents, which axtb itself would take, and what is no name.
    let wrong = [
        json!("h2o"),
        json!("Water"),
        json!("n-hexane"),
        json!("ch2cl2"),
        json!("brine"),
        json!(""),
        json!(80),
        json!(true),
    ];
    for written in wrong {
        let refused = refusal(&world_of(&WATER, written.clone()));
        let begins = "model: calculator.settings.solvent: one of acetone, acetonitrile, ";
        assert!(refused.starts_with(begins), "{refused}");
        assert!(refused.contains(", water, wet_octanol, not "), "{refused}");
        assert!(refused.ends_with(&format!("not {written}")), "{refused}");
    }

    // Vacuum is written too: a world says what it is in.
    let mut unsaid = world_of(&WATER, Value::Null);
    let settings = unsaid["model"]["calculator"]["settings"]
        .as_object_mut()
        .unwrap();
    settings.remove("solvent");
    assert_eq!(
        refusal(&unsaid),
        "model: missing field `calculator.settings.solvent`"
    );
}

#[test]
fn water_steadies_an_ion_more_than_hexane_does_and_a_methyl_hardly_at_all() {
    let steadied_by = |molecule: &Molecule, solvent: &str| {
        energy_of(molecule, Value::Null) - energy_of(molecule, json!(solvent))
    };
    // Measured: ammonium 0.138 Eh in water and 0.069 in hexane, chloride 0.114 and 0.074.
    for ion in [&AMMONIUM, &CHLORIDE] {
        let by_water = steadied_by(ion, "water");
        let by_hexane = steadied_by(ion, "hexane");
        assert!(by_water > 0.1, "{by_water} Eh");
        assert!(by_hexane > 0.05, "{by_hexane} Eh");
        assert!(by_water > by_hexane + 0.03, "{by_water} and {by_hexane} Eh");
    }
    // Measured: 0.0001 Eh in water, 0.000002 in hexane.
    assert!(steadied_by(&METHYL, "water").abs() < 1e-3);
    assert!(steadied_by(&METHYL, "hexane").abs() < 1e-3);
}

#[test]
fn ammonia_takes_the_proton_of_hydrogen_chloride_in_water_and_not_in_vacuum_or_hexane() {
    // NH3 + HCl -> NH4+ + Cl-, each of the four on its own: what the ions cost.
    let ions_cost = |solvent: Value| {
        let ions = energy_of(&AMMONIUM, solvent.clone()) + energy_of(&CHLORIDE, solvent.clone());
        let molecules = energy_of(&AMMONIA, solvent.clone()) + energy_of(&HYDROGEN_CHLORIDE, solvent);
        (ions - molecules) * KCAL_MOL_IN_A_HARTREE
    };
    // Measured: +125, +37 and -21 kcal/mol. From the acidities in water it is -21.
    let in_vacuum = ions_cost(Value::Null);
    let in_hexane = ions_cost(json!("hexane"));
    let in_water = ions_cost(json!("water"));
    assert!((in_vacuum - 125.0).abs() < 5.0, "{in_vacuum} kcal/mol");
    assert!((in_hexane - 37.0).abs() < 5.0, "{in_hexane} kcal/mol");
    assert!((in_water + 21.0).abs() < 5.0, "{in_water} kcal/mol");
}

#[test]
fn a_radical_in_a_solvent_is_told_its_unpaired_electron() {
    for solvent in [json!("water"), json!("hexane")] {
        let mut session = start(&world_of(&METHYL, solvent));
        let whole = ask(
            &mut session,
            json!({ "query": "part", "of": { "fragment_of": "C1" } }),
        );
        assert_eq!(whole, json!({ "charge": 0, "unpaired": 1 }));
    }
}

#[test]
fn the_charges_of_the_atoms_are_those_of_the_molecule_in_its_solvent() {
    let charge_of_oxygen = |solvent: Value| {
        let mut session = start(&world_of(&WATER, solvent));
        let charges = ask(
            &mut session,
            json!({ "query": "charges", "of": { "fragment_of": "O1" } }),
        );
        charges["O1"].as_f64().unwrap()
    };
    // Water around a water molecule pulls its charges further apart.
    let in_vacuum = charge_of_oxygen(Value::Null);
    let in_water = charge_of_oxygen(json!("water"));
    assert!(in_water < in_vacuum - 0.01, "{in_vacuum} and {in_water}");
}

#[test]
fn the_solvent_is_changed_in_the_run_and_the_world_says_which_it_is_in() {
    let mut session = start(&borane_and_ammonia_on_their_own(Value::Null));
    assert_eq!(the_solvent_of(&mut session), Value::Null);
    let in_vacuum = potential_energy(&mut session);

    let into = |solvent: Value| json!({ "action": "set", "calculator": { "settings": { "solvent": solvent } } });
    let done = act(&mut session, into(json!("water")));
    assert!(done.get("error").is_none(), "{done}");
    assert_eq!(the_solvent_of(&mut session), json!("water"));
    let in_water = potential_energy(&mut session);
    assert!(in_water < in_vacuum - 1e-3, "{in_vacuum} and {in_water} Eh");

    // The other settings stayed what they were.
    let model = ask(&mut session, json!({ "query": "model" }));
    assert_eq!(model["calculator"]["settings"]["scf_accuracy"], json!(0.1));

    let done = act(&mut session, into(json!("hexane")));
    assert!(done.get("error").is_none(), "{done}");
    let in_hexane = potential_energy(&mut session);
    assert!(in_hexane < in_vacuum, "{in_vacuum} and {in_hexane} Eh");
    assert!(in_hexane > in_water, "{in_hexane} and {in_water} Eh");

    // A name that is none changes nothing.
    let refused = act(&mut session, into(json!("h2o")));
    let error = refused["error"].as_str().unwrap();
    assert!(
        error.starts_with("set: calculator.settings.solvent: one of acetone, "),
        "{refused}"
    );
    assert_eq!(the_solvent_of(&mut session), json!("hexane"));
    assert_eq!(potential_energy(&mut session), in_hexane);

    // Back in vacuum the world has the energy it had there.
    let done = act(&mut session, into(Value::Null));
    assert!(done.get("error").is_none(), "{done}");
    assert_eq!(the_solvent_of(&mut session), Value::Null);
    let back = potential_energy(&mut session);
    assert!((back - in_vacuum).abs() < 1e-9, "{in_vacuum} and {back} Eh");
}

#[test]
fn a_run_in_water_keeps_its_energy_and_its_electrons_are_never_restarted() {
    let mut session = start(&borane_and_ammonia_on_their_own(json!("water")));
    let total = |session: &mut Session| {
        let energy = ask(session, json!({ "query": "energy" }));
        energy["total"]["amount"].as_f64().unwrap()
    };
    let at_start = total(&mut session);
    let mut furthest = 0.0_f64;
    for _ in 0..200 {
        session.next_boundary();
        furthest = furthest.max((total(&mut session) - at_start).abs());
    }
    assert_eq!(session.world().time_fs(), 100.0);
    // Measured: 5e-5 Eh, the same as in vacuum.
    assert!(furthest < 3e-4, "the energy went {furthest} Eh from where it began");

    // The energy of every step changed by what the forces did: the forces of the solvent
    // are those of its energy.
    for event in session.run().events() {
        let restarted = matches!(event.kind, EventKind::ElectronsRestarted { .. });
        assert!(!restarted, "{event:?}");
    }
}

#[test]
fn a_run_that_changes_its_solvent_repeats_itself_and_its_journal_replays_it_to_the_bit() {
    let fs = |amount: f64| json!({ "unit": "fs", "amount": amount });
    let mut scenario = borane_and_ammonia_on_their_own(json!("water"));
    scenario["events"] = json!([
        { "name": "a while", "when": { "elapsed": fs(20.0) }, "pause": true },
        { "name": "time is up", "when": { "elapsed": fs(40.0) }, "pause": true }
    ]);
    // In water to the pause, in hexane from there on.
    let run_through_two_solvents = || {
        let mut session = start(&scenario);
        while session.next_boundary().is_some() {}
        assert_eq!(session.world().time_fs(), 20.0);
        let into_hexane = json!({ "action": "set", "calculator": { "settings": { "solvent": "hexane" } } });
        let done = act(&mut session, into_hexane);
        assert!(done.get("error").is_none(), "{done}");
        session.resume();
        while session.next_boundary().is_some() {}
        assert_eq!(session.world().time_fs(), 40.0);
        session
    };

    let first = run_through_two_solvents();
    let second = run_through_two_solvents();
    assert_eq!(first.world().positions(), second.world().positions());
    assert_eq!(first.world().velocities(), second.world().velocities());
    assert_eq!(first.run().journal(), second.run().journal());

    // The journal goes through text, as it would between programs, and is run as a scenario:
    // it begins in water and changes the solvent where the run did.
    let journal = first.journal();
    let written = serde_json::to_string(&journal).unwrap();
    let read_back: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(
        read_back["model"]["calculator"]["settings"]["solvent"],
        json!("water")
    );
    let mut replay = start(&read_back);
    while replay.next_boundary().is_some() {}
    assert_eq!(replay.world().time_fs(), 40.0);
    assert_eq!(the_solvent_of(&mut replay), json!("hexane"));
    assert_eq!(replay.world().positions(), first.world().positions(), "to the bit");
    assert_eq!(replay.world().velocities(), first.world().velocities(), "to the bit");

    // The same run all in water ends elsewhere: the solvent reached the forces.
    let mut all_in_water = start(&scenario);
    while all_in_water.next_boundary().is_some() {}
    all_in_water.resume();
    while all_in_water.next_boundary().is_some() {}
    assert_eq!(all_in_water.world().time_fs(), 40.0);
    assert_ne!(all_in_water.world().positions(), first.world().positions());
}

#[test]
fn a_saved_world_is_in_the_solvent_it_was_saved_in() {
    let mut session = start(&borane_and_ammonia_on_their_own(json!("water")));
    for _ in 0..20 {
        session.next_boundary();
    }
    // The solvent it was changed to in the run, not the one the scenario began with.
    let into_dmso = json!({ "action": "set", "calculator": { "settings": { "solvent": "dmso" } } });
    let done = act(&mut session, into_dmso);
    assert!(done.get("error").is_none(), "{done}");
    let energy = potential_energy(&mut session);

    let written = serde_json::to_string(&session.save_world()).unwrap();
    let saved: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(
        saved["model"]["calculator"]["settings"]["solvent"],
        json!("dmso")
    );
    let mut loaded = start(&saved);
    assert_eq!(loaded.world().positions(), session.world().positions());
    assert_eq!(the_solvent_of(&mut loaded), json!("dmso"));
    let loaded_energy = potential_energy(&mut loaded);
    assert!((loaded_energy - energy).abs() < 1e-9, "{energy} and {loaded_energy} Eh");
}

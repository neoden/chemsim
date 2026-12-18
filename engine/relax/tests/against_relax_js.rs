//! The relaxation against what the page's JavaScript gave before it (`app/src/relax.js`).
//!
//! `reference.json` has, for ten molecules of the page's library put off their minima, the
//! model Hessian at the start and where the JavaScript walk ended on GFN2-xTB. The algorithm
//! here is that one ported, so the two must agree: the model Hessian to the last digits, the
//! walk in its steps and in where it arrives.
//!
//! Measured when this was written: the same number of steps for every molecule, energies
//! within 1e-14 hartree and positions within 1e-13 bohr. The reference ran in WebAssembly and
//! this runs on the machine, so the last digits need not be the same, and the limits below
//! leave room for that.

use chemsim_relax::model_hessian::model_hessian;
use chemsim_relax::{Relaxation, Settings, State};
use serde_json::Value;

/// A molecule of the reference: what an axtb calculator is made of.
#[derive(Clone)]
struct Molecule {
    atomic_numbers: Vec<usize>,
    /// In bohr.
    positions: Vec<[f64; 3]>,
    charge: i64,
    unpaired: Option<usize>,
}

/// The axtb calculator of a molecule as the reference was computed: GFN2-xTB in vacuum with
/// axtb's own settings, on one thread.
fn calculator_of(molecule: &Molecule, keep_orbitals: bool) -> Result<axtb::Calculator, String> {
    let mut options = axtb::Options::default();
    options.scf.threads = 1;
    options.scf.keep_orbitals = keep_orbitals;
    axtb::Calculator::new(
        axtb::Method::Gfn2,
        &molecule.atomic_numbers,
        &molecule.positions,
        molecule.charge as f64,
        molecule.unpaired,
        options,
    )
    .map_err(|error| error.to_string())
}

/// A relaxation of a molecule that can be computed, started.
fn started(molecule: &Molecule, keep_orbitals: bool, settings: &Settings) -> Relaxation {
    let calculator = calculator_of(molecule, keep_orbitals).expect("the molecule is computed");
    Relaxation::start(calculator, &molecule.positions, settings)
}

struct Case {
    key: String,
    molecule: Molecule,
    start: Vec<f64>,
    model_hessian_at_start: Vec<f64>,
    energy_at_start: f64,
    steps: usize,
    energy: f64,
    positions: Vec<f64>,
}

fn numbers(value: &Value) -> Vec<f64> {
    let items = value.as_array().expect("a list of numbers");
    items.iter().map(|item| item.as_f64().unwrap()).collect()
}

fn cases() -> Vec<Case> {
    let written = include_str!("reference.json");
    let reference: Value = serde_json::from_str(written).unwrap();
    let mut cases = Vec::new();
    for case in reference["cases"].as_array().unwrap() {
        assert_eq!(case["converged"], Value::Bool(true));
        let start = numbers(&case["start"]);
        let atomic_numbers = numbers(&case["atomic_numbers"]);
        let molecule = Molecule {
            atomic_numbers: atomic_numbers
                .iter()
                .map(|&number| number as usize)
                .collect(),
            positions: start
                .chunks(3)
                .map(|atom| [atom[0], atom[1], atom[2]])
                .collect(),
            charge: case["charge"].as_i64().unwrap(),
            unpaired: case["unpaired"].as_u64().map(|count| count as usize),
        };
        cases.push(Case {
            key: case["key"].as_str().unwrap().to_string(),
            molecule,
            start,
            model_hessian_at_start: numbers(&case["model_hessian_at_start"]),
            energy_at_start: case["energy_at_start"].as_f64().unwrap(),
            steps: case["steps"].as_u64().unwrap() as usize,
            energy: case["energy"].as_f64().unwrap(),
            positions: numbers(&case["positions"]),
        });
    }
    cases
}

fn largest_difference(first: &[f64], second: &[f64]) -> f64 {
    assert_eq!(first.len(), second.len());
    let mut largest: f64 = 0.0;
    for (a, b) in first.iter().zip(second) {
        largest = largest.max((a - b).abs());
    }
    largest
}

#[test]
fn the_model_hessian_is_the_one_relax_js_built() {
    for case in cases() {
        let hessian = model_hessian(&case.molecule.atomic_numbers, &case.start);
        let difference = largest_difference(&hessian, &case.model_hessian_at_start);
        assert!(difference < 1e-12, "{}: differs by {difference}", case.key);
    }
}

#[test]
fn the_relaxation_arrives_where_relax_js_did() {
    // As the reference was computed: with the orbitals kept.
    let keep_orbitals = true;
    let settings = Settings::default();
    for case in cases() {
        let mut relaxation = started(&case.molecule, keep_orbitals, &settings);
        let at_start = relaxation.energy();
        assert!(
            (at_start - case.energy_at_start).abs() < 1e-9,
            "{}: starts at {at_start}, the reference at {}",
            case.key,
            case.energy_at_start
        );

        let outcome = relaxation.run_to_the_end();
        let positions: Vec<f64> = relaxation.positions().into_iter().flatten().collect();
        let moved = largest_difference(&positions, &case.positions);
        println!(
            "{}: {} steps (reference {}), energy off by {:.1e}, positions by {:.1e} bohr",
            case.key,
            relaxation.steps(),
            case.steps,
            relaxation.energy() - case.energy,
            moved
        );
        assert_eq!(outcome, State::Converged, "{}", case.key);
        assert_eq!(relaxation.steps(), case.steps, "{}", case.key);
        assert!(
            (relaxation.energy() - case.energy).abs() < 1e-8,
            "{}",
            case.key
        );
        assert!(
            moved < 1e-4,
            "{}: {moved} bohr from the reference",
            case.key
        );
        assert!(relaxation.largest_force() < settings.largest_force);
    }
}

#[test]
fn the_minimum_is_the_same_whether_or_not_the_orbitals_are_kept() {
    // Without the orbitals axtb solves for the occupied ones alone: other last digits in
    // the forces, the same minimum.
    for case in cases() {
        let keep_orbitals = false;
        let mut relaxation = started(&case.molecule, keep_orbitals, &Settings::default());
        assert!(relaxation.electrons().unwrap().orbitals.is_none());
        let outcome = relaxation.run_to_the_end();
        assert_eq!(outcome, State::Converged, "{}", case.key);
        assert!(
            (relaxation.energy() - case.energy).abs() < 1e-7,
            "{}: {} against {}",
            case.key,
            relaxation.energy(),
            case.energy
        );
    }
}

#[test]
fn a_relaxation_can_be_stepped_and_read_between_the_steps() {
    let water = cases().remove(0);
    let keep_orbitals = true;
    let mut relaxation = started(&water.molecule, keep_orbitals, &Settings::default());
    assert_eq!(relaxation.state(), &State::Going);
    assert_eq!(relaxation.steps(), 0);
    assert_eq!(relaxation.positions(), water.molecule.positions);

    let mut energy_before = relaxation.energy();
    while relaxation.step() == &State::Going {
        assert!(relaxation.energy() <= energy_before + 1e-10);
        energy_before = relaxation.energy();
        // What a viewer draws is there at every step.
        let electrons = relaxation.electrons().unwrap();
        assert_eq!(electrons.qat.len(), 3);
        assert!(electrons.orbitals.is_some());
    }
    assert_eq!(relaxation.state(), &State::Converged);
}

#[test]
fn a_molecule_that_cannot_be_computed_gives_a_relaxation_that_has_failed() {
    // Two electrons cannot have three of them unpaired. axtb makes a calculator of them and
    // finds out when it computes.
    let impossible = Molecule {
        atomic_numbers: vec![1, 1],
        positions: vec![[0.0, 0.0, 0.0], [1.4, 0.0, 0.0]],
        charge: 0,
        unpaired: Some(3),
    };
    let mut relaxation = started(&impossible, false, &Settings::default());
    assert!(
        matches!(relaxation.state(), State::Failed(_)),
        "{:?}",
        relaxation.state()
    );
    assert!(matches!(relaxation.step(), State::Failed(_)));
    assert_eq!(relaxation.steps(), 0);
    assert_eq!(relaxation.positions(), impossible.positions);
    assert!(relaxation.electrons().is_none());
}

#[test]
fn a_molecule_no_calculator_could_be_made_of_reads_as_a_relaxation_that_has_failed() {
    let positions = [[0.0, 0.0, 0.0], [1.4, 0.0, 0.0]];
    let why = "no calculator has this element".to_string();
    let mut relaxation = Relaxation::that_could_not_start(&positions, why.clone());
    assert_eq!(relaxation.state(), &State::Failed(why.clone()));
    assert_eq!(relaxation.step(), &State::Failed(why));
    assert_eq!(relaxation.steps(), 0);
    assert_eq!(relaxation.positions(), positions);
    assert!(relaxation.energy().is_nan());
    assert!(relaxation.electrons().is_none());
}

#[test]
fn positions_that_are_not_of_the_calculators_molecule_are_refused() {
    let hydrogen = Molecule {
        atomic_numbers: vec![1, 1],
        positions: vec![[0.0, 0.0, 0.0], [1.4, 0.0, 0.0]],
        charge: 0,
        unpaired: None,
    };
    let calculator = calculator_of(&hydrogen, false).unwrap();
    let three = [[0.0, 0.0, 0.0], [1.4, 0.0, 0.0], [2.8, 0.0, 0.0]];
    let relaxation = Relaxation::start(calculator, &three, &Settings::default());
    assert_eq!(
        relaxation.state(),
        &State::Failed("a calculator of 2 atoms and 3 positions".to_string())
    );
    assert_eq!(relaxation.positions(), three);
}

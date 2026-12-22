//! The page's module: what the page in the browser computes with, as one WebAssembly file.
//!
//! It decides nothing itself. It puts what three libraries can do behind a flat interface
//! that JavaScript calls without a binding generator. There are three groups of functions,
//! independent of one another:
//!
//! 1. **The run.** The door of the engine, the same one its MCP server has: a method called
//!    by name, JSON in and JSON out ([`Module::call`]). What the methods are, the engine says
//!    itself (the method `describe`, and `engine/core/API.md`).
//! 2. **Electronic structure.** Atoms, positions, charge, spin and the settings of the
//!    calculator in; orbitals and the multipoles of the atoms out, as a flat list of numbers
//!    ([`Module::electronic_structure`], the layout is in [`electrons`]). Straight from axtb,
//!    without a world.
//! 3. **Relaxation.** Start one for a molecule, take a step, read the geometry it has
//!    reached ([`Module::start_relaxation`] and what follows it). The electrons of a
//!    geometry on the way are not given: whoever wants those of the geometry reached asks
//!    for its electronic structure.
//!
//! The electronic structure and the relaxation are computed with the calculator of a frame
//! of the engine, read by the engine's own reader ([`settings`]) and made into an axtb
//! calculator by the engine's own function: in the same solvent as the run.
//!
//! The module has no way into the engine other than its door: what the page needs of a
//! world, it asks for as any host does.
//!
//! [`Module`] is all of it in Rust, on the thread that calls it, which the tests use.
//!
//! The page does not compute its pictures and relaxations on the thread that holds its
//! world: the run would wait for them. [`threads`] has a thread for each of the two, in the
//! same memory, that take orders and tell of their results. Each thread that computes keeps
//! the memory it gives back ([`memory`]), so that they do not wait for each other.
//!
//! [`interface`] is all of that as the functions the WebAssembly file exports.

pub mod electrons;
pub mod interface;
pub mod memory;
pub mod molecule;
pub mod relaxing;
pub mod settings;
pub mod threads;

use chemsim_engine::api::{refusal, Host};
use chemsim_engine::{Engine, Error};
use chemsim_relax::State;
use serde_json::Value;

use electrons::{Also, Electrons, Failure};
use molecule::Molecule;
pub use relaxing::RelaxationLimits;
use relaxing::Relaxing;

/// In the WebAssembly file every thread keeps the memory it gives back.
#[cfg(target_family = "wasm")]
#[global_allocator]
static MEMORY: memory::KeptByEachThread = memory::KeptByEachThread;

/// Everything the page computes with.
pub struct Module {
    /// The engine and the world it holds, if one is loaded.
    host: Host,
    electrons: Electrons,
    relaxing: Relaxing,
}

impl Default for Module {
    fn default() -> Module {
        Module::new()
    }
}

impl Module {
    pub fn new() -> Module {
        let build_name = format!("chemsim-page {}", env!("CARGO_PKG_VERSION"));
        Module {
            host: Host::new(Engine::new().with_build_name(build_name)),
            electrons: Electrons::new(),
            relaxing: Relaxing::new(),
        }
    }

    // ---- 1. The run

    /// Calls a method of the engine by its name, as `caller`, with its arguments as JSON
    /// text. Answers with JSON text: the reply of the method, or a refusal.
    pub fn call(&mut self, caller: &str, name: &str, arguments: &str) -> String {
        let answer = match serde_json::from_str::<Value>(arguments) {
            Ok(arguments) => self.host.call(caller, name, &arguments),
            Err(error) => {
                let not_json =
                    Error::action(format!("{name}: the arguments are not JSON: {error}"));
                refusal(None, &not_json)
            }
        };
        answer.to_string()
    }

    /// The tools of the engine as its MCP server lists them, JSON text: for each its name,
    /// its description and the JSON Schema of its arguments. For a page that shows them to
    /// an agent some other way than MCP.
    pub fn tools(&self) -> String {
        serde_json::Value::Array(chemsim_engine::mcp::tools()).to_string()
    }

    // ---- 2. Electronic structure

    /// The electronic structure of a molecule where its atoms are, as the flat list of
    /// numbers described in [`electrons`].
    ///
    /// `calculator` is the calculator of a frame as the frame has it, JSON text:
    /// `{ "name": "GFN2-xTB", "settings": { ... } }`.
    ///
    /// `also`: what to work out beside the orbitals ([`electrons::Also`]).
    pub fn electronic_structure(
        &mut self,
        molecule: &Molecule,
        calculator: &str,
        fresh: bool,
        also: &Also,
    ) -> Result<Vec<f64>, Failure> {
        self.electrons.numbers_of(molecule, calculator, fresh, also)
    }

    // ---- 3. Relaxation

    /// Starts relaxing a molecule; a relaxation that was going on is let go of. Returns the
    /// state it starts in: a molecule that cannot be computed where it is has failed already.
    pub fn start_relaxation(
        &mut self,
        molecule: &Molecule,
        calculator: &str,
        limits: RelaxationLimits,
    ) -> State {
        self.relaxing.start(molecule, calculator, limits)
    }

    /// Takes one step of the relaxation, if it is going. Returns the state after it.
    pub fn step_relaxation(&mut self) -> State {
        self.relaxing.step()
    }

    /// Lets go of the relaxation.
    pub fn stop_relaxation(&mut self) {
        self.relaxing.stop();
    }

    /// Where the relaxation is, as a flat list of numbers: see [`Relaxing::numbers`].
    pub fn relaxation_numbers(&self) -> Result<Vec<f64>, String> {
        self.relaxing.numbers()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::electrons::tests::{ammonia_and_borane, unpack};
    use serde_json::json;

    fn example_scenario() -> Value {
        let written = include_str!("../../core/examples/bh3-nh3.json");
        serde_json::from_str(written).unwrap()
    }

    fn call(module: &mut Module, name: &str, arguments: Value) -> Value {
        let answer = module.call("user", name, &arguments.to_string());
        serde_json::from_str(&answer).unwrap()
    }

    fn started() -> Module {
        let mut module = Module::new();
        let answer = call(
            &mut module,
            "start",
            json!({ "scenario": example_scenario() }),
        );
        assert_eq!(answer["started"], json!(true), "{answer}");
        module
    }

    fn femtoseconds(amount: f64) -> Value {
        json!({ "unit": "fs", "amount": amount })
    }

    #[test]
    fn the_door_is_the_engines_own() {
        let mut module = Module::new();
        // Before a world is loaded the engine says so itself.
        let early = call(&mut module, "frame", json!({}));
        assert_eq!(early["consequence"], json!("not_now"), "{early}");
        // It describes itself, as it does over MCP.
        let described = call(
            &mut module,
            "describe",
            json!({ "names": ["axis_direction"] }),
        );
        assert_eq!(described["described"][0]["name"], json!("axis_direction"));

        let mut module = started();
        let world = call(&mut module, "query", json!({ "ask": { "query": "world" } }));
        assert_eq!(world["answer"]["atoms"].as_array().unwrap().len(), 8);

        let not_json = module.call("user", "query", "{ ask");
        let not_json: Value = serde_json::from_str(&not_json).unwrap();
        assert_eq!(not_json["consequence"], json!("mistake"), "{not_json}");
        let message = not_json["error"].as_str().unwrap();
        assert!(
            message.starts_with("query: the arguments are not JSON"),
            "{message}"
        );
    }

    #[test]
    fn the_tools_are_listed_as_the_mcp_server_lists_them() {
        let listed: Value = serde_json::from_str(&Module::new().tools()).unwrap();
        let tools = listed.as_array().unwrap();
        assert_eq!(tools.len(), 13);
        for tool in tools {
            assert!(tool["name"].is_string());
            assert!(tool["description"].is_string());
            assert_eq!(tool["inputSchema"]["type"], json!("object"), "{tool}");
        }
        // Each of them can be called through the door by the name it is listed under.
        let mut module = Module::new();
        let help = call(&mut module, "help", json!({}));
        assert!(help["text"].is_string());
    }

    #[test]
    fn a_run_for_so_many_time_steps_takes_exactly_that_many() {
        let mut module = started();
        let model = call(&mut module, "query", json!({ "ask": { "query": "model" } }));
        let time_step = &model["answer"]["dynamics"]["dt"];
        assert_eq!(time_step["unit"], json!("fs"));
        let time_step = time_step["amount"].as_f64().unwrap();

        let step_now = |module: &mut Module| {
            let frame = call(module, "frame", json!({}));
            frame["at"]["step"].as_u64().unwrap()
        };
        let before = step_now(&mut module);
        call(
            &mut module,
            "run",
            json!({ "for": femtoseconds(time_step) }),
        );
        assert_eq!(step_now(&mut module), before + 1);
        call(
            &mut module,
            "run",
            json!({ "for": femtoseconds(3.0 * time_step) }),
        );
        assert_eq!(step_now(&mut module), before + 4);
        // Many single steps do not drift from the whole: fifty of them are fifty steps.
        for _ in 0..50 {
            call(
                &mut module,
                "run",
                json!({ "for": femtoseconds(time_step) }),
            );
        }
        assert_eq!(step_now(&mut module), before + 54);
    }

    #[test]
    fn the_orbitals_of_a_frame_are_computed_from_the_frame_alone() {
        let mut module = started();
        let frame = call(&mut module, "frame", json!({}));
        assert_eq!(frame["positions"]["unit"], json!("bohr"));

        // What a viewer does: the atoms that are present, and the frame's own calculator.
        let positions = frame["positions"]["amount"].as_array().unwrap();
        let read_position = |atom: &Value| -> [f64; 3] {
            let parts = atom.as_array().unwrap();
            [0, 1, 2].map(|axis| parts[axis].as_f64().unwrap())
        };
        let molecule = Molecule {
            atomic_numbers: frame["numbers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|number| number.as_u64().unwrap() as usize)
                .collect(),
            positions: positions.iter().map(read_position).collect(),
            charge: frame["charge"].as_i64().unwrap(),
            unpaired: Some(frame["unpaired"].as_u64().unwrap() as usize),
        };
        let calculator = frame["calculator"].to_string();
        let numbers = module
            .electronic_structure(&molecule, &calculator, false, &Also::default())
            .unwrap();
        let unpacked = unpack(&numbers);
        assert_eq!(unpacked.atom_count, 8);
        assert_eq!(unpacked.function_count, 14);

        // Looking does not change the run: a world that was looked at and one that was not
        // go the same way to the bit.
        let mut left_alone = started();
        for _ in 0..10 {
            module
                .electronic_structure(&molecule, &calculator, false, &Also::default())
                .unwrap();
            call(&mut module, "run", json!({ "for": femtoseconds(0.5) }));
            call(&mut left_alone, "run", json!({ "for": femtoseconds(0.5) }));
        }
        let looked_at = call(&mut module, "frame", json!({}));
        let not_looked_at = call(&mut left_alone, "frame", json!({}));
        assert_eq!(looked_at["at"], not_looked_at["at"]);
        assert_eq!(looked_at["positions"], not_looked_at["positions"]);
    }

    #[test]
    fn a_calculator_the_module_cannot_read_is_a_failure_and_not_a_crash() {
        let mut module = Module::new();
        let springs = json!({ "name": "springs", "settings": {} }).to_string();
        let failure = module
            .electronic_structure(&ammonia_and_borane(), &springs, false, &Also::default())
            .unwrap_err();
        assert!(
            failure.message.contains("GFN2-xTB and g-xTB only"),
            "{}",
            failure.message
        );
        assert!(failure.converged);
    }

    fn gfn2_xtb() -> String {
        json!({
            "name": "GFN2-xTB",
            "settings": {
                "scf_accuracy": 1,
                "electronic_temperature": { "unit": "K", "amount": 300 },
                "solvent": null
            }
        })
        .to_string()
    }

    #[test]
    fn a_relaxation_is_started_stepped_and_read() {
        let mut module = Module::new();
        assert!(module.relaxation_numbers().is_err());
        assert!(matches!(module.step_relaxation(), State::Failed(_)));

        let limits = RelaxationLimits {
            largest_force: 5e-5,
            max_steps: 600,
        };
        let molecule = ammonia_and_borane();
        let state = module.start_relaxation(&molecule, &gfn2_xtb(), limits);
        assert_eq!(state, State::Going);
        let at_start = module.relaxation_numbers().unwrap();
        assert_eq!(at_start[0], 0.0, "no step yet");
        assert_eq!(at_start[3], 8.0);
        assert_eq!(at_start.len(), 4 + 3 * 8);
        assert_eq!(at_start[4..7], molecule.positions[0]);

        let mut state = State::Going;
        let mut steps = 0;
        while state == State::Going {
            state = module.step_relaxation();
            steps += 1;
            // Where it is can be read between two steps.
            assert_eq!(module.relaxation_numbers().unwrap()[0], steps as f64);
        }
        assert_eq!(state, State::Converged);
        let at_end = module.relaxation_numbers().unwrap();
        assert_eq!(at_end[0], steps as f64);
        assert!(at_end[1] < at_start[1], "the energy went down");
        assert!(at_end[2] < limits.largest_force);

        module.stop_relaxation();
        assert!(module.relaxation_numbers().is_err());
    }

    #[test]
    fn a_molecule_is_relaxed_in_the_solvent_of_its_calculator() {
        let in_solvent = |solvent: Value| {
            json!({
                "name": "GFN2-xTB",
                "settings": {
                    "scf_accuracy": 1,
                    "electronic_temperature": { "unit": "K", "amount": 300 },
                    "solvent": solvent
                }
            })
            .to_string()
        };
        let limits = RelaxationLimits {
            largest_force: 5e-5,
            max_steps: 600,
        };
        let molecule = ammonia_and_borane();
        let mut module = Module::new();

        // Where it starts, the relaxation has the energy the picture of the molecule in
        // that solvent has: the two are computed alike.
        let mut energy_at_the_end = Vec::new();
        for solvent in [Value::Null, json!("hexane"), json!("water")] {
            let calculator = in_solvent(solvent.clone());
            let drawn = module
                .electronic_structure(&molecule, &calculator, true, &Also::default())
                .unwrap();
            let state = module.start_relaxation(&molecule, &calculator, limits);
            assert_eq!(state, State::Going, "{solvent}");
            let at_start = module.relaxation_numbers().unwrap()[1];
            assert!(
                (at_start - drawn[0]).abs() < 1e-8,
                "in {solvent}: {at_start} Eh relaxed, {} Eh drawn",
                drawn[0]
            );
            let mut state = State::Going;
            while state == State::Going {
                state = module.step_relaxation();
            }
            assert_eq!(state, State::Converged, "{solvent}");
            energy_at_the_end.push(module.relaxation_numbers().unwrap()[1]);
        }
        // The adduct of borane and ammonia has its charges apart: a polar solvent steadies
        // it more.
        let [in_vacuum, in_hexane, in_water] = energy_at_the_end[..] else {
            panic!("three solvents");
        };
        assert!(in_hexane < in_vacuum - 1e-3, "{in_vacuum} and {in_hexane}");
        assert!(in_water < in_hexane - 1e-3, "{in_hexane} and {in_water}");

        // A solvent that is none is a relaxation that has failed, with its reason.
        let state = module.start_relaxation(&molecule, &in_solvent(json!("brine")), limits);
        let State::Failed(message) = state else {
            panic!("it started");
        };
        assert!(message.starts_with("calculator.settings.solvent: one of"), "{message}");
    }

    #[test]
    fn a_relaxation_that_cannot_start_says_why() {
        let mut module = Module::new();
        let limits = RelaxationLimits {
            largest_force: 5e-5,
            max_steps: 600,
        };
        let springs = json!({ "name": "springs", "settings": {} }).to_string();
        let state = module.start_relaxation(&ammonia_and_borane(), &springs, limits);
        assert!(matches!(&state, State::Failed(message) if message.contains("GFN2-xTB and g-xTB only")));

        let mut impossible = ammonia_and_borane();
        impossible.unpaired = Some(1);
        let state = module.start_relaxation(&impossible, &gfn2_xtb(), limits);
        assert!(matches!(state, State::Failed(_)));
        // It is there to be read: the atoms where they were.
        let numbers = module.relaxation_numbers().unwrap();
        assert_eq!(numbers[4..7], impossible.positions[0]);
    }
}

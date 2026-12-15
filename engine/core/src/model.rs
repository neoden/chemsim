//! The model: how the world is computed. The quantum method, the integrator and its
//! thermostat, the wall, and the algorithm of the random streams.
//!
//! A model is read from JSON and checked once. A model that exists is one the engine can run.
//!
//! Names that can take only certain values (the method, the integrator, the kind of
//! thermostat, the random algorithm) are types with exactly those values, so that a name the
//! engine does not have cannot be read at all. Amounts are quantities, kept in the unit they
//! were written in, so that a model is saved exactly as it was given.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::quantity::{Duration, Length, Stiffness, Temperature};
use crate::vector::Vec3;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Model {
    pub engine: QuantumMethod,
    pub dynamics: Dynamics,
    pub wall: Option<Wall>,
    pub rng: RandomSource,
}

/// The quantum-chemical methods the engine has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Method {
    #[serde(rename = "GFN2-xTB")]
    Gfn2Xtb,
}

/// The solvents the engine has: none. A model says `"solvent": null`, which is vacuum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Solvent {}

/// The quantum-chemical method and how accurately it is solved.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct QuantumMethod {
    pub method: Method,
    /// A multiplier of the calculator's own thresholds: 1 is its default, smaller is tighter.
    pub scf_accuracy: f64,
    pub electronic_temperature: Temperature,
    pub solvent: Option<Solvent>,
}

/// The schemes of a time step the engine has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Integrator {
    #[serde(rename = "BAOAB")]
    Baoab,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Dynamics {
    pub integrator: Integrator,
    /// The time step.
    pub dt: Duration,
    pub thermostat: Option<Thermostat>,
}

impl Dynamics {
    /// The time step in femtoseconds.
    pub fn dt_fs(&self) -> f64 {
        self.dt.in_femtoseconds()
    }
}

/// The kinds of thermostat the engine has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThermostatKind {
    Langevin,
}

/// A Langevin thermostat: friction and random kicks that hold the temperature.
///
/// The kicks come from a stream of random numbers that begins from `seed`. How far the stream
/// has gone is not here: that changes with every step and belongs to the world, which keeps
/// it and saves it in its `state`. The model only says how the thermostat is set up.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Thermostat {
    #[serde(rename = "type")]
    pub kind: ThermostatKind,
    pub temperature: Temperature,
    /// How quickly the thermostat acts: the time over which a velocity is forgotten.
    pub tau: Duration,
    /// Take away the drift of the whole after the kicks, which do not conserve momentum.
    pub remove_drift: bool,
    /// What the stream of random kicks begins from.
    pub seed: u32,
}

impl Thermostat {
    pub fn temperature_kelvin(&self) -> f64 {
        self.temperature.in_kelvin()
    }

    pub fn tau_fs(&self) -> f64 {
        self.tau.in_femtoseconds()
    }
}

/// A soft spherical wall: beyond the radius a nucleus feels a spring towards the centre.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Wall {
    pub center: Length<Vec3>,
    pub radius: Length,
    /// How hard the wall pushes back for every unit of length squared beyond the radius.
    pub k: Stiffness,
}

impl Wall {
    pub fn center_bohr(&self) -> Vec3 {
        self.center.in_bohr()
    }

    pub fn radius_bohr(&self) -> f64 {
        self.radius.in_bohr()
    }

    /// The stiffness in hartree per bohr squared.
    pub fn stiffness_atomic(&self) -> f64 {
        self.k.in_atomic_units()
    }
}

/// The algorithms of random numbers the engine has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RandomAlgorithm {
    Mulberry32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RandomSource {
    pub algorithm: RandomAlgorithm,
}

impl Model {
    /// Reads and checks a model.
    pub fn from_json(value: &Value) -> Result<Model> {
        Model::read(value).map_err(|error| Error::scenario(format!("model: {}", error.message)))
    }

    fn read(value: &Value) -> Result<Model> {
        let fields = Fields::of(value, "", &["engine", "dynamics", "wall", "rng"])?;
        let wall = match fields.written("wall") {
            None | Some(Value::Null) => None,
            Some(written) => Some(Wall::from_json(written, "wall")?),
        };
        let model = Model {
            engine: fields.required_with("engine", QuantumMethod::from_json)?,
            dynamics: fields.required_with("dynamics", Dynamics::from_json)?,
            wall,
            rng: fields.required_with("rng", RandomSource::from_json)?,
        };
        model.check()?;
        Ok(model)
    }

    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).expect("a model is plain data")
    }

    /// Refuses amounts the engine cannot run with.
    pub fn check(&self) -> Result<()> {
        let refuse = |message: &str| Err(Error::scenario(message));

        if !is_positive(self.engine.scf_accuracy) {
            return refuse("engine.scf_accuracy must be a positive number");
        }
        if !is_not_negative(self.engine.electronic_temperature.in_kelvin()) {
            return refuse("engine.electronic_temperature must not be negative");
        }
        if !is_positive(self.dynamics.dt_fs()) {
            return refuse("dynamics.dt must be a positive time");
        }
        if let Some(thermostat) = &self.dynamics.thermostat {
            if !is_not_negative(thermostat.temperature_kelvin()) {
                return refuse("dynamics.thermostat.temperature must not be negative");
            }
            if !is_positive(thermostat.tau_fs()) {
                return refuse("dynamics.thermostat.tau must be a positive time");
            }
        }
        if let Some(wall) = &self.wall {
            let wall_is_sound = wall.center.amount.iter().all(|x| x.is_finite())
                && is_positive(wall.radius.amount)
                && is_positive(wall.k.amount);
            if !wall_is_sound {
                return refuse("wall must be null or have a center, a radius > 0 and k > 0");
            }
        }
        Ok(())
    }
}

impl QuantumMethod {
    fn from_json(value: &Value, path: &str) -> Result<QuantumMethod> {
        const FIELDS: [&str; 4] = [
            "method",
            "scf_accuracy",
            "electronic_temperature",
            "solvent",
        ];
        let fields = Fields::of(value, path, &FIELDS)?;
        Ok(QuantumMethod {
            method: fields.required("method")?,
            scf_accuracy: fields.required("scf_accuracy")?,
            electronic_temperature: fields.required("electronic_temperature")?,
            solvent: fields.or_default("solvent")?,
        })
    }
}

impl Dynamics {
    fn from_json(value: &Value, path: &str) -> Result<Dynamics> {
        let fields = Fields::of(value, path, &["integrator", "dt", "thermostat"])?;
        let thermostat = match fields.written("thermostat") {
            None | Some(Value::Null) => None,
            Some(written) => Some(Thermostat::from_json(
                written,
                &fields.name_of("thermostat"),
            )?),
        };
        Ok(Dynamics {
            integrator: fields.required("integrator")?,
            dt: fields.required("dt")?,
            thermostat,
        })
    }
}

impl Thermostat {
    fn from_json(value: &Value, path: &str) -> Result<Thermostat> {
        const FIELDS: [&str; 5] = ["type", "temperature", "tau", "remove_drift", "seed"];
        let fields = Fields::of(value, path, &FIELDS)?;
        Ok(Thermostat {
            kind: fields.required("type")?,
            temperature: fields.required("temperature")?,
            tau: fields.required("tau")?,
            remove_drift: fields.required("remove_drift")?,
            seed: fields.required("seed")?,
        })
    }
}

impl Wall {
    fn from_json(value: &Value, path: &str) -> Result<Wall> {
        let fields = Fields::of(value, path, &["center", "radius", "k"])?;
        Ok(Wall {
            center: fields.required("center")?,
            radius: fields.required("radius")?,
            k: fields.required("k")?,
        })
    }
}

impl RandomSource {
    fn from_json(value: &Value, path: &str) -> Result<RandomSource> {
        let fields = Fields::of(value, path, &["algorithm"])?;
        Ok(RandomSource {
            algorithm: fields.required("algorithm")?,
        })
    }
}

fn is_positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

fn is_not_negative(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    pub(crate) fn example_model_json() -> Value {
        json!({
            "engine": {
                "method": "GFN2-xTB",
                "scf_accuracy": 0.1,
                "electronic_temperature": { "unit": "K", "amount": 300 },
                "solvent": null
            },
            "dynamics": {
                "integrator": "BAOAB",
                "dt": { "unit": "fs", "amount": 0.5 },
                "thermostat": {
                    "type": "langevin",
                    "temperature": { "unit": "K", "amount": 300 },
                    "tau": { "unit": "fs", "amount": 100 },
                    "remove_drift": true,
                    "seed": 1
                }
            },
            "wall": null,
            "rng": { "algorithm": "mulberry32" }
        })
    }

    fn refusal(model: &Value) -> String {
        Model::from_json(model).unwrap_err().message
    }

    #[test]
    fn the_thermostat_is_written_with_its_seed() {
        let model = Model::from_json(&example_model_json()).unwrap();
        assert_eq!(model.dynamics.thermostat.as_ref().unwrap().seed, 1);
        let written = model.to_json();
        assert_eq!(written["dynamics"]["thermostat"]["seed"], json!(1));
    }

    #[test]
    fn a_checked_model_reads_back_the_same() {
        let model = Model::from_json(&example_model_json()).unwrap();
        let again = Model::from_json(&model.to_json()).unwrap();
        assert_eq!(model, again);
    }

    #[test]
    fn amounts_are_kept_in_the_unit_they_were_written_in() {
        let mut json = example_model_json();
        json["dynamics"]["dt"] = json!({ "unit": "ps", "amount": 0.0005 });
        json["wall"] = json!({
            "center": { "unit": "A", "amount": [0, 0, 0] },
            "radius": { "unit": "A", "amount": 3 },
            "k": { "unit": "kcal_mol_A2", "amount": 200 }
        });
        let model = Model::from_json(&json).unwrap();
        assert!((model.dynamics.dt_fs() - 0.5).abs() < 1e-15);
        assert!((model.wall.as_ref().unwrap().radius_bohr() - 5.6691783739).abs() < 1e-9);
        let written = model.to_json();
        assert_eq!(
            written["dynamics"]["dt"],
            json!({ "unit": "ps", "amount": 0.0005 })
        );
        assert_eq!(
            written["wall"]["radius"],
            json!({ "unit": "A", "amount": 3.0 })
        );
    }

    #[test]
    fn a_refusal_names_the_field_with_the_path_to_it() {
        let mut unknown = example_model_json();
        unknown["dynamics"]["time_step"] = json!(1.0);
        assert!(refusal(&unknown).starts_with("model: unknown field `dynamics.time_step`"));

        let mut bare_number = example_model_json();
        bare_number["dynamics"]["dt"] = json!(0.5);
        let message = refusal(&bare_number);
        assert!(
            message.starts_with("model: dynamics.dt: a time is written with its unit"),
            "{message}"
        );

        let mut wrong_unit = example_model_json();
        wrong_unit["dynamics"]["thermostat"]["tau"] = json!({ "unit": "K", "amount": 100 });
        assert_eq!(
            refusal(&wrong_unit),
            "model: dynamics.thermostat.tau: \"K\" is not a unit of time; use one of: fs, ps"
        );
    }

    #[test]
    fn a_thermostat_needs_a_seed_and_does_not_keep_how_far_its_stream_has_gone() {
        let mut with_state = example_model_json();
        with_state["dynamics"]["thermostat"]["rng_state"] = json!(5);
        let message = refusal(&with_state);
        assert!(
            message.contains("unknown field `dynamics.thermostat.rng_state`"),
            "{message}"
        );

        let mut without_seed = example_model_json();
        without_seed["dynamics"]["thermostat"]
            .as_object_mut()
            .unwrap()
            .remove("seed");
        let message = refusal(&without_seed);
        assert!(
            message.contains("missing field `dynamics.thermostat.seed`"),
            "{message}"
        );
    }

    #[test]
    fn names_the_engine_does_not_have_cannot_be_read() {
        let mut method = example_model_json();
        method["engine"]["method"] = json!("GFN1-xTB");
        assert!(
            refusal(&method).contains("engine.method"),
            "{}",
            refusal(&method)
        );
        assert!(refusal(&method).contains("GFN1-xTB"));

        let mut solvent = example_model_json();
        solvent["engine"]["solvent"] = json!("water");
        assert!(Model::from_json(&solvent).is_err());

        let mut integrator = example_model_json();
        integrator["dynamics"]["integrator"] = json!("Verlet");
        assert!(Model::from_json(&integrator).is_err());

        let mut algorithm = example_model_json();
        algorithm["rng"]["algorithm"] = json!("xorshift");
        assert!(Model::from_json(&algorithm).is_err());
    }

    #[test]
    fn amounts_out_of_range_are_refused_in_words() {
        let mut json = example_model_json();
        json["dynamics"]["dt"] = json!({ "unit": "fs", "amount": -1 });
        assert_eq!(refusal(&json), "model: dynamics.dt must be a positive time");
    }
}

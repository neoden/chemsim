//! The calculator of a frame, read for the electronic structure.
//!
//! A frame of the engine says what its world is computed with: `{ "name": "GFN2-xTB",
//! "settings": { ... } }`. The page hands that over as it is, and this reads it: the same
//! table of settings the engine reads a scenario by, and the same refusals.

use chemsim_engine::axtb_calculator::Gfn2Xtb;
use chemsim_engine::calculator::{CalculatorKind, Settings};
use chemsim_engine::fields::Fields;
use chemsim_engine::model::CalculatorChoice;
use chemsim_engine::quantity::Temperature;
use serde_json::Value;

/// How the electrons are solved: what the settings of `GFN2-xTB` say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElectronSettings {
    /// A multiplier of axtb's own thresholds: 1 is its default, smaller is tighter.
    pub scf_accuracy: f64,
    pub electronic_temperature_kelvin: f64,
}

/// Reads the calculator of a frame from its JSON text. A calculator this module cannot
/// compute the electronic structure with is refused by its name.
pub fn read_calculator(written: &str) -> Result<ElectronSettings, String> {
    let value: Value = match serde_json::from_str(written) {
        Ok(value) => value,
        Err(error) => return Err(format!("calculator: not JSON: {error}")),
    };
    let refused = |error: chemsim_engine::Error| error.message;

    let choice = Fields::of(&value, "calculator", CalculatorChoice::FIELDS).map_err(refused)?;
    let name: String = choice.required("name").map_err(refused)?;
    let settings: Settings = choice.required("settings").map_err(refused)?;

    let kind = Gfn2Xtb;
    if name != kind.name() {
        return Err(format!(
            "calculator.name: the electronic structure is computed with {} only, not \"{name}\"",
            kind.name()
        ));
    }
    let settings =
        Fields::of_map(&settings, "calculator.settings", kind.settings()).map_err(refused)?;
    // Making a calculator of the kind checks the settings as the engine does: an accuracy
    // that is not positive, a temperature below zero, a solvent.
    kind.make(&settings).map_err(refused)?;

    let scf_accuracy: f64 = settings.required("scf_accuracy").map_err(refused)?;
    let temperature: Temperature = settings
        .required("electronic_temperature")
        .map_err(refused)?;
    Ok(ElectronSettings {
        scf_accuracy,
        electronic_temperature_kelvin: temperature.in_kelvin(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn calculator(settings: Value) -> String {
        json!({ "name": "GFN2-xTB", "settings": settings }).to_string()
    }

    fn as_a_scenario_writes_it() -> Value {
        json!({
            "scf_accuracy": 0.1,
            "electronic_temperature": { "unit": "K", "amount": 300 },
            "solvent": null
        })
    }

    #[test]
    fn the_calculator_of_a_frame_is_read_as_the_engine_reads_it() {
        let read = read_calculator(&calculator(as_a_scenario_writes_it())).unwrap();
        assert_eq!(read.scf_accuracy, 0.1);
        assert_eq!(read.electronic_temperature_kelvin, 300.0);
    }

    #[test]
    fn a_calculator_it_does_not_know_is_refused_by_name() {
        let springs = json!({ "name": "springs", "settings": {} }).to_string();
        assert_eq!(
            read_calculator(&springs).unwrap_err(),
            "calculator.name: the electronic structure is computed with GFN2-xTB only, not \
             \"springs\""
        );
    }

    #[test]
    fn settings_the_engine_would_refuse_are_refused_the_same_way() {
        let mut misspelled = as_a_scenario_writes_it();
        misspelled["scf_accuracey"] = json!(1);
        let refused = read_calculator(&calculator(misspelled)).unwrap_err();
        assert!(
            refused.starts_with("unknown field `calculator.settings.scf_accuracey`"),
            "{refused}"
        );

        let mut negative = as_a_scenario_writes_it();
        negative["scf_accuracy"] = json!(-1);
        let refused = read_calculator(&calculator(negative)).unwrap_err();
        assert_eq!(
            refused,
            "calculator.settings.scf_accuracy must be a positive number"
        );

        let mut bare = as_a_scenario_writes_it();
        bare["electronic_temperature"] = json!(300);
        let refused = read_calculator(&calculator(bare)).unwrap_err();
        assert!(refused.contains("is written with its unit"), "{refused}");

        assert!(read_calculator("{")
            .unwrap_err()
            .starts_with("calculator: not JSON"));
    }
}

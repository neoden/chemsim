//! The calculator of a frame, read for the electronic structure and for relaxation.
//!
//! A frame of the engine says what its world is computed with: `{ "name": "GFN2-xTB",
//! "settings": { ... } }`, or the same with `g-xTB`. The page hands that over as it is, and
//! this reads it with the engine's own reader of those settings: the same table, the same
//! refusals, and the same settings in the end, the solvent among them. What is computed
//! here for a picture is computed as the run is, by the same method.

use axtb::Method;
use chemsim_engine::axtb_calculator::{self, AxtbSettings, Gfn2Xtb};
use chemsim_engine::axtb_electrons::TwoSpins;
use chemsim_engine::calculator::{CalculatorKind, Failure, Settings};
use chemsim_engine::electrons::Electrons;
use chemsim_engine::fields::Fields;
use chemsim_engine::gxtb_calculator::{self, GXtb, GxtbSettings};
use chemsim_engine::model::CalculatorChoice;
use serde_json::Value;

/// The calculator of a frame, read: which method of the library, with its settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FrameCalculator {
    Gfn2Xtb(AxtbSettings),
    GXtb(GxtbSettings),
}

impl FrameCalculator {
    /// The library's calculator of a molecule by this method with these settings: its
    /// atoms, where they are (in bohr), its charge and its unpaired electrons (`None`: the
    /// lowest their number allows). It is made by the engine's own function for the method,
    /// so that it is the calculator a run of the engine would compute with.
    pub fn method_of(
        &self,
        atomic_numbers: &[usize],
        positions: &[[f64; 3]],
        charge: i64,
        unpaired: Option<usize>,
    ) -> Result<Box<dyn Method>, axtb::Error> {
        match self {
            FrameCalculator::Gfn2Xtb(settings) => {
                let calculator =
                    settings.calculator_of(atomic_numbers, positions, charge, unpaired)?;
                Ok(Box::new(calculator))
            }
            FrameCalculator::GXtb(settings) => {
                let calculator =
                    settings.calculator_of(atomic_numbers, positions, charge, unpaired)?;
                Ok(Box::new(calculator))
            }
        }
    }

    /// What the two spins of a molecule with unpaired electrons have in common by this
    /// method: the same orbitals, or orbitals of their own.
    pub fn two_spins(&self) -> TwoSpins {
        match self {
            FrameCalculator::Gfn2Xtb(_) => axtb_calculator::TWO_SPINS,
            FrameCalculator::GXtb(_) => gxtb_calculator::TWO_SPINS,
        }
    }

    /// The electrons in full as the engine reads them from what this method found, with
    /// its orbitals and the overlap of its functions.
    pub fn electrons_of(
        &self,
        found: &axtb::SinglePoint,
        atomic_numbers: &[usize],
    ) -> Result<Electrons, Failure> {
        match self {
            FrameCalculator::Gfn2Xtb(_) => axtb_calculator::electrons_of(found, atomic_numbers),
            FrameCalculator::GXtb(_) => gxtb_calculator::electrons_of(found, atomic_numbers),
        }
    }
}

/// Reads the calculator of a frame from its JSON text. A calculator this module cannot
/// compute the electronic structure with is refused by its name.
pub fn read_calculator(written: &str) -> Result<FrameCalculator, String> {
    let value: Value = match serde_json::from_str(written) {
        Ok(value) => value,
        Err(error) => return Err(format!("calculator: not JSON: {error}")),
    };
    let refused = |error: chemsim_engine::Error| error.message;

    let choice = Fields::of(&value, "calculator", CalculatorChoice::FIELDS).map_err(refused)?;
    let name: String = choice.required("name").map_err(refused)?;
    let settings: Settings = choice.required("settings").map_err(refused)?;

    if name == Gfn2Xtb.name() {
        let settings = Fields::of_map(&settings, "calculator.settings", Gfn2Xtb.settings())
            .map_err(refused)?;
        let read = AxtbSettings::read(&settings).map_err(refused)?;
        return Ok(FrameCalculator::Gfn2Xtb(read));
    }
    if name == GXtb.name() {
        let settings =
            Fields::of_map(&settings, "calculator.settings", GXtb.settings()).map_err(refused)?;
        let read = GxtbSettings::read(&settings).map_err(refused)?;
        return Ok(FrameCalculator::GXtb(read));
    }
    Err(format!(
        "calculator.name: the electronic structure is computed with {} and {} only, not \"{name}\"",
        Gfn2Xtb.name(),
        GXtb.name()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn calculator(settings: Value) -> String {
        json!({ "name": "GFN2-xTB", "settings": settings }).to_string()
    }

    /// The settings of a calculator that was read as GFN2-xTB.
    fn gfn2(read: FrameCalculator) -> AxtbSettings {
        match read {
            FrameCalculator::Gfn2Xtb(settings) => settings,
            other => panic!("{other:?} is not GFN2-xTB"),
        }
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
        let read = gfn2(read_calculator(&calculator(as_a_scenario_writes_it())).unwrap());
        assert_eq!(read.accuracy, 0.1);
        assert_eq!(read.electronic_temperature_kelvin, 300.0);
        assert_eq!(read.solvent, None);

        let mut in_water = as_a_scenario_writes_it();
        in_water["solvent"] = json!("water");
        let read = gfn2(read_calculator(&calculator(in_water)).unwrap());
        assert_eq!(read.solvent.map(|solvent| solvent.name()), Some("water"));
    }

    #[test]
    fn a_frame_of_a_world_on_g_xtb_is_read_with_the_settings_of_that_method() {
        let written = json!({
            "name": "g-xTB",
            "settings": { "scf_accuracy": 0.1, "electronic_temperature": { "unit": "K", "amount": 0 } }
        });
        let read = read_calculator(&written.to_string()).unwrap();
        let FrameCalculator::GXtb(settings) = read else {
            panic!("{read:?} is not g-xTB");
        };
        assert_eq!(settings.accuracy, 0.1);
        assert_eq!(settings.electronic_temperature_kelvin, 0.0);

        // It has no solvent: a frame that gives it one is refused, as the engine refuses it.
        let mut with_a_solvent = written.clone();
        with_a_solvent["settings"]["solvent"] = json!("water");
        let refused = read_calculator(&with_a_solvent.to_string()).unwrap_err();
        assert!(
            refused.starts_with("unknown field `calculator.settings.solvent`"),
            "{refused}"
        );
    }

    #[test]
    fn a_calculator_it_does_not_know_is_refused_by_name() {
        let springs = json!({ "name": "springs", "settings": {} }).to_string();
        assert_eq!(
            read_calculator(&springs).unwrap_err(),
            "calculator.name: the electronic structure is computed with GFN2-xTB and g-xTB \
             only, not \"springs\""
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

        let mut in_brine = as_a_scenario_writes_it();
        in_brine["solvent"] = json!("brine");
        let refused = read_calculator(&calculator(in_brine)).unwrap_err();
        assert!(
            refused.starts_with("calculator.settings.solvent: one of acetone, "),
            "{refused}"
        );

        assert!(read_calculator("{")
            .unwrap_err()
            .starts_with("calculator: not JSON"));
    }
}

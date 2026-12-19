//! Quantities: every amount of something goes with its unit.
//!
//! A length, an energy, a time is written as `{ "unit": "A", "amount": 3.2 }`, wherever it is:
//! in what a scenario or an agent says, in what the engine answers, in a saved world. An
//! amount is never a bare number whose unit has to be known from somewhere else.
//!
//! Each kind of quantity has several units, and the engine converts between them. A unit of
//! the wrong kind (an energy where a length is wanted) is refused, with the units that would
//! do. The engine answers and saves in fixed units, so that what it writes it reads back to
//! the bit: an amount in the unit it is already in is not touched.
//!
//! | Quantity | Units |
//! |---|---|
//! | length | `A` (ångström), `bohr` |
//! | energy | `kcal_mol`, `kJ_mol`, `eV`, `Eh` (hartree) |
//! | time | `fs`, `ps` |
//! | temperature | `K` |
//! | angle | `deg`, `rad` |
//! | velocity | `A_fs`, `A_ps`, `au` (bohr per atomic unit of time) |
//! | force | `kcal_mol_A`, `Eh_bohr` |
//! | stiffness | `kcal_mol_A2`, `Eh_bohr2` |
//! | dipole moment | `D` (debye), `e_bohr` (the electron charge times bohr) |
//!
//! Counts are not quantities and stay plain numbers: a charge and a number of unpaired
//! electrons (counts of electrons), a seed, the number of a step.

use std::fmt::Debug;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{json, Value};

use crate::shape::{AmountShape, Described, Kind};
use crate::units::{ATOMIC_TIME_PER_FEMTOSECOND, BOHR_IN_ANGSTROM, KCAL_PER_MOL_IN_HARTREE};
use crate::vector::Vec3;

const KJ_PER_MOL_IN_HARTREE: f64 = 2625.4996394799;
const EV_IN_HARTREE: f64 = 27.211386245988;
/// One electron charge times one bohr, in debye.
const E_BOHR_IN_DEBYE: f64 = 2.541746473;

/// The units of one kind of quantity.
pub trait Unit: Copy + PartialEq + Debug + 'static {
    /// What is measured in these units, for messages: `"a length"`.
    const MEASURES: &'static str;
    /// Every unit of the kind, with the name it is written by.
    const ALL: &'static [(&'static str, Self)];

    /// How many of the engine's own unit of this kind one of this unit is.
    fn in_engine_units(self) -> Fraction;

    /// The name the unit is written by.
    fn name(self) -> &'static str {
        let found = Self::ALL.iter().find(|(_, unit)| *unit == self);
        found.map(|(name, _)| *name).expect("every unit is in ALL")
    }

    fn from_name(name: &str) -> Option<Self> {
        let found = Self::ALL.iter().find(|(known, _)| *known == name);
        found.map(|(_, unit)| *unit)
    }

    /// The names of all units of the kind: `A, bohr`.
    fn names() -> String {
        Self::name_list().join(", ")
    }

    /// The names of all units of the kind, as a list.
    fn name_list() -> Vec<&'static str> {
        Self::ALL.iter().map(|(name, _)| *name).collect()
    }
}

/// A factor kept as the two numbers it is defined by: `times / over`.
///
/// An ångström is one bohr over 0.529177210903. Kept so, a length in ångström becomes bohr by
/// dividing by that very number, which gives the nearest number there is. Multiplying by
/// 1/0.529..., a number rounded beforehand, could be off in the last digit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fraction {
    pub times: f64,
    pub over: f64,
}

impl Fraction {
    const ONE: Fraction = Fraction::times(1.0);

    const fn times(times: f64) -> Fraction {
        Fraction { times, over: 1.0 }
    }

    const fn one_over(over: f64) -> Fraction {
        Fraction { times: 1.0, over }
    }

    fn value(self) -> f64 {
        self.times / self.over
    }
}

/// Something that can be an amount: a number, a vector, a list of vectors.
pub trait Amount: Clone {
    /// The amount multiplied by one number and divided by another.
    fn scaled(&self, times: f64, over: f64) -> Self;
}

/// An amount that a host may write says which shape it has.
pub trait ShapedAmount {
    const SHAPE: AmountShape;
}

impl ShapedAmount for f64 {
    const SHAPE: AmountShape = AmountShape::Number;
}

impl ShapedAmount for Vec<f64> {
    const SHAPE: AmountShape = AmountShape::Numbers;
}

impl ShapedAmount for Vec3 {
    const SHAPE: AmountShape = AmountShape::Vector;
}

impl ShapedAmount for Vec<Vec3> {
    const SHAPE: AmountShape = AmountShape::Vectors;
}

impl<U: Unit, A: ShapedAmount> Described for Quantity<U, A> {
    const KIND: Kind = Kind::Quantity {
        measures: U::MEASURES,
        units: U::name_list,
        amount: A::SHAPE,
    };
}

impl Amount for f64 {
    fn scaled(&self, times: f64, over: f64) -> f64 {
        self * times / over
    }
}

impl Amount for Vec3 {
    fn scaled(&self, times: f64, over: f64) -> Vec3 {
        self.map(|component| component * times / over)
    }
}

impl Amount for Vec<f64> {
    fn scaled(&self, times: f64, over: f64) -> Vec<f64> {
        self.iter().map(|number| number * times / over).collect()
    }
}

impl Amount for Vec<Vec3> {
    fn scaled(&self, times: f64, over: f64) -> Vec<Vec3> {
        self.iter()
            .map(|vector| vector.scaled(times, over))
            .collect()
    }
}

/// An amount of something in a unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quantity<U, A = f64> {
    pub unit: U,
    pub amount: A,
}

impl<U: Unit, A: Amount> Quantity<U, A> {
    pub fn new(amount: A, unit: U) -> Quantity<U, A> {
        Quantity { unit, amount }
    }

    /// The amount in another unit. In the unit it is already in, it is given as it is.
    pub fn in_unit(&self, unit: U) -> A {
        if unit == self.unit {
            return self.amount.clone();
        }
        // (amount * from) / to, with each of the two factors a fraction.
        let from = self.unit.in_engine_units();
        let to = unit.in_engine_units();
        self.amount
            .scaled(from.times * to.over, from.over * to.times)
    }

    /// The amount in the unit of its kind the engine computes in (bohr for a length).
    pub fn in_engine_units(&self) -> A {
        let factor = self.unit.in_engine_units();
        self.amount.scaled(factor.times, factor.over)
    }

    /// The same quantity written in another unit.
    pub fn converted_to(&self, unit: U) -> Quantity<U, A> {
        Quantity::new(self.in_unit(unit), unit)
    }
}

impl<U: Unit, A: Serialize> Serialize for Quantity<U, A> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        json!({ "unit": self.unit.name(), "amount": self.amount }).serialize(serializer)
    }
}

impl<'de, U: Unit, A: DeserializeOwned> Deserialize<'de> for Quantity<U, A> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let written = Value::deserialize(deserializer)?;
        read_quantity(&written).map_err(serde::de::Error::custom)
    }
}

/// Reads `{ "unit": ..., "amount": ... }`, or says in words why it is not one.
fn read_quantity<U: Unit, A: DeserializeOwned>(written: &Value) -> Result<Quantity<U, A>, String> {
    let example_unit = U::ALL[0].0;
    let not_a_quantity = || {
        format!(
            "{} is written with its unit, {{ \"unit\": \"{example_unit}\", \"amount\": ... }}, \
             not as {written}",
            U::MEASURES
        )
    };
    let fields = written.as_object().ok_or_else(not_a_quantity)?;
    let (Some(unit), Some(amount)) = (fields.get("unit"), fields.get("amount")) else {
        return Err(not_a_quantity());
    };
    if fields.len() != 2 {
        return Err(not_a_quantity());
    }

    let unit_name = unit.as_str().ok_or_else(not_a_quantity)?;
    let unit = U::from_name(unit_name).ok_or_else(|| {
        format!(
            "\"{unit_name}\" is not a unit of {}; use one of: {}",
            U::MEASURES
                .trim_start_matches("a ")
                .trim_start_matches("an "),
            U::names()
        )
    })?;
    let amount = serde_json::from_value(amount.clone())
        .map_err(|error| format!("the amount of {}: {error}", U::MEASURES))?;
    Ok(Quantity { unit, amount })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LengthUnit {
    Angstrom,
    Bohr,
}

impl Unit for LengthUnit {
    const MEASURES: &'static str = "a length";
    const ALL: &'static [(&'static str, Self)] =
        &[("A", LengthUnit::Angstrom), ("bohr", LengthUnit::Bohr)];

    /// In bohr.
    fn in_engine_units(self) -> Fraction {
        match self {
            LengthUnit::Angstrom => Fraction::one_over(BOHR_IN_ANGSTROM),
            LengthUnit::Bohr => Fraction::ONE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnergyUnit {
    KcalPerMol,
    KjPerMol,
    ElectronVolt,
    Hartree,
}

impl Unit for EnergyUnit {
    const MEASURES: &'static str = "an energy";
    const ALL: &'static [(&'static str, Self)] = &[
        ("kcal_mol", EnergyUnit::KcalPerMol),
        ("kJ_mol", EnergyUnit::KjPerMol),
        ("eV", EnergyUnit::ElectronVolt),
        ("Eh", EnergyUnit::Hartree),
    ];

    /// In hartree.
    fn in_engine_units(self) -> Fraction {
        match self {
            EnergyUnit::KcalPerMol => Fraction::one_over(KCAL_PER_MOL_IN_HARTREE),
            EnergyUnit::KjPerMol => Fraction::one_over(KJ_PER_MOL_IN_HARTREE),
            EnergyUnit::ElectronVolt => Fraction::one_over(EV_IN_HARTREE),
            EnergyUnit::Hartree => Fraction::ONE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeUnit {
    Femtosecond,
    Picosecond,
}

impl Unit for TimeUnit {
    const MEASURES: &'static str = "a time";
    const ALL: &'static [(&'static str, Self)] =
        &[("fs", TimeUnit::Femtosecond), ("ps", TimeUnit::Picosecond)];

    /// In femtoseconds: the engine keeps its clock in them.
    fn in_engine_units(self) -> Fraction {
        match self {
            TimeUnit::Femtosecond => Fraction::ONE,
            TimeUnit::Picosecond => Fraction::times(1000.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemperatureUnit {
    Kelvin,
}

impl Unit for TemperatureUnit {
    const MEASURES: &'static str = "a temperature";
    const ALL: &'static [(&'static str, Self)] = &[("K", TemperatureUnit::Kelvin)];

    /// In kelvin.
    fn in_engine_units(self) -> Fraction {
        Fraction::ONE
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AngleUnit {
    Degree,
    Radian,
}

impl Unit for AngleUnit {
    const MEASURES: &'static str = "an angle";
    const ALL: &'static [(&'static str, Self)] =
        &[("deg", AngleUnit::Degree), ("rad", AngleUnit::Radian)];

    /// In radians.
    fn in_engine_units(self) -> Fraction {
        match self {
            AngleUnit::Degree => Fraction::times(std::f64::consts::PI / 180.0),
            AngleUnit::Radian => Fraction::ONE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VelocityUnit {
    AngstromPerFemtosecond,
    AngstromPerPicosecond,
    /// Bohr per atomic unit of time: what the engine computes in.
    Atomic,
}

impl Unit for VelocityUnit {
    const MEASURES: &'static str = "a velocity";
    const ALL: &'static [(&'static str, Self)] = &[
        ("A_fs", VelocityUnit::AngstromPerFemtosecond),
        ("A_ps", VelocityUnit::AngstromPerPicosecond),
        ("au", VelocityUnit::Atomic),
    ];

    /// In bohr per atomic unit of time.
    fn in_engine_units(self) -> Fraction {
        let angstrom_per_fs = BOHR_IN_ANGSTROM * ATOMIC_TIME_PER_FEMTOSECOND;
        match self {
            VelocityUnit::AngstromPerFemtosecond => Fraction::one_over(angstrom_per_fs),
            VelocityUnit::AngstromPerPicosecond => Fraction::one_over(angstrom_per_fs * 1000.0),
            VelocityUnit::Atomic => Fraction::ONE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForceUnit {
    KcalPerMolPerAngstrom,
    HartreePerBohr,
}

impl Unit for ForceUnit {
    const MEASURES: &'static str = "a force";
    const ALL: &'static [(&'static str, Self)] = &[
        ("kcal_mol_A", ForceUnit::KcalPerMolPerAngstrom),
        ("Eh_bohr", ForceUnit::HartreePerBohr),
    ];

    /// In hartree per bohr.
    fn in_engine_units(self) -> Fraction {
        match self {
            ForceUnit::KcalPerMolPerAngstrom => Fraction {
                times: BOHR_IN_ANGSTROM,
                over: KCAL_PER_MOL_IN_HARTREE,
            },
            ForceUnit::HartreePerBohr => Fraction::ONE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StiffnessUnit {
    KcalPerMolPerAngstrom2,
    HartreePerBohr2,
}

impl Unit for StiffnessUnit {
    const MEASURES: &'static str = "a stiffness";
    const ALL: &'static [(&'static str, Self)] = &[
        ("kcal_mol_A2", StiffnessUnit::KcalPerMolPerAngstrom2),
        ("Eh_bohr2", StiffnessUnit::HartreePerBohr2),
    ];

    /// In hartree per bohr squared.
    fn in_engine_units(self) -> Fraction {
        match self {
            StiffnessUnit::KcalPerMolPerAngstrom2 => Fraction {
                times: BOHR_IN_ANGSTROM * BOHR_IN_ANGSTROM,
                over: KCAL_PER_MOL_IN_HARTREE,
            },
            StiffnessUnit::HartreePerBohr2 => Fraction::ONE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DipoleUnit {
    Debye,
    ElectronBohr,
}

impl Unit for DipoleUnit {
    const MEASURES: &'static str = "a dipole moment";
    const ALL: &'static [(&'static str, Self)] =
        &[("D", DipoleUnit::Debye), ("e_bohr", DipoleUnit::ElectronBohr)];

    /// In electron charges times bohr.
    fn in_engine_units(self) -> Fraction {
        match self {
            DipoleUnit::Debye => Fraction::one_over(E_BOHR_IN_DEBYE),
            DipoleUnit::ElectronBohr => Fraction::ONE,
        }
    }
}

/// A length. With a vector for its amount it is a place or a shift; with a list of vectors,
/// the places of many atoms.
pub type Length<A = f64> = Quantity<LengthUnit, A>;
pub type Energy<A = f64> = Quantity<EnergyUnit, A>;
pub type Duration = Quantity<TimeUnit>;
pub type Temperature = Quantity<TemperatureUnit>;
pub type Angle = Quantity<AngleUnit>;
pub type Velocity<A = f64> = Quantity<VelocityUnit, A>;
pub type Force = Quantity<ForceUnit>;
pub type Stiffness = Quantity<StiffnessUnit>;
/// A dipole moment. With a vector for its amount it has a direction too.
pub type Dipole<A = f64> = Quantity<DipoleUnit, A>;

impl<A: Amount> Quantity<LengthUnit, A> {
    pub fn in_bohr(&self) -> A {
        self.in_unit(LengthUnit::Bohr)
    }

    pub fn in_angstrom(&self) -> A {
        self.in_unit(LengthUnit::Angstrom)
    }

    pub fn bohr(amount: A) -> Self {
        Quantity::new(amount, LengthUnit::Bohr)
    }

    pub fn angstrom(amount: A) -> Self {
        Quantity::new(amount, LengthUnit::Angstrom)
    }

    /// A length the engine has in bohr, written in ångström.
    pub fn bohr_as_angstrom(amount: A) -> Self {
        Quantity::bohr(amount).converted_to(LengthUnit::Angstrom)
    }
}

impl<A: Amount> Quantity<EnergyUnit, A> {
    pub fn in_hartree(&self) -> A {
        self.in_unit(EnergyUnit::Hartree)
    }

    pub fn hartree(amount: A) -> Self {
        Quantity::new(amount, EnergyUnit::Hartree)
    }
}

impl Energy {
    /// An energy the engine has in hartree, written in kcal/mol.
    pub fn hartree_as_kcal_per_mol(amount: f64) -> Energy {
        Energy::hartree(amount).converted_to(EnergyUnit::KcalPerMol)
    }

    /// An energy the engine has in hartree, written in electronvolts.
    pub fn hartree_as_electronvolts(amount: f64) -> Energy {
        Energy::hartree(amount).converted_to(EnergyUnit::ElectronVolt)
    }
}

impl<A: Amount> Quantity<DipoleUnit, A> {
    /// A dipole moment the engine has in electron charges times bohr, written in debye.
    pub fn atomic_as_debye(amount: A) -> Self {
        Quantity::new(amount, DipoleUnit::ElectronBohr).converted_to(DipoleUnit::Debye)
    }
}

impl Duration {
    pub fn in_femtoseconds(&self) -> f64 {
        self.in_unit(TimeUnit::Femtosecond)
    }

    pub fn femtoseconds(amount: f64) -> Duration {
        Quantity::new(amount, TimeUnit::Femtosecond)
    }
}

impl Temperature {
    pub fn in_kelvin(&self) -> f64 {
        self.in_unit(TemperatureUnit::Kelvin)
    }

    pub fn kelvin(amount: f64) -> Temperature {
        Quantity::new(amount, TemperatureUnit::Kelvin)
    }
}

impl Angle {
    pub fn in_radians(&self) -> f64 {
        self.in_unit(AngleUnit::Radian)
    }

    pub fn radians(amount: f64) -> Angle {
        Quantity::new(amount, AngleUnit::Radian)
    }

    /// An angle the engine has in radians, written in degrees.
    pub fn radians_as_degrees(amount: f64) -> Angle {
        Angle::radians(amount).converted_to(AngleUnit::Degree)
    }
}

impl<A: Amount> Quantity<VelocityUnit, A> {
    /// In bohr per atomic unit of time.
    pub fn in_atomic_units(&self) -> A {
        self.in_unit(VelocityUnit::Atomic)
    }

    pub fn atomic(amount: A) -> Self {
        Quantity::new(amount, VelocityUnit::Atomic)
    }
}

impl Force {
    /// A force the engine has in hartree per bohr, written in kcal/mol per ångström.
    pub fn atomic_as_kcal_per_mol_per_angstrom(amount: f64) -> Force {
        Quantity::new(amount, ForceUnit::HartreePerBohr)
            .converted_to(ForceUnit::KcalPerMolPerAngstrom)
    }
}

impl Stiffness {
    /// In hartree per bohr squared.
    pub fn in_atomic_units(&self) -> f64 {
        self.in_unit(StiffnessUnit::HartreePerBohr2)
    }
}

/// A quantity of any kind, as it is written, in the engine's own unit of its kind: what kind
/// it is and how much. For comparing two quantities whose kind is not known beforehand.
pub fn in_engine_units(written: &Value) -> Option<(&'static str, f64)> {
    let unit = written.get("unit")?.as_str()?;
    let amount = written.get("amount")?.as_f64()?;
    let of_kind =
        |kind: &'static str, factor: Option<f64>| factor.map(|factor| (kind, amount * factor));
    fn factor<U: Unit>(name: &str) -> Option<f64> {
        U::from_name(name).map(|unit| unit.in_engine_units().value())
    }
    None.or_else(|| of_kind(LengthUnit::MEASURES, factor::<LengthUnit>(unit)))
        .or_else(|| of_kind(EnergyUnit::MEASURES, factor::<EnergyUnit>(unit)))
        .or_else(|| of_kind(TimeUnit::MEASURES, factor::<TimeUnit>(unit)))
        .or_else(|| of_kind(TemperatureUnit::MEASURES, factor::<TemperatureUnit>(unit)))
        .or_else(|| of_kind(AngleUnit::MEASURES, factor::<AngleUnit>(unit)))
        .or_else(|| of_kind(VelocityUnit::MEASURES, factor::<VelocityUnit>(unit)))
        .or_else(|| of_kind(ForceUnit::MEASURES, factor::<ForceUnit>(unit)))
        .or_else(|| of_kind(StiffnessUnit::MEASURES, factor::<StiffnessUnit>(unit)))
        .or_else(|| of_kind(DipoleUnit::MEASURES, factor::<DipoleUnit>(unit)))
}

/// Quantities as they are written, for the tests: `fs(40)` is `{ "unit": "fs", "amount": 40 }`.
#[cfg(test)]
pub(crate) mod written {
    use serde::Serialize;
    use serde_json::{json, Value};

    pub(crate) fn fs(amount: impl Serialize) -> Value {
        json!({ "unit": "fs", "amount": amount })
    }

    pub(crate) fn kelvin(amount: impl Serialize) -> Value {
        json!({ "unit": "K", "amount": amount })
    }

    pub(crate) fn angstrom(amount: impl Serialize) -> Value {
        json!({ "unit": "A", "amount": amount })
    }

    pub(crate) fn kcal_mol(amount: impl Serialize) -> Value {
        json!({ "unit": "kcal_mol", "amount": amount })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read<U: Unit, A: DeserializeOwned>(written: Value) -> Result<Quantity<U, A>, String> {
        serde_json::from_value(written).map_err(|error| error.to_string())
    }

    #[test]
    fn a_conversion_divides_by_the_number_the_unit_is_defined_by() {
        // The nearest number to 1.1 / 0.529..., not 1.1 times a rounded 1 / 0.529...
        for angstrom in [1.1, 0.74, 3.2, 0.091718, 1.008452] {
            assert_eq!(
                Length::angstrom(angstrom).in_bohr(),
                angstrom / BOHR_IN_ANGSTROM
            );
            assert_eq!(
                Length::bohr(angstrom).in_angstrom(),
                angstrom * BOHR_IN_ANGSTROM
            );
        }
        let five = Quantity::new(5.0, EnergyUnit::KcalPerMol);
        assert_eq!(five.in_hartree(), 5.0 / KCAL_PER_MOL_IN_HARTREE);
    }

    #[test]
    fn a_quantity_is_its_unit_and_its_amount() {
        let distance: Length = read(json!({ "unit": "A", "amount": 3.2 })).unwrap();
        assert_eq!(distance, Length::angstrom(3.2));
        assert_eq!(
            serde_json::to_value(distance).unwrap(),
            json!({ "unit": "A", "amount": 3.2 })
        );
    }

    #[test]
    fn units_of_one_kind_are_converted() {
        let distance: Length = read(json!({ "unit": "A", "amount": 1.0 })).unwrap();
        assert!((distance.in_bohr() - 1.8897261246).abs() < 1e-9);
        let energy: Energy = read(json!({ "unit": "kcal_mol", "amount": 627.509474 })).unwrap();
        assert!((energy.in_hartree() - 1.0).abs() < 1e-12);
        let electron_volts: Energy =
            read(json!({ "unit": "eV", "amount": 27.211386245988 })).unwrap();
        assert!((electron_volts.in_hartree() - 1.0).abs() < 1e-12);
        let time: Duration = read(json!({ "unit": "ps", "amount": 0.5 })).unwrap();
        assert_eq!(time.in_femtoseconds(), 500.0);
        let angle: Angle = read(json!({ "unit": "deg", "amount": 180 })).unwrap();
        assert!((angle.in_radians() - std::f64::consts::PI).abs() < 1e-15);
    }

    #[test]
    fn an_amount_in_the_unit_it_is_in_is_not_touched() {
        let awkward = 0.1 + 0.2;
        assert_eq!(Length::bohr(awkward).in_bohr().to_bits(), awkward.to_bits());
        assert_eq!(
            Length::angstrom(awkward).in_angstrom().to_bits(),
            awkward.to_bits()
        );
    }

    #[test]
    fn an_amount_may_be_a_vector_or_a_list_of_them() {
        let place: Length<Vec3> = read(json!({ "unit": "bohr", "amount": [1, 2, 3] })).unwrap();
        assert_eq!(place.in_bohr(), [1.0, 2.0, 3.0]);
        let places: Length<Vec<Vec3>> =
            read(json!({ "unit": "A", "amount": [[0, 0, 0], [0.529177210903, 0, 0]] })).unwrap();
        assert!((places.in_bohr()[1][0] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn what_is_not_a_quantity_is_refused_in_words() {
        let bare: Result<Length, String> = read(json!(3.2));
        let message = bare.unwrap_err();
        assert!(
            message.contains("a length is written with its unit"),
            "{message}"
        );
        assert!(message.contains("\"unit\": \"A\""), "{message}");

        let wrong_kind: Result<Length, String> = read(json!({ "unit": "kcal_mol", "amount": 5 }));
        assert_eq!(
            wrong_kind.unwrap_err(),
            "\"kcal_mol\" is not a unit of length; use one of: A, bohr"
        );
        let wrong_amount: Result<Energy, String> = read(json!({ "unit": "eV", "amount": "five" }));
        assert!(wrong_amount
            .unwrap_err()
            .starts_with("the amount of an energy: "));
        let extra: Result<Energy, String> = read(json!({ "unit": "eV", "amount": 5, "about": 1 }));
        assert!(extra.is_err());
    }

    #[test]
    fn two_quantities_of_any_kind_can_be_brought_to_one_unit() {
        let (kind, bohr) =
            in_engine_units(&json!({ "unit": "A", "amount": 0.529177210903 })).unwrap();
        assert_eq!(kind, "a length");
        assert!((bohr - 1.0).abs() < 1e-12);
        let (kind, _) = in_engine_units(&json!({ "unit": "K", "amount": 300 })).unwrap();
        assert_eq!(kind, "a temperature");
        assert!(in_engine_units(&json!({ "unit": "furlong", "amount": 1 })).is_none());
        assert!(in_engine_units(&json!(5)).is_none());
    }
}

//! Units and the table of the elements.
//!
//! Inside the engine everything is in atomic units: lengths in bohr, energies in hartree,
//! velocities in atomic units of velocity. Time is the exception: it is kept in femtoseconds.
//! Whatever is read or written says its unit beside the amount (see [`crate::quantity`]), so
//! nothing here decides what unit a scenario is in.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// One bohr in ångström.
pub const BOHR_IN_ANGSTROM: f64 = 0.529177210903;

/// Atomic units of time in one femtosecond.
pub const ATOMIC_TIME_PER_FEMTOSECOND: f64 = 41.341373335;

/// Atomic units of time in one picosecond.
pub const ATOMIC_TIME_PER_PICOSECOND: f64 = ATOMIC_TIME_PER_FEMTOSECOND * 1000.0;

/// The Boltzmann constant in hartree per kelvin.
pub const BOLTZMANN: f64 = 3.166811563e-6;

/// Electron masses in one atomic mass unit.
pub const ELECTRON_MASSES_PER_AMU: f64 = 1822.888486209;

/// kcal/mol in one hartree.
pub const KCAL_PER_MOL_IN_HARTREE: f64 = 627.509474;

/// Converts a length in ångström to bohr.
pub fn angstrom_to_bohr(length: f64) -> f64 {
    length / BOHR_IN_ANGSTROM
}

/// Converts a length in bohr to ångström.
pub fn bohr_to_angstrom(length: f64) -> f64 {
    length * BOHR_IN_ANGSTROM
}

/// The elements GFN2-xTB has: the first 86, hydrogen to radon.
const SYMBOLS: [&str; 86] = [
    "H", "He", "Li", "Be", "B", "C", "N", "O", "F", "Ne", "Na", "Mg", "Al", "Si", "P", "S", "Cl",
    "Ar", "K", "Ca", "Sc", "Ti", "V", "Cr", "Mn", "Fe", "Co", "Ni", "Cu", "Zn", "Ga", "Ge", "As",
    "Se", "Br", "Kr", "Rb", "Sr", "Y", "Zr", "Nb", "Mo", "Tc", "Ru", "Rh", "Pd", "Ag", "Cd", "In",
    "Sn", "Sb", "Te", "I", "Xe", "Cs", "Ba", "La", "Ce", "Pr", "Nd", "Pm", "Sm", "Eu", "Gd", "Tb",
    "Dy", "Ho", "Er", "Tm", "Yb", "Lu", "Hf", "Ta", "W", "Re", "Os", "Ir", "Pt", "Au", "Hg", "Tl",
    "Pb", "Bi", "Po", "At", "Rn",
];

/// Atomic masses in atomic mass units.
const MASSES_AMU: [f64; 86] = [
    1.008, 4.0026, 6.94, 9.0122, 10.81, 12.011, 14.007, 15.999, 18.998, 20.180, 22.990, 24.305,
    26.982, 28.085, 30.974, 32.06, 35.45, 39.948, 39.098, 40.078, 44.956, 47.867, 50.942, 51.996,
    54.938, 55.845, 58.933, 58.693, 63.546, 65.38, 69.723, 72.630, 74.922, 78.971, 79.904, 83.798,
    85.468, 87.62, 88.906, 91.224, 92.906, 95.95, 98.0, 101.07, 102.91, 106.42, 107.87, 112.41,
    114.82, 118.71, 121.76, 127.60, 126.90, 131.29, 132.91, 137.33, 138.91, 140.12, 140.91, 144.24,
    145.0, 150.36, 151.96, 157.25, 158.93, 162.50, 164.93, 167.26, 168.93, 173.05, 174.97, 178.49,
    180.95, 183.84, 186.21, 190.23, 192.22, 195.08, 196.97, 200.59, 204.38, 207.2, 208.98, 209.0,
    210.0, 222.0,
];

/// Valence electrons of each element in GFN2-xTB. The d metals count their d electrons; zinc,
/// cadmium and mercury do not; every lanthanide has three.
const VALENCE_ELECTRONS: [i64; 86] = [
    1, 2, 1, 2, 3, 4, 5, 6, 7, 8, 1, 2, 3, 4, 5, 6, 7, 8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 2, 3,
    4, 5, 6, 7, 8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 2, 3, 4, 5, 6, 7, 8, 1, 2, 3, 3, 3, 3, 3, 3,
    3, 3, 3, 3, 3, 3, 3, 3, 3, 4, 5, 6, 7, 8, 9, 10, 11, 2, 3, 4, 5, 6, 7, 8,
];

/// Covalent radii in ångström (Cordero et al., 2008).
const COVALENT_RADII_ANGSTROM: [f64; 86] = [
    0.31, 0.28, 1.28, 0.96, 0.84, 0.76, 0.71, 0.66, 0.57, 0.58, 1.66, 1.41, 1.21, 1.11, 1.07, 1.05,
    1.02, 1.06, 2.03, 1.76, 1.70, 1.60, 1.53, 1.39, 1.39, 1.32, 1.26, 1.24, 1.32, 1.22, 1.22, 1.20,
    1.19, 1.20, 1.20, 1.16, 2.20, 1.95, 1.90, 1.75, 1.64, 1.54, 1.47, 1.46, 1.42, 1.39, 1.45, 1.44,
    1.42, 1.39, 1.39, 1.38, 1.39, 1.40, 2.44, 2.15, 2.07, 2.04, 2.03, 2.01, 1.99, 1.98, 1.98, 1.96,
    1.94, 1.92, 1.92, 1.89, 1.90, 1.87, 1.87, 1.75, 1.70, 1.62, 1.51, 1.44, 1.41, 1.36, 1.36, 1.32,
    1.45, 1.46, 1.48, 1.40, 1.50, 1.50,
];

/// Van der Waals radii in ångström (Bondi; Alvarez for the rest), by element symbol. Elements
/// that are not listed take [`DEFAULT_VAN_DER_WAALS_RADIUS_ANGSTROM`].
const VAN_DER_WAALS_RADII_ANGSTROM: [(&str, f64); 21] = [
    ("H", 1.2),
    ("He", 1.4),
    ("Li", 1.82),
    ("Be", 1.53),
    ("B", 1.92),
    ("C", 1.7),
    ("N", 1.55),
    ("O", 1.52),
    ("F", 1.47),
    ("Ne", 1.54),
    ("Na", 2.27),
    ("Mg", 1.73),
    ("Al", 1.84),
    ("Si", 2.1),
    ("P", 1.8),
    ("S", 1.8),
    ("Cl", 1.75),
    ("Ar", 1.88),
    ("K", 2.75),
    ("Br", 1.85),
    ("I", 1.98),
];

const DEFAULT_VAN_DER_WAALS_RADIUS_ANGSTROM: f64 = 2.0;

/// A chemical element, kept as its atomic number.
///
/// In JSON an element is its symbol (`"N"`). Reading an unknown symbol is an error, so an
/// `Element` that exists is always one the engine can compute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Element {
    atomic_number: usize,
}

impl Element {
    /// The element with this symbol, if the engine has it.
    pub fn from_symbol(symbol: &str) -> Option<Element> {
        let index = SYMBOLS.iter().position(|known| *known == symbol)?;
        Some(Element {
            atomic_number: index + 1,
        })
    }

    pub fn atomic_number(self) -> usize {
        self.atomic_number
    }

    pub fn symbol(self) -> &'static str {
        SYMBOLS[self.table_index()]
    }

    /// The mass in atomic units (electron masses).
    pub fn mass(self) -> f64 {
        MASSES_AMU[self.table_index()] * ELECTRON_MASSES_PER_AMU
    }

    /// The electrons of this element that the calculator treats explicitly.
    pub fn valence_electrons(self) -> i64 {
        VALENCE_ELECTRONS[self.table_index()]
    }

    pub fn covalent_radius_angstrom(self) -> f64 {
        COVALENT_RADII_ANGSTROM[self.table_index()]
    }

    pub fn van_der_waals_radius_angstrom(self) -> f64 {
        let symbol = self.symbol();
        VAN_DER_WAALS_RADII_ANGSTROM
            .iter()
            .find(|(known, _)| *known == symbol)
            .map(|(_, radius)| *radius)
            .unwrap_or(DEFAULT_VAN_DER_WAALS_RADIUS_ANGSTROM)
    }

    fn table_index(self) -> usize {
        self.atomic_number - 1
    }
}

impl Serialize for Element {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.symbol())
    }
}

impl crate::shape::Described for Element {
    const KIND: crate::shape::Kind = crate::shape::Kind::Element;
}

impl<'de> Deserialize<'de> for Element {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Element, D::Error> {
        let symbol = String::deserialize(deserializer)?;
        Element::from_symbol(&symbol)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown element {symbol:?}")))
    }
}

/// The electrons the calculator sees: the valence electrons of the atoms minus the charge.
pub fn electron_count(elements: &[Element], charge: i64) -> i64 {
    let valence: i64 = elements
        .iter()
        .map(|element| element.valence_electrons())
        .sum();
    valence - charge
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_are_found_by_symbol() {
        let nitrogen = Element::from_symbol("N").unwrap();
        assert_eq!(nitrogen.atomic_number(), 7);
        assert_eq!(nitrogen.symbol(), "N");
        assert_eq!(nitrogen.valence_electrons(), 5);
        assert!(Element::from_symbol("Xx").is_none());
    }

    #[test]
    fn an_element_is_its_symbol_in_json() {
        let boron: Element = serde_json::from_str("\"B\"").unwrap();
        assert_eq!(boron.atomic_number(), 5);
        assert_eq!(serde_json::to_string(&boron).unwrap(), "\"B\"");
        assert!(serde_json::from_str::<Element>("\"Qq\"").is_err());
    }

    #[test]
    fn electrons_are_valence_minus_charge() {
        let ammonium = [
            Element::from_symbol("N").unwrap(),
            Element::from_symbol("H").unwrap(),
            Element::from_symbol("H").unwrap(),
            Element::from_symbol("H").unwrap(),
            Element::from_symbol("H").unwrap(),
        ];
        assert_eq!(electron_count(&ammonium, 1), 8);
    }

    #[test]
    fn radii_fall_back_where_the_table_has_none() {
        let iron = Element::from_symbol("Fe").unwrap();
        assert_eq!(iron.van_der_waals_radius_angstrom(), 2.0);
        let hydrogen = Element::from_symbol("H").unwrap();
        assert_eq!(hydrogen.van_der_waals_radius_angstrom(), 1.2);
    }
}

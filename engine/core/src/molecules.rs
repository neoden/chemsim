//! The named molecules of a scenario.
//!
//! A scenario may keep its molecules in a section of their own, `molecules`, and have its
//! `add` actions refer to them by name instead of repeating the geometry. A name is a
//! shorthand of the text, like a parameter: it is replaced by the molecule itself when the
//! scenario is read. The world and the actions never see a name.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::action::Molecule;
use crate::error::{Error, Result};

/// The `molecules` section of a scenario: each molecule under its name.
pub type NamedMolecules = BTreeMap<String, Molecule>;

/// A copy of `written` in which every `add` that names a molecule has the molecule itself.
///
/// `written` may be one action, a list of them, or anything that holds actions, such as the
/// program of a scenario.
pub fn put_in_named_molecules(written: &Value, molecules: &NamedMolecules) -> Result<Value> {
    match written {
        Value::Array(items) => {
            let replaced: Result<Vec<Value>> = items
                .iter()
                .map(|item| put_in_named_molecules(item, molecules))
                .collect();
            Ok(Value::Array(replaced?))
        }
        Value::Object(fields) => {
            let mut replaced = Map::new();
            for (key, value) in fields {
                replaced.insert(key.clone(), put_in_named_molecules(value, molecules)?);
            }
            if let Some(name) = name_of_molecule_to_add(fields) {
                let molecule = molecules.get(name).ok_or_else(|| {
                    let known: Vec<&str> = molecules.keys().map(String::as_str).collect();
                    let listed = if known.is_empty() {
                        "it names none".to_string()
                    } else {
                        format!("it has: {}", known.join(", "))
                    };
                    Error::action(format!(
                        "add: no molecule \"{name}\" in the scenario; {listed}. A molecule can \
                         also be given outright, with its elements and positions"
                    ))
                })?;
                // The molecule keeps the name it was asked for by, unless it has one of its own:
                // the fragment it is added as is called that by default.
                let mut molecule = molecule.clone();
                molecule.name.get_or_insert_with(|| name.to_string());
                let molecule = serde_json::to_value(molecule).expect("a molecule is plain data");
                replaced.insert("molecule".into(), molecule);
            }
            Ok(Value::Object(replaced))
        }
        other => Ok(other.clone()),
    }
}

/// The name an `add` action gives instead of a molecule, if these are the fields of one.
fn name_of_molecule_to_add(fields: &Map<String, Value>) -> Option<&str> {
    let is_add = fields.get("op").and_then(Value::as_str) == Some("add");
    if !is_add {
        return None;
    }
    fields.get("molecule").and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quantity::written::{angstrom, fs};
    use serde_json::json;

    fn hydrogen() -> Value {
        json!({
            "charge": 0,
            "elements": ["H", "H"],
            "positions": angstrom([[0.0, 0.0, 0.0], [0.74, 0.0, 0.0]])
        })
    }

    /// The molecule as it is put in: with the name it was asked for by.
    fn named_hydrogen() -> Value {
        let mut molecule = hydrogen();
        molecule["name"] = json!("h2");
        molecule
    }

    fn molecules() -> NamedMolecules {
        serde_json::from_value(json!({ "h2": hydrogen() })).unwrap()
    }

    #[test]
    fn a_name_is_replaced_by_the_molecule() {
        let written = json!({ "op": "add", "molecule": "h2", "as": "left" });
        let replaced = put_in_named_molecules(&written, &molecules()).unwrap();
        assert_eq!(replaced["molecule"], named_hydrogen());
        assert_eq!(replaced["as"], json!("left"));
    }

    #[test]
    fn names_are_replaced_inside_a_program() {
        let program = json!({
            "steps": [{
                "at": fs(10),
                "do": [{ "op": "mark", "name": "h2" }, { "op": "add", "molecule": "h2" }]
            }]
        });
        let replaced = put_in_named_molecules(&program, &molecules()).unwrap();
        let actions = &replaced["steps"][0]["do"];
        assert_eq!(
            actions[0],
            json!({ "op": "mark", "name": "h2" }),
            "only add is touched"
        );
        assert_eq!(actions[1]["molecule"], named_hydrogen());
    }

    #[test]
    fn a_molecule_given_in_full_stays_as_it_is() {
        let written = json!({ "op": "add", "molecule": hydrogen() });
        assert_eq!(
            put_in_named_molecules(&written, &molecules()).unwrap(),
            written
        );
    }

    #[test]
    fn an_unknown_name_is_refused() {
        let written = json!({ "op": "add", "molecule": "water" });
        let error = put_in_named_molecules(&written, &molecules()).unwrap_err();
        assert_eq!(
            error.message,
            "add: no molecule \"water\" in the scenario; it has: h2. A molecule can also be given \
             outright, with its elements and positions"
        );
    }
}

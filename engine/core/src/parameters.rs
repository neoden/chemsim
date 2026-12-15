//! Parameters of a scenario: named numbers with their limits.
//!
//! A scenario declares its parameters with their values and ranges, and with their units where
//! they are quantities: `"gap": { "value": 3.2, "unit": "A", "range": [2.6, 4] }`. Anywhere in
//! its model, setup and program a value may be written as `{ "$param": "name" }` (see
//! [`substitute`]). A run is started with
//! values for some parameters (the rest keep their own), and every reference is replaced by
//! its value before anything else is read.

use std::collections::BTreeMap;

use serde_json::{Map, Number, Value};

use crate::error::{Error, Result};
use crate::quantity;

/// The values of the parameters a run is made with.
pub type ParameterValues = BTreeMap<String, f64>;

const REFERENCE_KEY: &str = "$param";
const LARGEST_SEED: f64 = 4_294_967_295.0;

/// The values to run with: the scenario's own, overridden by `given`, checked against the
/// limits the scenario declares.
pub fn parameter_values(
    declared: Option<&Value>,
    given: &ParameterValues,
) -> Result<ParameterValues> {
    let empty = Map::new();
    let declared = match declared {
        None => &empty,
        Some(Value::Object(map)) => map,
        Some(_) => return Err(Error::scenario("parameters must be an object")),
    };

    for name in given.keys() {
        if !declared.contains_key(name) {
            let known: Vec<&str> = declared.keys().map(String::as_str).collect();
            let listed = if known.is_empty() {
                "none".to_string()
            } else {
                known.join(", ")
            };
            return Err(Error::scenario(format!(
                "no parameter \"{name}\"; the scenario has: {listed}"
            )));
        }
    }

    let mut values = ParameterValues::new();
    for (name, declaration) in declared {
        let value = match given.get(name) {
            Some(value) => *value,
            None => declared_value(name, declaration)?,
        };
        if !value.is_finite() {
            return Err(Error::scenario(format!(
                "parameter \"{name}\" is {value}, not a number"
            )));
        }
        check_limits(name, declaration, value)?;
        values.insert(name.clone(), value);
    }
    Ok(values)
}

fn declared_value(name: &str, declaration: &Value) -> Result<f64> {
    declaration
        .get("value")
        .and_then(Value::as_f64)
        .ok_or_else(|| Error::scenario(format!("parameter \"{name}\" has no number as its value")))
}

fn check_limits(name: &str, declaration: &Value, value: f64) -> Result<()> {
    let is_seed = declaration.get("kind").and_then(Value::as_str) == Some("seed");
    if is_seed {
        let is_whole = value.fract() == 0.0;
        if !is_whole || value < 0.0 || value > LARGEST_SEED {
            return Err(Error::scenario(format!(
                "parameter \"{name}\" is a seed: a whole number from 0 to 2^32 - 1, not {value}"
            )));
        }
        return Ok(());
    }

    let Some(range) = declaration.get("range") else {
        return Ok(());
    };
    let limits = range
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_f64).collect::<Vec<f64>>());
    let Some(&[low, high]) = limits.as_deref() else {
        return Err(Error::scenario(format!(
            "parameter \"{name}\": range is two numbers, [low, high]"
        )));
    };
    if value < low || value > high {
        return Err(Error::scenario(format!(
            "parameter \"{name}\" = {value} is outside its range [{low}, {high}]"
        )));
    }
    Ok(())
}

/// The unit a parameter is declared with, if it is a quantity.
fn declared_unit<'a>(name: &str, declared: Option<&'a Value>) -> Result<Option<&'a str>> {
    let Some(unit) = declared.and_then(|declared| declared.get(name)?.get("unit")) else {
        return Ok(None);
    };
    let known = unit.as_str().filter(|unit| {
        let one_of_it = serde_json::json!({ "unit": unit, "amount": 1 });
        quantity::in_engine_units(&one_of_it).is_some()
    });
    match known {
        Some(unit) => Ok(Some(unit)),
        None => Err(Error::scenario(format!(
            "parameter \"{name}\": {unit} is not a unit the engine knows"
        ))),
    }
}

/// A copy of `value` with every `{ "$param": name }` replaced by that parameter.
///
/// A parameter declared with a unit is a quantity, and a reference to it becomes the whole
/// quantity: `"distance": { "$param": "gap" }` reads `"distance": { "unit": "A", "amount": 3 }`.
/// Inside the amount of a quantity that is written out, where only a number fits, it becomes
/// the number, and the unit written there must be the parameter's:
/// `{ "unit": "A", "amount": [0, { "$param": "gap" }, 0] }`.
///
/// A parameter without a unit is a plain number (a seed, a charge) and cannot be an amount.
pub fn substitute(
    value: &Value,
    values: &ParameterValues,
    declared: Option<&Value>,
) -> Result<Value> {
    substitute_within(value, values, declared, None)
}

/// `amount_in` is the unit of the quantity whose amount `value` is part of, if it is.
fn substitute_within(
    value: &Value,
    values: &ParameterValues,
    declared: Option<&Value>,
    amount_in: Option<&str>,
) -> Result<Value> {
    match value {
        Value::Array(items) => {
            let mut replaced = Vec::new();
            for item in items {
                replaced.push(substitute_within(item, values, declared, amount_in)?);
            }
            Ok(Value::Array(replaced))
        }
        Value::Object(map) => {
            if let Some(reference) = map.get(REFERENCE_KEY) {
                return resolve_reference(map, reference, values, declared, amount_in);
            }
            let unit_of_this = map.get("unit").and_then(Value::as_str);
            let mut replaced = Map::new();
            for (key, item) in map {
                let amount_in = if key == "amount" { unit_of_this } else { None };
                let item = substitute_within(item, values, declared, amount_in)?;
                replaced.insert(key.clone(), item);
            }
            Ok(Value::Object(replaced))
        }
        other => Ok(other.clone()),
    }
}

fn resolve_reference(
    map: &Map<String, Value>,
    reference: &Value,
    values: &ParameterValues,
    declared: Option<&Value>,
    amount_in: Option<&str>,
) -> Result<Value> {
    if map.len() != 1 {
        return Err(Error::scenario(format!(
            "a parameter reference has nothing but \"$param\": {}",
            Value::Object(map.clone())
        )));
    }
    let name = reference
        .as_str()
        .ok_or_else(|| Error::scenario("\"$param\" takes the name of a parameter"))?;
    let value = values
        .get(name)
        .ok_or_else(|| Error::scenario(format!("no parameter \"{name}\"")))?;
    let number = number_to_json(*value);

    match (declared_unit(name, declared)?, amount_in) {
        (None, None) => Ok(number),
        (Some(unit), None) => Ok(serde_json::json!({ "unit": unit, "amount": number })),
        (Some(unit), Some(written)) if unit == written => Ok(number),
        (Some(unit), Some(written)) => Err(Error::scenario(format!(
            "parameter \"{name}\" is in {unit} and is used in an amount written in {written}"
        ))),
        (None, Some(written)) => Err(Error::scenario(format!(
            "parameter \"{name}\" has no unit and is used in an amount written in {written}; \
             declare it with \"unit\": \"{written}\""
        ))),
    }
}

/// A number as JSON. Whole numbers are written as integers, so that a seed or a charge taken
/// from a parameter reads as the whole number it is.
pub fn number_to_json(value: f64) -> Value {
    const LARGEST_EXACT_INTEGER: f64 = 9_007_199_254_740_992.0;
    let is_whole = value.fract() == 0.0 && value.abs() < LARGEST_EXACT_INTEGER;
    if is_whole {
        return Value::Number(Number::from(value as i64));
    }
    Number::from_f64(value)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn declared() -> Value {
        json!({
            "distance": { "value": 3.2, "unit": "A", "range": [2.6, 4] },
            "seed_noise": { "value": 1, "kind": "seed" }
        })
    }

    fn given(pairs: &[(&str, f64)]) -> ParameterValues {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), *value))
            .collect()
    }

    #[test]
    fn parameters_keep_their_own_values_unless_given() {
        let values = parameter_values(Some(&declared()), &given(&[("distance", 2.8)])).unwrap();
        assert_eq!(values["distance"], 2.8);
        assert_eq!(values["seed_noise"], 1.0);
    }

    #[test]
    fn a_value_outside_the_range_is_refused() {
        let error = parameter_values(Some(&declared()), &given(&[("distance", 5.0)])).unwrap_err();
        assert!(
            error.message.contains("outside its range"),
            "{}",
            error.message
        );
    }

    #[test]
    fn a_seed_is_a_whole_number() {
        let error =
            parameter_values(Some(&declared()), &given(&[("seed_noise", 1.5)])).unwrap_err();
        assert!(error.message.contains("seed"), "{}", error.message);
    }

    #[test]
    fn an_unknown_parameter_is_refused() {
        let error = parameter_values(Some(&declared()), &given(&[("nope", 1.0)])).unwrap_err();
        assert!(
            error.message.contains("no parameter \"nope\""),
            "{}",
            error.message
        );
    }

    #[test]
    fn a_parameter_with_a_unit_is_a_quantity() {
        let declared = json!({
            "T": { "value": 300, "unit": "K" },
            "gap": { "value": 3.2, "unit": "A" },
            "seed": { "value": 7, "kind": "seed" }
        });
        let values = given(&[("T", 300.0), ("gap", 3.2), ("seed", 7.0)]);
        let document = json!({
            "thermostat": { "temperature": { "$param": "T" } },
            "list": [{ "distance": { "$param": "gap" }, "seed": { "$param": "seed" } }],
            "center": { "unit": "A", "amount": [0, { "$param": "gap" }, 0] }
        });
        let replaced = substitute(&document, &values, Some(&declared)).unwrap();
        assert_eq!(
            replaced,
            json!({
                "thermostat": { "temperature": { "unit": "K", "amount": 300 } },
                "list": [{ "distance": { "unit": "A", "amount": 3.2 }, "seed": 7 }],
                "center": { "unit": "A", "amount": [0, 3.2, 0] }
            })
        );
    }

    #[test]
    fn a_parameter_used_in_an_amount_must_be_in_its_unit() {
        let declared = json!({
            "gap": { "value": 3.2, "unit": "A" },
            "bare": { "value": 2 },
            "odd": { "value": 2, "unit": "furlong" }
        });
        let values = given(&[("gap", 3.2), ("bare", 2.0), ("odd", 2.0)]);
        let refusal = |document: Value| {
            substitute(&document, &values, Some(&declared))
                .unwrap_err()
                .message
        };
        let other_unit = refusal(json!({ "unit": "bohr", "amount": [0, { "$param": "gap" }, 0] }));
        assert_eq!(
            other_unit,
            "parameter \"gap\" is in A and is used in an amount written in bohr"
        );
        let no_unit = refusal(json!({ "unit": "A", "amount": { "$param": "bare" } }));
        assert!(no_unit.contains("has no unit"), "{no_unit}");
        let unknown = refusal(json!({ "x": { "$param": "odd" } }));
        assert!(unknown.contains("\"furlong\" is not a unit"), "{unknown}");
    }

    #[test]
    fn a_reference_to_nothing_is_refused() {
        let error = substitute(&json!({ "$param": "missing" }), &given(&[]), None).unwrap_err();
        assert!(error.message.contains("no parameter \"missing\""));
    }
}

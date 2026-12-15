//! Reading the fields of an object one at a time, so that whatever is wrong can be named.
//!
//! What a person or an agent writes is read through this: an action, a model, a patch. A
//! refusal says which field it is about, with the path to it:
//!
//! ```text
//! push: energy: "kcal" is not a unit of energy; use one of: kcal_mol, kJ_mol, eV, Eh
//! set: dynamics.dt: a time is written with its unit, { "unit": "fs", "amount": ... }, not as 0.5
//! place: unknown field `distance_A`; it may have: what, anchor, at, may_bond
//! ```

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::error::{Error, Result};

/// The fields of one object that is being read.
pub struct Fields<'a> {
    fields: &'a Map<String, Value>,
    /// Where the object is in what is being read: `""` for the whole, `"dynamics"` and so on.
    path: String,
}

/// The name of a field with the path to it: `dynamics.dt`.
pub fn field_name(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

impl<'a> Fields<'a> {
    /// The fields of an object, of which only `known` may be there.
    pub fn of(value: &'a Value, path: &str, known: &[&str]) -> Result<Fields<'a>> {
        let Value::Object(fields) = value else {
            let what = if path.is_empty() { "this" } else { path };
            return Err(Error::action(format!("{what} is an object, not {value}")));
        };
        Fields::of_map(fields, path, known)
    }

    /// As [`Fields::of`], for an object that is already taken apart.
    pub fn of_map(
        fields: &'a Map<String, Value>,
        path: &str,
        known: &[&str],
    ) -> Result<Fields<'a>> {
        if let Some(unknown) = fields.keys().find(|key| !known.contains(&key.as_str())) {
            return Err(Error::action(format!(
                "unknown field `{}`; it may have: {}",
                field_name(path, unknown),
                known.join(", ")
            )));
        }
        Ok(Fields {
            fields,
            path: path.to_string(),
        })
    }

    /// The name of a field of this object, with the path to it.
    pub fn name_of(&self, key: &str) -> String {
        field_name(&self.path, key)
    }

    /// A field as it is written, if it is there.
    pub fn written(&self, key: &str) -> Option<&'a Value> {
        self.fields.get(key)
    }

    pub fn has(&self, key: &str) -> bool {
        self.fields.contains_key(key)
    }

    /// The value of a field, if it is written.
    pub fn optional<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let Some(value) = self.fields.get(key) else {
            return Ok(None);
        };
        serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|error| Error::action(format!("{}: {error}", self.name_of(key))))
    }

    /// The value of a field that must be written.
    pub fn required<T: DeserializeOwned>(&self, key: &str) -> Result<T> {
        self.optional(key)?
            .ok_or_else(|| Error::action(format!("missing field `{}`", self.name_of(key))))
    }

    /// The value of a field, or what it is when it is not written.
    pub fn or_default<T: DeserializeOwned + Default>(&self, key: &str) -> Result<T> {
        Ok(self.optional(key)?.unwrap_or_default())
    }

    /// A field read by a function of its own, which is told the path to it.
    pub fn optional_with<T>(
        &self,
        key: &str,
        read: impl Fn(&Value, &str) -> Result<T>,
    ) -> Result<Option<T>> {
        match self.fields.get(key) {
            None => Ok(None),
            Some(value) => Ok(Some(read(value, &self.name_of(key))?)),
        }
    }

    /// As [`Fields::optional_with`], for a field that must be written.
    pub fn required_with<T>(
        &self,
        key: &str,
        read: impl Fn(&Value, &str) -> Result<T>,
    ) -> Result<T> {
        self.optional_with(key, read)?
            .ok_or_else(|| Error::action(format!("missing field `{}`", self.name_of(key))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quantity::Length;
    use serde_json::json;

    #[test]
    fn a_field_is_read_by_its_name() {
        let written = json!({ "count": 3, "distance": { "unit": "A", "amount": 2.5 } });
        let fields = Fields::of(&written, "", &["count", "distance", "note"]).unwrap();
        assert_eq!(fields.required::<i64>("count").unwrap(), 3);
        assert_eq!(
            fields.required::<Length>("distance").unwrap(),
            Length::angstrom(2.5)
        );
        assert_eq!(fields.optional::<String>("note").unwrap(), None);
        assert!(fields.or_default::<bool>("note").is_ok());
    }

    #[test]
    fn a_refusal_names_the_field_with_the_path_to_it() {
        let written = json!({ "distance": 2.5 });
        let fields = Fields::of(&written, "at", &["distance", "from"]).unwrap();
        let wrong = fields.required::<Length>("distance").unwrap_err().message;
        assert!(
            wrong.starts_with("at.distance: a length is written with its unit"),
            "{wrong}"
        );
        let missing = fields.required::<String>("from").unwrap_err().message;
        assert_eq!(missing, "missing field `at.from`");

        let unknown = Fields::of(&written, "at", &["from"]).err().unwrap().message;
        assert_eq!(unknown, "unknown field `at.distance`; it may have: from");
        assert!(Fields::of(&json!(5), "at", &[]).is_err());
    }
}

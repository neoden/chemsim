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
use crate::shape::{Described, Field};

/// The fields of one object that is being read, by the table of the fields it may have.
pub struct Fields<'a> {
    fields: &'a Map<String, Value>,
    /// The fields the object may have (see [`crate::shape`]).
    table: &'static [Field],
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
    /// The fields of an object, which may have only those of the table.
    pub fn of(value: &'a Value, path: &str, table: &'static [Field]) -> Result<Fields<'a>> {
        let Value::Object(fields) = value else {
            let what = if path.is_empty() { "this" } else { path };
            return Err(Error::action(format!("{what} is an object, not {value}")));
        };
        Fields::of_map(fields, path, table)
    }

    /// As [`Fields::of`], for an object that is already taken apart.
    pub fn of_map(
        fields: &'a Map<String, Value>,
        path: &str,
        table: &'static [Field],
    ) -> Result<Fields<'a>> {
        let is_known = |key: &String| table.iter().any(|field| field.name == key);
        if let Some(unknown) = fields.keys().find(|key| !is_known(key)) {
            let names: Vec<&str> = table.iter().map(|field| field.name).collect();
            let allowed = if names.is_empty() {
                "nothing may be written here".to_string()
            } else {
                format!("it may have: {}", names.join(", "))
            };
            return Err(Error::action(format!(
                "unknown field `{}`; {allowed}",
                field_name(path, unknown)
            )));
        }
        Ok(Fields {
            fields,
            table,
            path: path.to_string(),
        })
    }

    /// The name of a field of this object, with the path to it.
    pub fn name_of(&self, key: &str) -> String {
        field_name(&self.path, key)
    }

    /// A field as it is written, if it is there.
    pub fn written(&self, key: &str) -> Option<&'a Value> {
        self.described(key);
        self.fields.get(key)
    }

    pub fn has(&self, key: &str) -> bool {
        self.described(key);
        self.fields.contains_key(key)
    }

    /// What the table says of a field. Reading a field the table does not have is a mistake
    /// of the engine's code, not of what was written, and it stops there.
    fn described(&self, key: &str) -> &'static Field {
        let found = self.table.iter().find(|field| field.name == key);
        found.unwrap_or_else(|| panic!("the field `{}` is not in its table", self.name_of(key)))
    }

    /// Holds the code that reads a field to what the table says of it: the same kind of
    /// value, and written or not as the table says. So the schema that is made from the
    /// table describes what is really read.
    fn check_against_the_table<T: Described>(&self, key: &str, must_be_written: bool) {
        let field = self.described(key);
        assert!(
            field.kind == T::KIND,
            "the field `{}` is read as {:?} and its table says {:?}",
            self.name_of(key),
            T::KIND,
            field.kind
        );
        assert!(
            field.required == must_be_written,
            "the field `{}` is read as {} and its table says otherwise",
            self.name_of(key),
            if must_be_written {
                "required"
            } else {
                "optional"
            }
        );
    }

    fn read<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let Some(value) = self.fields.get(key) else {
            return Ok(None);
        };
        serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|error| Error::action(format!("{}: {error}", self.name_of(key))))
    }

    fn missing(&self, key: &str) -> Error {
        Error::action(format!("missing field `{}`", self.name_of(key)))
    }

    /// The value of a field, if it is written.
    pub fn optional<T: DeserializeOwned + Described>(&self, key: &str) -> Result<Option<T>> {
        self.check_against_the_table::<T>(key, false);
        self.read(key)
    }

    /// The value of a field that must be written.
    pub fn required<T: DeserializeOwned + Described>(&self, key: &str) -> Result<T> {
        self.check_against_the_table::<T>(key, true);
        self.read(key)?.ok_or_else(|| self.missing(key))
    }

    /// The value of a field, or what it is when it is not written.
    pub fn or_default<T: DeserializeOwned + Described + Default>(&self, key: &str) -> Result<T> {
        Ok(self.optional(key)?.unwrap_or_default())
    }

    /// A field read by a function of its own, which is told the path to it. What kind of
    /// value it takes the table says; that the function reads that kind is for the function.
    pub fn optional_with<T>(
        &self,
        key: &str,
        read: impl Fn(&Value, &str) -> Result<T>,
    ) -> Result<Option<T>> {
        assert!(!self.described(key).required);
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
        assert!(self.described(key).required);
        match self.fields.get(key) {
            None => Err(self.missing(key)),
            Some(value) => read(value, &self.name_of(key)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quantity::Length;
    use crate::shape::Kind;
    use serde_json::json;

    const FIELDS: &[Field] = &[
        Field::required("count", Kind::Integer, "how many"),
        Field::required("distance", Length::<f64>::KIND, "how far"),
        Field::optional("note", Kind::Text, "a remark"),
        Field::required("from", Kind::Text, "where from"),
    ];

    #[test]
    fn a_field_is_read_by_its_name() {
        let written = json!({ "count": 3, "distance": { "unit": "A", "amount": 2.5 } });
        let fields = Fields::of(&written, "", FIELDS).unwrap();
        assert_eq!(fields.required::<i64>("count").unwrap(), 3);
        assert_eq!(
            fields.required::<Length>("distance").unwrap(),
            Length::angstrom(2.5)
        );
        assert_eq!(fields.optional::<String>("note").unwrap(), None);
        assert!(fields.or_default::<String>("note").is_ok());
    }

    #[test]
    fn a_refusal_names_the_field_with_the_path_to_it() {
        let written = json!({ "distance": 2.5 });
        let fields = Fields::of(&written, "at", FIELDS).unwrap();
        let wrong = fields.required::<Length>("distance").unwrap_err().message;
        assert!(
            wrong.starts_with("at.distance: a length is written with its unit"),
            "{wrong}"
        );
        let missing = fields.required::<String>("from").unwrap_err().message;
        assert_eq!(missing, "missing field `at.from`");

        let with_another = json!({ "far": 1 });
        let unknown = Fields::of(&with_another, "at", FIELDS);
        assert_eq!(
            unknown.err().unwrap().message,
            "unknown field `at.far`; it may have: count, distance, note, from"
        );
        assert!(Fields::of(&json!(5), "at", &[]).is_err());
    }

    #[test]
    #[should_panic(expected = "is read as Number and its table says Integer")]
    fn reading_a_field_as_another_kind_than_its_table_says_is_caught() {
        let written = json!({ "count": 3 });
        let fields = Fields::of(&written, "", FIELDS).unwrap();
        let _ = fields.required::<f64>("count");
    }

    #[test]
    #[should_panic(expected = "is not in its table")]
    fn reading_a_field_that_is_not_in_the_table_is_caught() {
        let written = json!({ "count": 3 });
        let fields = Fields::of(&written, "", FIELDS).unwrap();
        let _ = fields.optional::<String>("remark");
    }
}

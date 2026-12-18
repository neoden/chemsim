//! Shapes: what can be written to the engine, described once.
//!
//! Everything a host writes (an action, a query, an event, a model, the settings of a
//! calculator) is an object with fields. Each such object has one table of its fields: the
//! name of each, what kind of value it takes, whether it must be written, and what it means.
//!
//! ```text
//! const FIELDS: &[Field] = &[
//!     Field::required("what", Kind::SELECTOR, "the atoms to send"),
//!     Field::required("energy", Energy::KIND, "the collision energy"),
//!     Field::optional("impact", Length::KIND, "how far off centre to aim; default: head on"),
//! ];
//! ```
//!
//! Three things come from that one table, so they cannot disagree:
//!
//! - **reading**: [`crate::fields::Fields`] reads an object by its table. A field that is not
//!   in the table is refused, and so is reading a field as another kind than the table says;
//! - **the schema**: [`schema_of`] writes the table as JSON Schema, which is what an agent is
//!   shown before it writes anything;
//! - **the documentation**, which is written from the same tables.
//!
//! [`fits`] checks a value against a kind. The engine reads by its own readers, which say
//! more in a refusal than a schema can; `fits` is how the tests hold the two together:
//! whatever a reader accepts, the schema must accept too.

use serde_json::{json, Map, Value};

/// A field of an object: its name, what it takes, whether it must be there, what it means.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
    /// What the field means, in words for whoever writes it.
    pub about: &'static str,
}

impl Field {
    pub const fn required(name: &'static str, kind: Kind, about: &'static str) -> Field {
        Field {
            name,
            kind,
            required: true,
            about,
        }
    }

    pub const fn optional(name: &'static str, kind: Kind, about: &'static str) -> Field {
        Field {
            name,
            kind,
            required: false,
            about,
        }
    }
}

/// What the amount of a quantity is: one number, a vector, or a vector for each atom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmountShape {
    Number,
    /// A list of numbers.
    Numbers,
    Vector,
    Vectors,
    /// A vector for each of some atoms, by their ids: `{ "N1": [x, y, z] }`.
    VectorByAtom,
}

/// A kind of value that has a name of its own and may contain itself: a selector is made of
/// selectors. In a schema it is written once, under its name, and referred to.
///
/// What it is made of is given by a function, so that it can be made of itself.
#[derive(Debug)]
pub struct Definition {
    pub name: &'static str,
    pub about: &'static str,
    pub kind: fn() -> Kind,
}

/// What kind of value a field takes.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Text,
    YesNo,
    /// Nothing but `true`: a field that is there to say "yes".
    True,
    /// A whole number, which may be negative: a charge.
    Integer,
    /// A whole number that is not negative: a count, a seed.
    Count,
    Number,
    /// The symbol of an element: `H`, `Cl`.
    Element,
    /// An amount with its unit: `{ "unit": "A", "amount": 3.2 }`.
    Quantity {
        /// What it measures, as a unit says it: `"a length"`.
        measures: &'static str,
        units: fn() -> Vec<&'static str>,
        amount: AmountShape,
    },
    /// One of these words.
    OneOf(&'static [&'static str]),
    /// An object with these fields and no others.
    Object(&'static [Field]),
    /// A list of values of one kind.
    List(&'static Kind),
    /// A list of exactly this many values of one kind.
    ListOf(&'static Kind, usize),
    /// Any one of these kinds.
    Either(&'static [Kind]),
    /// An object with the fields of one of these tables: one of the queries, one of the
    /// actions. The tables are listed where they are kept, so that a new one is here too.
    OneObjectOf(fn() -> Vec<&'static [Field]>),
    /// The kind, or `null`.
    OrNull(&'static Kind),
    /// An object whose fields have any names and values of one kind: molecules by name.
    Map(&'static Kind),
    /// A kind with a name of its own.
    Defined(&'static Definition),
    /// Nothing: `null`.
    Nothing,
    /// Whatever is written. Only what reads it later knows what it may be.
    Anything,
}

// Two kinds are the same when they would be written the same way. A defined kind is told by
// its name (it may contain itself), a quantity by what it measures and its shape.
impl PartialEq for Kind {
    fn eq(&self, other: &Kind) -> bool {
        match (self, other) {
            (Kind::Text, Kind::Text)
            | (Kind::YesNo, Kind::YesNo)
            | (Kind::True, Kind::True)
            | (Kind::Integer, Kind::Integer)
            | (Kind::Count, Kind::Count)
            | (Kind::Number, Kind::Number)
            | (Kind::Element, Kind::Element)
            | (Kind::Nothing, Kind::Nothing)
            | (Kind::Anything, Kind::Anything) => true,
            (
                Kind::Quantity {
                    measures, amount, ..
                },
                Kind::Quantity {
                    measures: other_measures,
                    amount: other_amount,
                    ..
                },
            ) => measures == other_measures && amount == other_amount,
            (Kind::OneOf(words), Kind::OneOf(other_words)) => words == other_words,
            (Kind::Object(fields), Kind::Object(other_fields)) => fields == other_fields,
            (Kind::List(item), Kind::List(other_item)) => item == other_item,
            (Kind::ListOf(item, count), Kind::ListOf(other_item, other_count)) => {
                item == other_item && count == other_count
            }
            (Kind::Either(kinds), Kind::Either(other_kinds)) => kinds == other_kinds,
            (Kind::OneObjectOf(tables), Kind::OneObjectOf(other_tables)) => {
                tables() == other_tables()
            }
            (Kind::OrNull(kind), Kind::OrNull(other_kind)) => kind == other_kind,
            (Kind::Map(kind), Kind::Map(other_kind)) => kind == other_kind,
            (Kind::Defined(definition), Kind::Defined(other_definition)) => {
                definition.name == other_definition.name
            }
            _ => false,
        }
    }
}

/// A type that is read from what a host writes says what kind of value it is written as.
pub trait Described {
    const KIND: Kind;
}

impl Described for String {
    const KIND: Kind = Kind::Text;
}

impl Described for bool {
    const KIND: Kind = Kind::YesNo;
}

impl Described for i64 {
    const KIND: Kind = Kind::Integer;
}

impl Described for u32 {
    const KIND: Kind = Kind::Count;
}

impl Described for f64 {
    const KIND: Kind = Kind::Number;
}

impl Described for Value {
    const KIND: Kind = Kind::Anything;
}

impl Described for Map<String, Value> {
    const KIND: Kind = Kind::Anything;
}

impl<T: Described> Described for Vec<T> {
    const KIND: Kind = Kind::List(&T::KIND);
}

/// The JSON Schema of an object with these fields, with the kinds it refers to by name
/// written out under `$defs`.
pub fn schema_of(fields: &[Field]) -> Value {
    let mut definitions = Map::new();
    let mut schema = object_schema(fields, &mut definitions);
    if !definitions.is_empty() {
        schema["$defs"] = Value::Object(definitions);
    }
    schema
}

/// The schema of an object with these fields, for a document that holds several schemas
/// with their definitions in one place: what the fields refer to by name is written into
/// `definitions`, once, and referred to as `#/$defs/name`.
pub fn schema_into(fields: &[Field], definitions: &mut Map<String, Value>) -> Value {
    object_schema(fields, definitions)
}

/// Writes a named kind into `definitions` in full, with everything it refers to.
pub fn define(definition: &'static Definition, definitions: &mut Map<String, Value>) {
    definitions.remove(definition.name);
    kind_schema(&Kind::Defined(definition), definitions);
}

/// Leaves a named kind out of `definitions`: in its place stand its description and where
/// its schema is to be found. For a definition that is large and seldom needed.
pub fn leave_out(definition: &Definition, found_at: &str, definitions: &mut Map<String, Value>) {
    let description = format!(
        "{} It is not written out here: {found_at}.",
        definition.about
    );
    let mut left_out = json!({ "description": description });
    if let Some(written_as) = json_type(&(definition.kind)()) {
        left_out["type"] = json!(written_as);
    }
    definitions.insert(definition.name.to_string(), left_out);
}

/// Keeps in `definitions` only what `schemas` refer to, directly or through a definition
/// that is kept, and what is named in `always`.
pub fn keep_what_is_referred_to(
    schemas: &[&Value],
    definitions: &mut Map<String, Value>,
    always: &[&str],
) {
    let refers_to = |text: &str, name: &str| text.contains(&format!("#/$defs/{name}\""));
    let mut text_of_what_is_kept = String::new();
    for schema in schemas {
        text_of_what_is_kept.push_str(&schema.to_string());
    }
    let mut kept: Vec<String> = Vec::new();
    loop {
        let newly_kept: Vec<String> = definitions
            .keys()
            .filter(|name| {
                let is_wanted =
                    always.contains(&name.as_str()) || refers_to(&text_of_what_is_kept, name);
                is_wanted && !kept.contains(name)
            })
            .cloned()
            .collect();
        if newly_kept.is_empty() {
            break;
        }
        for name in newly_kept {
            text_of_what_is_kept.push_str(&definitions[&name].to_string());
            kept.push(name);
        }
    }
    definitions.retain(|name, _| kept.contains(name));
}

/// The names a schema refers to under `$defs` that it does not define: none, in a schema
/// that is whole.
pub fn references_to_nowhere(schema: &Value) -> Vec<String> {
    let text = schema.to_string();
    let defined = schema.get("$defs").and_then(Value::as_object);
    let mut missing = Vec::new();
    for reference in text.split("#/$defs/").skip(1) {
        let name: String = reference.chars().take_while(|c| *c != '"').collect();
        let is_defined = defined.is_some_and(|defined| defined.contains_key(&name));
        if !is_defined && !missing.contains(&name) {
            missing.push(name);
        }
    }
    missing
}

/// The JSON Schema of one kind, with its `$defs`.
pub fn schema_of_kind(kind: &Kind) -> Value {
    let mut definitions = Map::new();
    let mut schema = kind_schema(kind, &mut definitions);
    if !definitions.is_empty() {
        schema["$defs"] = Value::Object(definitions);
    }
    schema
}

fn object_schema(fields: &[Field], definitions: &mut Map<String, Value>) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for field in fields {
        let mut property = kind_schema(&field.kind, definitions);
        // A reference stands alone: what it refers to has its own description.
        let is_reference = property.get("$ref").is_some();
        if is_reference {
            property = json!({ "allOf": [property] });
        }
        // The type is said here too, beside the reference: see [`json_type`].
        if property.get("type").is_none() {
            if let Some(written_as) = json_type(&field.kind) {
                property["type"] = json!(written_as);
            }
        }
        property["description"] = json!(field.about);
        properties.insert(field.name.to_string(), property);
        if field.required {
            required.push(field.name);
        }
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
}

/// The JSON type a kind is always written as, if there is one: `object`, `array`, `string`.
/// A kind that may be written as one type or another (a selector: a name, an object or a
/// list) has none.
///
/// A schema says it beside every reference, so that a client that does not follow
/// references still knows an object from a text: one that did not would hand the engine a
/// list written out as a text.
pub fn json_type(kind: &Kind) -> Option<&'static str> {
    json_type_within(kind, 0)
}

fn json_type_within(kind: &Kind, depth: usize) -> Option<&'static str> {
    // A kind that is made of itself has no end to follow: a few levels tell enough.
    if depth > 4 {
        return None;
    }
    let all_the_same = |types: Vec<Option<&'static str>>| -> Option<&'static str> {
        let first = types.first().copied().flatten()?;
        let all_are = types.iter().all(|one| *one == Some(first));
        all_are.then_some(first)
    };
    match kind {
        Kind::Text | Kind::Element | Kind::OneOf(_) => Some("string"),
        Kind::YesNo | Kind::True => Some("boolean"),
        Kind::Integer | Kind::Count => Some("integer"),
        Kind::Number => Some("number"),
        Kind::Quantity { .. } | Kind::Object(_) | Kind::Map(_) | Kind::OneObjectOf(_) => {
            Some("object")
        }
        Kind::List(_) | Kind::ListOf(_, _) => Some("array"),
        Kind::Either(kinds) => {
            let types = kinds
                .iter()
                .map(|kind| json_type_within(kind, depth + 1))
                .collect();
            all_the_same(types)
        }
        Kind::Defined(definition) => json_type_within(&(definition.kind)(), depth + 1),
        Kind::OrNull(_) | Kind::Nothing | Kind::Anything => None,
    }
}

/// The name a quantity is written under in `$defs`: `length`, `energy`, and for an amount
/// that is not one number, what it is: `length_xyz`, a position.
fn name_of_a_quantity(measures: &str, amount: AmountShape) -> String {
    let measured = measures.trim_start_matches("an ").trim_start_matches("a ");
    let shape = match amount {
        AmountShape::Number => "",
        AmountShape::Numbers => "_list",
        AmountShape::Vector => "_xyz",
        AmountShape::Vectors => "_xyz_list",
        AmountShape::VectorByAtom => "_xyz_by_atom",
    };
    format!("{measured}{shape}")
}

/// The schema of an object that is a named kind with some of its fields said more exactly:
/// the reply to a query is the reply to any query, with its own `answer`. The named kind is
/// written once in `definitions`; here stand the reference and the fields that differ.
pub fn schema_narrowing(
    base: &'static Definition,
    narrowed: &[Field],
    definitions: &mut Map<String, Value>,
) -> Value {
    let reference = kind_schema(&Kind::Defined(base), definitions);
    let narrowed_fields = object_schema(narrowed, definitions);
    json!({
        "type": "object",
        "$ref": reference["$ref"],
        "properties": narrowed_fields["properties"]
    })
}

fn kind_schema(kind: &Kind, definitions: &mut Map<String, Value>) -> Value {
    match kind {
        Kind::Text => json!({ "type": "string" }),
        Kind::YesNo => json!({ "type": "boolean" }),
        Kind::True => json!({ "const": true }),
        Kind::Integer => json!({ "type": "integer" }),
        Kind::Count => json!({ "type": "integer", "minimum": 0 }),
        Kind::Number => json!({ "type": "number" }),
        Kind::Element => json!({
            "type": "string",
            "description": "the symbol of an element: H, C, Cl"
        }),
        Kind::Quantity {
            measures,
            units,
            amount,
        } => {
            // A quantity of a kind is written the same wherever it stands: it is written
            // once, under its name, and referred to.
            let name = name_of_a_quantity(measures, *amount);
            if definitions.contains_key(&name) {
                return json!({ "$ref": format!("#/$defs/{name}") });
            }
            let vector = json!({
                "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3
            });
            let amount_schema = match amount {
                AmountShape::Number => json!({ "type": "number" }),
                AmountShape::Numbers => json!({ "type": "array", "items": { "type": "number" } }),
                AmountShape::Vector => vector,
                AmountShape::Vectors => json!({ "type": "array", "items": vector }),
                AmountShape::VectorByAtom => {
                    json!({ "type": "object", "additionalProperties": vector })
                }
            };
            let what = match amount {
                AmountShape::Number => measures.to_string(),
                AmountShape::Numbers => format!("{measures}, one number for each"),
                AmountShape::Vector => format!("{measures} in three directions: [x, y, z]"),
                AmountShape::Vectors => format!("{measures} in three directions for each atom"),
                AmountShape::VectorByAtom => {
                    format!("{measures} in three directions for each atom, by its id")
                }
            };
            let written = json!({
                "type": "object",
                "description": format!("{what}, with its unit"),
                "properties": {
                    "unit": { "enum": units() },
                    "amount": amount_schema
                },
                "required": ["unit", "amount"],
                "additionalProperties": false
            });
            definitions.insert(name.clone(), written);
            json!({ "$ref": format!("#/$defs/{name}") })
        }
        Kind::OneOf(words) => json!({ "enum": words }),
        Kind::Object(fields) => object_schema(fields, definitions),
        Kind::List(item) => json!({ "type": "array", "items": kind_schema(item, definitions) }),
        Kind::ListOf(item, count) => json!({
            "type": "array",
            "items": kind_schema(item, definitions),
            "minItems": count,
            "maxItems": count
        }),
        Kind::Either(kinds) => {
            let choices: Vec<Value> = kinds
                .iter()
                .map(|kind| kind_schema(kind, definitions))
                .collect();
            json!({ "anyOf": choices })
        }
        Kind::OneObjectOf(tables) => {
            let choices: Vec<Value> = tables()
                .into_iter()
                .map(|fields| object_schema(fields, definitions))
                .collect();
            json!({ "anyOf": choices })
        }
        Kind::OrNull(kind) => json!({
            "anyOf": [kind_schema(kind, definitions), { "type": "null" }]
        }),
        Kind::Defined(definition) => {
            if !definitions.contains_key(definition.name) {
                // Put the name in first: the kind may contain itself.
                definitions.insert(definition.name.to_string(), Value::Null);
                let mut written = kind_schema(&(definition.kind)(), definitions);
                written["description"] = json!(definition.about);
                if written.get("type").is_none() {
                    if let Some(written_as) = json_type(kind) {
                        written["type"] = json!(written_as);
                    }
                }
                definitions.insert(definition.name.to_string(), written);
            }
            json!({ "$ref": format!("#/$defs/{}", definition.name) })
        }
        Kind::Map(kind) => json!({
            "type": "object",
            "additionalProperties": kind_schema(kind, definitions)
        }),
        Kind::Nothing => json!({ "type": "null" }),
        Kind::Anything => json!({}),
    }
}

/// A schema in which a number or a quantity may be written as a parameter of a scenario,
/// `{ "$param": name }`: what a scenario may write wherever its model, setup and events take
/// an amount.
pub fn with_parameters(mut schema: Value) -> Value {
    let definitions = schema.get_mut("$defs").map(Value::take);
    let mut schema = allowing_parameters(schema);
    let mut definitions = match definitions {
        Some(Value::Object(definitions)) => definitions,
        _ => Map::new(),
    };
    for definition in definitions.values_mut() {
        *definition = allowing_parameters(definition.take());
    }
    definitions.insert(
        "parameter".to_string(),
        json!({
            "type": "object",
            "description": "the value of a parameter of the scenario, by its name",
            "properties": { "$param": { "type": "string" } },
            "required": ["$param"],
            "additionalProperties": false
        }),
    );
    schema["$defs"] = Value::Object(definitions);
    schema
}

/// One level of [`with_parameters`]: a number, or a quantity, becomes "that or a parameter";
/// everything else is gone through.
fn allowing_parameters(schema: Value) -> Value {
    let Value::Object(mut fields) = schema else {
        return schema;
    };
    let is_a_number = matches!(
        fields.get("type").and_then(Value::as_str),
        Some("number" | "integer")
    );
    let is_a_quantity = fields
        .get("properties")
        .and_then(Value::as_object)
        .is_some_and(|properties| {
            properties.len() == 2
                && properties.contains_key("unit")
                && properties.contains_key("amount")
        });
    let description = fields.remove("description");
    for (_, inner) in fields.iter_mut() {
        *inner = match inner.take() {
            Value::Array(items) => {
                Value::Array(items.into_iter().map(allowing_parameters).collect())
            }
            other => allowing_parameters(other),
        };
    }
    let mut written = Value::Object(fields);
    if is_a_number || is_a_quantity {
        written = json!({ "anyOf": [written, { "$ref": "#/$defs/parameter" }] });
    }
    if let Some(description) = description {
        written["description"] = description;
    }
    written
}

/// Whether a value is of a kind, as far as its shape goes. `Err` says where it is not.
///
/// This is what the schema says, checked without a schema library. It knows nothing of what
/// only a reader can tell: that a name is an element, that a temperature is not negative.
pub fn fits(value: &Value, kind: &Kind, path: &str) -> Result<(), String> {
    let wrong = |what: &str| Err(format!("{path}: {what}, not {value}"));
    match kind {
        Kind::Text | Kind::Element => match value {
            Value::String(_) => Ok(()),
            _ => wrong("a text"),
        },
        Kind::YesNo => match value {
            Value::Bool(_) => Ok(()),
            _ => wrong("true or false"),
        },
        Kind::True => match value {
            Value::Bool(true) => Ok(()),
            _ => wrong("true"),
        },
        Kind::Integer => match value.as_i64() {
            Some(_) => Ok(()),
            None => wrong("a whole number"),
        },
        Kind::Count => match value.as_u64() {
            Some(_) => Ok(()),
            None => wrong("a whole number that is not negative"),
        },
        Kind::Number => match value.as_f64() {
            Some(_) => Ok(()),
            None => wrong("a number"),
        },
        Kind::Quantity { units, amount, .. } => {
            let Value::Object(written) = value else {
                return wrong("a quantity, { unit, amount }");
            };
            let has_only_these = written.keys().all(|key| key == "unit" || key == "amount");
            let unit = written.get("unit").and_then(Value::as_str);
            let unit_is_known = unit.is_some_and(|unit| units().contains(&unit));
            let is_vector = |value: &Value| {
                let items = value.as_array();
                items.is_some_and(|items| items.len() == 3 && items.iter().all(Value::is_number))
            };
            let amount_fits = match (written.get("amount"), amount) {
                (None, _) => false,
                (Some(written), AmountShape::Number) => written.is_number(),
                (Some(written), AmountShape::Numbers) => written
                    .as_array()
                    .is_some_and(|numbers| numbers.iter().all(Value::is_number)),
                (Some(written), AmountShape::Vector) => is_vector(written),
                (Some(written), AmountShape::Vectors) => written
                    .as_array()
                    .is_some_and(|vectors| vectors.iter().all(is_vector)),
                (Some(written), AmountShape::VectorByAtom) => written
                    .as_object()
                    .is_some_and(|by_atom| by_atom.values().all(is_vector)),
            };
            if has_only_these && unit_is_known && amount_fits {
                Ok(())
            } else {
                wrong("a quantity with a unit of its kind and an amount of its shape")
            }
        }
        Kind::OneOf(words) => match value.as_str() {
            Some(word) if words.contains(&word) => Ok(()),
            _ => wrong(&format!("one of {}", words.join(", "))),
        },
        Kind::Object(fields) => fits_fields(value, fields, path),
        Kind::List(item) => {
            let Value::Array(items) = value else {
                return wrong("a list");
            };
            for (number, written) in items.iter().enumerate() {
                fits(written, item, &format!("{path}[{number}]"))?;
            }
            Ok(())
        }
        Kind::ListOf(item, count) => {
            let is_of_that_length = value.as_array().is_some_and(|items| items.len() == *count);
            if !is_of_that_length {
                return wrong(&format!("a list of {count}"));
            }
            fits(value, &Kind::List(item), path)
        }
        Kind::Either(kinds) => {
            let fits_one = kinds.iter().any(|kind| fits(value, kind, path).is_ok());
            if fits_one {
                Ok(())
            } else {
                wrong("none of the forms it may have")
            }
        }
        Kind::OneObjectOf(tables) => {
            let tables = tables();
            let fits_one = tables
                .iter()
                .any(|fields| fits_fields(value, fields, path).is_ok());
            if fits_one {
                Ok(())
            } else {
                wrong("none of the forms it may have")
            }
        }
        Kind::OrNull(kind) => match value {
            Value::Null => Ok(()),
            _ => fits(value, kind, path),
        },
        Kind::Defined(definition) => fits(value, &(definition.kind)(), path),
        Kind::Map(kind) => {
            let Value::Object(written) = value else {
                return wrong("an object");
            };
            for (name, item) in written {
                fits(item, kind, &format!("{path}.{name}"))?;
            }
            Ok(())
        }
        Kind::Nothing => match value {
            Value::Null => Ok(()),
            _ => wrong("null"),
        },
        Kind::Anything => Ok(()),
    }
}

/// Whether an object has the fields of a table, as far as its shape goes.
pub fn fits_fields(value: &Value, fields: &[Field], path: &str) -> Result<(), String> {
    let Value::Object(written) = value else {
        return Err(format!("{path}: an object, not {value}"));
    };
    for key in written.keys() {
        if !fields.iter().any(|field| field.name == key) {
            return Err(format!("{path}: no field `{key}`"));
        }
    }
    for field in fields {
        let field_path = format!("{path}.{}", field.name);
        match written.get(field.name) {
            Some(written) => fits(written, &field.kind, &field_path)?,
            None if field.required => return Err(format!("{field_path}: missing")),
            None => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TREE: Definition = Definition {
        name: "tree",
        about: "a leaf, or branches",
        kind: tree,
    };

    const BRANCHES: &[Field] = &[Field::required(
        "branches",
        Kind::List(&Kind::Defined(&TREE)),
        "the trees that grow from here",
    )];

    fn tree() -> Kind {
        Kind::Either(&[Kind::Text, Kind::Object(BRANCHES)])
    }

    const FIELDS: &[Field] = &[
        Field::required("tree", Kind::Defined(&TREE), "what grows"),
        Field::optional("count", Kind::Count, "how many"),
        Field::optional("mood", Kind::OneOf(&["calm", "wild"]), "how it grows"),
        Field::optional("wall", Kind::OrNull(&Kind::Number), "its height, or none"),
    ];

    #[test]
    fn a_table_is_written_as_a_schema_with_what_it_refers_to() {
        let schema = schema_of(FIELDS);
        assert_eq!(schema["required"], json!(["tree"]));
        assert_eq!(schema["additionalProperties"], json!(false));
        assert_eq!(
            schema["properties"]["count"],
            json!({ "type": "integer", "minimum": 0, "description": "how many" })
        );
        assert_eq!(
            schema["properties"]["tree"],
            json!({ "allOf": [{ "$ref": "#/$defs/tree" }], "description": "what grows" })
        );
        // A kind that contains itself is written once and refers to itself.
        let tree = &schema["$defs"]["tree"];
        assert_eq!(tree["description"], json!("a leaf, or branches"));
        assert_eq!(
            tree["anyOf"][1]["properties"]["branches"]["items"],
            json!({ "$ref": "#/$defs/tree" })
        );
    }

    #[test]
    fn a_value_fits_its_kind_or_the_place_is_said() {
        let fits_table = |value: Value| fits_fields(&value, FIELDS, "it");
        assert!(fits_table(json!({ "tree": "leaf" })).is_ok());
        let nested = json!({
            "tree": { "branches": ["leaf", { "branches": [] }] },
            "count": 2, "mood": "wild", "wall": null
        });
        assert!(fits_table(nested).is_ok());

        assert_eq!(fits_table(json!({})).unwrap_err(), "it.tree: missing");
        assert_eq!(
            fits_table(json!({ "tree": "leaf", "leaves": 3 })).unwrap_err(),
            "it: no field `leaves`"
        );
        assert!(fits_table(json!({ "tree": "leaf", "count": -1 })).is_err());
        assert!(fits_table(json!({ "tree": "leaf", "mood": "angry" })).is_err());
        assert!(fits_table(json!({ "tree": { "branches": [5] } })).is_err());
    }

    #[test]
    fn kinds_are_the_same_when_they_are_written_the_same_way() {
        assert_eq!(Vec::<String>::KIND, Kind::List(&Kind::Text));
        assert_ne!(Vec::<String>::KIND, Kind::List(&Kind::Number));
        assert_eq!(Kind::Defined(&TREE), Kind::Defined(&TREE));
        assert_ne!(Kind::Count, Kind::Integer);
    }
}

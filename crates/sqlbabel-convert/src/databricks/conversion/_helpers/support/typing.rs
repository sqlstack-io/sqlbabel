//! Databricks type names read from the tree, and the casts DuckDB performs the same way.

use serde_json::Value;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_diagnostics::snowflake::classification::main::cast_type_name::cast_type_name;
use sqlbabel_parse::databricks::parse::main::parse::parse;
use sqlbabel_syntax::DataType;

use crate::databricks::conversion::_helpers::functions::structs::struct_type;
use crate::databricks::conversion::_helpers::support::tree::{
    constant_text, field, node_kind, outside_function, refused_function, understood,
};
use crate::databricks::conversion::constants::{
    CAST_KIND, DECIMAL_PLAIN_SCALE, DEFAULT_DECIMAL, DOUBLE_EXACT_DIGITS, GEOGRAPHY_SRID,
    GEOMETRY_ANY_REFUSAL, MAX_DECIMAL_PRECISION, RECORDED_REJECTIONS, SCHEMA_SELECT_FIELDS,
    SCHEMA_UNJUDGED, SCHEMA_UNMAPPED_NAMES, TIME_PRECISION, TIMESTAMP_LTZ_NAME, TIMESTAMP_NTZ_NAME,
    UNKNOWN_TYPE_MESSAGE, VARIANT_TYPE_NAME, VOID_NAME,
};
use crate::databricks::conversion::models::{DatabricksType, Element, IntervalField, StructField};

/// The Databricks type a serialised data type names, or a refusal for a type no rule maps.
pub(crate) fn databricks_type(node: &Value) -> Result<DatabricksType, Refusal> {
    let name = node
        .get("data_type")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_owned();
    let refusal = |reason: &str| cast_refusal(node, reason);
    let fields: &[&str] = match name.as_str() {
        "boolean" | "date" | "binary" => &["data_type", "length"],
        "tiny_int" | "small_int" | "int" | "big_int" | "string" => {
            &["data_type", "length", "spelling"]
        }
        "float" | "double" => &["data_type", "precision", "scale", "real_spelling"],
        "decimal" => &["data_type", "precision", "scale", "spelling"],
        "timestamp" => &["data_type", "timezone", "spelling"],
        "time" => &["data_type", "precision", "timezone", "spelling"],
        "array" => {
            let payload = understood(node, "data_type", &["data_type", "element_type"])?;
            let element = databricks_type(field(payload, "element_type"))?;
            if let DatabricksType::Array(inner) = element {
                return DatabricksType::nested_array(inner)
                    .filter(|_| inner != Element::Null)
                    .ok_or_else(|| {
                        refusal("no rule maps arrays of arrays of this element type to DuckDB")
                    });
            }
            if let DatabricksType::Struct(fields) = element {
                return DatabricksType::struct_array(fields).ok_or_else(|| {
                    cast_refusal(
                        field(payload, "element_type"),
                        "no rule maps arrays of STRUCT elements with nested fields to DuckDB",
                    )
                });
            }
            return match Element::of(element) {
                Some(element) if element != Element::Null => Ok(DatabricksType::Array(element)),
                _ => Err(refusal(
                    "no rule maps arrays of this element type to DuckDB",
                )),
            };
        }
        "map" => {
            let payload = understood(node, "data_type", &["data_type", "key_type", "value_type"])?;
            let key = Element::of(databricks_type(field(payload, "key_type"))?);
            let value = Element::of(databricks_type(field(payload, "value_type"))?);
            return match (key, value) {
                (Some(key), Some(value))
                    if key != Element::Null && !key.is_float() && value != Element::Null =>
                {
                    Ok(DatabricksType::Map(key, value))
                }
                _ => Err(refusal(
                    "no rule maps maps of these key and value types to DuckDB",
                )),
            };
        }
        "struct" => {
            let payload = understood(node, "data_type", &["data_type", "fields", "nested"])?;
            let mut fields: Vec<(String, DatabricksType)> = Vec::new();
            for item in field(payload, "fields").as_array().into_iter().flatten() {
                let item = understood(item, "struct_field", &["name", "data_type", "colon"])?;
                let name = field(item, "name").as_str().unwrap_or_default();
                let plain = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                if !plain
                    || fields
                        .iter()
                        .any(|(seen, _)| seen.eq_ignore_ascii_case(name))
                {
                    return Err(refusal(
                        "no rule maps a struct field that is unnamed, delimited or repeated",
                    ));
                }
                fields.push((name.to_owned(), databricks_type(field(item, "data_type"))?));
            }
            return match fields.is_empty() {
                true => Err(refusal("no rule maps an empty struct to DuckDB")),
                false => Ok(struct_type(&fields)),
            };
        }
        "interval" => {
            let payload = understood(node, "data_type", &["data_type", "unit", "to"])?;
            let keyword = |name: &str| field(payload, name).as_str().map(str::to_ascii_uppercase);
            let start = keyword("unit").as_deref().and_then(IntervalField::named);
            let end = match keyword("to") {
                Some(to) => IntervalField::named(&to),
                None => start,
            };
            return start
                .zip(end)
                .and_then(|(start, end)| DatabricksType::ansi_interval(start, end))
                .ok_or_else(|| {
                    refusal("no rule maps an interval without one ANSI qualifier to DuckDB")
                });
        }
        "custom" if node.get("name").and_then(Value::as_str) == Some(TIMESTAMP_NTZ_NAME) => {
            return understood(node, "data_type", &["data_type", "name"])
                .map(|_| DatabricksType::TimestampNtz);
        }
        "custom" if node.get("name").and_then(Value::as_str) == Some(TIMESTAMP_LTZ_NAME) => {
            return understood(node, "data_type", &["data_type", "name"])
                .map(|_| DatabricksType::Timestamp);
        }
        "custom"
            if node
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| name.eq_ignore_ascii_case(VARIANT_TYPE_NAME)) =>
        {
            return understood(node, "data_type", &["data_type", "name"])
                .map(|_| DatabricksType::Variant);
        }
        "custom"
            if node
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| name.eq_ignore_ascii_case(VOID_NAME)) =>
        {
            return understood(node, "data_type", &["data_type", "name"])
                .map(|_| DatabricksType::Null);
        }
        "custom"
            if node
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| name.contains(" COLLATE ")) =>
        {
            return Err(refusal(
                "no rule converts a string type written with a collation, which decides how Databricks compares and names its values",
            ));
        }
        "geometry" | "geography" => {
            let payload = understood(node, "data_type", &["data_type", "subtype", "srid", "crs"])?;
            let srid = field(payload, "srid").as_u64();
            return match (name.as_str(), srid) {
                _ if !field(payload, "subtype").is_null() || !field(payload, "crs").is_null() => {
                    Err(refusal(
                        "no rule maps a shape subtype or a named CRS to DuckDB",
                    ))
                }
                ("geometry", Some(srid)) => u32::try_from(srid)
                    .map(|srid| DatabricksType::Geometry(Some(srid)))
                    .map_err(|_| refusal("the SRID is outside INT")),
                ("geography", Some(srid)) if srid == u64::from(GEOGRAPHY_SRID) => {
                    Ok(DatabricksType::Geography(Some(GEOGRAPHY_SRID)))
                }
                _ => Err(refusal(GEOMETRY_ANY_REFUSAL)),
            };
        }
        _ => return Err(refusal("no rule maps this type to DuckDB")),
    };
    let payload = understood(node, "data_type", fields)?;
    let number = |name: &str| field(payload, name).as_u64();
    if !field(payload, "length").is_null() {
        return Err(refusal("a length on this type has no DuckDB counterpart"));
    }
    match name.as_str() {
        "boolean" => Ok(DatabricksType::Boolean),
        "date" => Ok(DatabricksType::Date),
        "binary" => Ok(DatabricksType::Binary),
        "tiny_int" => Ok(DatabricksType::TinyInt),
        "small_int" => Ok(DatabricksType::SmallInt),
        "int" => Ok(DatabricksType::Int),
        "big_int" => Ok(DatabricksType::BigInt),
        "string" => Ok(DatabricksType::String),
        "float" | "double" if number("precision").is_some() || number("scale").is_some() => Err(
            refusal("a precision on a float type has no DuckDB counterpart"),
        ),
        "float" => Ok(DatabricksType::Float),
        "double" => Ok(DatabricksType::Double),
        "decimal" => decimal(number("precision"), number("scale")).ok_or_else(|| {
            refusal("the decimal's precision and scale are outside 1 to 38 and 0 to precision")
        }),
        "time" => match (number("precision"), field(payload, "timezone").as_bool()) {
            (None | Some(TIME_PRECISION), Some(false) | None) => Ok(DatabricksType::Time),
            _ => Err(refusal(
                "no rule maps a TIME of other than microseconds to DuckDB",
            )),
        },
        "timestamp" => match field(payload, "timezone").as_bool() {
            Some(true) => Ok(DatabricksType::Timestamp),
            _ => Ok(DatabricksType::TimestampNtz),
        },
        _ => Err(refusal("no rule maps this type to DuckDB")),
    }
}

/// The fraction digits a cast to `TIME(p)` keeps when `p` is below microseconds and the type names no time zone, `None` for any other type.
pub(crate) fn coarse_time_digits(node: &Value) -> Result<Option<u64>, Refusal> {
    if node.get("data_type").and_then(Value::as_str) != Some("time") {
        return Ok(None);
    }
    let payload = understood(
        node,
        "data_type",
        &["data_type", "precision", "timezone", "spelling"],
    )?;
    if field(payload, "timezone").as_bool() == Some(true) {
        return Ok(None);
    }
    Ok(field(payload, "precision")
        .as_u64()
        .filter(|digits| *digits < TIME_PRECISION))
}

/// A refusal of the cast type `node` names, as statements name the construct.
fn cast_refusal(node: &Value, reason: &str) -> Refusal {
    missing(cast_construct(node), reason.to_owned())
}

/// The key of the cast type `node` names, as statements name the construct.
pub(crate) fn cast_key(node: &Value) -> String {
    cast_construct(node).key()
}

/// The construct of the cast type `node` names.
fn cast_construct(node: &Value) -> Construct {
    let cast_name = serde_json::from_value::<DataType>(node.clone()).map_or_else(
        |_| {
            node.get("data_type")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_ascii_uppercase()
        },
        |parsed| cast_type_name(&parsed),
    );
    Construct::new(ConstructFamily::Cast, &cast_name)
}

/// `DECIMAL(p, s)`, `DECIMAL(p)` meaning scale 0, or plain `DECIMAL(10, 0)`.
fn decimal(precision: Option<u64>, scale: Option<u64>) -> Option<DatabricksType> {
    let (precision, scale) = match (precision, scale) {
        (None, None) => return Some(DEFAULT_DECIMAL),
        (Some(precision), scale) => (precision, scale.unwrap_or(0)),
        (None, Some(_)) => return None,
    };
    match (u8::try_from(precision), u8::try_from(scale)) {
        (Ok(precision), Ok(scale))
            if (1..=MAX_DECIMAL_PRECISION).contains(&precision) && scale <= precision =>
        {
            Some(DatabricksType::Decimal { precision, scale })
        }
        _ => None,
    }
}

/// Whether Databricks recorded a compile-time rejection of `name` called on `arguments`, its argument types as refusals name them.
pub(crate) fn recorded_rejection(name: &str, arguments: &str) -> bool {
    let call = format!("{name}({arguments})");
    RECORDED_REJECTIONS.lines().any(|line| line == call)
}

/// Whether Databricks rejects a cast of `from` to `to` when it compiles the query: BOOLEAN from non-text, non-numeric types, TIME from INT, and BINARY from an integer.
pub(crate) fn rejected_cast(from: DatabricksType, to: DatabricksType) -> bool {
    use DatabricksType as T;
    (to == T::Time && from == T::Int)
        || (to == T::Binary && from.is_integral())
        || (to == T::Boolean
            && (from.is_ansi_interval()
                || matches!(
                    from,
                    T::Binary | T::Date | T::Timestamp | T::TimestampNtz | T::Array(_) | T::Map(..)
                )))
}

/// Whether DuckDB casts every value of `from` to `to` as Databricks does; a decimal of 15 digits becomes DOUBLE by one exact division, an integer becomes FLOAT rounded to nearest as Java's widening does, and an integer too wide for a DECIMAL raises an overflow in both.
pub(crate) fn same_cast(from: DatabricksType, to: DatabricksType) -> bool {
    use DatabricksType as T;
    match (from, to) {
        (T::Null, _) => true,
        (from, to) if from == to => true,
        (from, to) if from.is_integral() && to.is_integral() => true,
        (from, T::Double) if from.is_integral() => true,
        (T::Decimal { precision, .. }, T::Double) => usize::from(precision) <= DOUBLE_EXACT_DIGITS,
        (from, T::Decimal { .. } | T::Float) if from.is_integral() => true,
        (T::Int | T::BigInt | T::SmallInt | T::TinyInt, T::String) => true,
        (T::Decimal { precision, scale }, T::String) => {
            scale <= DECIMAL_PLAIN_SCALE && precision > scale
        }
        (from, T::Boolean) if from.is_integral() => true,
        (T::Decimal { .. }, T::Decimal { .. }) | (T::Float, T::Double) => true,
        (T::Date, T::Timestamp | T::TimestampNtz) | (T::TimestampNtz, T::Timestamp) => true,
        (T::Array(Element::Null), T::Array(_) | T::StructArray(_) | T::NestedArray(_)) => true,
        (T::NestedArray(Element::Null), T::NestedArray(_)) => true,
        (T::Array(from), T::Array(to)) | (T::NestedArray(from), T::NestedArray(to)) => {
            same_cast(from.scalar(), to.scalar())
        }
        (T::Map(Element::Null, Element::Null), T::Map(..)) => true,
        (T::Map(from_key, from_value), T::Map(to_key, to_value)) => {
            from_key == to_key && same_cast(from_value.scalar(), to_value.scalar())
        }
        _ => false,
    }
}

/// How a schema string reads: the type it names, Databricks rejecting it, or a type no rule maps.
pub(crate) enum Schema {
    /// The type the string names.
    Read(DatabricksType),
    /// Text Databricks reads as no type, which it rejects when it compiles the query.
    Rejected,
    /// Why no rule maps the type Databricks reads, or why this reading does not judge the text.
    Unread(String),
}

/// How Databricks folds an argument it reads as a constant string, such as a schema.
pub(crate) enum Folded {
    /// A constant string, or one cast to STRING, and its text.
    Text(String),
    /// A column or NULL, which Databricks rejects when it compiles the query.
    Rejected,
    /// Any other expression, which this reading does not judge.
    Unjudged,
}

/// How Databricks folds `node` where it takes a constant string: the text of a constant string, plainly or cast to STRING; a column or NULL, which it rejects; or another expression.
pub(crate) fn folded_text(node: &Value) -> Folded {
    let inner = match node_kind(node) {
        Some((CAST_KIND, cast))
            if cast.pointer("/to/data_type").and_then(Value::as_str) == Some("string")
                && cast.pointer("/to/length").is_none_or(Value::is_null) =>
        {
            cast.get("this").unwrap_or(&Value::Null)
        }
        _ => node,
    };
    if let Some(text) = constant_text(inner) {
        return Folded::Text(text);
    }
    match node_kind(inner) {
        Some(("column" | "null", _)) => Folded::Rejected,
        _ => Folded::Unjudged,
    }
}

/// The type the schema string `text` names, as Databricks's type parser reads it; with `fields`, text that names no type reads as a list of fields, such as `a INT, b STRING`, making a STRUCT.
pub(crate) fn schema(text: &str, fields: bool) -> Schema {
    if text.trim().is_empty() {
        return Schema::Rejected;
    }
    let upper = text.to_ascii_uppercase();
    if SCHEMA_UNJUDGED.iter().any(|marker| upper.contains(marker)) {
        return Schema::Unread(
            "no rule reads a schema string with a comment, constraint or option".to_owned(),
        );
    }
    let typed = cast_target(text);
    let read = match (typed, fields) {
        (Err(_), true) => cast_target(&format!("STRUCT<{text}>")),
        (typed, _) => typed,
    };
    match read {
        Ok(node) => match databricks_type(&node) {
            Ok(data_type) => Schema::Read(data_type),
            Err(refusal) => Schema::Unread(refusal.reason),
        },
        Err(true) => Schema::Rejected,
        Err(false) => Schema::Unread("the schema string does not parse alone".to_owned()),
    }
}

/// The serialised type of `CAST(NULL AS text)` read alone, or whether the parser's failure is Databricks rejecting the text: a syntax error or a type name Databricks knows none of.
fn cast_target(text: &str) -> Result<Value, bool> {
    let parsed = parse(&format!("SELECT CAST(NULL AS {text})")).map_err(|error| {
        !error.guard
            && (error.syntax || error.message.starts_with(UNKNOWN_TYPE_MESSAGE))
            && !SCHEMA_UNMAPPED_NAMES
                .iter()
                .any(|name| error.message.ends_with(&format!(" {name}")))
    })?;
    if !parsed.gaps.is_empty() {
        return Err(true);
    }
    let [statement] = parsed.statements.as_slice() else {
        return Err(true);
    };
    let tree = serde_json::to_value(statement).map_err(|_| false)?;
    let select = tree.get("select").ok_or(true)?;
    let alone = select.as_object().is_some_and(|fields| {
        fields.iter().all(|(name, value)| {
            SCHEMA_SELECT_FIELDS.contains(&name.as_str())
                || value.is_null()
                || value == &Value::Bool(false)
                || value.as_array().is_some_and(Vec::is_empty)
        })
    });
    match select.pointer("/expressions/0/cast") {
        Some(cast)
            if alone
                && select.pointer("/expressions/1").is_none()
                && cast.get("this") == Some(&serde_json::json!({ "null": null })) =>
        {
            cast.get("to").cloned().ok_or(false)
        }
        _ => Err(true),
    }
}

/// The fields of the function `name`'s schema argument `node`, each of a type `readable` accepts: refused as Databricks refuses a schema that is no string literal or names no type.
pub(crate) fn schema_struct(
    name: &str,
    node: &Value,
    readable: fn(DatabricksType) -> bool,
) -> Result<&'static [StructField], Refusal> {
    match schema_type(name, node, readable, false)? {
        DatabricksType::Struct(fields) => Ok(fields),
        other => Err(refused_function(
            name,
            format!("no rule reads {name} into {}", other.name()),
        )),
    }
}

/// The type the function `name`'s schema argument `node` names: a struct of fields of types `readable` accepts, or, where `collections`, an array of such elements or a map from STRING to such values; refused as Databricks refuses a schema that is no string literal or names no type.
pub(crate) fn schema_type(
    name: &str,
    node: &Value,
    readable: fn(DatabricksType) -> bool,
    collections: bool,
) -> Result<DatabricksType, Refusal> {
    let text = match folded_text(node) {
        Folded::Text(text) => text,
        Folded::Rejected => {
            return Err(outside_function(
                name,
                format!(
                    "Databricks reads {name}'s schema only from a constant string, never a column or NULL"
                ),
            ));
        }
        Folded::Unjudged => {
            return Err(refused_function(
                name,
                format!(
                    "no rule reads {name}'s schema from an expression other than a constant string"
                ),
            ));
        }
    };
    match schema(&text, true) {
        Schema::Read(DatabricksType::Struct(fields))
            if fields.iter().all(|field| readable(field.data_type)) =>
        {
            Ok(DatabricksType::Struct(fields))
        }
        Schema::Read(DatabricksType::Array(element))
            if collections && readable(element.scalar()) =>
        {
            Ok(DatabricksType::Array(element))
        }
        Schema::Read(DatabricksType::Map(Element::String, item))
            if collections && readable(item.scalar()) =>
        {
            Ok(DatabricksType::Map(Element::String, item))
        }
        Schema::Read(other) => Err(refused_function(
            name,
            format!("no rule reads {name} into {}", other.name()),
        )),
        Schema::Rejected => Err(outside_function(
            name,
            format!("Databricks reads no type from the schema '{text}'"),
        )),
        Schema::Unread(reason) => Err(refused_function(name, reason)),
    }
}

/// The wider of two integer types, `None` unless both are integers.
pub(crate) fn wider_integer(left: DatabricksType, right: DatabricksType) -> Option<DatabricksType> {
    match (left.integer_digits(), right.integer_digits()) {
        (Some(left_digits), Some(right_digits)) if left_digits >= right_digits => Some(left),
        (Some(_), Some(_)) => Some(right),
        _ => None,
    }
}

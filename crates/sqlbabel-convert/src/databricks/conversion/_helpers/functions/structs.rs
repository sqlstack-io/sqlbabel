//! Structs: `named_struct(...)`, the interned STRUCT types and a struct written as Databricks returns it.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{bound, quoted_text, typed};
use crate::databricks::conversion::_helpers::functions::numbers::java_digits_text;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, node_kind, refused_function, understood,
};
use crate::databricks::conversion::constants::{
    CONTROL_CHARACTERS, CONTROL_ERROR, DOUBLE_TEXT_DIGITS, DOUBLE_TEXT_ERROR, JAVA_LONG_DOUBLE,
    JAVA_SHORT_DOUBLE, JAVA_SHORTEST_DOUBLE, LAMBDA_DOUBLE, LAMBDA_ELEMENT, RENDERED_ELEMENTS,
    TIMESTAMP_TEXT_ERROR, UNFORMATTED_YEAR_ERROR,
};
use crate::databricks::conversion::models::{
    DatabricksType, Element, Emitted, Literal, StructField,
};
use crate::databricks::text_formats::constants::JAVA_ISO_MILLIS;

/// The lambda parameter a struct's text binds each element of an array field to.
const FIELD_ELEMENT: &str = "field_element";

/// The rewrite of the struct function `name`, `None` when no rewrite handles it.
pub(crate) fn struct_rewrite(name: &str) -> Option<Rewrite> {
    match name {
        "NAMED_STRUCT" => Some(named_struct),
        _ => None,
    }
}

/// The STRUCT type of `fields` in order.
pub(crate) fn struct_type(fields: &[(String, DatabricksType)]) -> DatabricksType {
    DatabricksType::Struct(interned(fields))
}

/// `fields` in order as a struct's fields; each distinct shape is interned once for the process.
pub(crate) fn interned(fields: &[(String, DatabricksType)]) -> &'static [StructField] {
    type Shapes = HashMap<Vec<(String, DatabricksType)>, &'static [StructField]>;
    static SHAPES: OnceLock<Mutex<Shapes>> = OnceLock::new();
    let mut shapes = SHAPES
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    shapes.entry(fields.to_vec()).or_insert_with(|| {
        let leaked: Vec<StructField> = fields
            .iter()
            .map(|(name, data_type)| StructField {
                name: Box::leak(name.clone().into_boxed_str()),
                data_type: *data_type,
            })
            .collect();
        Box::leak(leaked.into_boxed_slice())
    })
}

/// Whether DuckDB writes a field of `data_type` as Databricks writes it inside a struct: a scalar it renders, an array of integers, a map from STRING to integers, or a struct of such fields.
fn rendered_field(data_type: DatabricksType) -> bool {
    matches!(
        data_type,
        DatabricksType::Null
            | DatabricksType::Double
            | DatabricksType::Date
            | DatabricksType::Timestamp
            | DatabricksType::TimestampNtz
    ) || matches!(data_type, DatabricksType::Array(element) if element.scalar().is_integral())
        || matches!(data_type, DatabricksType::Map(Element::String, item) if item.scalar().is_integral())
        || matches!(data_type, DatabricksType::Struct(fields) if !fields.is_empty() && rendered_fields(fields))
        || Element::of(data_type).is_some_and(|element| RENDERED_ELEMENTS.contains(&element))
}

/// Whether DuckDB writes every field of `fields` as Databricks writes it.
pub(crate) fn rendered_fields(fields: &[StructField]) -> bool {
    fields.iter().all(|field| rendered_field(field.data_type))
}

/// `named_struct(name1, value1, ...)`: constant names distinct in any case, and values of any type. A field DuckDB does not write as Databricks does is refused where the struct is written, by the result column or the function writing it.
fn named_struct(values: &[Emitted]) -> Option<Emitted> {
    if values.is_empty() || !values.len().is_multiple_of(2) {
        return None;
    }
    let mut fields: Vec<(String, DatabricksType)> = Vec::new();
    let mut items: Vec<String> = Vec::new();
    for pair in values.chunks(2) {
        let (Some(Literal::Text(name)), value) = (&pair[0].literal, &pair[1]) else {
            return None;
        };
        if fields
            .iter()
            .any(|(seen, _)| seen.eq_ignore_ascii_case(name))
        {
            return None;
        }
        items.push(format!("{}: {}", quoted_text(name), value.sql));
        fields.push((name.clone(), value.data_type));
    }
    Some(typed(
        format!("{{{}}}", items.join(", ")),
        struct_type(&fields),
    ))
}

/// `struct(value, ...)`: each field named by its alias, by its bare column's name, or `colN` by its position.
pub(crate) fn struct_call(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    if args.is_empty() {
        return Err(refused_function(
            name,
            "no rule converts an empty struct".to_owned(),
        ));
    }
    let mut fields: Vec<(String, DatabricksType)> = Vec::new();
    let mut items: Vec<String> = Vec::new();
    for (position, arg) in (1..).zip(args) {
        let (field_name, value) = match node_kind(arg) {
            Some(("alias", payload)) => {
                let alias = understood(payload, "alias", &["this", "alias"])?;
                (
                    identifier(field(alias, "alias"))?,
                    expression(field(alias, "this"), site)?,
                )
            }
            Some(("column", payload))
                if payload.get("table").is_none_or(Value::is_null)
                    && let Some(name) = payload.get("name") =>
            {
                (identifier(name)?, expression(arg, site)?)
            }
            _ => (format!("col{position}"), expression(arg, site)?),
        };
        if !rendered_field(value.data_type) {
            return Err(refused_function(
                name,
                format!(
                    "no rule writes a {} field as Databricks returns it",
                    value.data_type.name()
                ),
            ));
        }
        if fields
            .iter()
            .any(|(seen, _)| seen.eq_ignore_ascii_case(&field_name))
        {
            return Err(refused_function(
                name,
                format!("no rule converts a struct naming `{field_name}` twice"),
            ));
        }
        items.push(format!("{}: {}", quoted_text(&field_name), value.sql));
        fields.push((field_name, value.data_type));
    }
    Ok(typed(
        format!("{{{}}}", items.join(", ")),
        struct_type(&fields),
    ))
}

/// A struct as Databricks returns it: a JSON object of each field's text in order, a DOUBLE as `double_text`, a DATE as `date_text`, a TIMESTAMP as `zulu_timestamp_text` and a TIMESTAMP_NTZ as `local_timestamp_text` write it, a map or struct field as `nested_text` writes it, an array field as a JSON list of each element's text, a NULL field as `null`.
pub(crate) fn struct_text(value: &str, fields: &[StructField]) -> String {
    let member =
        |field: &StructField| format!("struct_extract({value}, {})", quoted_text(field.name));
    let parts: Vec<String> = fields
        .iter()
        .map(|field| {
            let name = serde_json::to_string(field.name).unwrap_or_default();
            if let Some(text) = nested_text(&member(field), field.data_type) {
                return format!(
                    "{} || coalesce({text}, 'null')",
                    quoted_text(&format!("{name}:"))
                );
            }
            if let DatabricksType::Array(_) = field.data_type {
                return format!(
                    "{} || coalesce(CAST(to_json(list_transform({}, lambda {FIELD_ELEMENT}: CAST({FIELD_ELEMENT} AS VARCHAR))) AS VARCHAR), 'null')",
                    quoted_text(&format!("{name}:")),
                    member(field)
                );
            }
            let text = match field.data_type {
                DatabricksType::Double => double_text(&member(field)),
                DatabricksType::Timestamp => {
                    zulu_timestamp_text(&member(field), &raised(TIMESTAMP_TEXT_ERROR))
                }
                DatabricksType::Date => date_text(&member(field)),
                DatabricksType::TimestampNtz => local_timestamp_text(&member(field)),
                _ => format!("CAST({} AS VARCHAR)", member(field)),
            };
            format!(
                "{} || coalesce(CAST(to_json({text}) AS VARCHAR), 'null')",
                quoted_text(&format!("{name}:"))
            )
        })
        .collect();
    let written = format!(
        "CASE WHEN {value} IS NULL THEN NULL ELSE '{{' || {} || '}}' END",
        parts.join(" || ',' || ")
    );
    let checks: Vec<String> = fields
        .iter()
        .filter(|field| field.data_type == DatabricksType::String)
        .map(|field| {
            format!(
                "coalesce(regexp_matches({}, '{CONTROL_CHARACTERS}'), FALSE)",
                member(field)
            )
        })
        .collect();
    match checks.is_empty() {
        true => written,
        false => format!(
            "CASE WHEN {} THEN error('{CONTROL_ERROR}') ELSE {written} END",
            checks.join(" OR ")
        ),
    }
}

/// An array of structs as Databricks returns it: a JSON list of each struct as [`struct_text`] writes it, a NULL element as `null`.
pub(crate) fn struct_array_text(array: &str, fields: &[StructField]) -> String {
    format!(
        "CASE WHEN {array} IS NULL THEN NULL ELSE '[' || array_to_string(list_transform({array}, \
         lambda {e}: coalesce({}, 'null')), ',') || ']' END",
        struct_text(LAMBDA_ELEMENT, fields),
        e = LAMBDA_ELEMENT
    )
}

/// `text`, the text of the DATE or TIMESTAMP `value`, for NULL or a `year`, counted astronomically, from 1 to 9999; any other year raises.
pub(crate) fn year_written(value: &str, year: &str, text: &str) -> String {
    format!(
        "CASE WHEN {value} IS NULL OR {year} BETWEEN 1 AND 9999 THEN {text} \
         ELSE CAST(error('{UNFORMATTED_YEAR_ERROR}') AS VARCHAR) END"
    )
}

/// A DATE as Databricks writes it, `yyyy-MM-dd`, NULL for NULL; a year outside 1 to 9999 raises, as no rule shows Databricks writing it.
pub(crate) fn date_text(value: &str) -> String {
    year_written(
        value,
        &format!("year({value})"),
        &format!("CAST({value} AS VARCHAR)"),
    )
}

/// A TIMESTAMP as Spark's CSV and JSON writers write it in a session at offset zero, to the millisecond with a `Z`, NULL for NULL; in a session at another offset it raises `unwritten`, as no recording shows it, and a year in UTC outside 1 to 9999 raises, as no rule shows Databricks writing it.
pub(crate) fn zulu_timestamp_text(value: &str, unwritten: &str) -> String {
    year_written(
        value,
        &format!("year({value} AT TIME ZONE 'UTC')"),
        &format!(
            "CASE WHEN timezone_hour({value}) <> 0 OR timezone_minute({value}) <> 0 THEN {unwritten} \
             ELSE strftime({value}, '{JAVA_ISO_MILLIS}') || 'Z' END"
        ),
    )
}

/// A map from STRING to integers or a struct field as Databricks writes it inside a struct: a JSON object of each key and its value's text, raising for a key holding a control character as a STRING field does; a struct as [`struct_text`] writes it. `None` for any other type.
fn nested_text(value: &str, data_type: DatabricksType) -> Option<String> {
    match data_type {
        DatabricksType::Map(Element::String, _) => Some(format!(
            "CASE WHEN coalesce(list_bool_or(list_transform(map_keys({value}), lambda {FIELD_ELEMENT}: regexp_matches({FIELD_ELEMENT}, '{CONTROL_CHARACTERS}'))), FALSE) \
             THEN error('{CONTROL_ERROR}') ELSE CAST(to_json(CAST({value} AS MAP(VARCHAR, VARCHAR))) AS VARCHAR) END"
        )),
        DatabricksType::Struct(fields) => Some(struct_text(value, fields)),
        _ => None,
    }
}

/// A TIMESTAMP_NTZ as Spark's JSON writer writes it, to the millisecond without a zone, NULL for NULL; a year outside 1 to 9999 raises, as no rule shows Databricks writing it.
fn local_timestamp_text(value: &str) -> String {
    year_written(
        value,
        &format!("year({value})"),
        &format!("strftime({value}, '{JAVA_ISO_MILLIS}')"),
    )
}

/// A DOUBLE as Databricks writes it in a struct field or a CSV line, Java's Double.toString text of NaN, Infinity, a zero, or a value in JAVA_SHORTEST_DOUBLE or from JAVA_LONG_DOUBLE of at most DOUBLE_TEXT_DIGITS digits, and at most JAVA_SHORT_DOUBLE digits from its bound; any other raises, as JDK 17 may write it with other digits.
pub(crate) fn double_text(value: &str) -> String {
    let (low, high) = JAVA_SHORTEST_DOUBLE;
    let (short_from, short_digits) = JAVA_SHORT_DOUBLE;
    let d = LAMBDA_DOUBLE;
    let unwritten = raised(DOUBLE_TEXT_ERROR);
    let digits = java_digits_text(d, "DOUBLE", DOUBLE_TEXT_DIGITS);
    bound(
        value,
        d,
        &format!(
            "CASE WHEN {d} IS NULL THEN NULL WHEN isnan({d}) THEN 'NaN' \
             WHEN isinf({d}) THEN (CASE WHEN {d} > 0 THEN 'Infinity' ELSE {unwritten} END) \
             WHEN {d} = 0 THEN (CASE WHEN signbit({d}) THEN '-0.0' ELSE '0.0' END) \
             WHEN abs({d}) < {low} OR (abs({d}) >= {high} AND abs({d}) < {JAVA_LONG_DOUBLE}) \
             OR (abs({d}) >= {short_from} AND CAST(printf('%.{}e', abs({d})) AS DOUBLE) <> abs({d})) THEN {unwritten} \
             ELSE coalesce((CASE WHEN {d} < 0 THEN '-' ELSE '' END) || ({digits}), {unwritten}) END",
            short_digits - 1
        ),
    )
}

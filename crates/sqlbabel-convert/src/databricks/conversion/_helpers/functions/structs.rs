//! Structs: `named_struct(...)`, the interned STRUCT types and a struct written as Databricks returns it.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, node_kind, refused_function, understood,
};
use crate::databricks::conversion::constants::{
    CONTROL_CHARACTERS, CONTROL_ERROR, LAMBDA_ELEMENT, NTZ_FIELD_ERROR, NTZ_FIELD_FORMAT,
    RENDERED_ELEMENTS,
};
use crate::databricks::conversion::models::{
    DatabricksType, Element, Emitted, Literal, StructField,
};

/// The rewrite of the struct function `name`, `None` when no rewrite handles it.
pub(crate) fn struct_rewrite(name: &str) -> Option<Rewrite> {
    match name {
        "NAMED_STRUCT" => Some(named_struct),
        _ => None,
    }
}

/// The STRUCT type of `fields` in order; each distinct shape is interned once for the process.
pub(crate) fn struct_type(fields: &[(String, DatabricksType)]) -> DatabricksType {
    type Shapes = HashMap<Vec<(String, DatabricksType)>, &'static [StructField]>;
    static SHAPES: OnceLock<Mutex<Shapes>> = OnceLock::new();
    let mut shapes = SHAPES
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let interned: &'static [StructField] = shapes.entry(fields.to_vec()).or_insert_with(|| {
        let leaked: Vec<StructField> = fields
            .iter()
            .map(|(name, data_type)| StructField {
                name: Box::leak(name.clone().into_boxed_str()),
                data_type: *data_type,
            })
            .collect();
        Box::leak(leaked.into_boxed_slice())
    });
    DatabricksType::Struct(interned)
}

/// Whether DuckDB writes a field of `data_type` as Databricks writes it inside a struct.
fn rendered_field(data_type: DatabricksType) -> bool {
    matches!(
        data_type,
        DatabricksType::Null | DatabricksType::TimestampNtz
    ) || Element::of(data_type).is_some_and(|element| RENDERED_ELEMENTS.contains(&element))
}

/// Whether DuckDB writes every field of `fields` as Databricks writes it.
pub(crate) fn rendered_fields(fields: &[StructField]) -> bool {
    fields.iter().all(|field| rendered_field(field.data_type))
}

/// A struct field's JSON as Databricks writes it: a TIMESTAMP_NTZ to the millisecond, raising below it or outside four-digit years, any other value as its text; `null` for NULL.
fn field_text(member: &str, data_type: DatabricksType) -> String {
    match data_type {
        DatabricksType::TimestampNtz => format!(
            "CASE WHEN {member} IS NULL THEN 'null' \
             WHEN microsecond({member}) % 1000 <> 0 OR year({member}) NOT BETWEEN 1000 AND 9999 \
             THEN error('{NTZ_FIELD_ERROR}') ELSE '\"' || strftime({member}, '{NTZ_FIELD_FORMAT}') || '\"' END"
        ),
        _ => format!("coalesce(CAST(to_json(CAST({member} AS VARCHAR)) AS VARCHAR), 'null')"),
    }
}

/// `named_struct(name1, value1, ...)`: constant names distinct in any case, and values DuckDB writes as Databricks does.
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
        if !rendered_field(value.data_type)
            || fields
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

/// `arrays_zip(a, ...)` of bare array columns: an array of structs whose `i`-th holds each array's `i`-th element, named after its column, padded with NULLs to the longest array, and NULL when any array is NULL.
pub(crate) fn arrays_zip(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let refusal = |reason: &str| refused_function(name, reason.to_owned());
    if args.is_empty() {
        return Err(refusal("no rule converts ARRAYS_ZIP of no arrays"));
    }
    let mut fields: Vec<(String, DatabricksType)> = Vec::new();
    let mut arrays: Vec<String> = Vec::new();
    for arg in args {
        let Some(("column", payload)) = node_kind(arg) else {
            return Err(refusal(
                "no rule names an ARRAYS_ZIP field after an argument that is no bare column",
            ));
        };
        let (Some(column), true) = (
            payload.get("name"),
            payload.get("table").is_none_or(Value::is_null),
        ) else {
            return Err(refusal(
                "no rule names an ARRAYS_ZIP field after a qualified column",
            ));
        };
        let field_name = identifier(column)?;
        let value = expression(arg, site)?;
        let DatabricksType::Array(element) = value.data_type else {
            return Err(refusal("ARRAYS_ZIP converts only arrays"));
        };
        if !RENDERED_ELEMENTS.contains(&element) {
            return Err(refused_function(
                name,
                format!(
                    "no rule writes an ARRAYS_ZIP field of {} as Databricks returns it",
                    element.scalar().name()
                ),
            ));
        }
        if fields
            .iter()
            .any(|(seen, _)| seen.eq_ignore_ascii_case(&field_name))
        {
            return Err(refused_function(
                name,
                format!("no rule converts ARRAYS_ZIP naming `{field_name}` twice"),
            ));
        }
        fields.push((field_name, element.scalar()));
        arrays.push(value.sql);
    }
    let DatabricksType::Struct(interned) = struct_type(&fields) else {
        return Err(refusal("no rule types the zipped struct"));
    };
    let items: Vec<String> = (1..)
        .zip(&fields)
        .map(|(position, (field_name, _))| {
            format!("{}: {LAMBDA_ELEMENT}[{position}]", quoted_text(field_name))
        })
        .collect();
    let nulls: Vec<String> = arrays
        .iter()
        .map(|array| format!("{array} IS NULL"))
        .collect();
    Ok(typed(
        format!(
            "(CASE WHEN {} THEN NULL ELSE list_transform(list_zip({}), lambda {LAMBDA_ELEMENT}: {{{}}}) END)",
            nulls.join(" OR "),
            arrays.join(", "),
            items.join(", ")
        ),
        DatabricksType::Array(Element::Struct(interned)),
    ))
}

/// A struct as Databricks returns it: a JSON object of each field's text in order, a NULL field as `null`.
pub(crate) fn struct_text(value: &str, fields: &[StructField]) -> String {
    let member =
        |field: &StructField| format!("struct_extract({value}, {})", quoted_text(field.name));
    let parts: Vec<String> = fields
        .iter()
        .map(|field| {
            let name = serde_json::to_string(field.name).unwrap_or_default();
            format!(
                "{} || {}",
                quoted_text(&format!("{name}:")),
                field_text(&member(field), field.data_type)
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

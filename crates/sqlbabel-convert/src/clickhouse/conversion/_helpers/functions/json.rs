//! Flat compact JSON, with the first matching key and the original spelling of each scalar.

use serde_json::Value;
use sqlbabel_blocks::steps::models::{ElementKind, ScalarOperand};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::expressions::literals::raise;
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{
    field as tree_field, node_kind, outside_function, understood,
};
use crate::clickhouse::conversion::constants::{JSON_SCALAR, UNREAD_TEXT_ERROR};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// Bind only the explicit cast of a physical column, never a stored Dynamic or a computed expression.
pub(crate) fn dynamic_value(
    name: &str,
    inputs: &[Value],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let outside = || {
        outside_function(
            name,
            format!("{name} requires a direct UInt8 column cast to Dynamic"),
        )
    };
    let [arg, options @ ..] = inputs else {
        return Err(outside());
    };
    let Some(("cast", payload)) = node_kind(arg) else {
        return Err(outside());
    };
    let cast = understood(payload, "cast", &["this", "to"])?;
    let input = tree_field(cast, "this");
    if tree_field(cast, "to")
        != &serde_json::json!({"data_type":"clickhouse","clickhouse_type":{"name":"Dynamic"}})
        || !matches!(node_kind(input), Some(("column", _)))
    {
        return Err(outside());
    }
    let value = expression(input, site)?;
    let ClickHouseType::Integer { signed, bits } = value.data_type else {
        return Err(outside());
    };
    let requested = match options {
        [] => None,
        [option] if matches!(node_kind(option), Some(("literal", _))) => {
            let Some(Literal::Text(text)) = expression(option, site)?.literal else {
                return Err(outside());
            };
            Some(text)
        }
        _ => return Err(outside()),
    };
    let ty = ScalarOperand {
        kind: ElementKind::Integer { signed, bits },
        nullable: value.nullable,
    };
    let sql = ty
        .dynamic_value(name, &value.sql, requested.as_deref(), site.log)
        .ok_or_else(outside)?;
    let (result, nullable) = match name {
        "dynamicElement" => (value.data_type, true),
        "dynamicType" => (ClickHouseType::String, false),
        _ => (ClickHouseType::Bool, false),
    };
    Ok(Emitted::typed(sql, result, nullable))
}

/// Restrict the input before extracting fields: simpleJSON searches nested objects too, unlike JSONExtract.
pub(crate) fn json_call(name: &str, value: &Emitted, args: &[Emitted]) -> Option<Emitted> {
    let x = &value.sql;
    let member = format!(r#""[A-Za-z_][A-Za-z_0-9]*":{JSON_SCALAR}"#);
    let object = format!(r"\{{(?:{member}(?:,{member})*)?\}}");
    let array = format!(r"\[(?:{JSON_SCALAR}(?:,{JSON_SCALAR})*)?\]");
    let valid = format!("regexp_full_match({x}, '{object}|{array}')");
    let mut nullable = value.nullable;
    let mut domain = valid.clone();
    let length =
        format!("CASE WHEN {x} IN ('[]', '{{}}') THEN 0 ELSE len(string_split({x}, ',')) END");
    let (result, sql) = match (name, args) {
        ("JSONLength", []) => (ClickHouseType::integer(false, 64), length),
        ("JSONArrayLength" | "JSON_ARRAY_LENGTH", []) => {
            nullable = true;
            (
                ClickHouseType::integer(false, 64),
                format!("CASE WHEN starts_with({x}, '[') THEN {length} END"),
            )
        }
        ("isValidJSON", []) => {
            domain = format!(
                "({valid} OR {x} = '' OR regexp_full_match({x}, '[a-zA-Z]+') AND {x} NOT IN ('true', 'false', 'null'))"
            );
            (ClickHouseType::integer(false, 8), valid)
        }
        _ => {
            let field = field(name, x, args)?;
            if matches!(
                field.0,
                ClickHouseType::Float64 | ClickHouseType::Integer { bits: 64, .. }
            ) {
                domain = format!(r#"({domain} AND NOT regexp_matches({x}, ':" *(nan|inf)', 'i'))"#);
            }
            field
        }
    };
    let failure = raise(UNREAD_TEXT_ERROR, &result);
    let ty = result.duckdb_name();
    Some(Emitted::typed(
        format!(
            "CASE WHEN {x} IS NULL THEN NULL WHEN {domain} THEN CAST(({sql}) AS {ty}) ELSE {failure} END"
        ),
        result,
        nullable,
    ))
}

/// A single named field or a single `$.key` path. Keys cannot contain regex syntax.
fn field(name: &str, x: &str, args: &[Emitted]) -> Option<(ClickHouseType, String)> {
    let (base, flag) = match name.strip_suffix("CaseInsensitive") {
        Some(base) if base.starts_with("JSONExtract") => (base, ", 'i'"),
        Some(_) => return None,
        None => (name, ""),
    };
    let key = match (base, args) {
        ("JSONExtract", [key, ty]) if matches!(&ty.literal,Some(Literal::Text(s)) if s=="Int64") => {
            key
        }
        ("JSONExtract", _) => return None,
        (_, [key]) => key,
        _ => return None,
    };
    let Some(Literal::Text(key)) = &key.literal else {
        return None;
    };
    if args
        .iter()
        .any(|arg| arg.nullable || arg.data_type != ClickHouseType::String)
    {
        return None;
    }
    let key = match base {
        "JSON_QUERY" | "JSON_EXISTS" | "JSON_VALUE" => key.strip_prefix("$.")?,
        _ => key.as_str(),
    };
    if !key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return None;
    }
    let raw = format!(r#"regexp_extract({x}, '"{key}":({JSON_SCALAR})', 1{flag})"#);
    let text = format!(r#"trim({raw}, '"')"#);
    let string = ClickHouseType::String;
    let boolean = ClickHouseType::integer(false, 8);
    let signed = ClickHouseType::integer(true, 64);
    Some(match base {
        "JSONHas" | "simpleJSONHas" | "visitParamHas" | "JSON_EXISTS" => {
            (boolean, format!("{raw} <> ''"))
        }
        "JSON_QUERY" => (
            string,
            format!("CASE WHEN {raw} = '' THEN '' ELSE '[' || {raw} || ']' END"),
        ),
        "JSON_VALUE" => (string, text),
        "JSONExtractRaw" | "simpleJSONExtractRaw" | "visitParamExtractRaw" => (string, raw),
        "simpleJSONExtractString" | "visitParamExtractString" => (
            string,
            format!(r#"CASE WHEN starts_with({raw}, '"') THEN {text} ELSE '' END"#),
        ),
        "JSONExtractString" => (
            string,
            format!("CASE WHEN {raw} = 'null' THEN '' ELSE {text} END"),
        ),
        "simpleJSONExtractBool" | "visitParamExtractBool" => (boolean, format!("{raw} = 'true'")),
        "JSONExtractBool" => (
            boolean,
            format!("{raw} = 'true' OR coalesce(TRY_CAST({raw} AS BIGINT), 0) <> 0"),
        ),
        "JSONExtract" => (
            signed,
            format!(
                "CASE WHEN {raw} = 'true' THEN 1 ELSE coalesce(TRY_CAST({text} AS BIGINT), 0) END"
            ),
        ),
        "JSONExtractInt" | "simpleJSONExtractInt" | "visitParamExtractInt" => {
            (signed, format!("coalesce(TRY_CAST({text} AS BIGINT), 0)"))
        }
        "JSONExtractUInt" | "simpleJSONExtractUInt" | "visitParamExtractUInt" => (
            ClickHouseType::integer(false, 64),
            format!("greatest(coalesce(TRY_CAST({text} AS BIGINT), 0), 0)"),
        ),
        "JSONExtractFloat" | "simpleJSONExtractFloat" | "visitParamExtractFloat" => (
            ClickHouseType::Float64,
            format!("coalesce(TRY_CAST({text} AS BIGINT), 0)"),
        ),
        _ => return None,
    })
}

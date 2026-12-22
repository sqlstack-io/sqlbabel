//! Arrays written by the registered JSON output wrapper, with no intermediate JSON coercion.

use serde_json::Value;
use sqlbabel_blocks::arrays::main::json_array_range::json_array_range;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::inline_text::texts;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::patterns::regex_call;
use crate::duckdb::conversion::_helpers::databricks::positions::tokens;
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::variance::bounded_integer;
use crate::duckdb::conversion::_helpers::databricks::variant_documents::invalid;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::understood;
use crate::duckdb::conversion::constants::MAX_ARRAY_SIZE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn small_column(col: &Value, input: &Input) -> Result<(String, String), Refusal> {
    let key = bounded_integer(col, input)?;
    let (_, rows) = input
        .cast_values
        .iter()
        .find(|(name, _)| *name == key)
        .ok_or_else(invalid)?;
    if !rows
        .iter()
        .flatten()
        .all(|n| n.abs() <= (MAX_ARRAY_SIZE / 4) as f64)
    {
        return Err(invalid());
    }
    Ok((qualified(col)?, format!("CAST(`{key}` AS BIGINT)")))
}

fn argument(node: &Value, input: &Input) -> Result<(String, String), Refusal> {
    let value = &node["named_argument"]["value"]["cast"]["this"];
    if let Some(n) = integer(value) {
        if n.unsigned_abs() > MAX_ARRAY_SIZE / 4 {
            return Err(invalid());
        }
        return Ok((n.to_string(), format!("{n}L")));
    }
    let inner = &value["cast"]["this"];
    let (source, sql) = if let Some(col) = inner.get("column") {
        small_column(col, input)?
    } else if let Some(n) = integer(&inner["cast"]["this"]) {
        let DuckdbType::Decimal {
            precision,
            scale: 0,
        } = target_type(&inner["cast"]["to"])?
        else {
            return Err(invalid());
        };
        if n.unsigned_abs() > MAX_ARRAY_SIZE / 4
            || n.unsigned_abs().to_string().len() > usize::from(precision)
        {
            return Err(invalid());
        }
        (
            format!("CAST({n} AS DECIMAL({precision},0))"),
            format!("{n}L"),
        )
    } else {
        let add = &inner["cast"]["this"]["paren"]["this"]["add"];
        let (col, sql) = small_column(&add["left"]["cast"]["this"]["column"], input)?;
        let n = integer(&add["right"]["cast"]["this"]).ok_or_else(invalid)?;
        if n.unsigned_abs() > MAX_ARRAY_SIZE / 4 {
            return Err(invalid());
        }
        (
            format!(
                "CAST((CAST({col} AS DECIMAL(38,0)) + CAST({n} AS DECIMAL(38,0))) AS DECIMAL(38,0))"
            ),
            format!("({sql} + {n}L)"),
        )
    };
    Ok((format!("CAST({source} AS BIGINT)"), sql))
}

fn range(expr: &Value, input: &Input, log: &ProvenanceLog) -> Result<String, Refusal> {
    let pack = &expr["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0];
    let args = &pack["function"]["args"];
    let (lo, a) = argument(&args[0], input)?;
    let (hi, b) = argument(&args[1], input)?;
    let (step, s) = argument(&args[2], input)?;
    let (expected, ids) = identify_raises(&json_array_range((&lo, &hi, &step), log));
    let [id] = ids.as_slice() else {
        return Err(invalid());
    };
    if !matches_formula(expr, &expected)? {
        return Err(invalid());
    }
    Ok(format!(
        "CASE WHEN {a} IS NULL OR {b} IS NULL OR {s} IS NULL THEN NULL WHEN {s} = 0 THEN CAST(RAISE_ERROR('sqlbabel:100050#{id}: step size cannot be zero') AS STRING) WHEN ({s} > 0 AND {a} < {b}) OR ({s} < 0 AND {a} > {b}) THEN TO_JSON(SEQUENCE({a}, {b} - IF({s} > 0, 1L, -1L), {s})) ELSE '[]' END"
    ))
}

pub(super) fn array_text(
    expr: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    if expr.get("subscript").is_some() {
        return range(expr, input, log);
    }
    let value = if let Some(cast) = expr.get("cast") {
        understood(cast, "cast", &["this", "to"])?;
        if target_type(&cast["to"])? != DuckdbType::Json {
            return Err(invalid());
        }
        &cast["this"]
    } else {
        expr
    };
    let (op, [arg]) = scalar(&value["function"])? else {
        return Err(invalid());
    };
    if !matches!(op.as_str(), "to_json") {
        return Err(invalid());
    }
    let source = arg
        .pointer("/subscript/this/function/args/0/array/expressions/0/function/args/0")
        .unwrap_or(&arg["function"]["args"][0]);
    if texts(source, input).ok_or_else(invalid)?.iter().any(|s| {
        s.chars().any(char::is_control) || s.contains(['\u{2028}', '\u{2029}', '\u{feff}'])
    }) {
        return Err(invalid());
    }
    if let Some(sql) = tokens(arg, input, log)? {
        return Ok(format!("TO_JSON({sql})"));
    }
    let (op, args) = scalar(&arg["function"])?;
    if !matches!(op.as_str(), "regexp_extract_all")
        || !matches!(args, [base, _, _] if base.get("column").is_some())
    {
        return Err(invalid());
    }
    let (sql, _) = regex_call(&op, args, input, log)?;
    Ok(format!("TO_JSON({sql})"))
}

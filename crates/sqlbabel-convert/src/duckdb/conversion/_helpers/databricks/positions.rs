//! One-based character positions and aligned byte searches.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, string_literal};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::inline_text::texts;
use crate::duckdb::conversion::_helpers::databricks::moments::{
    formula, matches_formula, qualified, same,
};
use crate::duckdb::conversion::constants::TEXT_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

const BYTE_POSITION_DIGITS: u8 = (i32::MAX / 3).ilog10() as u8 + 1;

const SEARCH: &str = "list_transform([struct_pack(n := NULL, h := NULL, p := NULL)], \
    lambda s: CASE WHEN s['p'] IS NOT NULL AND s['h'] IS NOT NULL AND s['n'] IS NOT NULL \
    THEN list_transform([greatest(s['p'], 1)], \
    lambda f: list_transform([strpos(substr(s['h'], f), s['n'])], \
    lambda i: CASE WHEN i = 0 OR f > greatest(length(s['h']), 1) THEN 0 ELSE i + f - 1 END)[1])[1] END)[1]";

const TAIL: &str = "list_transform([struct_pack(t := NULL, s := NULL)], lambda p: \
    list_transform([struct_pack(t := p['t'], s := (CASE WHEN p['s'] < -2147483647 \
    THEN -2147483647 WHEN p['s'] > 2147483647 THEN 2147483647 ELSE p['s'] END))], \
    lambda q: CASE WHEN q['s'] < 0 AND -q['s'] > length(q['t']) THEN '' \
    ELSE substring(q['t'], (CASE WHEN q['s'] = 0 THEN 1 ELSE q['s'] END)) END)[1])[1]";

/// Bind just the input slots. Every other field, including the lambda and index, must match.
fn inputs<'a>(node: &'a Value, template: &str) -> Result<Option<Vec<&'a Value>>, Refusal> {
    let path = "/subscript/this/function/args/0/array/expressions/0/function/args";
    let Some(args) = node.pointer(path).and_then(Value::as_array) else {
        return Ok(None);
    };
    if args
        .first()
        .is_none_or(|first| first.get("named_argument").is_none())
    {
        return Ok(None);
    }
    let mut expected = formula(template)?;
    let Some(slots) = expected.pointer_mut(path).and_then(Value::as_array_mut) else {
        return Ok(None);
    };
    if args.len() != slots.len() {
        return Ok(None);
    }
    let mut values: Vec<&Value> = Vec::new();
    for (arg, slot) in args.iter().zip(slots) {
        let value = &arg["named_argument"]["value"];
        slot["named_argument"]["value"] = value.clone();
        values.push(value);
    }
    Ok(same(node, &expected).then_some(values))
}

pub(super) fn tail(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let args = inputs(node, TAIL)?;
    let Some([text, start]) = args.as_deref() else {
        return Ok(None);
    };
    let _rule = log.rule(TEXT_RULE);
    let (s, DuckdbType::Varchar) = expression(text, input, log)? else {
        return Ok(None);
    };
    let (p, DuckdbType::BIGINT) = expression(start, input, log)? else {
        return Ok(None);
    };
    Ok(Some(format!(
        "CASE WHEN {p} < -LENGTH({s}) OR {p} > LENGTH({s}) THEN '' ELSE SUBSTRING({s}, CAST(IF({p} = 0, 1, {p}) AS INT)) END"
    )))
}

pub(super) fn search(
    node: &Value,
    precision: u8,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    if precision >= BYTE_POSITION_DIGITS
        && let Ok((op, [haystack, needle])) = scalar(&node["function"])
        && matches!(op.as_str(), "strpos")
        && let Some(h) = byte_string(haystack, input, log)?
        && let Some(n) = byte_string(needle, input, log)?
    {
        let _rule = log.rule(TEXT_RULE);
        return Ok(Some(format!("((INSTR({h}, {n}) + 2L) DIV 3)")));
    }
    let args = inputs(node, SEARCH)?;
    let Some([needle, haystack, start]) = args.as_deref() else {
        return Ok(None);
    };
    let Some(values) = texts(haystack, input) else {
        return Ok(None);
    };
    if values
        .iter()
        .any(|v| v.len().max(1).to_string().len() > usize::from(precision))
    {
        return Ok(None);
    }
    let _rule = log.rule(TEXT_RULE);
    let (h, _) = expression(haystack, input, log)?;
    let (n, DuckdbType::Varchar) = expression(needle, input, log)? else {
        return Ok(None);
    };
    let (p, DuckdbType::BIGINT) = expression(start, input, log)? else {
        return Ok(None);
    };
    let f = format!("GREATEST({p}, 1L)");
    let i = format!("INSTR(SUBSTRING({h}, CAST({f} AS INT)), {n})");
    Ok(Some(format!(
        "CASE WHEN {p} IS NULL OR {h} IS NULL OR {n} IS NULL THEN NULL WHEN {p} > 4294967295L THEN RAISE_ERROR('Substring offset outside of supported range') WHEN {f} > GREATEST(LENGTH({h}), 1) THEN 0 WHEN {i} = 0 THEN 0 ELSE {i} + {f} - 1 END"
    )))
}

/// Delimit every hex byte so matches cannot start on the low nibble.
fn byte_string(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let arg = &node["function"]["args"][0]["function"]["args"][0]["function"]["args"][0]["function"]
        ["args"][0];
    let Some(column) = arg.get("column") else {
        return Ok(None);
    };
    let source = qualified(column)?;
    let expected = format!(
        "array_to_string(list_transform(regexp_extract_all(hex({source}), '..'), lambda b: chr(57344 + CAST('0x' || b AS INTEGER))), '')"
    );
    if !matches_formula(node, &expected)? {
        return Ok(None);
    }
    let (sql, DuckdbType::Blob) = expression(arg, input, log)? else {
        return Ok(None);
    };
    Ok(Some(format!(
        "REGEXP_REPLACE(HEX({sql}), '(..)', {})",
        string_literal(":$1")
    )))
}

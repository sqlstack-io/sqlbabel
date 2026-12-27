//! One-based character positions and aligned byte searches.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, string_literal};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::inline_text::texts;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::support::recognition::parsed_expression as formula;
use crate::duckdb::conversion::constants::TEXT_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};
use sqlbabel_blocks::steps::main::same::same;

const BYTE_POSITION_DIGITS: u8 = (i32::MAX / 3).ilog10() as u8 + 1;
const PAIR: &str = "/subscript/this/function/args/0/array/expressions/0/function/args";
const TOKEN: &str = "list_transform([row(NULL, NULL)], lambda p: list_filter(CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL WHEN p[2] = '' THEN [p[1]] ELSE string_split_regex(p[1], '[' || regexp_escape(p[2]) || ']') END, lambda t: t <> ''))[1]";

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
    let Some(args) = node.pointer(PAIR).and_then(Value::as_array) else {
        return Ok(None);
    };
    if args
        .first()
        .is_none_or(|first| first.get("named_argument").is_none())
    {
        return Ok(None);
    }
    let mut expected = formula(template)?;
    let Some(slots) = expected.pointer_mut(PAIR).and_then(Value::as_array_mut) else {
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

pub(super) fn slice(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    if let Some((s, n, op)) = edge(node, input, log, false)? {
        return Ok(Some(format!("{op}({s}, {n})")));
    }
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

fn edge(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
    binary: bool,
) -> Result<Option<(String, String, String)>, Refusal> {
    let call = &node["subscript"]["this"]["function"]["args"][1]["lambda"]["body"]["function"];
    let Some(op @ ("left" | "right")) = call["name"].as_str() else {
        return Ok(None);
    };
    let template = format!(
        "list_transform([struct_pack(t := NULL, n := NULL)], lambda p: {op}(p['t'], (CASE WHEN p['n'] < 0 THEN 0 WHEN p['n'] > 2147483647 THEN 2147483647 ELSE p['n'] END)))[1]"
    );
    let args = inputs(node, &template)?;
    let Some([text, count]) = args.as_deref() else {
        return Ok(None);
    };
    let _rule = log.rule(TEXT_RULE);
    let s = if binary {
        let Some(bytes) = byte_source(text, input, log)? else {
            return Ok(None);
        };
        bytes
    } else {
        let (s, DuckdbType::Varchar) = expression(text, input, log)? else {
            return Ok(None);
        };
        s
    };
    let (n, DuckdbType::BIGINT) = expression(count, input, log)? else {
        return Ok(None);
    };
    let length = format!(
        "CAST(CASE WHEN {n} < 0 THEN 0 WHEN {n} > LENGTH({s}) THEN LENGTH({s}) ELSE {n} END AS INT)"
    );
    Ok(Some((s, length, op.to_ascii_uppercase())))
}

pub(super) fn binary_edge(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let path = "/function/args/0/function/args/0/function/args/0/function/args/0";
    let Some(inner) = node.pointer(path) else {
        return Ok(None);
    };
    let Some((s, n, op)) = edge(inner, input, log, true)? else {
        return Ok(None);
    };
    let mut expected = formula(
        "unhex(array_to_string(list_transform(regexp_extract_all(NULL, '.'), lambda c: lpad(hex(unicode(c) - 57344), 2, '0')), ''))",
    )?;
    let Some(slot) = expected.pointer_mut(path) else {
        return Ok(None);
    };
    *slot = inner.clone();
    if !same(node, &expected) {
        return Ok(None);
    }
    let start = match op.as_str() {
        "LEFT" => "1".to_owned(),
        _ => format!("LENGTH({s}) - {n} + 1"),
    };
    Ok(Some(format!("SUBSTRING({s}, {start}, {n})")))
}

pub(super) fn tokens(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let Some(items) = node.pointer(PAIR).and_then(Value::as_array) else {
        return Ok(None);
    };
    let [text, delimiter] = items.as_slice() else {
        return Ok(None);
    };
    let mut expected = formula(TOKEN)?;
    let Some(slot) = expected.pointer_mut(PAIR) else {
        return Ok(None);
    };
    *slot = Value::Array(items.clone());
    if !same(node, &expected) || texts(text, input).is_none() {
        return Ok(None);
    }
    let Some(delimiters) = texts(delimiter, input) else {
        return Ok(None);
    };
    let _rule = log.rule(TEXT_RULE);
    let (s, DuckdbType::Varchar) = expression(text, input, log)? else {
        return Ok(None);
    };
    let (d, _) = expression(delimiter, input, log)?;
    if delimiters.is_empty() {
        return Ok(Some("CAST(NULL AS ARRAY<STRING>)".to_owned()));
    }
    let mut sql = format!("CASE {d}");
    for value in delimiters {
        let split = if value.is_empty() {
            format!("IF({s} IS NULL, NULL, ARRAY({s}))")
        } else {
            let class = value
                .chars()
                .map(|c| format!("\\x{{{:X}}}", c as u32))
                .collect::<String>();
            format!("SPLIT({s}, r'[{class}]', -1)")
        };
        sql.push_str(&format!(" WHEN {} THEN {split}", string_literal(value)));
    }
    Ok(Some(format!("FILTER({sql} END, token -> token <> '')")))
}

/// Delimit every hex byte so matches cannot start on the low nibble.
fn byte_string(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    Ok(byte_source(node, input, log)?.map(|sql| {
        format!(
            "REGEXP_REPLACE(HEX({sql}), '(..)', {})",
            string_literal(":$1")
        )
    }))
}

fn byte_source(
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
    Ok(Some(sql))
}

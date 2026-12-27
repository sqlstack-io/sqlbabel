//! Inspect the type at a constant path of each literal document, keeping missing paths distinct from JSON null.

use serde_json::Value;
use sqlbabel_blocks::semi_structured::models::TypedSource;
use sqlbabel_blocks::variants::main::json_typed_text::json_typed_text;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{name, string_literal};
use crate::duckdb::conversion::_helpers::databricks::fixtures::positional_rows;
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::json_types::{numeric_kind, site, supported};
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::query::{bind_input, order_and_limit};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::json_literals::{Node, document, located};
use crate::duckdb::conversion::_helpers::expressions::temporal::{
    calendar_date, naive_instant, zoned_instant,
};
use crate::duckdb::conversion::_helpers::support::recognition::parsed_expression as formula;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, outside, understood};
use crate::duckdb::conversion::constants::{
    INT64_DECIMAL_WIDTH, JSON_RULE, MAX_DECIMAL_PRECISION, MICROS_PER_MILLISECOND,
    QUOTIENT_SITE_DIGITS,
};
use crate::duckdb::conversion::models::DuckdbType;

fn invalid() -> Refusal {
    outside(
        "json_type",
        "expected a guarded inspection of literal JSON documents".to_owned(),
    )
}

pub(super) fn guard_tag(node: &Value) -> Option<&str> {
    match node {
        Value::Array(items) => items.iter().find_map(guard_tag),
        Value::Object(fields) => fields.values().find_map(guard_tag),
        Value::String(s) => {
            let (tag, _) = s.split_once('#')?.1.split_once(':')?;
            (tag.len() == QUOTIENT_SITE_DIGITS && tag.bytes().all(|b| b.is_ascii_hexdigit()))
                .then_some(tag)
        }
        _ => None,
    }
}

/// Only the JSON string type is observed. Prove the formatter cannot lose precision first.
fn typed_clock(node: &Value) -> Result<Value, Refusal> {
    let cast = &node["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0]["cast"];
    let text = literal(&cast["this"])?;
    let tag = guard_tag(node).ok_or_else(invalid)?;
    let millis = |micros: i64| micros % MICROS_PER_MILLISECOND == 0;
    let (ty, source) = if calendar_date(text).is_some() {
        ("DATE", TypedSource::Date)
    } else if zoned_instant(text).is_some_and(millis) {
        ("TIMESTAMPTZ", TypedSource::TimestampLocal)
    } else if let Some(us) = naive_instant(text).filter(|us| millis(*us)) {
        if matches!(target_type(&cast["to"]), Ok(DuckdbType::Timestamp)) {
            ("TIMESTAMP", TypedSource::Timestamp)
        } else {
            us.checked_mul(1_000).ok_or_else(invalid)?;
            ("TIMESTAMP_NS", TypedSource::TimestampNanos)
        }
    } else {
        return Err(invalid());
    };
    let expected = json_typed_text(
        &format!("CAST('{text}' AS {ty})"),
        source,
        &ProvenanceLog::default(),
    )
    .replace("#?", &format!("#{tag}"));
    if !matches_formula(node, &expected)? {
        return Err(invalid());
    }
    Ok(cast["this"].clone())
}

fn typed_binary(node: &Value) -> Result<Value, Refusal> {
    let arg = &node["function"]["args"][0]["subscript"]["this"]["function"]["args"][0]["array"]["expressions"]
        [0];
    let tag = guard_tag(node).ok_or_else(invalid)?;
    let source = if arg.get("null").is_some() {
        "NULL".to_owned()
    } else {
        let hex = literal(arg)?;
        if !hex.len().is_multiple_of(2) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        format!("'{hex}'")
    };
    let expected = format!(
        r#"unhex(list_transform([{source}], lambda src: CASE WHEN src IS NOT NULL THEN coalesce(CASE WHEN regexp_full_match(src, '(?:[0-9A-Fa-f]{{2}})*') THEN upper(src) END, CAST(CAST(CAST('sqlbabel:100115#{tag}: The following string is not a legal hex-encoded value' AS INTEGER) AS "NULL") AS VARCHAR)) END)[1])"#
    );
    if !matches_formula(node, &expected)? {
        return Err(invalid());
    }
    formula(&format!("CAST({source} AS VARCHAR)"))
}

fn typed_decimal(node: &Value, arg: &Value, tag: &str) -> Result<Value, Refusal> {
    let cast = &arg["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0]["cast"];
    let DuckdbType::Decimal { precision, scale } = target_type(&cast["to"])? else {
        return Err(invalid());
    };
    let text = cast["this"]["literal"]["value"]
        .as_str()
        .ok_or_else(invalid)?;
    let (whole, fraction) = text.split_once('.').ok_or_else(invalid)?;
    if whole.len() + fraction.len() > usize::from(precision)
        || fraction.len() != usize::from(scale)
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(invalid());
    }
    let normalized = text.trim_end_matches('0').trim_end_matches('.');
    let expected = format!(
        "sqlbabel.json_checked_v7('{tag}', CAST(list_transform([CAST({text} AS DECIMAL({precision},{scale}))], lambda d: (CASE WHEN d = trunc(d) THEN CAST(CAST(trunc(d) AS DECIMAL(38,0)) AS VARCHAR) ELSE rtrim(CAST(d AS VARCHAR), '0') END))[1] AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])"
    );
    if !supported(normalized, false) || !matches_formula(node, &expected)? {
        return Err(invalid());
    }
    formula(&format!("'{normalized}'"))
}

fn document_text(node: &Value, checked: bool) -> Result<Value, Refusal> {
    if node.get("cast").is_some() && matches_formula(node, "CAST(NULL AS JSON)")? {
        return formula("CAST(NULL AS VARCHAR)");
    }
    let call = &node["function"];
    if let Ok((op, [arg])) = scalar(call)
        && matches!(op.as_str(), "json")
        && (supported(literal(arg)?, false)
            || serde_json::from_str::<Value>(literal(arg)?)
                .is_ok_and(|v| v.is_object() || v.is_array()))
    {
        return Ok(arg.clone());
    }
    if !checked {
        return Err(invalid());
    }
    let tag = site(node).ok_or_else(invalid)?;
    let arg = &call["args"][1]["cast"]["this"];
    if arg.get("subscript").is_some() {
        return typed_decimal(node, arg, tag);
    }
    let text = literal(arg)?;
    let normalized = text
        .strip_suffix(".0")
        .filter(|n| {
            n.len() <= usize::from(INT64_DECIMAL_WIDTH)
                && n.parse::<i64>().is_ok_and(|v| v.to_string() == *n)
        })
        .unwrap_or(text);
    let wide = (20..=usize::from(MAX_DECIMAL_PRECISION)).contains(&text.len())
        && !text.starts_with('0')
        && text.bytes().all(|b| b.is_ascii_digit());
    if !(supported(normalized, false) || wide)
        || !matches_formula(
            node,
            &format!(
                "sqlbabel.json_checked_v7('{tag}', CAST('{}' AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])",
                text.replace('\'', "''")
            ),
        )?
    {
        return Err(invalid());
    }
    let mut result = arg.clone();
    result["literal"]["value"] = Value::from(normalized);
    Ok(result)
}

fn typed_float(node: &Value) -> Result<Value, Refusal> {
    let arg = &node["cast"]["this"]["subscript"]["this"]["function"]["args"][0]["array"]["expressions"]
        [0];
    let text = arg["cast"]["this"]["cast"]["this"]["literal"]["value"]
        .as_str()
        .ok_or_else(invalid)?;
    let number = text.parse::<f64>().map_err(|_| invalid())?;
    if !number.is_normal()
        || !text
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'))
    {
        return Err(invalid());
    }
    let tag = guard_tag(node).ok_or_else(invalid)?;
    let expected = format!(
        r#"CAST(list_transform([CAST(CAST({text} AS DOUBLE) AS DOUBLE)], lambda held_double: (CASE WHEN held_double = 0 AND signbit(held_double) THEN CAST(CAST(CAST('json_fidelity#{tag}: a FLOAT in a VARIANT that is negative zero' AS INTEGER) AS "NULL") AS JSON) ELSE to_json(held_double) END))[1] AS VARIANT)"#
    );
    if !matches_formula(node, &expected)? {
        return Err(invalid());
    }
    formula(&format!("'{text}'"))
}

fn rows(
    node: &Value,
    checked: bool,
    clock: bool,
    (binary, float): (bool, bool),
) -> Result<Value, Refusal> {
    let mut result = node.clone();
    let mut nullable = false;
    let mut stack = vec![&mut result];
    while let Some(branch) = stack.pop() {
        if branch.get("union").is_some() {
            let union = &mut branch["union"];
            for (key, child) in union.as_object_mut().into_iter().flatten() {
                if matches!(key.as_str(), "left" | "right") {
                    stack.push(child);
                }
            }
            continue;
        }
        let cells = branch["select"]["expressions"]
            .as_array_mut()
            .ok_or_else(invalid)?;
        let [_, doc] = cells.as_mut_slice() else {
            return Err(invalid());
        };
        let value = if doc.get("alias").is_some() {
            &mut doc["alias"]["this"]
        } else {
            doc
        };
        *value = if clock {
            typed_clock(value)?
        } else if float {
            typed_float(value)?
        } else if binary {
            let text = typed_binary(value)?;
            nullable |= text["cast"]["this"].get("null").is_some();
            text
        } else {
            document_text(value, checked)?
        };
    }
    if binary && !nullable {
        return Err(invalid());
    }
    Ok(result)
}

fn projection(expr: &Value, source: &str, key: &str, values: &[String]) -> Result<String, Refusal> {
    if expr.get("paren").is_some()
        && let Some(sql) = numeric_kind(expr, source, &format!("`{key}`"), None)?
    {
        return Ok(sql);
    }
    let args = &expr["subscript"]["this"]["function"]["args"];
    let value = &args[0]["array"]["expressions"][0];
    let (arg, path) = if let Ok((op, [_, p])) = scalar(&value["function"])
        && matches!(op.as_str(), "json_extract")
    {
        let path = literal(p)?;
        let member = path
            .strip_prefix("$.\"")
            .and_then(|s| s.strip_suffix('"'))
            .is_some_and(|s| {
                !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            });
        let index = path
            .strip_prefix("$[")
            .and_then(|s| s.strip_suffix(']'))
            .is_some_and(|s| s.parse::<u32>().is_ok_and(|n| n.to_string() == s));
        if !member && !index {
            return Err(invalid());
        }
        (format!("json_extract({source}, '{path}')"), path)
    } else {
        (source.to_owned(), "$")
    };
    let test = |body: &str| {
        matches_formula(
            expr,
            &format!(
                "list_transform([{arg}], lambda j: (CASE WHEN j IS NULL THEN NULL {body} END))[1]"
            ),
        )
    };
    let kind = if test("ELSE json_type(j) = 'ARRAY'")? {
        "ARRAY"
    } else if test("ELSE json_type(j) = 'BOOLEAN'")? {
        "BOOLEAN"
    } else {
        let error = &args[1]["lambda"]["body"]["paren"]["this"]["case"]["whens"][1][1];
        let message = literal(&error["cast"]["this"]["cast"]["this"])?;
        if message.contains('\'')
            || !test(&format!(
                r#"WHEN (json_type(j) = 'VARCHAR' AND regexp_full_match(json_extract_string(j, '$'), '[0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}}( [0-9]{{2}}:[0-9]{{2}}:[0-9]{{2}}\.[0-9]{{3}}( Z)?)?')) THEN CAST(CAST('{message}' AS INTEGER) AS "NULL") ELSE false"#
            ))?
        {
            return Err(invalid());
        }
        "TEMPORAL"
    };
    let mut sql = format!("CASE `{key}`");
    for text in values {
        let doc = document(text).ok_or_else(invalid)?;
        let Some(v) = located(&doc, path).ok_or_else(invalid)? else {
            continue;
        };
        let found = match (kind, v) {
            ("ARRAY", Node::Array(_)) => true,
            ("BOOLEAN", Node::Scalar(s)) => matches!(s.as_str(), "true" | "false"),
            ("TEMPORAL", Node::Scalar(s)) if s.starts_with('"') && s.contains('-') => {
                return Err(invalid());
            }
            _ => false,
        };
        sql.push_str(&format!(" WHEN {} THEN {found}", string_literal(text)));
    }
    Ok(format!("{sql} WHEN NULL THEN CAST(NULL AS BOOLEAN) END"))
}

pub(super) fn literal_kinds(
    node: &Value,
    checked: bool,
    log: &ProvenanceLog,
) -> Result<Option<(String, Columns)>, Refusal> {
    let query = &node["select"];
    let first = &query["expressions"][0]["alias"]["this"];
    if first.get("subscript").is_none() && first.get("paren").is_none() {
        return Ok(None);
    }
    let cte = &query["with"]["ctes"][0];
    let mut tree = cte["this"].clone();
    let data = if tree["select"]["expressions"][0]["star"]["replace"].is_array() {
        let Some(child) = tree.pointer_mut("/select/from/expressions/0/subquery/this") else {
            return Ok(None);
        };
        child
    } else {
        &mut tree
    };
    let clock = first["paren"]["this"].get("eq").is_some();
    let binary = first["paren"]["this"].get("case").is_some();
    let float = first["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0]["cast"]["this"].get("column").is_some();
    if !clock && data.get("union").is_none() {
        return Ok(None);
    }
    let Ok(normalized) = rows(data, checked, clock, (binary, float)) else {
        return Ok(None);
    };
    *data = normalized;
    let _rule = log.rule(JSON_RULE);
    let mut select = understood(
        query,
        "select",
        &["expressions", "with", "from", "order_by"],
    )?
    .clone();
    let relation = name(&cte["alias"])?;
    understood(cte, "cte", &["alias", "this"])?;
    if !matches!(
        query["with"]["ctes"].as_array().map(Vec::as_slice),
        Some([_])
    ) {
        return Err(invalid());
    }
    understood(
        &query["from"]["expressions"][0]["table"],
        "table",
        &["name"],
    )?;
    select.get_mut("with").ok_or_else(invalid)?["ctes"][0]["this"] =
        positional_rows(&tree)?.unwrap_or(tree);
    let (prefix, from, input) = bind_input(&select, log)?;
    let [(key, values)] = input.text_values.as_slice() else {
        return Err(invalid());
    };
    let [
        (ordinal, DuckdbType::Decimal { scale: 0, .. }),
        (document, DuckdbType::Varchar),
    ] = input.columns.as_slice()
    else {
        return Err(invalid());
    };
    if document != key {
        return Err(invalid());
    }
    if let Some(terms) = query["order_by"]["expressions"].as_array() {
        for term in terms {
            if name(&term["this"]["column"]["name"])? != *ordinal {
                return Err(invalid());
            }
        }
    }
    let source = format!("\"{relation}\".\"{key}\"");
    let mut columns = Columns::new();
    let mut fields: Vec<String> = Vec::new();
    for item in list(&select, "expressions") {
        let alias = understood(&item["alias"], "alias", &["this", "alias"])?;
        let id = name(field(alias, "alias"))?;
        if columns
            .iter()
            .any(|(other, _)| id.eq_ignore_ascii_case(other))
        {
            return Err(invalid());
        }
        let expr = field(alias, "this");
        let sql = if clock || binary || float {
            let expected = if clock {
                format!("(json_type({source}) = 'VARCHAR')")
            } else if float {
                format!(
                    "list_transform([CAST({source} AS JSON)], lambda v: json_type(v) IN ('DOUBLE', 'BIGINT', 'UBIGINT'))[1]"
                )
            } else {
                format!("(CASE WHEN {source} IS NOT NULL THEN true END)")
            };
            if !matches_formula(expr, &expected)? {
                return Err(invalid());
            }
            format!("CASE WHEN `{key}` IS NOT NULL THEN TRUE END")
        } else {
            projection(expr, &source, key, values)?
        };
        fields.push(format!("{sql} AS `{id}`"));
        columns.push((id, DuckdbType::Boolean));
    }
    let order = order_and_limit(&select, &input, &columns, log)?;
    Ok(Some((
        format!("{prefix}SELECT {}{from}{order}", fields.join(", ")),
        columns,
    )))
}

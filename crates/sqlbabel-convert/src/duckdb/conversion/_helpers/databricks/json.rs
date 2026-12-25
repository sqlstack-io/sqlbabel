//! Resolve literal JSON paths without reparsing documents as unordered Databricks maps.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    column, expression, name, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::json_pairs::pair;
use crate::duckdb::conversion::_helpers::databricks::query::fixture_rows;
use crate::duckdb::conversion::_helpers::databricks::records::record_projection;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::casts::{
    decimal_text_value, integer_text, target_type,
};
use crate::duckdb::conversion::_helpers::expressions::json::{Spelling, spelling, standardized};
use crate::duckdb::conversion::_helpers::expressions::json_literals::{
    Node, document, located, quoted, tokens, written,
};
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, list, refused_function, understood,
};
use crate::duckdb::conversion::constants::{JSON_NEGATIVE_ZERO, JSON_NULL, JSON_RULE};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

/// In Java's fixed-point range, a short decimal has a unique round-trip spelling.
fn fixed_double(x: f64) -> bool {
    const ZERO: f64 = 0.0;
    const SAFE_DIGITS: usize = f64::DIGITS as usize;
    x == ZERO
        || (1e-3..1e7).contains(&x.abs())
            && format!("{x:e}")
                .split_once('e')
                .is_some_and(|(mantissa, _)| {
                    mantissa.bytes().filter(u8::is_ascii_digit).count() <= SAFE_DIGITS
                })
}

fn fixed_expression(input: &DatabricksInput, arg: &Value) -> bool {
    if let Some(cast) = arg.get("cast") {
        return cast["this"]["literal"]["value"]
            .as_str()
            .is_some_and(|s| s.parse::<f64>().is_ok_and(fixed_double));
    }
    let value = if let Some(product) = arg.get("mul") {
        let factor = &product["left"];
        let magnitude = factor.get("neg").map_or(factor, |neg| &neg["this"]);
        if !matches!(magnitude["literal"]["value"].as_str(), Some("1" | "1.0")) {
            return false;
        }
        &product["right"]
    } else {
        arg
    };
    let Ok((key, DuckdbType::Double)) = column(&value["column"], &input.columns) else {
        return false;
    };
    input
        .numeric_values
        .iter()
        .any(|(name, rows)| *name == key && rows.iter().flatten().copied().all(fixed_double))
}

pub(super) fn create_json(
    name: &str,
    args: &[Value],
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Json, Signed, Varchar};
    let _rule = log.rule(JSON_RULE);
    let invalid = || {
        refused_function(
            name,
            "expected scalar values with known JSON spelling".to_owned(),
        )
    };
    let scalar = |arg: &Value| {
        let (sql, ty) = expression(arg, input, log)?;
        match ty {
            Signed { .. } | DuckdbType::Boolean => Ok(format!("CAST({sql} AS STRING)")),
            Varchar if arg.get("literal").is_some() => Ok(string_literal(&quoted(literal(arg)?))),
            Varchar
                if matches!(name, "json_object")
                    && super::moments::matches_formula(arg, "CAST(NULL AS VARCHAR)")? =>
            {
                Ok("'null'".to_owned())
            }
            Varchar => Ok(json_call("json_quote", (arg, &[]), input, log)?.0),
            DuckdbType::Double if fixed_expression(input, arg) => {
                Ok(format!("CAST({sql} AS STRING)"))
            }
            _ => Err(invalid()),
        }
    };
    let sql = match (name, args) {
        ("to_json", [arg]) => scalar(arg)?,
        ("array_to_json", [arg]) => {
            let (sql, DuckdbType::List(element)) = expression(arg, input, log)? else {
                return Err(invalid());
            };
            if !matches!(element.get(), Signed { .. }) {
                return Err(invalid());
            }
            format!("TO_JSON({sql})")
        }
        ("row_to_json", [arg]) if arg.get("struct").is_some() => {
            let record = record_projection(arg, input, log)?.ok_or_else(invalid)?;
            if !record
                .fields
                .iter()
                .all(|(_, ty)| matches!(ty, Signed { .. }))
            {
                return Err(invalid());
            }
            format!("TO_JSON({}, MAP('ignoreNullFields', 'false'))", record.sql)
        }
        ("json_object", [key, value]) if key.get("column").is_some() => {
            let (key, Varchar) = column(&key["column"], &input.columns)? else {
                return Err(invalid());
            };
            let (sql, Signed { .. }) = expression(value, input, log)? else {
                return Err(invalid());
            };
            let (_, texts) = input
                .text_values
                .iter()
                .find(|(k, _)| *k == key)
                .ok_or_else(invalid)?;
            if texts.iter().any(|s| s.chars().any(char::is_control)) {
                return Err(invalid());
            }
            format!("TO_JSON(MAP(`{key}`, {sql}))")
        }
        ("json_object", [_, _, ..]) if args.len().is_multiple_of(2) => {
            let mut pairs: Vec<String> = Vec::new();
            for [field, value] in args.as_chunks::<2>().0 {
                let key = string_literal(&quoted(literal(field)?));
                pairs.push(format!("{key}, ':', COALESCE({}, 'null')", scalar(value)?));
            }
            format!("CONCAT('{{', {}, '}}')", pairs.join(", ',', "))
        }
        _ => return Err(invalid()),
    };
    Ok((sql, Json))
}

/// A single-row length or type projection never observes a number's magnitude.
pub(super) fn shape_input(select: &Value) -> Option<Value> {
    let [item] = select["expressions"].as_array()?.as_slice() else {
        return None;
    };
    let Ok((op, [doc, ..])) = scalar(&item["alias"]["this"]["function"]) else {
        return None;
    };
    if !matches!(op.as_str(), "json_array_length" | "json_type")
        || understood(
            select,
            "select",
            &["expressions", "with", "from", "order_by"],
        )
        .is_err()
    {
        return None;
    }
    let [cte] = select["with"]["ctes"].as_array()?.as_slice() else {
        return None;
    };
    let key = doc["column"]["name"]["name"].as_str()?;
    let fields = cte["this"]["select"]["expressions"].as_array()?;
    let index = fields.iter().position(|field| {
        field["alias"]["alias"]["name"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(key))
    })?;
    let cast = &fields[index]["alias"]["this"]["cast"];
    let text = cast["this"]["literal"]["value"].as_str()?;
    if !matches!(cast["to"]["data_type"].as_str(), Some("json"))
        || document(text).is_some()
        || text.contains('\\')
    {
        return None;
    }
    let shape = if matches!(op.as_str(), "json_type") {
        let shape = standardized(text)?;
        if serde_json::from_str::<Value>(&shape).is_err() {
            return None;
        }
        shape
    } else {
        if serde_json::from_str::<serde::de::IgnoredAny>(text).is_err() {
            return None;
        }
        let mut parts = tokens(text);
        for token in &mut parts {
            if matches!(token.as_bytes().first(), Some(b'-' | b'0'..=b'9')) {
                *token = "0".to_owned();
            }
        }
        parts.join("")
    };
    let mut normalized = select.clone();
    normalized["with"]["ctes"][0]["this"]["select"]["expressions"][index]["alias"]["this"]["cast"]
        ["this"]["literal"]["value"] = Value::String(shape);
    Some(normalized)
}

pub(super) fn json_call(
    name: &str,
    (doc, rest): (&Value, &[Value]),
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Boolean, Json, Varchar};
    let _rule = log.rule(JSON_RULE);
    let invalid = || {
        refused_function(
            name,
            "expected literal JSON documents and a supported constant path".to_owned(),
        )
    };
    if matches!(name, "json_array") {
        let mut entries: Vec<String> = Vec::new();
        for arg in std::iter::once(doc).chain(rest) {
            let (key, ty) = column(&arg["column"], &input.columns)?;
            let member = match ty {
                DuckdbType::Signed { .. } => format!("CAST(`{key}` AS STRING)"),
                DuckdbType::Double if fixed_expression(input, arg) => {
                    format!("CAST(`{key}` AS STRING)")
                }
                Varchar => json_call("json_quote", (arg, &[]), input, log)?.0,
                _ => return Err(invalid()),
            };
            entries.push(format!("COALESCE({member}, 'null')"));
        }
        return Ok((
            format!("CONCAT('[', {}, ']')", entries.join(", ',', ")),
            Json,
        ));
    }
    let (key, ty) = column(doc.get("column").ok_or_else(invalid)?, &input.columns)?;
    if ty != Json
        && !(ty == Varchar && matches!(name, "json" | "json_valid" | "json_type" | "json_quote"))
    {
        return Err(invalid());
    }
    let (_, values) = input
        .text_values
        .iter()
        .find(|(alias, _)| *alias == key)
        .ok_or_else(invalid)?;
    let output = match (name, rest) {
        (
            "json_contains" | "json_merge_patch" | "json_deep_merge" | "json_merge_patch_diff",
            [arg],
        ) => {
            return pair(name, (&key, values), arg, input).ok_or_else(invalid);
        }
        ("json_valid", []) => Boolean,
        ("json_array_length", [] | [_]) => DuckdbType::Unsigned { bits: 64 },
        ("json_structure", []) => Json,
        ("json_quote", []) if ty == Varchar => Json,
        ("json_keys", [] | [_]) => DuckdbType::list_of(Varchar),
        ("json_exists", [_]) => Boolean,
        ("json_type", [] | [_])
        | ("json_extract_string" | "json_extract_path_text" | "json_value", [_])
        | ("json_pretty" | "json_normalize", []) => Varchar,
        ("json_extract" | "json_extract_path" | "json_remove", [_])
        | ("json" | "json_strip_nulls", []) => Json,
        ("json_insert" | "json_replace" | "json_set", [_, _]) => Json,
        _ => return Err(invalid()),
    };
    let path = match rest.first() {
        None => "$".to_owned(),
        Some(arg) => simple_path(arg).ok_or_else(invalid)?,
    };
    let replacement = if let [_, arg] = rest {
        let (alias, ty) = column(arg.get("column").ok_or_else(invalid)?, &input.columns)?;
        if ty != DuckdbType::BIGINT {
            return Err(invalid());
        }
        Some(format!("`{alias}`"))
    } else {
        None
    };
    let spelling = match output {
        Boolean => "BOOLEAN",
        DuckdbType::Unsigned { .. } => "DECIMAL(20,0)",
        DuckdbType::List(_) => "ARRAY<STRING>",
        _ => "STRING",
    };
    let mut sql = format!("CASE `{key}`");
    if values.is_empty() {
        sql.push_str(" WHEN NULL THEN NULL");
    }
    for text in values {
        if matches!(name, "json_valid" | "json_quote") {
            let result = if matches!(name, "json_valid") {
                valid(text).ok_or_else(invalid)?.to_string()
            } else {
                string_literal(&quoted(text))
            };
            sql.push_str(&format!(" WHEN {} THEN {result}", string_literal(text)));
            continue;
        }
        if text.contains('\\')
            && !matches!(
                name,
                "json_value"
                    | "json_extract"
                    | "json_extract_path"
                    | "json_exists"
                    | "json_type"
                    | "json_extract_string"
                    | "json_extract_path_text"
                    | "json"
            )
        {
            return Err(invalid());
        }
        if ty == Varchar && matches!(name, "json" | "json_type") && malformed_token(text) {
            sql.push_str(&format!(
                " WHEN {} THEN FROM_JSON(CONCAT('{{\"v\":', `{key}`, '}}'), 'v STRING', MAP('mode', 'FAILFAST')).v",
                string_literal(text)
            ));
            continue;
        }
        let root = document(text).ok_or_else(invalid)?;
        let result = evaluate(name, root, &path, replacement.as_deref()).ok_or_else(invalid)?;
        sql.push_str(&format!(" WHEN {} THEN {result}", string_literal(text)));
    }
    sql.push_str(&format!(" ELSE CAST(NULL AS {spelling}) END"));
    if let Some(value) = replacement {
        sql = format!("IF({value} IS NULL, NULL, {sql})");
    }
    Ok((sql, output))
}

/// These are invalid even in a permissive parser when a field value is required.
fn malformed_token(text: &str) -> bool {
    let token = text.trim_matches([' ', '\n', '\t', '\r']);
    token.is_empty()
        || token
            .chars()
            .all(|c| c.is_alphabetic() || c == ' ' || !c.is_ascii())
            && matches!(spelling(text), Spelling::Invalid)
}

fn valid(text: &str) -> Option<bool> {
    match spelling(text) {
        Spelling::Invalid => Some(false),
        Spelling::TooDeep => {
            let mut inner = text.trim_matches([' ', '\n', '\t', '\r']);
            while let Some(body) = inner.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                inner = body.trim_matches([' ', '\n', '\t', '\r']);
            }
            (inner.is_empty() || matches!(spelling(inner), Spelling::Standard)).then_some(true)
        }
        _ => Some(true),
    }
}

fn simple_path(arg: &Value) -> Option<String> {
    let literal = arg.get("literal")?;
    if !matches!(literal["literal_type"].as_str(), Some("string")) {
        return None;
    }
    let path = literal["value"].as_str()?;
    let simple =
        |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if simple(path) && !path.starts_with(|c: char| c.is_ascii_digit()) {
        return Some(format!("$.{path}"));
    }
    let key = path.strip_prefix("$.")?;
    if let Some((field, index)) = key.split_once('[') {
        let index = index.strip_suffix(']')?;
        if !simple(field)
            || index.is_empty()
            || !index.bytes().all(|b| b.is_ascii_digit())
            || index.parse::<u32>().is_err()
        {
            return None;
        }
    } else if !simple(key) {
        return None;
    }
    Some(path.to_owned())
}

pub(super) fn numeric_path(
    op: &Value,
    input: &DatabricksInput,
    target: DuckdbType,
    tolerant: bool,
) -> bool {
    let Ok((key, DuckdbType::Json)) = column(&op["this"]["column"], &input.columns) else {
        return false;
    };
    let Some(path) = simple_path(&op["expression"]) else {
        return false;
    };
    let Some((_, values)) = input.text_values.iter().find(|(name, _)| *name == key) else {
        return false;
    };
    matches!(target, DuckdbType::Double | DuckdbType::Decimal { .. })
        && values.iter().all(|text| {
            let Some(root) = document(text) else {
                return false;
            };
            let Some(Some(value)) = located(&root, &path) else {
                return false;
            };
            let Some(number) = written(value) else {
                return false;
            };
            match target {
                DuckdbType::Double => number.parse::<f64>().is_ok_and(f64::is_finite),
                DuckdbType::Decimal { precision, scale } => {
                    tolerant
                        && (number.contains("e-")
                            && number.parse::<f64>().is_ok_and(f64::is_finite)
                            || integer_text(&number).is_some())
                        || decimal_text_value(&number, scale)
                            .is_some_and(|n| n.unsigned_abs() < 10_u128.pow(u32::from(precision)))
                }
                _ => false,
            }
        })
}

fn evaluate(name: &str, mut root: Node, path: &str, replacement: Option<&str>) -> Option<String> {
    use Node::{Array, Object, Scalar};
    if matches!(
        name,
        "json_remove" | "json_insert" | "json_replace" | "json_set"
    ) {
        return edit(name, root, path, replacement);
    }
    let found = located(&root, path)?;
    if matches!(name, "json_exists") {
        return Some(found.is_some().to_string());
    }
    let Some(value) = found else {
        return Some("NULL".to_owned());
    };
    match name {
        "json_keys" => {
            let keys = match value {
                Object(members) => members
                    .iter()
                    .map(|(k, _)| string_literal(k))
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => String::new(),
            };
            Some(format!("ARRAY({keys})"))
        }
        "json_type" => Some(string_literal(kind(value))),
        "json_array_length" => Some(match value {
            Array(items) => items.len().to_string(),
            _ => "0".to_owned(),
        }),
        "json_structure" => Some(string_literal(&structure(value, false)?)),
        "json_extract_string" | "json_extract_path_text" | "json_value" if matches!(value,Scalar(s) if s == JSON_NULL) => {
            Some("NULL".to_owned())
        }
        "json_value" if matches!(value, Array(_) | Object(_)) => Some("NULL".to_owned()),
        "json_extract_string" | "json_extract_path_text" if matches!(value,Scalar(s) if s.starts_with('"')) =>
        {
            let Ok(decoded) = serde_json::from_str::<String>(&written(value)?) else {
                return None;
            };
            (!decoded.contains('\0')).then(|| string_literal(&decoded))
        }
        "json_normalize" | "json_strip_nulls" => {
            normalize(&mut root, matches!(name, "json_strip_nulls"))?;
            Some(string_literal(&written(&root)?))
        }
        "json_pretty" => Some(string_literal(&pretty(value, 0)?)),
        _ => Some(string_literal(&written(value)?)),
    }
}

/// Uniform schemas survive grouping; arrays mixed with objects have only JSON in common.
pub(super) fn group_structure(input: &DatabricksInput, key: &str) -> Option<String> {
    if input.filtered || input.grouped || input.generated.is_some() || input.outer.is_some() {
        return None;
    }
    let (_, values) = input.text_values.iter().find(|(name, _)| name == key)?;
    let mut schemas: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut kinds: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    for text in values {
        let node = document(text)?;
        if !matches!(&node, Node::Scalar(s) if s == JSON_NULL) {
            kinds.insert(kind(&node));
            schemas.insert(structure(&node, true)?);
        }
    }
    let schema = if kinds.contains("ARRAY") && kinds.contains("OBJECT") {
        quoted("JSON")
    } else if schemas.len() <= 1 {
        schemas.pop_first().unwrap_or_else(|| quoted("NULL"))
    } else {
        return None;
    };
    Some(format!(
        "IF(COUNT(*) = 0, NULL, {})",
        string_literal(&schema)
    ))
}

fn structure(value: &Node, grouped: bool) -> Option<String> {
    match value {
        Node::Object(fields) if fields.is_empty() => Some(quoted("JSON")),
        Node::Object(fields) => {
            let mut parts: Vec<String> = Vec::new();
            let mut keys: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
            for (key, item) in fields {
                if !keys.insert(key) {
                    return None;
                }
                parts.push(format!("{}:{}", quoted(key), structure(item, grouped)?));
            }
            Some(format!("{{{}}}", parts.join(",")))
        }
        Node::Array(items) => {
            let mut common = None;
            for item in items {
                let ty = structure(item, grouped)?;
                if !matches!(item, Node::Scalar(s) if s == JSON_NULL) {
                    if common.as_ref().is_some_and(|prior| prior != &ty) {
                        return None;
                    }
                    common = Some(ty);
                }
            }
            Some(format!("[{}]", common.as_deref().unwrap_or("\"NULL\"")))
        }
        Node::Scalar(s) if grouped && s == JSON_NEGATIVE_ZERO => Some(quoted("UBIGINT")),
        Node::Scalar(_) => Some(quoted(kind(value))),
    }
}

fn kind(value: &Node) -> &'static str {
    match value {
        Node::Object(_) => "OBJECT",
        Node::Array(_) => "ARRAY",
        Node::Scalar(s) => match s.as_str() {
            JSON_NULL => "NULL",
            "true" | "false" => "BOOLEAN",
            _ if s.starts_with('"') => "VARCHAR",
            _ if s.starts_with('-')
                && let Ok(_) = s.parse::<i64>() =>
            {
                "BIGINT"
            }
            _ if let Ok(_) = s.parse::<u64>() => "UBIGINT",
            _ => "DOUBLE",
        },
    }
}

fn entries(node: &Node, (parent, path): (&str, &str), tree: bool) -> Option<Vec<String>> {
    let mut output: Vec<String> = Vec::new();
    if tree {
        output.push(format!(
            "NAMED_STRUCT('path', {}, 'type', '{}')",
            string_literal(parent),
            kind(node)
        ));
    }
    let mut member = |key: &str, value: &Node, child: String| {
        if tree {
            output.extend(entries(value, (path, &child), true)?);
        } else {
            output.push(format!(
                "NAMED_STRUCT('key', {}, 'value', {})",
                string_literal(key),
                string_literal(&written(value)?)
            ));
        }
        Some(())
    };
    match node {
        Node::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                member(&i.to_string(), item, format!("{path}[{i}]"))?;
            }
        }
        Node::Object(items) => {
            for (key, item) in items {
                if key.is_empty()
                    || (tree && !key.as_bytes()[0].is_ascii_alphabetic())
                    || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    return None;
                }
                member(key, item, format!("{path}.{key}"))?;
            }
        }
        Node::Scalar(_) if !tree => {
            output.push(format!(
                "NAMED_STRUCT('key', CAST(NULL AS STRING), 'value', {})",
                string_literal(&written(node)?)
            ));
        }
        Node::Scalar(_) => {}
    }
    Some(output)
}

pub(super) fn json_rows(
    node: &Value,
    log: &ProvenanceLog,
) -> Result<Option<(String, Columns)>, Refusal> {
    let Some(call) = node["from"]["expressions"][1]["alias"]["this"].get("function") else {
        return Ok(None);
    };
    let Ok((op, [arg, rest @ ..])) = scalar(call) else {
        return Ok(None);
    };
    if !matches!(op.as_str(), "json_each" | "json_tree") {
        return Ok(None);
    }
    let _rule = log.rule(JSON_RULE);
    let invalid = || {
        refused_function(
            &op,
            "expected qualified JSON fields from closed documents".to_owned(),
        )
    };
    let select = understood(node, "select", &["expressions", "with", "from"])?;
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [left, right] = list(from, "expressions") else {
        return Err(invalid());
    };
    let table = understood(&left["table"], "table", &["name"])?;
    let binding = understood(&right["alias"], "alias", &["this", "alias"])?;
    let alias = name(field(binding, "alias"))?;
    let (cte, body, input) = fixture_rows(field(select, "with"), log)?;
    if !name(field(table, "name"))?.eq_ignore_ascii_case(&cte) || alias.eq_ignore_ascii_case(&cte) {
        return Err(invalid());
    }
    let (key, DuckdbType::Json) = column(&arg["column"], &input.columns)? else {
        return Err(invalid());
    };
    let (_, values) = input
        .text_values
        .iter()
        .find(|(k, _)| *k == key)
        .ok_or_else(invalid)?;
    let tree = matches!(op.as_str(), "json_tree");
    let path = match rest {
        [] => "$".to_owned(),
        [p] if !tree => simple_path(p).ok_or_else(invalid)?,
        _ => return Err(invalid()),
    };
    let mut items: Vec<String> = Vec::new();
    let mut columns = Columns::new();
    for item in list(select, "expressions") {
        let fields = understood(&item["column"], "column", &["name", "table"])?;
        let col = name(field(fields, "name"))?.to_ascii_lowercase();
        if !alias.eq_ignore_ascii_case(&name(field(fields, "table"))?)
            || columns.iter().any(|(k, _)| k == &col)
        {
            return Err(invalid());
        }
        let ty = match (tree, col.as_str()) {
            (true, "path" | "type") | (false, "key") => DuckdbType::Varchar,
            (false, "value") => DuckdbType::Json,
            _ => return Err(invalid()),
        };
        items.push(format!("`{alias}`.`{col}` AS `{col}`"));
        columns.push((col, ty));
    }
    let mut rows = String::new();
    for text in values {
        let root = document(text).ok_or_else(invalid)?;
        let Some(value) = located(&root, &path).ok_or_else(invalid)? else {
            continue;
        };
        let entries_sql = entries(value, (&path, &path), tree).ok_or_else(|| {
            if tree {
                refused_function(
                    &op,
                    "expected unquoted JSON tree keys beginning with a letter".to_owned(),
                )
            } else {
                invalid()
            }
        })?;
        if !entries_sql.is_empty() {
            rows.push_str(&format!(
                " WHEN {} THEN ARRAY({})",
                string_literal(text),
                entries_sql.join(", ")
            ));
        }
    }
    if rows.is_empty() {
        return Err(invalid());
    }
    Ok(Some((
        format!(
            "WITH `{cte}` AS ({body}) SELECT {} FROM `{cte}` CROSS JOIN LATERAL INLINE(CASE `{key}`{rows} END) AS `{alias}`",
            items.join(", ")
        ),
        columns,
    )))
}

fn normalize(node: &mut Node, strip: bool) -> Option<()> {
    match node {
        Node::Object(members) => {
            if strip {
                members.retain(|(_, v)| !matches!(v, Node::Scalar(s) if s == JSON_NULL));
            } else {
                members.sort_by(|a, b| a.0.cmp(&b.0));
                if members.windows(2).any(|w| w[0].0 == w[1].0) {
                    return None;
                }
            }
            for (_, v) in members {
                normalize(v, strip)?;
            }
        }
        Node::Array(items) => {
            for item in items {
                normalize(item, strip)?;
            }
        }
        Node::Scalar(_) => (),
    }
    Some(())
}

fn pretty(node: &Node, depth: usize) -> Option<String> {
    let indent = "    ".repeat(depth);
    let (open, parts, close) = match node {
        Node::Object(members) if !members.is_empty() => (
            '{',
            members
                .iter()
                .map(|(k, v)| Some(format!("\"{k}\": {}", pretty(v, depth + 1)?)))
                .collect::<Option<Vec<_>>>()?,
            '}',
        ),
        Node::Array(items) if !items.is_empty() => (
            '[',
            items
                .iter()
                .map(|v| pretty(v, depth + 1))
                .collect::<Option<Vec<_>>>()?,
            ']',
        ),
        _ => return written(node),
    };
    Some(format!(
        "{open}\n{indent}    {}\n{indent}{close}",
        parts.join(&format!(",\n{indent}    "))
    ))
}

fn edit(name: &str, root: Node, path: &str, replacement: Option<&str>) -> Option<String> {
    let key = path.strip_prefix("$.")?;
    if key.contains('[') {
        return None;
    }
    let Node::Object(members) = root else {
        return Some(string_literal(&written(&root)?));
    };
    let mut pieces: Vec<String> = Vec::new();
    let mut seen = false;
    for (field, value) in members {
        if field == key && !matches!(name, "json_insert") {
            if !seen && let Some(sql) = replacement {
                pieces.push(format!(
                    "CONCAT({}, CAST({sql} AS STRING))",
                    string_literal(&format!("\"{key}\":"))
                ));
            }
        } else {
            pieces.push(string_literal(&format!("\"{field}\":{}", written(&value)?)));
        }
        seen |= field == key;
    }
    if !seen
        && !matches!(name, "json_replace")
        && let Some(sql) = replacement
    {
        pieces.push(format!(
            "CONCAT({}, CAST({sql} AS STRING))",
            string_literal(&format!("\"{key}\":"))
        ));
    }
    if pieces.is_empty() {
        return Some("'{}'".to_owned());
    }
    Some(format!("CONCAT('{{', {}, '}}')", pieces.join(", ',', ")))
}

/// `json(CAST(value AS VARCHAR))` of an integer, or a `DECIMAL` without scale, whose values all fit 64 bits: DuckDB reads the integer's digits back as the same JSON text, which Databricks writes by casting the value to STRING.
pub(super) fn integer_text_json(
    raw: &[Value],
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let [arg] = raw else {
        return Ok(None);
    };
    let Some(cast) = arg.get("cast") else {
        return Ok(None);
    };
    if !matches!(target_type(&cast["to"]), Ok(DuckdbType::Varchar)) {
        return Ok(None);
    }
    let (sql, ty) = expression(&cast["this"], input, log)?;
    let range = match ty {
        DuckdbType::Decimal {
            precision,
            scale: 0,
        } => 10i128
            .checked_pow(precision.into())
            .map(|bound| (1 - bound, bound - 1)),
        other => other.integer_range(),
    };
    if !range.is_some_and(|(low, high)| low >= i64::MIN.into() && high <= i64::MAX.into()) {
        return Ok(None);
    }
    let _rule = log.rule(JSON_RULE);
    Ok(Some((format!("CAST({sql} AS STRING)"), DuckdbType::Json)))
}

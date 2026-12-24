//! Flat records. Preserve field order, including when the whole record is null.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    cast_type, column, expression, name, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar as scalar_call;
use crate::duckdb::conversion::_helpers::databricks::patterns::common;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::json_literals::{
    Node, document, located, written,
};
use crate::duckdb::conversion::_helpers::expressions::json_numbers::printed_double;
use crate::duckdb::conversion::_helpers::expressions::patterns::regex_groups;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    bare_column, field, list, outside, understood,
};
use crate::duckdb::conversion::constants::{JSON_NULL, JSON_RULE, STRUCT_RULE, TEXT_RULE};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

pub(super) struct RecordProjection {
    pub(super) sql: String,
    pub(super) ty: DuckdbType,
    pub(super) fields: Columns,
}

fn unsupported() -> Refusal {
    outside(
        "struct",
        "expected a flat record with known scalar fields".to_owned(),
    )
}

fn simple(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with("_field_")
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn scalar(ty: DuckdbType) -> bool {
    matches!(
        ty,
        DuckdbType::INTEGER
            | DuckdbType::BIGINT
            | DuckdbType::Double
            | DuckdbType::Varchar
            | DuckdbType::Boolean
            | DuckdbType::Decimal { .. }
    )
}

fn typed_cast(
    cast: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<RecordProjection, Refusal> {
    let parts = understood(cast, "cast", &["this", "to"])?;
    let target = field(parts, "to");
    let source = field(parts, "this");
    let mut fields: Columns = Vec::new();
    let mut types: Vec<String> = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let members = target["fields"].as_array().ok_or_else(unsupported)?;
    let tuple = members
        .first()
        .is_some_and(|m| matches!(m["name"].as_str(), Some("")));
    let literal = source["struct"]["fields"].as_array();
    let row = source
        .get("function")
        .filter(|f| matches!(f["name"].as_str(),Some(s) if s.eq_ignore_ascii_case("row")));
    let existing = bare_column(source).and_then(|alias| {
        input
            .records
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&alias))
    });
    if members.is_empty()
        || literal.is_some_and(|v| tuple || v.len() != members.len())
        || existing.is_some_and(|(_, v)| v.len() != members.len())
    {
        return Err(unsupported());
    }
    if let Some(row) = row {
        let args = understood(row, "function", &["name", "args", "set_quantifier"])?;
        if !tuple
            || !matches!(row["set_quantifier"].as_str(), Some("none") | None)
            || list(args, "args").len() != members.len()
        {
            return Err(unsupported());
        }
    }
    for (i, m) in members.iter().enumerate() {
        let raw = m["name"].as_str().ok_or_else(unsupported)?;
        let key = if tuple && raw.is_empty() {
            format!("_field_{}", i + 1)
        } else if !tuple && simple(raw) {
            raw.to_owned()
        } else {
            return Err(unsupported());
        };
        let ty = target_type(&m["data_type"])?;
        if !scalar(ty) || fields.iter().any(|(k, _)| k.eq_ignore_ascii_case(&key)) {
            return Err(unsupported());
        }
        let spelling = cast_type(ty, ty)?;
        types.push(format!("`{key}`: {spelling}"));
        if let Some(alias) = bare_column(source)
            && let Some((_, texts)) = input
                .text_values
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&alias))
            && members.len() == 1
            && !tuple
            && ty == DuckdbType::INTEGER
            && input
                .columns
                .contains(&(alias.clone(), DuckdbType::Varchar))
        {
            let mut sql = format!("CASE `{alias}` WHEN NULL THEN NULL");
            for text in texts {
                let value = text
                    .strip_prefix(&format!("{{{key}:"))
                    .and_then(|v| v.strip_suffix('}'))
                    .ok_or_else(unsupported)?;
                let n = value
                    .trim_ascii()
                    .parse::<i32>()
                    .map_err(|_| unsupported())?;
                sql.push_str(&format!(
                    " WHEN {} THEN NAMED_STRUCT('{key}', CAST('{n}' AS INT))",
                    string_literal(text)
                ));
            }
            sql.push_str(&format!(" ELSE CAST(NULL AS STRUCT<`{key}`: INT>) END"));
            return Ok(RecordProjection {
                sql,
                ty: DuckdbType::Struct,
                fields: vec![(key, ty)],
            });
        } else if let Some((_, columns)) = existing {
            let (other, from) = &columns[i];
            if other != &key {
                return Err(unsupported());
            }
            cast_type(*from, ty)?;
        } else if source.get("null").is_none() {
            let value = if let Some(values) = literal {
                if values[i][0].as_str() != Some(raw) {
                    return Err(unsupported());
                }
                &values[i][1]
            } else {
                &row.ok_or_else(unsupported)?["args"][i]
            };
            let (sql, from) = expression(value, input, log)?;
            cast_type(from, ty)?;
            items.push(format!("'{key}', CAST({sql} AS {spelling})"));
        }
        fields.push((key, ty));
    }
    let sql = if items.is_empty() {
        let value = existing.map_or_else(|| "NULL".to_owned(), |(alias, _)| format!("`{alias}`"));
        format!("CAST({value} AS STRUCT<{}>)", types.join(", "))
    } else {
        format!("NAMED_STRUCT({})", items.join(", "))
    };
    Ok(RecordProjection {
        sql,
        ty: DuckdbType::Struct,
        fields,
    })
}

pub(super) fn position(arg: &Value) -> Result<usize, Refusal> {
    if !matches!(arg["literal"]["literal_type"].as_str(), Some("number")) {
        return Err(unsupported());
    }
    arg["literal"]["value"]
        .as_str()
        .ok_or_else(unsupported)?
        .parse::<usize>()
        .map_err(|_| unsupported())?
        .checked_sub(1)
        .ok_or_else(unsupported)
}

/// A record member by its 1-based position or, as DuckDB resolves keys, its case-insensitive name.
pub(super) fn member<'a>(
    members: &'a Columns,
    index: &Value,
) -> Result<Option<&'a (String, DuckdbType)>, Refusal> {
    if matches!(index["literal"]["literal_type"].as_str(), Some("string")) {
        let key = index["literal"]["value"].as_str().ok_or_else(unsupported)?;
        return Ok(members.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)));
    }
    Ok(members.get(position(index)?))
}

pub(super) fn constructed(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<RecordProjection>, Refusal> {
    let (kind, args) = if let Some(record) = node.get("struct") {
        (
            "struct",
            list(understood(record, "struct", &["fields"])?, "fields"),
        )
    } else if let Some(tuple) = node.get("tuple") {
        (
            "tuple",
            list(understood(tuple, "tuple", &["expressions"])?, "expressions"),
        )
    } else if node["function"]["name"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("struct_pack"))
    {
        ("pack", scalar_call(&node["function"])?.1)
    } else {
        return Ok(None);
    };
    let _rule = log.rule(STRUCT_RULE);
    if args.is_empty() {
        return Err(unsupported());
    }
    let mut fields: Columns = Vec::new();
    let mut items: Vec<String> = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        let (key, value) = match kind {
            "struct" => (arg[0].as_str().ok_or_else(unsupported)?.to_owned(), &arg[1]),
            "pack" => {
                let named = understood(
                    &arg["named_argument"],
                    "named_argument",
                    &["name", "value", "separator"],
                )?;
                (name(field(named, "name"))?, field(named, "value"))
            }
            _ => (format!("_field_{}", i + 1), arg),
        };
        if !matches!(kind, "tuple")
            && (!simple(&key) || fields.iter().any(|(k, _)| k.eq_ignore_ascii_case(&key)))
        {
            return Err(unsupported());
        }
        let (sql, ty) = expression(value, input, log)?;
        if !scalar(ty) {
            return Err(unsupported());
        }
        items.push(format!("'{key}', {sql}"));
        fields.push((key, ty));
    }
    Ok(Some(RecordProjection {
        sql: format!("NAMED_STRUCT({})", items.join(", ")),
        ty: DuckdbType::Struct,
        fields,
    }))
}

pub(super) fn row_projection(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<RecordProjection>, Refusal> {
    let (row, index) = if let Some(sub) = node.get("subscript") {
        (&sub["this"], Some(&sub["index"]))
    } else if matches!(node["function"]["name"].as_str(),Some(s) if s.eq_ignore_ascii_case("struct_extract"))
    {
        (
            &node["function"]["args"][0],
            Some(&node["function"]["args"][1]),
        )
    } else {
        (node, None)
    };
    let call = &row["function"];
    if !matches!(call["name"].as_str(),Some(s) if s.eq_ignore_ascii_case("row")) {
        return Ok(None);
    }
    let _rule = log.rule(STRUCT_RULE);
    if let Some(sub) = node.get("subscript") {
        understood(sub, "subscript", &["this", "index"])?;
    } else if index.is_some() {
        let outer = understood(
            &node["function"],
            "function",
            &["name", "args", "set_quantifier"],
        )?;
        if !matches!(list(outer, "args"), [_, _])
            || !matches!(field(outer, "set_quantifier").as_str(), Some("none") | None)
        {
            return Err(unsupported());
        }
    }
    let parts = understood(call, "function", &["name", "args", "set_quantifier"])?;
    let args = list(parts, "args");
    if args.is_empty() || !matches!(call["set_quantifier"].as_str(), Some("none") | None) {
        return Err(unsupported());
    }
    let mut items: Vec<String> = Vec::new();
    let mut fields: Columns = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        if index.is_some() && bare_column(arg).is_none() {
            return Err(unsupported());
        }
        let (sql, ty) = expression(arg, input, log)?;
        if !scalar(ty) {
            return Err(unsupported());
        }
        let key = format!("_field_{}", i + 1);
        items.push(format!("'{key}', {sql}"));
        fields.push((key, ty));
    }
    let sql = format!("NAMED_STRUCT({})", items.join(", "));
    if let Some(index) = index {
        let (key, ty) = fields.get(position(index)?).ok_or_else(unsupported)?;
        return Ok(Some(RecordProjection {
            sql: format!("{sql}.`{key}`"),
            ty: *ty,
            fields: Vec::new(),
        }));
    }
    Ok(Some(RecordProjection {
        sql,
        ty: DuckdbType::Struct,
        fields,
    }))
}

/// Scalar JSON numbers use DuckDB's VARCHAR spelling; nested values keep JSON spelling.
fn transformed(value: &Node, ty: DuckdbType) -> Option<String> {
    let text = written(value)?;
    if ty == DuckdbType::INTEGER {
        if let Ok(n) = text.parse::<i32>() {
            return Some(format!("CAST('{n}' AS INT)"));
        }
        let Ok(s) = serde_json::from_str::<String>(&text) else {
            return None;
        };
        return s
            .bytes()
            .all(|b| b.is_ascii_alphabetic())
            .then(|| "NULL".to_owned());
    }
    if let Node::Scalar(token) = value {
        if token.starts_with('"') {
            let Ok(s) = serde_json::from_str::<String>(&text) else {
                return None;
            };
            return (!s.contains('\0')).then(|| string_literal(&s));
        }
        if token.contains(['.', 'e', 'E']) && !matches!(token.as_str(), "true" | "false") {
            let Ok(n) = token.parse::<f64>() else {
                return None;
            };
            return Some(string_literal(&printed_double(n)?));
        }
        if !matches!(token.as_str(), "true" | "false") && token.parse::<i64>().is_err() {
            return None;
        }
    }
    Some(string_literal(&text))
}

fn json_record(
    doc: &Value,
    schema: &Value,
    input: &DatabricksInput,
    strict: bool,
) -> Result<RecordProjection, Refusal> {
    let (alias, DuckdbType::Json) = column(&doc["column"], &input.columns)? else {
        return Err(unsupported());
    };
    let Some(Node::Object(fields)) = document(literal(schema)?) else {
        return Err(unsupported());
    };
    let [(key, Node::Scalar(kind))] = fields.as_slice() else {
        return Err(unsupported());
    };
    if !simple(key) {
        return Err(unsupported());
    }
    let ty = match kind.to_ascii_uppercase().as_str() {
        "\"INTEGER\"" | "\"INT\"" => DuckdbType::INTEGER,
        "\"VARCHAR\"" => DuckdbType::Varchar,
        _ => return Err(unsupported()),
    };
    let (_, values) = input
        .text_values
        .iter()
        .find(|(k, _)| k == &alias)
        .ok_or_else(unsupported)?;
    let mut sql = format!("CASE `{alias}` WHEN NULL THEN NULL");
    for text in values {
        let root = document(text).ok_or_else(unsupported)?;
        if matches!(&root, Node::Scalar(s) if s == JSON_NULL) {
            continue;
        }
        if matches!(&root, Node::Object(items) if items.iter().filter(|(k,_)| k == key).count() > 1)
        {
            return Err(unsupported());
        }
        let value = match located(&root, &format!("$.{key}")).ok_or_else(unsupported)? {
            None if strict && matches!(root, Node::Object(_)) => {
                serde_json::from_str::<Value>(text).map_err(|_| unsupported())?;
                let map = format!("FROM_JSON(`{alias}`, 'MAP<STRING,STRING>')");
                format!(
                    "CAST(ELEMENT_AT(FILTER(MAP_ENTRIES({map}), e -> e.key = '{key}'), 1).value AS {})",
                    cast_type(ty, ty)?
                )
            }
            None if strict => return Err(unsupported()),
            None => "NULL".to_owned(),
            Some(Node::Scalar(s)) if s == JSON_NULL => "NULL".to_owned(),
            Some(Node::Scalar(s)) if strict && ty == DuckdbType::INTEGER => {
                let n = s.parse::<i32>().map_err(|_| unsupported())?;
                format!("CAST('{n}' AS INT)")
            }
            Some(_) if strict => return Err(unsupported()),
            Some(item) => transformed(item, ty).ok_or_else(unsupported)?,
        };
        sql.push_str(&format!(
            " WHEN {} THEN NAMED_STRUCT('{key}', {value})",
            string_literal(text)
        ));
    }
    sql.push_str(&format!(
        " ELSE CAST(NULL AS STRUCT<`{key}`: {}>) END",
        cast_type(ty, ty)?
    ));
    Ok(RecordProjection {
        sql,
        ty: DuckdbType::Struct,
        fields: vec![(key.clone(), ty)],
    })
}

pub(super) fn record_projection(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<RecordProjection>, Refusal> {
    if let Some(record) = constructed(node, input, log)? {
        return Ok(Some(record));
    }
    if let Some(call) = node.get("function")
        && let Some(name) = call["name"].as_str().map(str::to_ascii_lowercase)
        && matches!(
            name.as_str(),
            "json_transform" | "from_json" | "json_transform_strict" | "from_json_strict"
        )
        && let (_, [doc, schema]) = scalar_call(call)?
    {
        let _rule = log.rule(JSON_RULE);
        return json_record(doc, schema, input, name.ends_with("_strict")).map(Some);
    }
    if let Some(call) = node.get("function")
        && matches!(call["name"].as_str(), Some(s) if s.eq_ignore_ascii_case("regexp_extract"))
        && let (_, [arg, pattern, names]) = scalar_call(call)?
        && let Some(array) = names.get("array")
    {
        let _rule = log.rule(TEXT_RULE);
        let (sql, ty) = expression(arg, input, log)?;
        let body = common(literal(pattern)?).ok_or_else(unsupported)?;
        let groups = regex_groups(&body).ok_or_else(unsupported)?;
        let parts = understood(array, "array", &["expressions"])?;
        let keys = list(parts, "expressions");
        if ty != DuckdbType::Varchar || keys.is_empty() || keys.len() > groups {
            return Err(unsupported());
        }
        let mut fields: Columns = Vec::new();
        let mut items: Vec<String> = Vec::new();
        let regex = string_literal(&body);
        for (i, key) in keys.iter().enumerate() {
            let key = literal(key)?;
            if !simple(key) || fields.iter().any(|(k, _)| k.eq_ignore_ascii_case(key)) {
                return Err(unsupported());
            }
            fields.push((key.to_owned(), DuckdbType::Varchar));
            items.push(format!(
                "'{key}', REGEXP_EXTRACT({sql}, {regex}, {})",
                i + 1
            ));
        }
        return Ok(Some(RecordProjection {
            sql: format!(
                "IF({sql} IS NULL, NULL, NAMED_STRUCT({}))",
                items.join(", ")
            ),
            ty: DuckdbType::Struct,
            fields,
        }));
    }
    if let Some(cast) = node.get("cast")
        && matches!(cast["to"]["data_type"].as_str(), Some("struct"))
    {
        let _rule = log.rule(STRUCT_RULE);
        return typed_cast(cast, input, log).map(Some);
    }
    if let Some(row) = row_projection(node, input, log)? {
        return Ok(Some(row));
    }
    if input.records.is_empty() {
        return Ok(None);
    }
    let (alias, op, args) = if let Some(dot) = node.get("column")
        && !dot["table"].is_null()
    {
        understood(dot, "column", &["name", "table"])?;
        (name(&dot["table"])?, "dot".to_owned(), &[][..])
    } else if let Some(sub) = node.get("subscript")
        && let Some(alias) = bare_column(&sub["this"])
    {
        understood(sub, "subscript", &["this", "index"])?;
        (
            alias,
            "subscript".to_owned(),
            std::slice::from_ref(&sub["index"]),
        )
    } else if let Some(call) = node.get("function")
        && let Some(alias) = bare_column(&call["args"][0])
        && call["name"].as_str().is_some_and(|s| {
            s.to_ascii_lowercase().starts_with("struct_") || s.eq_ignore_ascii_case("remap_struct")
        })
    {
        let parts = understood(call, "function", &["name", "args", "set_quantifier"])?;
        if !matches!(call["set_quantifier"].as_str(), None | Some("none")) {
            return Err(unsupported());
        }
        (
            alias,
            call["name"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase(),
            &list(parts, "args")[1..],
        )
    } else {
        return Ok(None);
    };
    let Some((alias, fields)) = input
        .records
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(&alias))
    else {
        return Ok(None);
    };
    let _rule = log.rule(STRUCT_RULE);
    let col = format!("`{alias}`");
    let lookup = |wanted: &str| {
        fields
            .iter()
            .find(|(key, _)| simple(key) && key.eq_ignore_ascii_case(wanted))
    };
    let selected = match (op.as_str(), args) {
        ("dot", []) => lookup(&name(&node["column"]["name"])?),
        ("subscript" | "struct_extract", [arg])
            if matches!(arg["literal"]["literal_type"].as_str(), Some("string")) =>
        {
            lookup(arg["literal"]["value"].as_str().ok_or_else(unsupported)?)
        }
        ("struct_extract_at", [arg]) => fields.get(position(arg)?),
        ("struct_keys", []) if fields.iter().all(|(k, _)| simple(k)) => {
            let keys = fields
                .iter()
                .map(|(k, _)| string_literal(k))
                .collect::<Vec<_>>()
                .join(", ");
            return Ok(Some(RecordProjection {
                sql: format!("IF({col} IS NULL, NULL, ARRAY({keys}))"),
                ty: DuckdbType::list_of(DuckdbType::Varchar),
                fields: Vec::new(),
            }));
        }
        ("struct_values", []) => {
            let mut output: Columns = Vec::new();
            let mut items: Vec<String> = Vec::new();
            for (i, (key, ty)) in fields.iter().enumerate() {
                let unnamed = format!("_field_{}", i + 1);
                items.push(format!("'{unnamed}', {col}.`{key}`"));
                output.push((unnamed, *ty));
            }
            return Ok(Some(RecordProjection {
                sql: format!(
                    "IF({col} IS NULL, NULL, NAMED_STRUCT({}))",
                    items.join(", ")
                ),
                ty: DuckdbType::Struct,
                fields: output,
            }));
        }
        ("remap_struct", [target, mapping, defaults])
            if defaults.get("null").is_some()
                && target["cast"]["this"].get("null").is_some()
                && target["cast"]["to"]["data_type"].as_str() == Some("struct") =>
        {
            let output = typed_cast(&target["cast"], input, log)?.fields;
            return reordered(&col, fields, output, mapping).map(Some);
        }
        ("struct_insert" | "struct_update" | "struct_concat", [arg]) => {
            return edit(&col, fields, (&op, arg), (input, log)).map(Some);
        }
        _ => None,
    };
    let (key, ty) = selected.ok_or_else(unsupported)?;
    Ok(Some(RecordProjection {
        sql: format!("{col}.`{key}`"),
        ty: *ty,
        fields: Vec::new(),
    }))
}

fn reordered(
    col: &str,
    fields: &Columns,
    output: Columns,
    mapping: &Value,
) -> Result<RecordProjection, Refusal> {
    let map = understood(&mapping["struct"], "struct", &["fields"])?;
    let pairs = list(map, "fields");
    if output.len() != fields.len() || pairs.len() != fields.len() {
        return Err(unsupported());
    }
    let mut values: Vec<String> = Vec::new();
    for (key, ty) in &output {
        if !simple(key)
            || !fields.iter().any(|(k, t)| k == key && t == ty)
            || !pairs.iter().any(|pair| {
                pair[0].as_str() == Some(key) && matches!(literal(&pair[1]), Ok(s) if s == key)
            })
        {
            return Err(unsupported());
        }
        values.push(format!("'{key}', {col}.`{key}`"));
    }
    Ok(RecordProjection {
        sql: format!(
            "IF({col} IS NULL, NULL, NAMED_STRUCT({}))",
            values.join(", ")
        ),
        ty: DuckdbType::Struct,
        fields: output,
    })
}

fn edit(
    col: &str,
    fields: &Columns,
    (op, arg): (&str, &Value),
    (input, log): (&DatabricksInput, &ProvenanceLog),
) -> Result<RecordProjection, Refusal> {
    let (key, value) = if matches!(op, "struct_concat") {
        let [pair] = arg["struct"]["fields"]
            .as_array()
            .ok_or_else(unsupported)?
            .as_slice()
        else {
            return Err(unsupported());
        };
        (
            pair[0].as_str().ok_or_else(unsupported)?.to_owned(),
            &pair[1],
        )
    } else {
        let named = understood(
            &arg["named_argument"],
            "named_argument",
            &["name", "value", "separator"],
        )?;
        (name(field(named, "name"))?, field(named, "value"))
    };
    if !simple(&key) || !fields.iter().all(|(k, _)| simple(k)) {
        return Err(unsupported());
    }
    let (sql, ty) = expression(value, input, log)?;
    if !scalar(ty) {
        return Err(unsupported());
    }
    let mut output = fields.clone();
    if let Some((k, old)) = output
        .iter_mut()
        .find(|(k, _)| k.eq_ignore_ascii_case(&key))
    {
        if !matches!(op, "struct_update") || *k != key {
            return Err(unsupported());
        }
        *old = ty;
    } else {
        output.push((key.clone(), ty));
    }
    let items = output
        .iter()
        .map(|(k, _)| {
            if *k == key {
                format!("'{k}', {sql}")
            } else {
                format!("'{k}', {col}.`{k}`")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    Ok(RecordProjection {
        sql: format!("NAMED_STRUCT({items})"),
        ty: DuckdbType::Struct,
        fields: output,
    })
}

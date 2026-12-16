//! The same PIVOT and UNPIVOT operations over a FROM item or a preceding pipe block.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::functions::user_functions::find;
use crate::bigquery::conversion::_helpers::queries::query::{Context, Source, relation, select};
use crate::bigquery::conversion::_helpers::support::scope::Columns;
use crate::bigquery::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, outside, quoted, understood,
};
use crate::bigquery::conversion::models::BigqueryType;

pub(crate) fn rotated(
    node: &Value,
    input: Option<Source>,
    cx: Context<'_>,
) -> Result<Source, Refusal> {
    let Some((kind @ ("pivot" | "unpivot"), payload)) = node_kind(node) else {
        return Err(unsupported());
    };
    let fields: &[&str] = match kind {
        "pivot" => &["this", "expressions", "fields"],
        _ => &[
            "this",
            "value_column",
            "name_column",
            "columns",
            "include_nulls",
        ],
    };
    let op = understood(payload, kind, fields)?;
    let inner = Context { top: false, ..cx };
    let source = match input {
        Some(source) => source,
        None => relation(&json!({"expressions": [field(op, "this")]}), inner)?,
    };
    unique(kind, &source.columns)?;
    let result = match kind {
        "pivot" => pivot(op, source, inner)?,
        _ => unpivot(op, source)?,
    };
    unique(kind, &result.columns)?;
    Ok(result)
}

fn unique(kind: &str, columns: &Columns) -> Result<(), Refusal> {
    for (index, (name, _)) in columns.iter().enumerate() {
        if name.is_empty()
            || columns[..index]
                .iter()
                .any(|(other, _)| other.eq_ignore_ascii_case(name))
        {
            return Err(outside(
                kind,
                "the result needs unique nonempty column names".to_owned(),
            ));
        }
    }
    Ok(())
}

fn column<'a>(node: &Value, columns: &'a Columns) -> Result<&'a (String, BigqueryType), Refusal> {
    let Some(("column", payload)) = node_kind(node) else {
        return Err(outside(
            "column",
            "expected an unqualified input column".to_owned(),
        ));
    };
    let name = identifier(field(understood(payload, "column", &["name"])?, "name"))?;
    columns
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .ok_or_else(|| outside("column", format!("no unique input column named {name}")))
}

/// Group by untouched columns, using conditional SUM to keep overflow checks and NULL for missing labels.
fn pivot(op: &Payload, source: Source, cx: Context<'_>) -> Result<Source, Refusal> {
    let ([aggregate], [filter]) = (list(op, "expressions"), list(op, "fields")) else {
        return Err(unsupported());
    };
    let (Some(("function", function)), Some(("in", predicate))) =
        (node_kind(aggregate), node_kind(filter))
    else {
        return Err(unsupported());
    };
    let function = understood(function, "function", &["name", "args", "set_quantifier"])?;
    if !matches!(
        field(function, "set_quantifier").as_str(),
        None | Some("none")
    ) {
        return Err(unsupported());
    }
    let predicate = understood(predicate, "in", &["this", "expressions"])?;
    let [value] = list(function, "args") else {
        return Err(unsupported());
    };
    let key = field(predicate, "this");
    let (key_name, key_type) = column(key, &source.columns)?;
    let (measure, _) = column(value, &source.columns)?;
    if *key_type != BigqueryType::String
        || find(cx.functions, "SUM").is_some()
        || find(cx.functions, "IF").is_some()
        || !field(function, "name")
            .as_str()
            .is_some_and(|name| name.eq_ignore_ascii_case("SUM"))
    {
        return Err(unsupported());
    }
    let mut items: Vec<Value> = source
        .columns
        .iter()
        .filter(|(name, _)| name != key_name && name != measure)
        .map(|(name, _)| json!({"column": {"name": {"name": name}}}))
        .collect();
    let mut block = json!({});
    if !items.is_empty() {
        block["group_by"] = json!({"expressions": items});
    }
    for label in list(predicate, "expressions") {
        let Some(("literal", literal)) = node_kind(label) else {
            return Err(unsupported());
        };
        if !matches!(literal["literal_type"].as_str(), Some("string")) {
            return Err(unsupported());
        }
        let condition = json!({"eq": {"left": key, "right": label}});
        let argument =
            json!({"function": {"name": "IF", "args": [condition, value, {"null": {}}]}});
        let sum = json!({"function": {"name": "SUM", "args": [argument]}});
        items.push(json!({"alias": {"this": sum, "alias": {"name": literal["value"]}}}));
    }
    block["expressions"] = Value::Array(items);
    let (sql, columns) = select(&block, Some(source), cx, None)?;
    Ok(Source::subquery(&sql, columns))
}

/// Project the value before the label and reject input types DuckDB would coerce.
fn unpivot(op: &Payload, source: Source) -> Result<Source, Refusal> {
    let value = identifier(field(op, "value_column"))?;
    let label = identifier(field(op, "name_column"))?;
    let mut columns = source.columns;
    let mut names: Vec<String> = Vec::new();
    let mut data_type = None;
    for item in list(op, "columns") {
        let (name, kind) = column(item, &columns)?;
        if data_type.replace(*kind).is_some_and(|prior| prior != *kind) {
            return Err(outside(
                "unpivot",
                "UNPIVOT needs identical column types".to_owned(),
            ));
        }
        names.push(quoted(name));
        let name = name.clone();
        columns.retain(|(other, _)| *other != name);
    }
    columns.push((
        value.clone(),
        data_type.ok_or_else(|| outside("unpivot", "expected input columns".to_owned()))?,
    ));
    columns.push((label.clone(), BigqueryType::String));
    let projection = columns
        .iter()
        .map(|(name, _)| quoted(name))
        .collect::<Vec<_>>()
        .join(", ");
    let nulls = if flag(op, "include_nulls") {
        " INCLUDE NULLS"
    } else {
        ""
    };
    let sql = format!(
        "SELECT {projection} FROM {} UNPIVOT{nulls} ({} FOR {} IN ({}))",
        source.sql,
        quoted(&value),
        quoted(&label),
        names.join(", ")
    );
    Ok(Source::subquery(&sql, columns))
}

fn unsupported() -> Refusal {
    outside(
        "pivot",
        "only PIVOT with one built-in SUM and string labels converts".to_owned(),
    )
}

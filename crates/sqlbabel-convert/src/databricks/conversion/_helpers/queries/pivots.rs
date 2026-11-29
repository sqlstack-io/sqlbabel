//! `PIVOT` as the grouped query Databricks rewrites it to, and `UNPIVOT` as a `UNION ALL` of its columns.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::literals::quoted_text;
use crate::databricks::conversion::_helpers::queries::joins::Source;
use crate::databricks::conversion::_helpers::support::scope::named;
use crate::databricks::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, quoted, refused, understood,
};
use crate::databricks::conversion::constants::{
    AGGREGATE_CALL_KIND, AGGREGATES, COLUMN_KIND, FUNCTION_KIND, PIVOT_RULE,
};
use crate::databricks::conversion::models::DatabricksType;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

/// The select a `PIVOT` over `inner` stands for, and the name it is read by: each listed value's aggregates, filtered to the rows whose pivot column equals it and NULL in a group without such rows, as Databricks aggregates each value's rows apart, grouped by every column neither reads; and how many of its columns are those grouped ones.
pub(crate) fn pivoted(
    pivot: &Value,
    inner: &Source,
    log: &ProvenanceLog,
) -> Result<(Value, String, usize), Refusal> {
    let pivot = understood(pivot, "pivot", &["this", "expressions", "fields", "alias"])?;
    let _rule = log.rule(PIVOT_RULE);
    let [field_node] = list(pivot, "fields") else {
        return Err(refused(
            "pivot",
            "no rule converts a PIVOT of other than one FOR clause".to_owned(),
        ));
    };
    let Some(("in", within)) = node_kind(field_node) else {
        return Err(refused(
            "pivot",
            "no rule converts a PIVOT whose FOR clause is no IN list".to_owned(),
        ));
    };
    let within = understood(within, "in", &["this", "expressions"])?;
    let column = field(within, "this");
    if !matches!(node_kind(column), Some(("column", _))) {
        return Err(refused(
            "pivot",
            "no rule converts a PIVOT over anything but one column".to_owned(),
        ));
    }
    let mut aggregates: Vec<(Option<String>, &Value)> = Vec::new();
    for item in list(pivot, "expressions") {
        let (alias, call) = match node_kind(item) {
            Some(("alias", alias)) => {
                let alias = understood(alias, "alias", &["this", "alias", "alias_explicit_as"])?;
                (
                    Some(identifier(field(alias, "alias"))?),
                    field(alias, "this"),
                )
            }
            _ => (None, item),
        };
        let aggregate = node_kind(call).is_some_and(|(kind, payload)| {
            let name = payload
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_uppercase();
            kind == FUNCTION_KIND && AGGREGATES.iter().any(|(known, _)| *known == name)
        });
        if !aggregate {
            return Err(refused(
                "pivot",
                "no rule converts a PIVOT of anything but plain aggregate calls".to_owned(),
            ));
        }
        aggregates.push((alias, call));
    }
    if aggregates.len() > 1 && aggregates.iter().any(|(alias, _)| alias.is_none()) {
        return Err(refused(
            "pivot",
            "no rule names the columns of a PIVOT of several unaliased aggregates".to_owned(),
        ));
    }
    let Some((_, pivot_type)) = column
        .pointer("/column/name/name")
        .and_then(Value::as_str)
        .and_then(|name| named(&inner.columns, name))
    else {
        return Err(refused(
            "pivot",
            "the PIVOT column names no column the PIVOT reads".to_owned(),
        ));
    };
    let pivot_type = *pivot_type;
    let mut read: Vec<String> = columns_read(column);
    for (_, call) in &aggregates {
        read.extend(columns_read(call));
    }
    let mut items: Vec<Value> = inner
        .columns
        .iter()
        .filter(|(name, _)| !mentioned(&read, name))
        .map(|(name, _)| column_node(name))
        .collect();
    let keys = items.clone();
    let grouped = keys.len();
    for value in list(within, "expressions") {
        let (value_name, value) = match node_kind(value) {
            Some(("alias", alias)) => {
                let alias = understood(alias, "alias", &["this", "alias", "alias_explicit_as"])?;
                (identifier(field(alias, "alias"))?, field(alias, "this"))
            }
            _ => (literal_name(value)?, value),
        };
        let matched = match node_kind(value) {
            Some(("literal", literal)) => match literal.get("literal_type").and_then(Value::as_str)
            {
                Some("string") => pivot_type == DatabricksType::String,
                Some("number") => {
                    pivot_type.is_integral()
                        && literal
                            .get("value")
                            .and_then(Value::as_str)
                            .is_some_and(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
                }
                _ => false,
            },
            _ => false,
        };
        if !matched {
            return Err(refused(
                "pivot",
                "no rule converts a PIVOT value that is no string or integer literal of the column's type"
                    .to_owned(),
            ));
        }
        for (alias, call) in &aggregates {
            let Some((_, payload)) = node_kind(call) else {
                continue;
            };
            let filter = json!({ "eq": { "left": column, "right": value } });
            let mut filtered = payload.clone();
            if let Some(object) = filtered.as_object_mut() {
                object.insert("filter".to_owned(), filter.clone());
            }
            let present = json!({ "gt": {
                "left": { AGGREGATE_CALL_KIND: {
                    "args": [{ "star": {} }], "filter": filter, "name": "count", "set_quantifier": "none",
                }},
                "right": { "literal": { "literal_type": "number", "value": "0" } },
            }});
            let name = match alias {
                Some(alias) if aggregates.len() > 1 => format!("{value_name}_{alias}"),
                _ => value_name.clone(),
            };
            items.push(json!({ "alias": {
                "this": { "case": { "whens": [[present, { AGGREGATE_CALL_KIND: filtered }]] } },
                "alias": { "name": name, "quoted": true },
            }}));
        }
    }
    let name = match field(pivot, "alias") {
        Value::Null => inner.name.clone(),
        alias => identifier(alias)?,
    };
    let group_by = match keys.is_empty() {
        true => Value::Null,
        false => json!({ "expressions": keys }),
    };
    let select = json!({ "select": {
        "expressions": items,
        "from": { "expressions": [field(pivot, "this")] },
        "group_by": group_by,
    }});
    Ok((select, name, grouped))
}

/// `UNPIVOT [INCLUDE NULLS] (value FOR name IN (columns))` over `inner`: a row per row and column, the other columns first, then the column's name and its value, rows whose value is NULL dropped unless INCLUDE NULLS.
pub(crate) fn unpivoted(
    unpivot: &Value,
    inner: Source,
    log: &ProvenanceLog,
) -> Result<Source, Refusal> {
    let unpivot = understood(
        unpivot,
        "unpivot",
        &[
            "this",
            "columns",
            "include_nulls",
            "name_column",
            "value_column",
            "alias",
        ],
    )?;
    let _rule = log.rule(PIVOT_RULE);
    let name_column = identifier(field(unpivot, "name_column"))?;
    let value_column = identifier(field(unpivot, "value_column"))?;
    let mut unpivoted: Vec<(String, String)> = Vec::new();
    for item in list(unpivot, "columns") {
        let (label, column) = match node_kind(item) {
            Some(("alias", alias)) => {
                let alias = understood(alias, "alias", &["this", "alias", "alias_explicit_as"])?;
                (
                    Some(identifier(field(alias, "alias"))?),
                    field(alias, "this"),
                )
            }
            _ => (None, item),
        };
        let Some(("column", column)) = node_kind(column) else {
            return Err(refused(
                "unpivot",
                "no rule converts an UNPIVOT of anything but columns".to_owned(),
            ));
        };
        let column = understood(column, "column", &["name"])?;
        let written = identifier(field(column, "name"))?;
        let Some((defined, _)) = named(&inner.columns, &written) else {
            return Err(refused(
                "unpivot",
                format!("`{written}` names no column UNPIVOT reads"),
            ));
        };
        unpivoted.push((label.unwrap_or_else(|| defined.clone()), defined.clone()));
    }
    let mut types: Vec<DatabricksType> = Vec::new();
    for (_, column) in &unpivoted {
        if let Some((_, data_type)) = named(&inner.columns, column) {
            types.push(*data_type);
        }
    }
    let Some(value_type) = types.first().copied() else {
        return Err(refused("unpivot", "UNPIVOT of no column".to_owned()));
    };
    if types.iter().any(|data_type| *data_type != value_type) {
        return Err(refused(
            "unpivot",
            "no rule converts an UNPIVOT of columns of several types, which Databricks would widen"
                .to_owned(),
        ));
    }
    let kept: Vec<&(String, _)> = inner
        .columns
        .iter()
        .filter(|(name, _)| !unpivoted_column(&unpivoted, name))
        .collect();
    let kept_items: Vec<String> = kept.iter().map(|(name, _)| quoted(name)).collect();
    let branches: Vec<String> = unpivoted
        .iter()
        .map(|(label, column)| {
            let mut items: Vec<String> = kept_items.clone();
            items.push(format!(
                "{} AS {}",
                quoted_text(label),
                quoted(&name_column)
            ));
            items.push(format!("{} AS {}", quoted(column), quoted(&value_column)));
            let filter = match flag(unpivot, "include_nulls") {
                true => String::new(),
                false => format!(" WHERE {} IS NOT NULL", quoted(column)),
            };
            format!("SELECT {} FROM {}{filter}", items.join(", "), inner.sql)
        })
        .collect();
    let name = match field(unpivot, "alias") {
        Value::Null => inner.name.clone(),
        alias => identifier(alias)?,
    };
    let mut columns: Vec<_> = kept.into_iter().cloned().collect::<Vec<_>>();
    columns.push((name_column, DatabricksType::String));
    columns.push((value_column, value_type));
    Ok(Source {
        sql: format!("({}) AS {}", branches.join(" UNION ALL "), quoted(&name)),
        name,
        columns,
    })
}

/// The names of the columns `node` reads.
fn columns_read(node: &Value) -> Vec<String> {
    let mut read: Vec<String> = Vec::new();
    match node {
        Value::Object(fields) => {
            for (kind, payload) in fields {
                if let (COLUMN_KIND, Some(name)) = (
                    kind.as_str(),
                    payload.pointer("/name/name").and_then(Value::as_str),
                ) {
                    read.push(name.to_owned());
                }
                read.extend(columns_read(payload));
            }
        }
        Value::Array(items) => {
            for item in items {
                read.extend(columns_read(item));
            }
        }
        _ => {}
    }
    read
}

/// Whether `names` holds `name`, compared without case.
fn mentioned(names: &[String], name: &str) -> bool {
    names.iter().any(|listed| listed.eq_ignore_ascii_case(name))
}

/// Whether `name` is one of the columns UNPIVOT turns into rows.
fn unpivoted_column(unpivoted: &[(String, String)], name: &str) -> bool {
    unpivoted.iter().any(|(_, column)| column == name)
}

/// A column reference to `name` as the parser writes one.
fn column_node(name: &str) -> Value {
    json!({ "column": { "name": { "name": name, "quoted": true } } })
}

/// The column name Databricks gives an unaliased PIVOT value: a string's text or a number's digits.
fn literal_name(value: &Value) -> Result<String, Refusal> {
    let text = match node_kind(value) {
        Some(("literal", literal)) => literal.get("value").and_then(Value::as_str),
        _ => None,
    };
    match text {
        Some(text) => Ok(text.to_owned()),
        None => Err(refused(
            "pivot",
            "no rule names a PIVOT column of an unaliased value that is no literal".to_owned(),
        )),
    }
}

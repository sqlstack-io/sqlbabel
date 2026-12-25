//! `UNION`, `EXCEPT` and `INTERSECT` to BigQuery, with `ALL`, `BY NAME`, and an `ORDER BY` and row limit over the result.

use serde_json::{Map, Value};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::query::{
    distinct_columns, order_and_limit, query,
};
use crate::duckdb::conversion::_helpers::queries::relations::with_clause;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Limits, Scope, Site};
use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::constants::{QUERY_RULE, ZERO_SIGN_MERGE_REFUSAL};
use crate::duckdb::conversion::models::{DuckdbOptions, DuckdbType};

/// The name the row numbering of `EXCEPT ALL` and `INTERSECT ALL` starts from.
const COPY_NUMBER: &str = "n";

/// A set operation `kind` over two queries, reading the relations its `WITH` defines after those `fixture` holds.
pub(crate) fn set_operation(
    kind: &str,
    payload: &Value,
    (log, options): (&ProvenanceLog, DuckdbOptions),
    fixture: Option<&Scope>,
) -> Result<(String, Columns), Refusal> {
    let operation = understood(
        payload,
        kind,
        &[
            "left", "right", "all", "by_name", "distinct", "with", "order_by", "limit", "offset",
            "fetch",
        ],
    )?;
    let _rule = log.rule(QUERY_RULE);
    let (prefix, own) = match field(operation, "with") {
        Value::Null => (String::new(), None),
        with => {
            let (sql, context) = with_clause(with, (log, options), fixture)?;
            (sql, Some(context))
        }
    };
    let fixture = own.as_ref().or(fixture);
    let (left_sql, left) = operand(field(operation, "left"), (log, options), fixture)?;
    let right_node = named_after(field(operation, "right"), &left);
    let (mut right_sql, mut right) = operand(&right_node, (log, options), fixture)?;
    if flag(operation, "by_name") {
        (right_sql, right) = by_name(right_sql, &left, &right)?;
    }
    let columns = common_columns(kind, &left, &right)?;
    let all = flag(operation, "all");
    let body = match (kind, all) {
        ("union", true) => format!("{left_sql} UNION ALL {right_sql}"),
        (_, true) => {
            distinct_columns(&columns)?;
            numbered(kind, (&left_sql, &left), (&right_sql, &right))
        }
        (_, false) => {
            distinct_columns(&columns)?;
            format!(
                "{left_sql} {} DISTINCT {right_sql}",
                kind.to_ascii_uppercase()
            )
        }
    };
    zero_signs_kept(kind, &columns)?;
    let mut scope = Scope {
        columns: columns.clone(),
        ..Scope::default()
    };
    for (name, _) in &columns {
        let read = scope
            .read(name)
            .map_err(|reason| refused("order_by", reason))?;
        scope.outputs.push((name.clone(), read));
    }
    let sorting = Site {
        log,
        scope: &scope,
        outputs: true,
        options,
        aggregates: false,
        limits: Limits::default(),
    };
    let tail = order_and_limit(&limit_clauses(operation), sorting)?;
    Ok((format!("{prefix}{body}{tail}"), columns))
}

/// Refuses a set operation `kind` with a DOUBLE column, a list of DOUBLEs, or a STRUCT that may hold one: conversion does not know its rows, which BigQuery may fold to equal constants and merge, 0.0 with -0.0.
pub(crate) fn zero_signs_kept(kind: &str, columns: &Columns) -> Result<(), Refusal> {
    match columns
        .iter()
        .any(|(_, data_type)| holds_double(*data_type))
    {
        true => Err(outside(kind, ZERO_SIGN_MERGE_REFUSAL.to_owned())),
        false => Ok(()),
    }
}

/// Whether a value of `data_type` is or may hold a DOUBLE: a DOUBLE, a list or array of them, or a STRUCT.
pub(crate) fn holds_double(data_type: DuckdbType) -> bool {
    match data_type {
        DuckdbType::Double | DuckdbType::Struct => true,
        DuckdbType::List(element) | DuckdbType::Array { element, .. } => {
            element.get() == DuckdbType::Double
        }
        _ => false,
    }
}

/// One side of a set operation, in parentheses when it is itself a set operation or a block with its own `ORDER BY` or limit, which BigQuery would otherwise read as the whole operation's.
fn operand(
    node: &Value,
    (log, options): (&ProvenanceLog, DuckdbOptions),
    fixture: Option<&Scope>,
) -> Result<(String, Columns), Refusal> {
    let nested = match node_kind(node) {
        Some(("select", select)) => ["order_by", "limit", "offset", "fetch"]
            .iter()
            .any(|part| select.get(part).is_some_and(|value| !value.is_null())),
        _ => true,
    };
    if node_kind(node)
        .and_then(|(_, payload)| payload.get("with"))
        .is_some_and(|with| !with.is_null())
    {
        return Err(refused(
            "with",
            "no rule converts a WITH inside one side of a set operation".to_owned(),
        ));
    }
    let (sql, columns) = query(node, log, options, fixture)?;
    Ok(match nested {
        true => (format!("({sql})"), columns),
        false => (sql, columns),
    })
}

/// The right side's block with each unnamed expression named after the left side's column in its place: DuckDB names the result after the left side, so the right side's names show nowhere.
fn named_after(node: &Value, left: &Columns) -> Value {
    let mut node = node.clone();
    let items = node
        .get_mut("select")
        .and_then(|select| select.get_mut("expressions"))
        .and_then(Value::as_array_mut);
    for (item, (name, _)) in items.into_iter().flatten().zip(left) {
        if !matches!(node_kind(item), Some(("alias" | "column" | "star", _))) {
            let mut alias = Map::new();
            alias.insert("alias".to_owned(), serde_json::json!({ "name": name }));
            alias.insert("this".to_owned(), item.clone());
            *item = serde_json::json!({ "alias": alias });
        }
    }
    node
}

/// The right side of `UNION BY NAME` and its columns, both in the left side's order; refused where the two sides name different columns, which DuckDB fills with NULLs.
fn by_name(
    right_sql: String,
    left: &Columns,
    right: &Columns,
) -> Result<(String, Columns), Refusal> {
    let same_names = left.len() == right.len()
        && left
            .iter()
            .all(|(name, _)| column_named(right, name).is_some());
    if !same_names {
        return Err(refused(
            "by_name",
            "BY NAME over sides naming different columns fills the missing ones with NULLs, which no rule writes".to_owned(),
        ));
    }
    let in_order = left
        .iter()
        .zip(right)
        .all(|((name, _), (other, _))| name.eq_ignore_ascii_case(other));
    if in_order {
        return Ok((right_sql, right.clone()));
    }
    let reordered: Columns = left
        .iter()
        .filter_map(|(name, _)| column_named(right, name).cloned())
        .collect();
    let names: Vec<String> = reordered.iter().map(|(name, _)| quoted(name)).collect();
    Ok((
        format!("(SELECT {} FROM ({right_sql}))", names.join(", ")),
        reordered,
    ))
}

/// The column of `columns` called `name`, compared without case.
fn column_named<'a>(columns: &'a Columns, name: &str) -> Option<&'a (String, DuckdbType)> {
    columns
        .iter()
        .find(|(other, _)| other.eq_ignore_ascii_case(name))
}

/// The result columns: the left side's names, each the type both sides share, a wider integer where both are signed integers, which BigQuery holds alike as INT64.
fn common_columns(kind: &str, left: &Columns, right: &Columns) -> Result<Columns, Refusal> {
    if left.len() != right.len() {
        return Err(refused(
            kind,
            "the two sides of a set operation return different numbers of columns".to_owned(),
        ));
    }
    left.iter()
        .zip(right)
        .map(|((name, ours), (_, theirs))| match (*ours, *theirs) {
            (same, other) if same == other => Ok((name.clone(), same)),
            (DuckdbType::Signed { bits: a }, DuckdbType::Signed { bits: b }) => {
                Ok((name.clone(), DuckdbType::Signed { bits: a.max(b) }))
            }
            (ours, theirs) => Err(outside(
                kind,
                format!(
                    "DuckDB casts {} and {} to a common type for `{name}`, which no rule converts",
                    ours.name(),
                    theirs.name()
                ),
            )),
        })
        .collect()
}

/// `EXCEPT ALL` or `INTERSECT ALL`, which BigQuery lacks: each side's rows numbered among their identical copies, so the DISTINCT operation keeps as many copies as DuckDB does. Identical rows make the numbering order irrelevant.
fn numbered(
    kind: &str,
    (left_sql, left): (&str, &Columns),
    (right_sql, right): (&str, &Columns),
) -> String {
    let taken = |name: &str| {
        left.iter()
            .chain(right)
            .any(|(column, _)| column.eq_ignore_ascii_case(name))
    };
    let copy = (0..)
        .map(|number| match number {
            0 => COPY_NUMBER.to_owned(),
            number => format!("{COPY_NUMBER}{number}"),
        })
        .find(|name| !taken(name))
        .unwrap_or_default();
    let side = |sql: &str, columns: &Columns| {
        let keys: Vec<String> = columns.iter().map(|(name, _)| quoted(name)).collect();
        format!(
            "SELECT *, ROW_NUMBER() OVER (PARTITION BY {}) AS {copy} FROM ({sql})",
            keys.join(", ")
        )
    };
    format!(
        "SELECT * EXCEPT ({copy}) FROM ({} {} DISTINCT {})",
        side(left_sql, left),
        kind.to_ascii_uppercase(),
        side(right_sql, right)
    )
}

/// The operation's `ORDER BY` and limit as a block's clauses: DuckDB writes a set operation's `LIMIT` and `OFFSET` as the bare expression a block wraps in `this`.
fn limit_clauses(operation: &Payload) -> Payload {
    let mut clauses = Map::new();
    for part in ["order_by", "fetch"] {
        clauses.insert(part.to_owned(), field(operation, part).clone());
    }
    for part in ["limit", "offset"] {
        let value = match field(operation, part) {
            Value::Null => Value::Null,
            count => {
                let mut wrapped = Map::new();
                wrapped.insert("this".to_owned(), count.clone());
                Value::Object(wrapped)
            }
        };
        clauses.insert(part.to_owned(), value);
    }
    clauses
}

//! Cursors an effect case declares inside a transaction block: each a DuckDB temporary table of its query's rows in order, taken at `DECLARE` as PostgreSQL's insensitive cursor sees them, from which `FETCH` and `MOVE` remove the rows they pass.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{Catalog, Cursor};
use crate::postgres::conversion::_helpers::effects::objects::query;
use crate::postgres::conversion::_helpers::effects::session::skipped;
use crate::postgres::conversion::_helpers::support::tree::{
    identifier, node_kind, quoted, refused, refused_syntax,
};
use crate::postgres::conversion::constants::{
    CURSOR_FORWARD, CURSOR_PREFIX, CURSOR_QUERY_KEYS, DECLARE_SYNTAX, SPAN_KEY,
};

/// A refusal of the cursor statement `node` for `reason`.
fn unconverted(node: &str, reason: &str) -> Refusal {
    refused(node, reason.to_owned())
}

/// A refusal of a whole `DECLARE` for `reason`, named by its statement key, so it reaches that form alone.
fn declare_refused(reason: &str) -> Refusal {
    refused_syntax(DECLARE_SYNTAX, reason.to_owned())
}

/// The name an operand writes, an identifier wrapped in its node or not.
fn named(operand: &Value) -> Result<String, Refusal> {
    identifier(node_kind(operand).map_or(operand, |(_, payload)| payload))
}

/// Whether `node` holds only what reads a table's columns without raising, fields left empty and source positions aside: columns, literals, comparisons, `AND`, `OR`, `NOT` and `ORDER BY`. PostgreSQL runs a cursor's query as `FETCH` reads it and DuckDB's snapshot at `DECLARE`, so a query that may raise would raise at another statement.
fn raise_free(node: &Value) -> bool {
    match node {
        Value::Object(fields) => fields.iter().all(|(key, value)| {
            let empty = match value {
                Value::Null | Value::Bool(false) => true,
                Value::Array(items) => items.is_empty(),
                _ => false,
            };
            empty
                || key == SPAN_KEY
                || (CURSOR_QUERY_KEYS.contains(&key.as_str()) && raise_free(value))
        }),
        Value::Array(items) => items.iter().all(raise_free),
        _ => true,
    }
}

/// `DECLARE name CURSOR FOR query` inside a transaction block as DuckDB's temporary table of the query's rows, and the cursor the catalog gains; refused outside a block, where PostgreSQL raises 25P01, for a name an open cursor has, for a query without `ORDER BY`, whose rows `FETCH` would read in an order neither engine fixes, and for a query that may raise.
pub(crate) fn declare(
    operands: &[Value],
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<(String, Cursor), Refusal> {
    let [name, select] = operands else {
        return Err(declare_refused("the cursor names no name and query"));
    };
    let name = named(name)?;
    if catalog.before_transaction.is_none() || catalog.partial_rollback {
        return Err(declare_refused(
            "no rule converts a cursor outside a transaction block, where PostgreSQL raises, or in a script that rolls back to a savepoint, which closes the cursors opened after it",
        ));
    }
    if catalog.cursors.iter().any(|cursor| cursor.name == name) {
        return Err(declare_refused(&format!(
            "a cursor `{name}` is already open, which PostgreSQL refuses"
        )));
    }
    let ordered = select
        .get("select")
        .and_then(|payload| payload.get("order_by"))
        .is_some();
    if !ordered || !raise_free(select) {
        return Err(declare_refused(
            "no rule converts a cursor over a query without ORDER BY, or one that may raise, which PostgreSQL does as FETCH reads it and DuckDB as the cursor is declared",
        ));
    }
    let (sql, _) = query(select, (catalog, log))?;
    let cursor = Cursor {
        name,
        snapshot: format!("{CURSOR_PREFIX}{}", catalog.cursors_declared),
    };
    Ok((
        format!("CREATE TEMP TABLE {} AS {sql}", quoted(&cursor.snapshot)),
        cursor,
    ))
}

/// The rows `FETCH` or `MOVE` reads forward from an open cursor, `None` for `ALL`; refused for any other direction, which reads backward or from a set row, and for 0, which reads the current row again.
fn forward_count(operands: &[Value]) -> Result<(Option<u64>, String), Refusal> {
    let [direction, count, name] = operands else {
        return Err(unconverted("fetch", "no rule reads this FETCH or MOVE"));
    };
    let word = |node: &Value| {
        node.get("var")
            .and_then(|var| var.get("this"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let count = match (word(direction).as_deref(), word(count).as_deref()) {
        (Some(CURSOR_FORWARD), Some("ALL")) => None,
        (Some(CURSOR_FORWARD), None) => {
            let digits = count
                .get("literal")
                .and_then(|literal| literal.get("value"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            match digits.parse::<u64>() {
                Ok(count) if count > 0 => Some(count),
                _ => {
                    return Err(unconverted(
                        "fetch",
                        "no rule converts a FETCH or MOVE of 0 or backward rows, which reads the current row again or needs a scrollable plan",
                    ));
                }
            }
        }
        _ => {
            return Err(unconverted(
                "fetch",
                "no rule converts a FETCH or MOVE other than FORWARD, which reads backward or from a set row",
            ));
        }
    };
    Ok((count, named(name)?))
}

/// `FETCH [FORWARD] count | ALL FROM name`, or `MOVE`, as DuckDB's delete of the next rows of the cursor's table, which reports the count PostgreSQL's command tag does and leaves the rows after them for the next read; refused for a cursor the script has not opened in this transaction.
pub(crate) fn fetch(operands: &[Value], catalog: &Catalog) -> Result<String, Refusal> {
    let (count, name) = forward_count(operands)?;
    let Some(cursor) = catalog.cursors.iter().find(|cursor| cursor.name == name) else {
        return Err(unconverted(
            "fetch",
            &format!("this script has no open cursor `{name}`, which PostgreSQL refuses"),
        ));
    };
    let table = format!("temp.{}", quoted(&cursor.snapshot));
    Ok(match count {
        Some(count) => format!(
            "DELETE FROM {table} WHERE rowid IN (SELECT rowid FROM {table} ORDER BY rowid LIMIT {count})"
        ),
        None => format!("DELETE FROM {table}"),
    })
}

/// `CLOSE name` or `CLOSE ALL` as DuckDB's drop of the cursors' tables, and the cursors left open; refused for a cursor the script has not opened.
pub(crate) fn close(
    operands: &[Value],
    catalog: &Catalog,
) -> Result<(String, Vec<Cursor>), Refusal> {
    let all = matches!(
        operands,
        [operand] if operand.get("var").and_then(|var| var.get("this")).and_then(Value::as_str) == Some("ALL")
    );
    let (closed, kept): (Vec<Cursor>, Vec<Cursor>) = match (all, operands) {
        (true, _) => (catalog.cursors.clone(), Vec::new()),
        (false, [name]) => {
            let name = named(name)?;
            catalog
                .cursors
                .iter()
                .cloned()
                .partition(|cursor| cursor.name == name)
        }
        _ => return Err(unconverted("close", "no rule reads this CLOSE")),
    };
    if closed.is_empty() && !all {
        return Err(unconverted(
            "close",
            "this script has no such open cursor, which PostgreSQL refuses to close",
        ));
    }
    let dropped: Vec<String> = closed
        .iter()
        .map(|cursor| format!("DROP TABLE temp.{}", quoted(&cursor.snapshot)))
        .collect();
    let sql = match dropped.is_empty() {
        true => skipped("CLOSE ALL"),
        false => dropped.join("; "),
    };
    Ok((sql, kept))
}

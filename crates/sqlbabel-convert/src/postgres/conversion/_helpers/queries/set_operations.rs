//! `UNION`, `INTERSECT` and `EXCEPT` of query blocks, with the whole result's `ORDER BY` and row limit.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::operators::json_compared;
use crate::postgres::conversion::_helpers::queries::query::{
    Role, common_tables, direction, equality_type, rendered, role_block, row_count, sort_key, tied,
};
use crate::postgres::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::postgres::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside, quoted, refused, understood,
};
use crate::postgres::conversion::constants::{SET_OPERATION_RULE, SET_RESULT, UNION_KIND};
use crate::postgres::conversion::models::{Emitted, PostgresType};

/// A set operation's tree as DuckDB SQL.
struct Operand {
    /// Its DuckDB SQL, parenthesised only where DuckDB would bind it otherwise.
    sql: String,
    /// How tightly its operator binds: `INTERSECT` before `UNION` and `EXCEPT`; a query block binds tightest.
    binding: u8,
    /// Its columns, named by its first block.
    columns: Columns,
    /// Whether an operator in it compares rows, as all but `UNION ALL` do.
    compares: bool,
}

/// The statement `node`, a set operation: its blocks combined as PostgreSQL combines them, each column one type in every block, then the whole result ordered and limited.
pub(crate) fn set_operation(
    node: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Vec<(String, PostgresType)>), Refusal> {
    let Some((kind, payload)) = node_kind(node) else {
        return Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        ));
    };
    let root = understood(
        payload,
        kind,
        &[
            "left",
            "right",
            "all",
            "distinct",
            "with",
            "order_by",
            "limit",
            "offset",
            "with_ties",
        ],
    )?;
    let _rule = log.rule(SET_OPERATION_RULE);
    let tables = match field(root, "with") {
        Value::Null => Vec::new(),
        with => common_tables(with, log)?,
    };
    let visible: Vec<(String, Columns)> = tables
        .iter()
        .map(|table| (table.name.clone(), table.columns.clone()))
        .collect();
    let tree = operation((kind, root), (log, &visible), true)?;
    if tree.compares {
        for (name, data_type) in &tree.columns {
            let value = Emitted {
                sql: quoted(name),
                data_type: *data_type,
                literal: None,
            };
            json_compared(kind, &[&value])?;
            equality_type(kind, *data_type)?;
        }
    }
    let ties = flag(root, "with_ties");
    let outputs: Vec<(String, Emitted)> = tree
        .columns
        .iter()
        .map(|(name, data_type)| {
            (
                name.clone(),
                Emitted {
                    sql: format!("{}.{}", quoted(SET_RESULT), quoted(name)),
                    data_type: *data_type,
                    literal: None,
                },
            )
        })
        .collect();
    let wrapped = ties
        || outputs
            .iter()
            .any(|(_, emitted)| rendered(emitted) != emitted.sql);
    let scope = Scope {
        outputs: outputs.clone(),
        top: true,
        ..Scope::default()
    };
    let site = Site {
        log,
        scope: &scope,
        outputs: true,
        aggregates: false,
        windows: false,
        filter: false,
    };
    let mut keys: Vec<String> = Vec::new();
    let mut inline: Vec<String> = Vec::new();
    if let Some(order_by) = root.get("order_by").filter(|order| !order.is_null()) {
        let order_by = understood(order_by, "order_by", &["expressions"])?;
        for ordered in list(order_by, "expressions") {
            let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
            let (key, written) = sort_key(field(ordered, "this"), site, false)?;
            let direction = direction(ordered);
            keys.push(format!("{}{direction}", key.sql));
            inline.push(format!("{written}{direction}"));
        }
    }
    let mut sql = String::new();
    if !tables.is_empty() {
        let definitions: Vec<&str> = tables.iter().map(|table| table.sql.as_str()).collect();
        sql.push_str(&format!("WITH {} ", definitions.join(", ")));
    }
    match wrapped {
        true => {
            let items: Vec<String> = outputs
                .iter()
                .map(|(name, emitted)| format!("{} AS {}", rendered(emitted), quoted(name)))
                .collect();
            sql.push_str(&format!(
                "SELECT {} FROM ({}) AS {}",
                items.join(", "),
                tree.sql,
                quoted(SET_RESULT)
            ));
        }
        false => sql.push_str(&tree.sql),
    }
    let limit = match field(root, "limit") {
        Value::Null => None,
        limit if matches!(node_kind(limit), Some(("null", _))) => None,
        limit => Some(row_count(limit, "limit")?),
    };
    match (ties, &limit) {
        (true, _) if keys.is_empty() => {
            return Err(outside(
                "fetch",
                "WITH TIES cannot be specified without ORDER BY clause".to_owned(),
            ));
        }
        (true, _) if !field(root, "offset").is_null() => {
            return Err(refused(
                "fetch",
                "no rule converts FETCH ... WITH TIES after an OFFSET".to_owned(),
            ));
        }
        (true, Some(count)) => sql.push_str(&tied(&inline, count)),
        (true, None) => {
            return Err(refused(
                "fetch",
                "no rule converts FETCH ... WITH TIES without a row count".to_owned(),
            ));
        }
        (false, _) => {}
    }
    if !keys.is_empty() {
        let keys = match wrapped {
            true => &inline,
            false => &keys,
        };
        sql.push_str(&format!(" ORDER BY {}", keys.join(", ")));
    }
    if let (false, Some(count)) = (ties, &limit) {
        sql.push_str(&format!(" LIMIT {count}"));
    }
    if let Some(offset) = Some(field(root, "offset")).filter(|offset| !offset.is_null()) {
        sql.push_str(&format!(" OFFSET {}", row_count(offset, "offset")?));
    }
    Ok((sql, tree.columns))
}

/// One operator `kind` of the tree, `UNION`, `INTERSECT` or `EXCEPT`, over its two operands; `first` when its leftmost block names the columns.
fn operation(
    (kind, payload): (&str, &serde_json::Map<String, Value>),
    reading: (&ProvenanceLog, &[(String, Columns)]),
    first: bool,
) -> Result<Operand, Refusal> {
    let all = flag(payload, "all");
    let binding = match kind {
        "intersect" => 2,
        _ => 1,
    };
    let left = operand(field(payload, "left"), reading, first)?;
    let right = operand(field(payload, "right"), reading, false)?;
    if left.columns.len() != right.columns.len() {
        return Err(outside(
            kind,
            format!(
                "each {} query must have the same number of columns",
                kind.to_ascii_uppercase()
            ),
        ));
    }
    if let Some((name, _)) = left
        .columns
        .iter()
        .zip(&right.columns)
        .find(|((_, left), (_, right))| left != right || *left == PostgresType::Null)
        .map(|(left, _)| left)
    {
        return Err(refused(
            kind,
            format!(
                "no rule resolves the column `{name}` of a set operation whose queries give it different types, as PostgreSQL does"
            ),
        ));
    }
    let side = |operand: &Operand, tighter: bool| match tighter {
        true => operand.sql.clone(),
        false => format!("({})", operand.sql),
    };
    let keyword = match all {
        true => format!("{} ALL", kind.to_ascii_uppercase()),
        false => kind.to_ascii_uppercase(),
    };
    Ok(Operand {
        sql: format!(
            "{} {keyword} {}",
            side(&left, left.binding >= binding),
            side(&right, right.binding > binding)
        ),
        binding,
        compares: left.compares || right.compares || !(kind == UNION_KIND && all),
        columns: left.columns,
    })
}

/// An operand of a set operation: a query block, or another operator with nothing of its own but its operands.
fn operand(
    node: &Value,
    (log, visible): (&ProvenanceLog, &[(String, Columns)]),
    first: bool,
) -> Result<Operand, Refusal> {
    match node_kind(node) {
        Some(("select", payload)) => {
            if ["order_by", "limit", "offset", "fetch"]
                .iter()
                .any(|clause| payload.get(clause).is_some_and(|value| !value.is_null()))
            {
                return Err(refused(
                    "select",
                    "no rule converts a set operation's query with its own ORDER BY or row limit"
                        .to_owned(),
                ));
            }
            let (sql, columns) = role_block(payload, log, (visible, &[]), Role::Branch { first })?;
            Ok(Operand {
                sql,
                binding: 3,
                columns,
                compares: false,
            })
        }
        Some((kind @ ("union" | "intersect" | "except"), payload)) => {
            let payload = understood(payload, kind, &["left", "right", "all", "distinct"])?;
            operation((kind, payload), (log, visible), first)
        }
        Some((kind, _)) => Err(refused(
            kind,
            format!("no rule converts a {kind} as a set operation's query"),
        )),
        None => Err(refused(
            "select",
            "a set operation's query is no single node".to_owned(),
        )),
    }
}

//! Projected expressions over aggregate or window results: each result converts alone, then the expression over them, as values the writer does not know apart from a count's range.

use serde_json::Value;
use sqlbabel_blocks::floats::constants::{PAIR_MOMENTS, PAIR_SUMS};
use sqlbabel_blocks::steps::constants::{FLOAT_SUM_ID, STEP_CALL};
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, column_of, literal, predicate, quoted, scalar, unsupported,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_aggregates::{
    aggregate, is_aggregate, window,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_grouping::Grouping;
use crate::duckdb::conversion::_helpers::support::open_input::input_open;
use crate::duckdb::conversion::_helpers::support::scope::Scope;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, node_kind};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted, ListNull};

/// The prefix of the column each result takes inside the expression over results.
const RESULT_OPERAND: &str = "__sqlbabel_result_";

/// The most combinations of known result values an expression over results is checked against.
const MAX_RESULT_COMBINATIONS: usize = 4096;

/// Node kinds whose contents another query reads, so results inside them are not this projection's.
const OTHER_SCOPES: [&str; 2] = ["subquery", "select"];

/// One result inside an expression: the column standing for it, its SQL and type, and every value it can take when the writer knows them.
struct Operand {
    name: String,
    sql: String,
    ty: DuckdbType,
    values: Option<Vec<Constant>>,
}

/// A projected item other than a bare aggregate or window call, as `scalar` converts it, or else, holding aggregates or, ungrouped, window calls but not both, with each result read alone; with how many aggregate items it is. A grouped item reads no column but its keys outside aggregates.
pub(crate) fn projected(
    value: &Value,
    group: Option<&Grouping>,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType, usize), Refusal> {
    if group.is_some_and(|group| !group.reads_keys(value, &input.scope)) {
        return Err(unsupported("group_by"));
    }
    let aggregates = holds_aggregate(value);
    let windows = any_window(value, |_| true);
    match scalar(value, input, log) {
        Ok((sql, ty)) => Ok((sql, ty, 0)),
        Err(_) if aggregates != windows && (group.is_none() || !windows) => {
            let (sql, ty) = result_expression(value, input, log)?;
            Ok((sql, ty, usize::from(aggregates)))
        }
        Err(refusal) => Err(refusal),
    }
}

/// A QUALIFY condition holding no aggregate: a filter as WHERE takes it without window calls, else each window result converted alone, then the condition over them, which must be BOOLEAN as DuckDB reads it.
pub(crate) fn qualified(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    if holds_aggregate(node) {
        return Err(unsupported("qualify"));
    }
    if !any_window(node, |_| true) {
        return predicate(node, input, log);
    }
    match result_expression(node, input, log)? {
        (sql, DuckdbType::Boolean) => Ok(sql),
        _ => Err(unsupported("qualify")),
    }
}

/// The column a QUALIFY of `row_number() OVER (PARTITION BY column ...) = 1` leaves one row for each value of, NULL included, so ordering by it alone is unique.
pub(crate) fn first_per_partition(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let Some(pair) = unwrapped(node).get("eq") else {
        return Ok(None);
    };
    let right = unwrapped(&pair["right"]);
    if !matches!(node_kind(right), Some(("literal", _))) {
        return Ok(None);
    }
    let one = literal(right, log)?.constant;
    let Some(call) = unwrapped(&pair["left"]).get("window_function") else {
        return Ok(None);
    };
    let numbered = call["this"]["function"]["name"]
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case("row_number"));
    let Some([column]) = call["over"]["partition_by"].as_array().map(Vec::as_slice) else {
        return Ok(None);
    };
    if !numbered || !matches!(one, Some(Constant::Int(1) | Constant::Decimal(1))) {
        return Ok(None);
    }
    Ok(Some(
        column_of(column, &input.scope, unsupported)?.0.clone(),
    ))
}

/// `node` without the casts and parentheses around it.
fn unwrapped(mut node: &Value) -> &Value {
    while let Some(("cast" | "paren", payload)) = node_kind(node) {
        node = &payload["this"];
    }
    node
}

/// Whether a final sort must break ties because a window is not a whole-partition count, bit aggregate or guarded moment.
pub(super) fn requires_total_order(node: &Value) -> bool {
    any_window(node, |window| {
        let over = &window["over"];
        if !over["frame"].is_null()
            || over["order_by"]
                .as_array()
                .is_some_and(|keys| !keys.is_empty())
        {
            return true;
        }
        let Some(("function" | "aggregate_function", call)) = node_kind(&window["this"]) else {
            return true;
        };
        let name = call["name"].as_str().unwrap_or_default();
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "count" | "bit_and" | "bit_or" | "bit_xor"
        ) {
            return false;
        }
        let id = call["args"][0]["literal"]["value"].as_str();
        !name.eq_ignore_ascii_case(STEP_CALL)
            || !all_steps().iter().any(|step| {
                Some(step.id) == id
                    && (step.id == FLOAT_SUM_ID || matches!(step.block, PAIR_MOMENTS | PAIR_SUMS))
            })
    })
}

/// Whether `node` holds a matching window call outside any subquery.
fn any_window(node: &Value, matches: fn(&Value) -> bool) -> bool {
    match node {
        Value::Object(fields) => fields.iter().any(|(kind, value)| {
            (matches!(kind.as_str(), "window_function") && matches(value))
                || (!OTHER_SCOPES.contains(&kind.as_str()) && any_window(value, matches))
        }),
        Value::Array(items) => items.iter().any(|item| any_window(item, matches)),
        _ => false,
    }
}

/// Whether `node` holds an aggregate of the input outside any window call or subquery.
pub(crate) fn holds_aggregate(node: &Value) -> bool {
    if is_aggregate(node) {
        return true;
    }
    match node {
        Value::Object(fields) => fields.iter().any(|(kind, value)| {
            !matches!(kind.as_str(), "window_function")
                && !OTHER_SCOPES.contains(&kind.as_str())
                && holds_aggregate(value)
        }),
        Value::Array(items) => items.iter().any(holds_aggregate),
        _ => false,
    }
}

/// The expression over results, checked against every combination of the values its results can take: one row per combination, so a check that holds on every row holds for the result. Each result's column is found again by its name in the SQL, so an item already holding that name, such as in a string, refuses.
fn result_expression(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if node.to_string().contains(RESULT_OPERAND) {
        return Err(unsupported("aggregate values"));
    }
    let (tree, operands) = operands(node.clone(), input, log, Vec::new())?;
    let mut rows: Vec<Vec<Emitted>> = vec![Vec::new()];
    for operand in &operands {
        let cells: Vec<Emitted> = match &operand.values {
            Some(values) => values
                .iter()
                .map(|value| Emitted {
                    constant: Some(value.clone()),
                    ..unknown(operand)
                })
                .collect(),
            None => vec![unknown(operand)],
        };
        if rows.len() * cells.len() > MAX_RESULT_COMBINATIONS {
            return Err(unsupported("aggregate values"));
        }
        let mut next: Vec<Vec<Emitted>> = Vec::with_capacity(rows.len() * cells.len());
        for row in &rows {
            for cell in &cells {
                let mut row = row.clone();
                row.push(cell.clone());
                next.push(row);
            }
        }
        rows = next;
    }
    let after = Input {
        scope: Scope {
            columns: operands.iter().map(|o| (o.name.clone(), o.ty)).collect(),
            ..Scope::default()
        },
        rows,
        bare: true,
        ..Input::default()
    };
    let (mut sql, ty) = scalar(&tree, &after, log)?;
    for operand in &operands {
        sql = sql.replace(&quoted(&operand.name)?, &format!("({})", operand.sql));
    }
    Ok((sql, ty))
}

/// An operand the writer reads as its SQL and knows nothing more about.
fn unknown(operand: &Operand) -> Emitted {
    Emitted {
        sql: operand.sql.clone(),
        data_type: operand.ty,
        constant: None,
        atomic: false,
        integer_literal: false,
        json_read: None,
        list_null: ListNull::Unknown,
        fields: Vec::new(),
    }
}

/// Every value a ranking window call can take, from 1 to the rows it could number, so a check on its result holds on every row; `None` for other window calls.
fn rank_values(payload: &Value, input: &Input) -> Option<Vec<Constant>> {
    if input_open() {
        return None;
    }
    let call = payload["this"].get("function")?;
    let name = call["name"].as_str()?.to_ascii_lowercase();
    let ranked = matches!(name.as_str(), "row_number" | "rank" | "dense_rank")
        && call["args"].as_array().is_none_or(Vec::is_empty);
    let rows = input.rows.len().max(1);
    ranked.then(|| (1..=rows).map(|n| Constant::Int(n as i128)).collect())
}

/// The values a count can take: any number up to the rows it could count, since a FILTER or WHERE may drop any of them.
fn count_values(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Vec<Constant>>, Refusal> {
    if input_open() {
        return Ok(None);
    }
    let Some(payload) = node_kind(node).and_then(|(_, payload)| payload.as_object()) else {
        return Ok(None);
    };
    let name = field(payload, "name").as_str().unwrap_or_default();
    let plain = matches!(field(payload, "set_quantifier").as_str(), Some("none"));
    let ([arg], true) = (
        list(payload, "args"),
        plain && name.eq_ignore_ascii_case("count"),
    ) else {
        return Ok(None);
    };
    let counted = match arg.get("column") {
        Some(_) => input
            .values(arg, log)?
            .iter()
            .filter(|value| !matches!(value, Constant::Null))
            .count(),
        None => input.rows.len(),
    };
    let counted = i128::try_from(counted).map_err(|_| unsupported("count"))?;
    Ok(Some((0..=counted).map(Constant::Int).collect()))
}

/// `node` with each aggregate and window call replaced by a column naming its converted result, and those results after `found`.
fn operands(
    node: Value,
    input: &Input,
    log: &ProvenanceLog,
    found: Vec<Operand>,
) -> Result<(Value, Vec<Operand>), Refusal> {
    let mut found = found;
    let window_call = node.get("window_function");
    if window_call.is_some() || is_aggregate(&node) {
        let ((sql, ty), values) = match window_call {
            Some(payload) => (
                window(payload, input, log)?,
                rank_values(payload, input).or(count_values(&payload["this"], input, log)?),
            ),
            None => (
                aggregate(&node, input, log, "")?,
                count_values(&node, input, log)?,
            ),
        };
        let name = format!("{RESULT_OPERAND}{}", found.len());
        if input
            .scope
            .columns
            .iter()
            .any(|(column, _)| column.eq_ignore_ascii_case(&name))
        {
            return Err(unsupported("aggregate result name"));
        }
        let column = serde_json::json!({"column": {"name": {"name": name, "quoted": true}}});
        found.push(Operand {
            name,
            sql,
            ty,
            values,
        });
        return Ok((column, found));
    }
    match node {
        Value::Object(fields) => {
            let mut rebuilt = serde_json::Map::new();
            for (kind, value) in fields {
                let value = match OTHER_SCOPES.contains(&kind.as_str()) {
                    true => value,
                    false => {
                        let (value, next) = operands(value, input, log, found)?;
                        found = next;
                        value
                    }
                };
                rebuilt.insert(kind, value);
            }
            Ok((Value::Object(rebuilt), found))
        }
        Value::Array(items) => {
            let mut rebuilt = Vec::with_capacity(items.len());
            for item in items {
                let (item, next) = operands(item, input, log, found)?;
                found = next;
                rebuilt.push(item);
            }
            Ok((Value::Array(rebuilt), found))
        }
        other => Ok((other, found)),
    }
}

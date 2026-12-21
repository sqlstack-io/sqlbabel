//! Prove ordering for limited projections and cumulative counts.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::bound_column;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified, same};
use crate::duckdb::conversion::_helpers::databricks::query::set_key;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{Payload, list};
use crate::duckdb::conversion::constants::{DOUBLE_ZERO, WINDOW_RULE};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

/// Ties cannot change the selected rows if they agree on every projected value.
pub(super) fn ordered_projection(select: &Payload, order: &Payload, columns: &Columns) -> bool {
    let items = list(select, "expressions");
    if items.is_empty() || items.len() != columns.len() {
        return false;
    }
    for (item, (_, ty)) in items.iter().zip(columns) {
        let value = &item["alias"]["this"];
        if value["column"]["table"].is_null()
            || !(set_key(*ty) || matches!(ty, DuckdbType::Decimal { .. }))
            || !list(order, "expressions")
                .iter()
                .any(|term| same(value, &term["this"]))
        {
            return false;
        }
    }
    true
}

/// The text inventory omits nulls. Only equal lengths establish row alignment.
fn unique(input: &Input, group: &str, position: &str) -> bool {
    let Some((_, groups)) = input.text_values.iter().find(|(k, _)| k == group) else {
        return false;
    };
    let Some((_, positions)) = input.cast_values.iter().find(|(k, _)| k == position) else {
        return false;
    };
    let mut seen: BTreeSet<(&String, i32)> = BTreeSet::new();
    groups.len() == positions.len()
        && groups
            .iter()
            .zip(positions)
            .all(|(g, p)| p.is_some_and(|v| v.fract() == DOUBLE_ZERO && seen.insert((g, v as i32))))
}

/// A struct retains null events, which must break adjacency rather than disappear.
pub(super) fn event_count(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let value = &node["cast"]["this"];
    let list = &value["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0];
    let Some(window) = value
        .get("window_function")
        .or_else(|| list.get("window_function"))
    else {
        return Ok(None);
    };
    let filter = &window["this"]["aggregate_function"]["filter"]["paren"]["this"]["gt"];
    let arg = if list.is_null() {
        &filter["left"]
    } else {
        &window["this"]["function"]["args"][0]
    };
    let group = &window["over"]["partition_by"][0]["column"];
    let position = &window["over"]["order_by"][0]["this"]["column"];
    let Some(col) = arg.get("column") else {
        return Ok(None);
    };
    if group.is_null()
        || position.is_null()
        || input.grouped
        || input.generated.is_some()
        || input.outer.is_some()
    {
        return Ok(None);
    }
    let (g, DuckdbType::Varchar) = bound_column(group, input)? else {
        return Ok(None);
    };
    let (p, _) = bound_column(position, input)?;
    let (x, DuckdbType::Decimal { scale: 0, .. }) = bound_column(col, input)? else {
        return Ok(None);
    };
    if !input.int_decimals.contains(&p) || !unique(input, &g, &p) {
        return Ok(None);
    }
    let _rule = log.rule(WINDOW_RULE);
    let frame = |a: &str, b: &str| {
        format!(
            "OVER (PARTITION BY {a} ORDER BY {b} ASC NULLS LAST ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)"
        )
    };
    let over = frame(&qualified(group)?, &qualified(position)?);
    let target = frame(&format!("`{g}`"), &format!("`{p}`"));
    let source = qualified(col)?;
    let cast = |s: &str| format!("CAST({s} AS DECIMAL(18,0))");
    if list.is_null() {
        let Ok(n) = filter["right"]["cast"]["this"]["literal"]["value"]
            .as_str()
            .unwrap_or_default()
            .parse::<u32>()
        else {
            return Ok(None);
        };
        let expected = format!(
            "count(*) FILTER (WHERE ({source} > CAST({n} AS DECIMAL({},0)))) {over}",
            n.to_string().len()
        );
        return Ok(matches_formula(node, &cast(&expected))?
            .then(|| cast(&format!("COUNT_IF(`{x}` > {n}) {target}"))));
    }
    let rows = format!("SORT_ARRAY(COLLECT_LIST(NAMED_STRUCT('pos', `{p}`, 'v', `{x}`)) {target})");
    for (test, predicate, subtracts) in [
        ("events[i] <> events[i-1]", "e.v <> a[i-1].v", false),
        ("events[i] - events[i-1] > 1", "e.v - a[i-1].v > 1", true),
    ] {
        if subtracts && !input.int_decimals.contains(&x) {
            continue;
        }
        let expected = format!(
            "list_transform([list({source}) {over}], lambda events: len(list_filter(range(2, len(events)+1), lambda i: {test})))[1]"
        );
        if matches_formula(node, &cast(&expected))? {
            return Ok(Some(cast(&format!(
                "TRANSFORM(ARRAY({rows}), a -> SIZE(FILTER(a, (e, i) -> CASE WHEN i > 0 THEN {predicate} ELSE FALSE END)))[0]"
            ))));
        }
    }
    Ok(None)
}

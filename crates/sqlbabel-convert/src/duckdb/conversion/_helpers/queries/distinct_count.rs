//! BigQuery can deduplicate a STRUCT in SELECT DISTINCT but not in COUNT(DISTINCT ...).

use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::queries::relations::Relations;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Limits, Scope, Site};
use crate::duckdb::conversion::_helpers::support::tree::{Payload, field, list, understood};
use crate::duckdb::conversion::models::{DuckdbOptions, DuckdbType};

/// Keep NULL tuples in the inner projection: COUNT drops them without dropping their group.
pub(crate) fn distinct_count(
    payload: &Value,
    reading: &Relations,
    log: &ProvenanceLog,
    options: DuckdbOptions,
) -> Result<Option<(Payload, Relations)>, Refusal> {
    let Some((select, groups, argument)) = candidate(payload) else {
        return Ok(None);
    };
    let scope = &reading.scope;
    if scope.relation.is_none() || !reading.filters.is_empty() || scope.outer.is_some() {
        return Ok(None);
    }
    let site = Site {
        scope,
        log,
        options,
        outputs: false,
        aggregates: false,
        limits: Limits::default(),
    };
    let mut columns: Columns = Vec::new();
    let mut items: Vec<String> = Vec::new();
    for group in groups {
        let key = expression(group, site)?;
        let Some((name, _)) = scope.columns.iter().find(|(name, _)| {
            group["column"]["name"]["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        }) else {
            return Ok(None);
        };
        for item in list(select, "expressions") {
            if item["alias"]["alias"]["name"]
                .as_str()
                .is_some_and(|alias| alias.eq_ignore_ascii_case(name))
                && !item["alias"]["this"]["column"]["name"]["name"]
                    .as_str()
                    .is_some_and(|column| column.eq_ignore_ascii_case(name))
            {
                return Ok(None);
            }
        }
        columns.push((name.clone(), key.data_type));
        items.push(key.sql);
    }
    let value = expression(argument, site)?;
    if value.data_type != DuckdbType::Struct {
        return Ok(None);
    }
    let mut reserved = scope.clone();
    reserved.aliases.extend(
        list(select, "expressions")
            .iter()
            .filter_map(|item| item["alias"]["alias"]["name"].as_str().map(str::to_owned)),
    );
    let name = reserved.fresh("pair");
    items.push(format!("{} AS {name}", value.sql));
    columns.push((name.clone(), value.data_type));
    let mut outer = select.clone();
    let item = &mut outer["expressions"][groups.len()]["alias"]["this"];
    let count = if item.get("cast").is_some() {
        &mut item["cast"]["this"]
    } else {
        item
    };
    *count = json!({"function": {"name": "count", "args": [{"column": {"name": {"name": name}}}]}});
    let source = Relations {
        sql: format!(
            " FROM (SELECT DISTINCT {}{})",
            items.join(", "),
            reading.sql
        ),
        filters: Vec::new(),
        scope: Scope {
            columns,
            relation: scope.relation.clone(),
            alias: scope.alias.clone(),
            names: scope.names.clone(),
            anonymous: scope.anonymous,
            ..Scope::default()
        },
    };
    Ok(Some((outer, source)))
}

/// Only a sole count can discard duplicates before aggregation. Keep any cast outside it.
fn candidate(payload: &Value) -> Option<(&Payload, &[Value], &Value)> {
    let (last, keys) = payload.get("expressions")?.as_array()?.split_last()?;
    let item = last.get("alias")?.get("this")?;
    let count = item
        .get("cast")
        .map_or(item, |cast| &cast["this"])
        .get("aggregate_function")?;
    if !count.get("name")?.as_str()?.eq_ignore_ascii_case("count")
        || !matches!(count.get("set_quantifier")?.as_str(), Some("distinct"))
    {
        return None;
    }
    let Ok(call) = understood(
        count,
        "aggregate_function",
        &["name", "args", "set_quantifier"],
    ) else {
        return None;
    };
    let [argument] = list(call, "args") else {
        return None;
    };
    if argument.get("tuple").is_none() && argument.get("case").is_none() {
        return None;
    }
    let Ok(select) = understood(
        payload,
        "select",
        &["with", "from", "expressions", "group_by", "order_by"],
    ) else {
        return None;
    };
    let groups = match field(select, "group_by") {
        Value::Null => &[][..],
        group => {
            let Ok(keys) = understood(group, "group_by", &["expressions"]) else {
                return None;
            };
            list(keys, "expressions")
        }
    };
    if groups.len() != keys.len()
        || groups.iter().any(|g| g.get("column").is_none())
        || keys.iter().any(|k| {
            k.get("alias")
                .map_or(k, |a| &a["this"])
                .get("column")
                .is_none()
        })
    {
        return None;
    }
    if let Some(order) = field(select, "order_by").as_object()
        && list(order, "expressions")
            .iter()
            .any(|k| k["this"].get("column").is_none())
    {
        return None;
    }
    Some((select, groups, argument))
}

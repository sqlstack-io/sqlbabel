//! Defer a text cast through a single projection, so its consumer can still read the local clock.

use serde_json::Value;

use crate::snowflake::conversion::_helpers::expressions::casts::data_type_name;
use crate::snowflake::conversion::_helpers::expressions::temporal::zoned_literal_clock;
use crate::snowflake::conversion::_helpers::support::scope::ProjectedClock;
use crate::snowflake::conversion::_helpers::support::tree::{
    LITERAL_STRING, Payload, identifier_name, list, unexpected_fields,
};
use crate::snowflake::conversion::constants::VALUES_COLUMN_PREFIX;

/// Keep the original text in the CTE, without adding a column or changing any stored type.
pub(crate) fn delayed_clocks(select: &Payload) -> Option<(Value, Vec<(String, ProjectedClock)>)> {
    let [cte] = select.get("with")?.get("ctes")?.as_array()?.as_slice() else {
        return None;
    };
    let body = cte.pointer("/this/select")?.as_object()?;
    let [table] = list(select.get("from")?.as_object()?, "expressions") else {
        return None;
    };
    let table = table.get("table")?.as_object()?;
    if identifier_name(table.get("name")?)? != identifier_name(cte.get("alias")?)?
        || !unexpected_fields(table, &["name", "alias", "alias_explicit_as"]).is_empty()
        || !list(cte.as_object()?, "columns").is_empty()
        || !unexpected_fields(body, &["expressions", "from"]).is_empty()
        || !unexpected_fields(
            select,
            &["with", "from", "expressions", "where_clause", "order_by"],
        )
        .is_empty()
    {
        return None;
    }
    let mut clocks: Vec<(String, ProjectedClock)> = Vec::new();
    let mut rewritten = cte.get("this")?.clone();
    let projections = rewritten.pointer_mut("/select/expressions")?;
    for (index, item) in list(body, "expressions").iter().enumerate() {
        let alias = item.get("alias")?;
        let expression = alias.get("this")?;
        if expression.get("column").is_some() {
            continue;
        }
        let cast = expression.get("cast")?;
        if !matches!(
            data_type_name(cast.get("to")?)?.as_str(),
            "TIMESTAMP_TZ" | "TIMESTAMP_TZ(9)"
        ) {
            return None;
        }
        let source = cast.get("this")?;
        let clock = if explicit(source).is_some() {
            ProjectedClock::Literal(source.pointer("/literal/value")?.as_str()?.to_owned())
        } else {
            let name = identifier_name(source.pointer("/column/name")?)?;
            let [input] = list(body.get("from")?.as_object()?, "expressions") else {
                return None;
            };
            let values = input.get("values")?.as_object()?;
            if !unexpected_fields(values, &["expressions", "alias", "column_aliases"]).is_empty() {
                return None;
            }
            let rows = list(values, "expressions");
            let aliases = list(values, "column_aliases");
            let position = if aliases.is_empty() {
                let width = rows.first()?.get("expressions")?.as_array()?.len();
                (0..width).find(|index| name == format!("{VALUES_COLUMN_PREFIX}{}", index + 1))?
            } else {
                aliases
                    .iter()
                    .position(|alias| identifier_name(alias).as_ref() == Some(&name))?
            };
            let mut utc = true;
            let mut seen = false;
            for row in rows {
                let cell = row.get("expressions")?.get(position)?;
                if cell.get("null").is_none() {
                    utc &= explicit(cell)?;
                    seen = true;
                }
            }
            seen.then_some(ProjectedClock::Values { utc })?
        };
        clocks.push((identifier_name(alias.get("alias")?)?, clock));
        projections[index]["alias"]["this"] = source.clone();
    }
    if clocks.is_empty() {
        return None;
    }
    let mut pending: Vec<_> = select
        .iter()
        .filter_map(|(key, node)| {
            matches!(key.as_str(), "expressions" | "where_clause" | "order_by").then_some(node)
        })
        .collect();
    while let Some(node) = pending.pop() {
        if node.get("star").is_some()
            || node.get("select").is_some()
            || node.get("lambda").is_some()
        {
            return None;
        }
        match node {
            Value::Object(fields) => pending.extend(fields.values()),
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    Some((rewritten, clocks))
}

fn explicit(node: &Value) -> Option<bool> {
    if node.pointer("/literal/literal_type")?.as_str()? != LITERAL_STRING {
        return None;
    }
    let (utc, clock) = zoned_literal_clock(node.pointer("/literal/value")?.as_str()?)?;
    clock.map(|_| utc)
}

//! Defer a text cast through a single projection, so its consumer can still read the local clock.

use serde_json::Value;

use crate::snowflake::conversion::_helpers::expressions::casts::data_type_name;
use crate::snowflake::conversion::_helpers::expressions::scalar::call_name;
use crate::snowflake::conversion::_helpers::expressions::temporal::zoned_literal_clock;
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::unit_name;
use crate::snowflake::conversion::_helpers::support::scope::ProjectedClock;
use crate::snowflake::conversion::_helpers::support::tree::{
    LITERAL_STRING, Payload, flag, identifier_name, integer_literal, list, unexpected_fields,
};
use crate::snowflake::conversion::constants::{CONVERT_TIMEZONE, VALUES_COLUMN_PREFIX};

/// Keep the original text in the CTE, without adding a column or changing any stored type.
pub(crate) fn delayed_clocks(select: &Payload) -> Option<(Value, Vec<(String, ProjectedClock)>)> {
    let [cte] = select.get("with")?.get("ctes")?.as_array()?.as_slice() else {
        return None;
    };
    let [table] = list(select.get("from")?.as_object()?, "expressions") else {
        return None;
    };
    let table = table.get("table")?.as_object()?;
    if identifier_name(table.get("name")?)? != identifier_name(cte.get("alias")?)?
        || !unexpected_fields(table, &["name", "alias", "alias_explicit_as"]).is_empty()
        || !list(cte.as_object()?, "columns").is_empty()
        || !unexpected_fields(
            select,
            &["with", "from", "expressions", "where_clause", "order_by"],
        )
        .is_empty()
    {
        return None;
    }
    let query = cte.get("this")?;
    let union = query.get("union").is_some();
    let expressions = list(select, "expressions");
    let local_readers = union
        && expressions.iter().any(|item| item.get("alias").is_some())
        && expressions.iter().all(|item| {
            if item.get("column").is_some() {
                return true;
            }
            if let Some(reader) = item.pointer("/alias/this")
                && reads_boxed_clock(reader)
            {
                return true;
            }
            if let Some(target) = item.pointer("/alias/this/cast/to").and_then(data_type_name) {
                return matches!(
                    target.as_str(),
                    "DATE" | "TIMESTAMP_NTZ" | "TIMESTAMP_NTZ(9)"
                );
            }
            item.pointer("/alias/this/function").is_some_and(|call| {
                let unit = call.pointer("/args/0").and_then(unit_name);
                match call_name(call).as_str() {
                    "TO_TIMESTAMP_NTZ" => true,
                    "DATE_PART" => {
                        matches!(
                            unit.as_deref(),
                            Some(
                                "YEAR"
                                    | "MONTH"
                                    | "DAY"
                                    | "HOUR"
                                    | "MINUTE"
                                    | "SECOND"
                                    | "DAYOFWEEK"
                                    | "TIMEZONE_HOUR"
                                    | "TIMEZONE_MINUTE"
                            )
                        ) || (expressions.len() > 1
                            && matches!(unit.as_deref(), Some("EPOCH_SECOND")))
                    }
                    "DATEDIFF" | "TIMEDIFF" | "TIMESTAMPDIFF" => {
                        matches!(unit.as_deref(), Some("YEAR" | "MONTH" | "DAY" | "HOUR"))
                    }
                    _ => false,
                }
            })
        });
    let (rewritten, clocks) = project(query.clone(), false, local_readers)?;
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
            || (union
                && node
                    .get("function")
                    .is_some_and(|call| call_name(call) == CONVERT_TIMEZONE))
        {
            return None;
        }
        match node {
            Value::Object(fields) => pending.extend(fields.values()),
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    Some((
        rewritten,
        clocks
            .into_iter()
            .map(|(_, name, clock)| (name, clock))
            .collect(),
    ))
}

fn reads_boxed_clock(reader: &Value) -> bool {
    let boxed = if let Some(call) = reader.get("function")
        && matches!(call_name(call).as_str(), "TO_JSON" | "TO_VARCHAR")
    {
        call.pointer("/args/0")
    } else if matches!(
        reader
            .pointer("/cast/to")
            .and_then(data_type_name)
            .as_deref(),
        Some("VARCHAR")
    ) {
        reader.pointer("/cast/this")
    } else {
        None
    };
    boxed.is_some_and(|value| {
        value
            .get("function")
            .is_some_and(|call| matches!(call_name(call).as_str(), "TO_VARIANT"))
            || matches!(
                value
                    .pointer("/cast/to")
                    .and_then(data_type_name)
                    .as_deref(),
                Some("VARIANT")
            )
            || value.get("j_s_o_n_extract").is_some()
    })
}

type IndexedClock = (usize, String, ProjectedClock);

/// A UNION ALL can carry offset text only if every branch supplies it at the same positions.
fn project(
    mut node: Value,
    union: bool,
    local_readers: bool,
) -> Option<(Value, Vec<IndexedClock>)> {
    if let Some(operation) = node.get_mut("union") {
        let fields = operation.as_object()?;
        if !flag(fields, "all") || !unexpected_fields(fields, &["left", "right", "all"]).is_empty()
        {
            return None;
        }
        let (left, clocks) = project(operation.get_mut("left")?.take(), true, local_readers)?;
        let (right, other) = project(operation.get_mut("right")?.take(), true, local_readers)?;
        if !clocks.iter().map(|c| c.0).eq(other.iter().map(|c| c.0)) {
            return None;
        }
        operation["left"] = left;
        operation["right"] = right;
        return Some((node, clocks));
    }
    let body = node.get("select")?.as_object()?;
    if !unexpected_fields(body, &["expressions", "from"]).is_empty()
        || (union && body.get("from").is_some_and(|from| !from.is_null()))
    {
        return None;
    }
    let mut clocks: Vec<IndexedClock> = Vec::new();
    let mut integers = false;
    for (index, item) in list(body, "expressions").iter().enumerate() {
        let alias = item.get("alias")?;
        let expression = alias.get("this")?;
        if integer_literal(expression).is_some() {
            integers = true;
            continue;
        }
        if expression.get("column").is_some() && !union {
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
        let clock = if union {
            match explicit(source) {
                Some(false) => (),
                Some(true) if local_readers => (),
                None if local_readers && source.get("null").is_some() => (),
                _ => return None,
            }
            ProjectedClock::Values { utc: false }
        } else if explicit(source).is_some() {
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
        clocks.push((index, identifier_name(alias.get("alias")?)?, clock));
    }
    for (index, _, _) in &clocks {
        let expr = &mut node["select"]["expressions"][*index]["alias"]["this"];
        if integers && !local_readers && explicit(&expr["cast"]["this"]) == Some(true) {
            return None;
        }
        *expr = expr["cast"]["this"].take();
    }
    Some((node, clocks))
}

fn explicit(node: &Value) -> Option<bool> {
    if node.pointer("/literal/literal_type")?.as_str()? != LITERAL_STRING {
        return None;
    }
    let (utc, clock) = zoned_literal_clock(node.pointer("/literal/value")?.as_str()?)?;
    clock.map(|_| utc)
}

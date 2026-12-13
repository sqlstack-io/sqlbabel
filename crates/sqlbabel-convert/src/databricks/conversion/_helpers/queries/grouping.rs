//! A block's `GROUP BY`: its keys, the outputs `GROUP BY ALL` groups by, and `ROLLUP`, `CUBE` and `GROUPING SETS`.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::functions::variants::SCHEMA_AGGREGATES;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    digits_value, flag, list, node_kind, outside, refused, understood,
};
use crate::databricks::conversion::constants::{
    AGGREGATE_CALL_KIND, AGGREGATES, ANY_VALUE_NAME, CALENDAR_EQUALITY, COLUMN_KIND,
    FLOAT_ELEMENTS, FUNCTION_KIND, GROUPING_SET_FUNCTIONS, GROUPING_SETS, HIVE_GROUPING_SETS_KIND,
    LOWER_CASE_READ, MAX_CUBE_COLUMNS, ORDERED_PICKS, OWN_AGGREGATES, SHAPE_EQUALITY, TUPLE_KIND,
    UNGROUPED_SKIPS, WITHIN_GROUP_KIND,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted, Literal};
use crate::databricks::estimates::constants::ESTIMATED_AGGREGATES;

/// The `GROUP BY` clause, or none for `GROUP BY ALL` over aggregates only, a global aggregate; `outputs` are the block's results, each with whether its expression holds an aggregate; an integer key names one by position.
pub(crate) fn group_by(
    group_by: &Value,
    outputs: &[(&Emitted, bool)],
    site: Site<'_>,
) -> Result<Option<String>, Refusal> {
    let group = understood(
        group_by,
        "group_by",
        &["expressions", "all", "with_modifier"],
    )?;
    let keys: Vec<String> = match flag(group, "all") {
        true => outputs
            .iter()
            .filter(|(_, aggregated)| !aggregated)
            .map(|(output, _)| key((*output).clone()))
            .collect::<Result<_, _>>()?,
        false => match hive(list(group, "expressions"), site)? {
            Some(sets) => vec![listed_sets(&sets)],
            None => list(group, "expressions")
                .iter()
                .map(|item| match grouping_sets(item, site)? {
                    None => positioned_key(expression(item, site)?, outputs),
                    Some(sets) => Ok(listed_sets(&sets)),
                })
                .collect::<Result<_, _>>()?,
        },
    };
    Ok((!keys.is_empty()).then(|| format!(" GROUP BY {}", keys.join(", "))))
}

/// The SQL of the grouping columns GROUPING and GROUPING_ID read, in Databricks's order: Hive's listed keys, else each key in the order the items first name it. `None` unless the clause has ROLLUP, CUBE or GROUPING SETS, after converting its function keys so one no rule covers refuses as itself rather than as the column the SELECT list reads from it.
pub(crate) fn grouping_columns(
    group_by: &Value,
    site: Site<'_>,
) -> Result<Option<Vec<String>>, Refusal> {
    let group = understood(
        group_by,
        "group_by",
        &["expressions", "all", "with_modifier"],
    )?;
    let items = list(group, "expressions");
    let item_sets = items
        .iter()
        .map(|item| grouping_sets(item, site))
        .collect::<Result<Vec<_>, _>>()?;
    if flag(group, "all") || item_sets.iter().all(Option::is_none) {
        for item in items {
            if matches!(node_kind(item), Some((FUNCTION_KIND, _))) {
                expression(item, site)?;
            }
        }
        return Ok(None);
    }
    let hive = items
        .iter()
        .any(|item| node_kind(item).is_some_and(|(kind, _)| kind == HIVE_GROUPING_SETS_KIND));
    let mut columns: Vec<String> = Vec::new();
    for (item, sets) in items.iter().zip(item_sets) {
        let keys = match sets {
            Some(_) if hive => continue,
            Some(sets) => sets.concat(),
            None => vec![key(expression(item, site)?)?],
        };
        for key in keys {
            if !columns.contains(&key) {
                columns.push(key);
            }
        }
    }
    Ok(Some(columns))
}

/// The sets of Hive's `GROUP BY keys GROUPING SETS (...)`, `None` without one; each key must be in a set, as Databricks returns an always-NULL column otherwise.
fn hive(items: &[Value], site: Site<'_>) -> Result<Option<Vec<Vec<String>>>, Refusal> {
    let Some(sets) = items
        .iter()
        .find(|item| node_kind(item).is_some_and(|(kind, _)| kind == HIVE_GROUPING_SETS_KIND))
    else {
        return Ok(None);
    };
    let Some(sets) = grouping_sets(sets, site)? else {
        return Ok(None);
    };
    for item in items {
        if node_kind(item).is_some_and(|(kind, _)| kind == HIVE_GROUPING_SETS_KIND) {
            continue;
        }
        let listed = key(expression(item, site)?)?;
        if !sets.iter().any(|set| set.contains(&listed)) {
            return Err(refused(
                "group_by",
                "no rule converts a GROUP BY key outside its GROUPING SETS, which Databricks returns as NULL"
                    .to_owned(),
            ));
        }
    }
    Ok(Some(sets))
}

/// Whether `node` calls an aggregate outside a window, as `GROUP BY ALL` leaves such an output ungrouped.
pub(crate) fn aggregates(node: &Value) -> bool {
    match node {
        Value::Object(fields) => fields.iter().any(|(kind, payload)| {
            kind == AGGREGATE_CALL_KIND
                || kind == WITHIN_GROUP_KIND
                || (kind == FUNCTION_KIND && aggregate_name(payload))
                || aggregates(payload)
        }),
        Value::Array(items) => items.iter().any(aggregates),
        _ => false,
    }
}

/// Whether a SELECT list aggregates beside an item that is a bare column; a window, lambda or subquery anywhere in it answers no.
pub(crate) fn ungrouped_column(items: &[Value]) -> bool {
    !items.iter().any(|item| holds(item, UNGROUPED_SKIPS))
        && items.iter().any(aggregates)
        && items.iter().any(bare_column)
}

/// Whether `node` holds a node of one of `kinds`.
pub(crate) fn holds(node: &Value, kinds: &[&str]) -> bool {
    match node {
        Value::Object(fields) => fields
            .iter()
            .any(|(kind, payload)| kinds.contains(&kind.as_str()) || holds(payload, kinds)),
        Value::Array(items) => items.iter().any(|item| holds(item, kinds)),
        _ => false,
    }
}

/// Whether `item`, without its alias and parentheses, is a column: one Databricks reads outside any aggregate, where a column inside a call may be inside one no rule names.
fn bare_column(item: &Value) -> bool {
    match node_kind(item) {
        Some((COLUMN_KIND, _)) => true,
        Some(("alias" | "paren", payload)) => payload.get("this").is_some_and(bare_column),
        _ => false,
    }
}

/// Whether a call's `name` is an aggregate's, FIRST's or LAST's, or one a rule of its own converts.
fn aggregate_name(call: &Value) -> bool {
    let name = call
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_uppercase();
    AGGREGATES.iter().any(|(aggregate, _)| *aggregate == name)
        || ORDERED_PICKS.contains(&name.as_str())
        || name == ANY_VALUE_NAME
        || OWN_AGGREGATES.contains(&name.as_str())
        || SCHEMA_AGGREGATES.contains(&name.as_str())
        || ESTIMATED_AGGREGATES.contains(&name.as_str())
}

/// The grouping set of CUBE's `units` that `mask` keeps, the first unit its highest bit.
fn cube_set(units: &[Vec<String>], mask: usize) -> Vec<String> {
    let mut set: Vec<String> = Vec::new();
    for (index, unit) in units.iter().enumerate() {
        if mask & (1 << (units.len() - 1 - index)) != 0 {
            set.extend(unit.iter().cloned());
        }
    }
    set
}

/// An expression that is no literal: a literal number in `GROUP BY` or `ORDER BY` is a position.
pub(crate) fn not_positional(emitted: Emitted, kind: &str) -> Result<Emitted, Refusal> {
    match emitted.literal {
        Some(_) => Err(refused(
            kind,
            format!("no rule converts a literal in {kind}, which may name a position"),
        )),
        None => Ok(emitted),
    }
}

/// A plain `GROUP BY` key: an integer literal names the output at that position, counted from 1, as Databricks reads it; any other key groups by itself.
fn positioned_key(item: Emitted, outputs: &[(&Emitted, bool)]) -> Result<String, Refusal> {
    let (Some(Literal::Number(text)), DatabricksType::Int) = (&item.literal, item.data_type) else {
        return key(item);
    };
    let Some((output, aggregated)) = digits_value(text)
        .filter(|position| (1..=outputs.len() as u64).contains(position))
        .map(|position| outputs[position as usize - 1])
    else {
        return Err(outside(
            "group_by",
            format!(
                "position {text} is outside the {} columns the query returns, which Databricks rejects",
                outputs.len()
            ),
        ));
    };
    if aggregated {
        return Err(outside(
            "group_by",
            format!(
                "position {text} names an aggregate, which Databricks rejects as a grouping key"
            ),
        ));
    }
    key(output.clone())
}

/// `GROUPING SETS ((...), ...)` of `sets`.
fn listed_sets(sets: &[Vec<String>]) -> String {
    let sets: Vec<String> = sets
        .iter()
        .map(|set| format!("({})", set.join(", ")))
        .collect();
    format!("{GROUPING_SETS} ({})", sets.join(", "))
}

/// The grouping sets `item` stands for, `None` when it is a plain key: `ROLLUP` its prefixes, `CUBE` its subsets, and `GROUPING SETS` each listed set, nested ones stripped as Databricks strips them.
fn grouping_sets(item: &Value, site: Site<'_>) -> Result<Option<Vec<Vec<String>>>, Refusal> {
    let (name, args) = match node_kind(item) {
        Some((FUNCTION_KIND, call)) => {
            let name = call
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_uppercase();
            if !GROUPING_SET_FUNCTIONS.contains(&name.as_str()) {
                return Ok(None);
            }
            let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
            (name, list(call, "args"))
        }
        Some((HIVE_GROUPING_SETS_KIND, sets)) => {
            let sets = understood(sets, HIVE_GROUPING_SETS_KIND, &["expressions"])?;
            (GROUPING_SETS.to_owned(), list(sets, "expressions"))
        }
        _ => return Ok(None),
    };
    let mut units: Vec<Vec<String>> = Vec::new();
    let mut sets: Vec<Vec<String>> = Vec::new();
    for argument in args {
        if let Some(nested) = grouping_sets(argument, site)? {
            match name == GROUPING_SETS {
                true => sets.extend(nested),
                false => {
                    return Err(refused(
                        "group_by",
                        format!("no rule converts a grouping set nested in {name}"),
                    ));
                }
            }
            continue;
        }
        let unit = match node_kind(argument) {
            Some((TUPLE_KIND, tuple)) => {
                let tuple = understood(tuple, "tuple", &["expressions"])?;
                list(tuple, "expressions")
                    .iter()
                    .map(|item| key(expression(item, site)?))
                    .collect::<Result<Vec<String>, Refusal>>()?
            }
            _ => vec![key(expression(argument, site)?)?],
        };
        match name == GROUPING_SETS {
            true => sets.push(unit),
            false => units.push(unit),
        }
    }
    match name.as_str() {
        "ROLLUP" => sets.extend((0..=units.len()).rev().map(|end| units[..end].concat())),
        "CUBE" if units.len() <= MAX_CUBE_COLUMNS => {
            sets.extend(
                (0..1usize << units.len())
                    .rev()
                    .map(|mask| cube_set(&units, mask)),
            );
        }
        "CUBE" => {
            return Err(refused(
                "group_by",
                format!("no rule converts CUBE of more than {MAX_CUBE_COLUMNS} columns"),
            ));
        }
        _ => {}
    }
    if sets.is_empty() {
        return Err(refused("group_by", format!("{name} of nothing")));
    }
    Ok(Some(sets))
}

/// A grouping key's SQL, refused where DuckDB would read it as a position or Databricks groups it otherwise.
fn key(key: Emitted) -> Result<String, Refusal> {
    let key = not_positional(key, "group_by")?;
    let ungroupable = match key.data_type {
        DatabricksType::Struct(fields)
            if !fields.iter().all(|field| {
                matches!(
                    field.data_type,
                    DatabricksType::Timestamp | DatabricksType::TimestampNtz
                )
            }) =>
        {
            Some("no rule groups by a struct of other than timestamps as Databricks does")
        }
        DatabricksType::Variant => Some("no rule groups by a VARIANT as Databricks does"),
        DatabricksType::StructArray(_) => {
            Some("no rule groups by an array of structs as Databricks does")
        }
        DatabricksType::LowerCaseString => Some(LOWER_CASE_READ),
        _ => None,
    };
    if let Some(reason) = ungroupable {
        return Err(refused("group_by", reason.to_owned()));
    }
    if key.data_type == DatabricksType::CalendarInterval {
        return Err(refused("group_by", CALENDAR_EQUALITY.to_owned()));
    }
    if key.data_type.is_shape() {
        return Err(refused("group_by", SHAPE_EQUALITY.to_owned()));
    }
    if matches!(key.data_type, DatabricksType::Array(element) if element.is_float()) {
        return Err(refused("group_by", FLOAT_ELEMENTS.to_owned()));
    }
    if let DatabricksType::Map(..) = key.data_type {
        return Err(outside(
            "group_by",
            "Databricks rejects grouping by a map".to_owned(),
        ));
    }
    Ok(key.sql)
}

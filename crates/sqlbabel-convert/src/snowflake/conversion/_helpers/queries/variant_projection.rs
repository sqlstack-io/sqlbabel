//! Carry a homogeneous scalar through UNION ALL and wrap it at its only reader.

use serde_json::{Value, json};

use crate::snowflake::conversion::_helpers::expressions::casts::data_type_name;
use crate::snowflake::conversion::_helpers::expressions::scalar::call_name;
use crate::snowflake::conversion::_helpers::expressions::structured::plain_cast;
use crate::snowflake::conversion::_helpers::support::scope::Context;
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, column, flag, identifier_name, list, unexpected_fields,
};
use crate::snowflake::conversion::constants::{PERIOD_CONTAINS, VARIANT_NAME};

/// No predicate, sort key or second reader may observe the unwrapped column.
pub(super) fn read(select: &Payload, context: &Context<'_>) -> Option<Payload> {
    let [cte] = list(select.get("with")?.as_object()?, "ctes") else {
        return None;
    };
    let [source] = list(select.get("from")?.as_object()?, "expressions") else {
        return None;
    };
    let table = source.get("table")?.as_object()?;
    if !unexpected_fields(select, &["expressions", "with", "from", "order_by"]).is_empty()
        || !unexpected_fields(table, &["name"]).is_empty()
        || identifier_name(table.get("name")?)? != identifier_name(cte.get("alias")?)?
        || !list(cte.as_object()?, "columns").is_empty()
    {
        return None;
    }
    let (item, preceding) = list(select, "expressions").split_last()?;
    let reader = item.pointer("/alias/this")?;
    let shadowed = |name: &str| {
        context.schema.functions.contains_key(name) || context.options.overrides.contains_key(name)
    };
    let (path, instant) = if let Some(call) = reader.get("function") {
        let name = call_name(call);
        if shadowed(&name) {
            return None;
        }
        let instant = match (name.as_str(), list(call.as_object()?, "args")) {
            (PERIOD_CONTAINS, [_, date]) => Some(column(date)?),
            ("TYPEOF" | "IS_BINARY" | "IS_TIME" | "TO_JSON" | "TO_VARCHAR", [_]) => None,
            _ => return None,
        };
        ("/function/args/0", instant)
    } else {
        plain_cast(reader)?;
        ("/cast/this", None)
    };
    let name = column(reader.pointer(path)?)?;
    if (instant.is_none() && (!preceding.is_empty() || shadowed("TO_VARIANT")))
        || instant.as_ref() == Some(&name)
        || preceding
            .iter()
            .any(|item| column(item).is_none_or(|key| key == name))
    {
        return None;
    }
    if let Some(order) = select.get("order_by").and_then(Value::as_object) {
        for key in list(order, "expressions") {
            if column(key.get("this")?)? == name {
                return None;
            }
        }
    }
    let mut result = select.clone();
    let query = result.get_mut("with")?.pointer_mut("/ctes/0/this")?;
    let replacement = if instant.is_some() {
        let (body, (_, literal)) = unwrap_column(query.take(), &name, date_period)?;
        *query = body;
        Some(literal)
    } else {
        *query = unwrap_column(query.take(), &name, variant)?.0;
        None
    };
    let value = result
        .get_mut("expressions")?
        .as_array_mut()?
        .last_mut()?
        .pointer_mut("/alias/this")?
        .pointer_mut(path)?;
    *value = replacement
        .unwrap_or_else(|| json!({"function":{"name":"TO_VARIANT", "args":[value.take()]}}));
    Some(result)
}

/// Move a constant date period to its only reader without exposing its private representation.
fn date_period(expression: &Value) -> Option<(Value, Value)> {
    let (inner, target) = plain_cast(expression)?;
    let is_period = |ty| {
        matches!(
            data_type_name(ty).as_deref(),
            Some("PERIOD(DATE)" | "PERIOD ( DATE )")
        )
    };
    if !is_period(target) {
        return None;
    }
    let period = match plain_cast(inner) {
        Some((_, ty)) if is_period(ty) => inner,
        _ => expression,
    };
    let (text, _) = plain_cast(period)?;
    text.get("literal")?;
    Some((text.clone(), period.clone()))
}

/// Every branch must wrap the same type or constant at the same position.
fn unwrap_column<T: PartialEq>(
    mut query: Value,
    name: &str,
    extract: fn(&Value) -> Option<(Value, T)>,
) -> Option<(Value, (usize, T))> {
    if let Some(union) = query.get_mut("union") {
        let op = union.as_object()?;
        if !flag(op, "all") || !unexpected_fields(op, &["all", "left", "right"]).is_empty() {
            return None;
        }
        let (left, shape) = unwrap_column(union.get_mut("left")?.take(), name, extract)?;
        let (right, other) = unwrap_column(union.get_mut("right")?.take(), name, extract)?;
        union["left"] = left;
        union["right"] = right;
        return (shape == other).then_some((query, shape));
    }
    let body = query.get_mut("select")?.as_object_mut()?;
    if !unexpected_fields(body, &["expressions"]).is_empty() {
        return None;
    }
    let mut found = None;
    for (index, item) in body
        .get_mut("expressions")?
        .as_array_mut()?
        .iter_mut()
        .enumerate()
    {
        let alias = item.get_mut("alias")?;
        if identifier_name(alias.get("alias")?)? != name {
            let cell = alias.get("this")?;
            plain_cast(cell)
                .map_or(cell, |(value, _)| value)
                .get("literal")
                .or_else(|| cell.pointer("/cast/this/null"))?;
            continue;
        }
        if found.is_some() {
            return None;
        }
        let expression = alias.get_mut("this")?;
        let (scalar, kind) = extract(expression)?;
        *expression = scalar;
        found = Some((index, kind));
    }
    Some((query, found?))
}

fn variant(expression: &Value) -> Option<(Value, String)> {
    let wrapped = match plain_cast(expression) {
        Some((inner, target)) if data_type_name(target)? == VARIANT_NAME => inner,
        _ => expression,
    };
    let call = wrapped.get("function")?;
    let [scalar] = list(call.as_object()?, "args") else {
        return None;
    };
    let (literal, target) = plain_cast(scalar)?;
    literal.get("literal")?;
    let kind = data_type_name(target)?;
    if !matches!(call_name(call).as_str(), "TO_VARIANT")
        || !unexpected_fields(call.as_object()?, &["name", "args"]).is_empty()
        || !matches!(kind.as_str(), "BINARY" | "TIME" | "TIME(9)")
    {
        return None;
    }
    Some((scalar.clone(), kind))
}

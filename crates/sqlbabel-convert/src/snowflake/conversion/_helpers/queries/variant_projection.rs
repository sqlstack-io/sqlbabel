//! Carry a homogeneous scalar through UNION ALL and wrap it at its only reader.

use serde_json::{Value, json};

use crate::snowflake::conversion::_helpers::expressions::casts::data_type_name;
use crate::snowflake::conversion::_helpers::expressions::scalar::call_name;
use crate::snowflake::conversion::_helpers::expressions::structured::plain_cast;
use crate::snowflake::conversion::_helpers::support::scope::Context;
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, column, flag, identifier_name, list, unexpected_fields,
};
use crate::snowflake::conversion::constants::VARIANT_NAME;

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
        || context.schema.functions.contains_key("TO_VARIANT")
        || context.options.overrides.contains_key("TO_VARIANT")
    {
        return None;
    }
    let [item] = list(select, "expressions") else {
        return None;
    };
    let reader = item.pointer("/alias/this")?;
    let path = if let Some(call) = reader.get("function") {
        let name = call_name(call);
        if !matches!(
            name.as_str(),
            "TYPEOF" | "IS_BINARY" | "IS_TIME" | "TO_JSON" | "TO_VARCHAR"
        ) || list(call.as_object()?, "args").len() != 1
            || context.schema.functions.contains_key(&name)
            || context.options.overrides.contains_key(&name)
        {
            return None;
        }
        "/function/args/0"
    } else {
        plain_cast(reader)?;
        "/cast/this"
    };
    let name = column(reader.pointer(path)?)?;
    if let Some(order) = select.get("order_by").and_then(Value::as_object) {
        for key in list(order, "expressions") {
            if column(key.get("this")?)? == name {
                return None;
            }
        }
    }
    let mut result = select.clone();
    let query = result.get_mut("with")?.pointer_mut("/ctes/0/this")?;
    *query = unwrap_column(query.take(), &name)?.0;
    let value = result
        .get_mut("expressions")?
        .pointer_mut("/0/alias/this")?
        .pointer_mut(path)?;
    *value = json!({"function":{"name":"TO_VARIANT", "args":[value.take()]}});
    Some(result)
}

/// Every branch must wrap the same type at the same position.
fn unwrap_column(mut query: Value, name: &str) -> Option<(Value, (usize, String))> {
    if let Some(union) = query.get_mut("union") {
        let op = union.as_object()?;
        if !flag(op, "all") || !unexpected_fields(op, &["all", "left", "right"]).is_empty() {
            return None;
        }
        let (left, shape) = unwrap_column(union.get_mut("left")?.take(), name)?;
        let (right, other) = unwrap_column(union.get_mut("right")?.take(), name)?;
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
            alias.pointer("/this/literal")?;
            continue;
        }
        if found.is_some() {
            return None;
        }
        let expression = alias.get_mut("this")?;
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
        *expression = scalar.clone();
        found = Some((index, kind));
    }
    Some((query, found?))
}

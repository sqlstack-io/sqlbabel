//! Keep array positions as object keys when FLATTEN is the only consumer.

use serde_json::{Value, json};

use crate::snowflake::conversion::_helpers::expressions::scalar::call_name;
use crate::snowflake::conversion::_helpers::queries::flatten::FLATTEN_NAME;
use crate::snowflake::conversion::_helpers::support::scope::Context;
use crate::snowflake::conversion::_helpers::support::tree::{
    LITERAL_STRING, Payload, identifier_name, list, unexpected_fields,
};
use crate::snowflake::conversion::constants::{
    ARRAY_CONSTRUCT_NAME, OBJECT_CONSTRUCTOR, TABLE_WRAPPER,
};

/// FLATTEN exposes the original container through this column.
pub(crate) const ORIGINAL: &str = "THIS";
/// The named FLATTEN argument that supplies the array.
const INPUT: &str = "INPUT";

/// OBJECT_CONSTRUCT drops SQL NULL but retains JSON null. The intermediate object must never escape.
pub(crate) fn indexed_input(select: &Payload, context: &Context<'_>) -> Option<Payload> {
    let sources = list(select.get("from")?.as_object()?, "expressions");
    let (call, direct) = match sources {
        [source] => {
            let wrapper = source.pointer("/alias/this/function")?;
            if call_name(wrapper) != TABLE_WRAPPER
                || wrapper.get("args")?.as_array()?.len() != 1
                || !unexpected_fields(wrapper.as_object()?, &["name", "args"]).is_empty()
                || !unexpected_fields(
                    source.get("alias")?.as_object()?,
                    &["this", "alias", "alias_explicit_as", "alias_keyword"],
                )
                .is_empty()
            {
                return None;
            }
            (wrapper.pointer("/args/0/function")?, true)
        }
        [_, source] => (source.pointer("/lateral/this/function")?, false),
        _ => return None,
    };
    if call_name(call) != FLATTEN_NAME
        || !unexpected_fields(call.as_object()?, &["name", "args"]).is_empty()
        || !unexpected_fields(select, &["with", "from", "expressions", "order_by"]).is_empty()
        || [ARRAY_CONSTRUCT_NAME, OBJECT_CONSTRUCTOR, FLATTEN_NAME]
            .iter()
            .any(|name| {
                context.schema.functions.contains_key(*name)
                    || context.options.overrides.contains_key(*name)
            })
    {
        return None;
    }
    let args = call.get("args")?.as_array()?;
    let input = args.first()?.get("named_argument")?;
    if identifier_name(input.get("name")?)? != INPUT
        || !matches!(args.as_slice(), [_] | [_, _])
        || args.iter().skip(1).any(|arg| {
            arg.pointer("/named_argument/name")
                .and_then(identifier_name)
                .as_deref()
                != Some("OUTER")
        })
    {
        return None;
    }
    let input = input.get("value")?;
    let (array, hidden) = if direct {
        (input, None)
    } else {
        let [cte] = select.get("with")?.get("ctes")?.as_array()?.as_slice() else {
            return None;
        };
        let table = sources.first()?.get("table")?.as_object()?;
        let name = identifier_name(cte.get("alias")?)?;
        let column = input.get("column")?;
        if !unexpected_fields(table, &["name"]).is_empty()
            || identifier_name(table.get("name")?)? != name
            || identifier_name(column.get("table")?)? != name
            || !list(cte.as_object()?, "columns").is_empty()
        {
            return None;
        }
        let body = cte.pointer("/this/select")?.as_object()?;
        if !unexpected_fields(body, &["expressions", "from"]).is_empty() {
            return None;
        }
        let key = identifier_name(column.get("name")?)?;
        let mut found = None;
        for (i, item) in list(body, "expressions").iter().enumerate() {
            let alias = item.get("alias")?;
            if identifier_name(alias.get("alias")?)? == key {
                if found.is_some() {
                    return None;
                }
                found = Some((alias.get("this")?, i));
            } else if found.is_some() || alias.pointer("/this/column").is_none() {
                return None;
            }
        }
        let (array, i) = found?;
        (array, Some((key, i)))
    };
    let function = array.get("function")?;
    let constructor = function.as_object()?;
    let values = list(constructor, "args");
    if call_name(function) != ARRAY_CONSTRUCT_NAME
        || !unexpected_fields(constructor, &["name", "args"]).is_empty()
        || !values.iter().any(|v| v.get("null").is_some())
    {
        return None;
    }
    let mut pending: Vec<_> = ["expressions", "order_by"]
        .iter()
        .filter_map(|k| select.get(*k))
        .collect();
    while let Some(node) = pending.pop() {
        if node.get("star").is_some() || node.get("select").is_some() {
            return None;
        }
        if let Some(column) = node.get("column") {
            let name = identifier_name(column.get("name")?)?;
            if name == ORIGINAL || hidden.as_ref().is_some_and(|(key, _)| key == &name) {
                return None;
            }
        }
        match node {
            Value::Object(fields) => pending.extend(fields.values()),
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    let mut pairs: Vec<Value> = Vec::new();
    for (i, value) in values.iter().enumerate() {
        pairs.push(json!({"literal":{"literal_type":LITERAL_STRING,"value":i.to_string()}}));
        pairs.push(value.clone());
    }
    let mut rewritten = select.clone();
    let target = match hidden {
        Some((_, i)) => rewritten
            .get_mut("with")?
            .pointer_mut(&format!("/ctes/0/this/select/expressions/{i}/alias/this"))?,
        None => rewritten.get_mut("from")?.pointer_mut(
            "/expressions/0/alias/this/function/args/0/function/args/0/named_argument/value",
        )?,
    };
    *target = json!({"function":{"name":OBJECT_CONSTRUCTOR,"args":pairs}});
    Some(rewritten)
}

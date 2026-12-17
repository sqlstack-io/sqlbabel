//! Push the sole bitmap reader down to its builder so the binary state never escapes.

use crate::snowflake::conversion::constants::{BITMAP_ARRAY, BITMAP_BUCKET, BITMAP_BUILD};
use serde_json::Value;

use crate::snowflake::conversion::_helpers::expressions::scalar::call_name;
use crate::snowflake::conversion::_helpers::support::scope::Context;
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, identifier_name, list, unexpected_fields,
};

fn column(node: &Value) -> Option<String> {
    let fields = node.get("column")?.as_object()?;
    if !unexpected_fields(fields, &["name"]).is_empty() {
        return None;
    }
    identifier_name(fields.get("name")?)
}

fn grouping_key(item: &Value) -> Option<(String, &Value)> {
    if let Some(name) = column(item) {
        return Some((name, item));
    }
    let expression = item.pointer("/alias/this")?;
    let call = expression.get("function")?;
    if call_name(call) != BITMAP_BUCKET {
        return None;
    }
    let [input] = list(call.as_object()?, "args") else {
        return None;
    };
    column(input)?;
    Some((identifier_name(item.pointer("/alias/alias")?)?, expression))
}

pub(super) fn read(select: &Payload, context: &Context<'_>) -> Option<Payload> {
    let (reader, keys) = list(select, "expressions").split_last()?;
    let expression = reader.pointer("/alias/this")?;
    let name = call_name(expression.get("function")?);
    if !matches!(name.as_str(), "BITMAP_COUNT" | BITMAP_ARRAY)
        || !unexpected_fields(
            select,
            &["expressions", "from", "order_by", "where_clause", "with"],
        )
        .is_empty()
        || context.schema.functions.contains_key(&name)
        || context.options.overrides.contains_key(&name)
        || context.schema.functions.contains_key(BITMAP_BUCKET)
        || context.options.overrides.contains_key(BITMAP_BUCKET)
    {
        return None;
    }
    let args = expression.pointer("/function/args")?.as_array()?;
    let bitmap = column(args.first()?)?;
    let [source] = list(select.get("from")?.as_object()?, "expressions") else {
        return None;
    };
    let subquery = source.get("subquery")?.as_object()?;
    let inner = subquery.get("this")?.get("select")?.as_object()?;
    if !unexpected_fields(subquery, &["this"]).is_empty()
        || !unexpected_fields(inner, &["expressions", "from", "group_by"]).is_empty()
    {
        return None;
    }
    let (state, projected) = list(inner, "expressions").split_last()?;
    let builder = state.pointer("/alias/this")?;
    if identifier_name(state.pointer("/alias/alias")?)? != bitmap
        || call_name(builder.get("aggregate_function")?) != BITMAP_BUILD
    {
        return None;
    }
    let groups = list(inner.get("group_by")?.as_object()?, "expressions");
    let mut names: std::collections::BTreeMap<String, &Value> = std::collections::BTreeMap::new();
    for item in projected {
        let (key, value) = grouping_key(item)?;
        if key == bitmap
            || !groups
                .iter()
                .any(|group| column(group).as_ref() == Some(&key))
            || names.insert(key, value).is_some()
        {
            return None;
        }
    }
    let key = |node: &Value| names.get(&column(node)?).copied();
    for item in keys {
        key(item)?;
    }
    if let Some(order) = select.get("order_by").and_then(Value::as_object) {
        for item in list(order, "expressions") {
            key(item.get("this")?)?;
        }
    }
    if let Some(filter) = select.get("where_clause").filter(|v| !v.is_null()) {
        let eq = filter.pointer("/this/eq")?;
        key(eq.get("left")?)?;
        eq.pointer("/right/literal")?;
    }
    let mut pushed = expression.clone();
    pushed["function"]["args"][0] = builder.clone();
    match args.as_slice() {
        [_] => (),
        [_, bucket] if name == BITMAP_ARRAY && bucket.get("null").is_some() => (),
        [_, bucket] if name == BITMAP_ARRAY => pushed["function"]["args"][1] = key(bucket)?.clone(),
        _ => return None,
    }
    let mut rewritten = select.clone();
    rewritten.get_mut("expressions")?[keys.len()]["alias"]["this"] = args[0].clone();
    rewritten.get_mut("from")?["expressions"][0]["subquery"]["this"]["select"]["expressions"]
        [projected.len()]["alias"]["this"] = pushed;
    Some(rewritten)
}

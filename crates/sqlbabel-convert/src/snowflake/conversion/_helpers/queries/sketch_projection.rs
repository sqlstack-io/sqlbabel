//! Fuse a private grouped state with its readers while the original observations are available.

use serde_json::{Value, json};

use crate::snowflake::conversion::_helpers::expressions::scalar::call_name;
use crate::snowflake::conversion::_helpers::support::scope::Context;
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, column, identifier_name, integer_literal, list, unexpected_fields,
};
use crate::snowflake::conversion::constants::{
    DIGEST_ACCUMULATE, DIGEST_ESTIMATE, TOP_K_ACCUMULATE, TOP_K_ESTIMATE,
};

fn aggregate<'a>(node: &'a Value, name: &str, ctx: &Context<'_>) -> Option<&'a [Value]> {
    let call = node.get("aggregate_function")?;
    let fields = call.as_object()?;
    (call_name(call) == name
        && !ctx.schema.functions.contains_key(name)
        && !ctx.options.overrides.contains_key(name)
        && unexpected_fields(fields, &["name", "args"]).is_empty())
    .then(|| list(fields, "args"))
}

/// Without compression or eviction, merging states pools observations. Keep both columns so the grouping key still resolves.
pub(super) fn read(select: &Payload, ctx: &Context<'_>) -> Option<Payload> {
    let (last, _) = list(select, "expressions").split_last()?;
    let reader = last.pointer("/alias/this/aggregate_function")?;
    let name = call_name(reader);
    let (build, merge) = match name.as_str() {
        DIGEST_ESTIMATE => (DIGEST_ACCUMULATE, "APPROX_PERCENTILE_COMBINE"),
        TOP_K_ESTIMATE => (TOP_K_ACCUMULATE, "APPROX_TOP_K_COMBINE"),
        _ => return None,
    };
    let arg = aggregate(last.pointer("/alias/this")?, &name, ctx)?.first()?;
    let combine = aggregate(arg, merge, ctx);
    let state = column(match combine {
        None => arg,
        Some(args) => args.first()?,
    })?;
    let mut rows = if combine.is_some() {
        super::bitmap_projection::without_null(select, &state)?
    } else {
        select.clone()
    };
    if !unexpected_fields(&rows, &["expressions", "from", "with", "order_by"]).is_empty() {
        return None;
    }
    let [source] = list(rows.get("from")?.as_object()?, "expressions") else {
        return None;
    };
    let subquery = source.get("subquery")?.as_object()?;
    let inner = subquery.get("this")?.get("select")?.as_object()?;
    let group = inner.get("group_by")?.as_object()?;
    let [key] = list(group, "expressions") else {
        return None;
    };
    let [projected, alias] = list(inner, "expressions") else {
        return None;
    };
    let key_name = column(key)?;
    if key_name == state
        || column(projected)? != key_name
        || identifier_name(alias.pointer("/alias/alias")?)? != state
        || !unexpected_fields(subquery, &["this"]).is_empty()
        || !unexpected_fields(inner, &["expressions", "from", "group_by"]).is_empty()
        || !unexpected_fields(group, &["expressions"]).is_empty()
        || !unexpected_fields(alias.get("alias")?.as_object()?, &["this", "alias"]).is_empty()
    {
        return None;
    }
    let builder = alias.pointer("/alias/this")?;
    let inputs = aggregate(builder, build, ctx)?;
    let value = inputs.first()?;
    if column(value)? == key_name {
        return None;
    }
    let mut items = list(&rows, "expressions").to_vec();
    if let Some(args) = combine {
        match args {
            [_] => (),
            [_, n]
                if build == TOP_K_ACCUMULATE
                    && integer_literal(n)? == integer_literal(inputs.get(1)?)? => {}
            _ => return None,
        }
        if items.len() != 1 || rows.get("order_by").is_some_and(|v| !v.is_null()) {
            return None;
        }
        let combined = builder.clone();
        let mut raw = inner.clone();
        raw.remove("group_by");
        raw.insert("expressions".to_owned(), json!([key, value]));
        rows.get_mut("from")?["expressions"][0]["subquery"]["this"]["select"] = Value::Object(raw);
        items[0]["alias"]["this"]["aggregate_function"]["args"][0] = combined;
    } else {
        if let Some(order) = rows.get("order_by").and_then(Value::as_object) {
            for item in list(order, "expressions") {
                if column(item.get("this")?)? != key_name {
                    return None;
                }
            }
        }
        for item in &mut items {
            if column(item).as_ref() == Some(&key_name) {
                continue;
            }
            let expr = item.pointer_mut("/alias/this")?;
            if column(aggregate(expr, &name, ctx)?.first()?)? != state {
                return None;
            }
            expr["aggregate_function"]["args"][0] = builder.clone();
        }
        let from = inner.get("from")?.clone();
        rows.insert("group_by".to_owned(), Value::Object(group.clone()));
        rows.insert("from".to_owned(), from);
    }
    rows.insert("expressions".to_owned(), Value::Array(items));
    Some(rows)
}

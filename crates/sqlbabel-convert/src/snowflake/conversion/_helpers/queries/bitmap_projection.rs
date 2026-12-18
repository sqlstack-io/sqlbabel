//! Push the sole bitmap reader down to its builder so the binary state never escapes.

use serde_json::{Value, json};
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_semantics::snowflake::typing::types::ColumnSpec;

use crate::snowflake::conversion::_helpers::expressions::scalar::call_name;
use crate::snowflake::conversion::_helpers::queries::query::{
    ConvertedQuery, QueryRequest, convert_select,
};
use crate::snowflake::conversion::_helpers::support::scope::Context;
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, column, flag, identifier_name, list, unexpected_fields,
};
use crate::snowflake::conversion::constants::{
    BITMAP_ARRAY, BITMAP_BUCKET, BITMAP_BUILD, BITMAP_COUNT,
};

/// A trailing NULL state contributes no observations to a combined aggregate.
pub(super) fn without_null(select: &Payload, state: &str) -> Option<Payload> {
    let [source] = list(select.get("from")?.as_object()?, "expressions") else {
        return None;
    };
    let subquery = source.get("subquery")?.as_object()?;
    let Some(union) = subquery.get("this")?.get("union") else {
        return Some(select.clone());
    };
    let op = union.as_object()?;
    let left = union.pointer("/left/select")?.as_object()?;
    let right = union.pointer("/right/select")?.as_object()?;
    let [projected] = list(left, "expressions") else {
        return None;
    };
    let [null] = list(right, "expressions") else {
        return None;
    };
    if !unexpected_fields(select, &["expressions", "from", "with"]).is_empty()
        || !unexpected_fields(subquery, &["this"]).is_empty()
        || !unexpected_fields(op, &["left", "right", "all", "distinct"]).is_empty()
        || !flag(op, "all")
        || flag(op, "distinct")
        || !unexpected_fields(left, &["expressions", "from", "where_clause"]).is_empty()
        || !unexpected_fields(right, &["expressions"]).is_empty()
        || column(projected)? != state
        || null.get("null").is_none()
    {
        return None;
    }
    let mut rows = left.clone();
    if let Some(with) = select.get("with") {
        rows.insert("with".to_owned(), with.clone());
    }
    rows.insert("expressions".to_owned(), select.get("expressions")?.clone());
    Some(rows)
}

fn key_filter(node: &Value, bitmap: &str) -> Option<()> {
    if let Some(and) = node.get("and") {
        key_filter(and.get("left")?, bitmap)?;
        return key_filter(and.get("right")?, bitmap);
    }
    let eq = node.get("eq")?;
    eq.pointer("/right/literal")?;
    (identifier_name(eq.pointer("/left/column/name")?)? != bitmap).then_some(())
}

/// Keep the cross product and its key predicates intact. Only the two state columns change.
fn paired(select: &Payload, args: &[Value]) -> Option<Payload> {
    let mut rows = select.clone();
    let sources = rows.get_mut("from")?["expressions"].as_array_mut()?;
    if sources.len() != args.len() {
        return None;
    }
    let mut projected: Vec<Value> = Vec::new();
    for (source, arg) in sources.iter_mut().zip(args) {
        let column = arg.get("column")?.as_object()?;
        let relation = identifier_name(column.get("table")?)?;
        let bitmap = identifier_name(column.get("name")?)?;
        if !unexpected_fields(column, &["table", "name"]).is_empty()
            || !unexpected_fields(source.get("subquery")?.as_object()?, &["this", "alias"])
                .is_empty()
            || identifier_name(source.pointer("/subquery/alias")?)? != relation
        {
            return None;
        }
        if let Some(filter) = select.get("where_clause").filter(|v| !v.is_null()) {
            key_filter(filter.get("this")?, &bitmap)?;
        }
        let inner = source
            .pointer_mut("/subquery/this/select")?
            .as_object_mut()?;
        if !unexpected_fields(inner, &["expressions", "from", "group_by"]).is_empty() {
            return None;
        }
        let state = inner.get_mut("expressions")?.as_array_mut()?.last_mut()?;
        if identifier_name(state.pointer("/alias/alias")?)? != bitmap {
            return None;
        }
        let builder = state.pointer_mut("/alias/this")?;
        if call_name(builder.get("aggregate_function")?) != BITMAP_BUILD {
            return None;
        }
        *builder = json!({"function":{"name":BITMAP_ARRAY,"args":[builder]}});
        projected.push(json!({"alias":{"this":arg,"alias":column.get("table")?}}));
    }
    rows.insert("expressions".to_owned(), Value::Array(projected));
    Some(rows)
}

/// Combine sorted one-based position sets only inside a single count or array reader.
pub(super) fn combine(
    select: &Payload,
    request: QueryRequest<'_>,
) -> Option<Result<ConvertedQuery, Refusal>> {
    let [item] = list(select, "expressions") else {
        return None;
    };
    let reader = item.pointer("/alias/this/function")?;
    let name = call_name(reader);
    if !matches!(name.as_str(), BITMAP_COUNT | BITMAP_ARRAY)
        || !request.output.written
        || !unexpected_fields(reader.as_object()?, &["name", "args"]).is_empty()
        || !unexpected_fields(select, &["expressions", "from", "where_clause", "with"]).is_empty()
    {
        return None;
    }
    let [input] = list(reader.as_object()?, "args") else {
        return None;
    };
    let operation = input
        .get("aggregate_function")
        .or_else(|| input.get("function"))?;
    let op = call_name(operation);
    let context = request.context;
    if !unexpected_fields(operation.as_object()?, &["name", "args"]).is_empty()
        || [name.as_str(), op.as_str(), BITMAP_ARRAY]
            .into_iter()
            .any(|key| {
                context.schema.functions.contains_key(key)
                    || context.options.overrides.contains_key(key)
            })
    {
        return None;
    }
    let args = list(operation.as_object()?, "args");
    let combine = match op.as_str() {
        "BITMAP_AND_AGG" | "BITMAP_AND" => "list_intersect(a,b)",
        "BITMAP_OR_AGG" | "BITMAP_OR" => "list_distinct(list_concat(a,b))",
        _ => return None,
    };
    let project = |mut rows: Payload, bitmap: &Value| {
        let call = &mut rows.get_mut("expressions")?[0]["alias"]["this"]["function"];
        call["name"] = Value::from(BITMAP_ARRAY);
        call["args"][0] = bitmap.clone();
        read(&rows, context)
    };
    let (pushed, columns, bits) = match (op.ends_with("_AGG"), args) {
        (true, [state]) => (
            project(without_null(select, &column(state)?)?, state)?,
            "bits",
            format!("list_reduce(list(bits::INTEGER[]),lambda a,b: {combine})"),
        ),
        (false, [left, right]) if left.get("null").is_some() || right.get("null").is_some() => {
            let state = if left.get("null").is_some() {
                right
            } else {
                left
            };
            (
                project(select.clone(), state)?,
                "bits",
                "NULL::INTEGER[]".to_owned(),
            )
        }
        (false, [_, _]) => (
            paired(select, args)?,
            "x,y",
            format!("list_reduce([x::INTEGER[],y::INTEGER[]],lambda a,b: {combine})"),
        ),
        _ => return None,
    };
    let alias = identifier_name(item.pointer("/alias/alias")?)?;
    Some(convert_select(&pushed, request, false).map(|(sql, _)| {
        let (result, data_type) = if name == BITMAP_COUNT {
            (
                format!("CAST(coalesce(len({bits}),0) AS DECIMAL(9,0))"),
                SnowflakeType::Number {
                    precision: 9,
                    scale: 0,
                },
            )
        } else {
            (
                format!("to_json(list_sort({bits}))"),
                SnowflakeType::SemiStructured,
            )
        };
        let output = quoted_identifier(&alias, context.log);
        (
            format!("SELECT {result} AS {output} FROM ({sql}) AS states({columns})"),
            vec![ColumnSpec::new(alias, data_type)],
        )
    }))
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

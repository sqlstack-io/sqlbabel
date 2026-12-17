//! Mixed FLOAT and fixed-point VARIANT groups whose only observable key is its text.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_semantics::snowflake::typing::types::{ColumnSpec, ScopeRelation};

use crate::snowflake::conversion::_helpers::expressions::casts::data_type_name;
use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_held};
use crate::snowflake::conversion::_helpers::expressions::spellings::as_typed;
use crate::snowflake::conversion::_helpers::queries::sources::convert_from;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Scope};
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, flag, identifier_name, list, unexpected_fields,
};
use crate::snowflake::conversion::constants::{
    FROM_SUBQUERY, SET_OPERATION, TO_VARIANT_RULE, UNALIASED_SUBQUERY_PREFIX, VARCHAR_NAME,
};

const BUILDER: &str = "TO_VARIANT";

fn column(node: &Value) -> Option<String> {
    let fields = node.get("column")?.as_object()?;
    if !unexpected_fields(fields, &["name"]).is_empty() {
        return None;
    }
    identifier_name(fields.get("name")?)
}

/// A typed projection could reveal which branch supplied the representative of a tie.
fn text_key(select: &Payload) -> Option<String> {
    let [key] = list(select.get("group_by")?.as_object()?, "expressions") else {
        return None;
    };
    let name = column(key)?;
    if !unexpected_fields(
        select,
        &["with", "from", "expressions", "group_by", "order_by"],
    )
    .is_empty()
    {
        return None;
    }
    let mut aliases: Vec<String> = Vec::new();
    for item in list(select, "expressions") {
        let alias = item.get("alias")?;
        let expression = alias.get("this")?;
        let output = identifier_name(alias.get("alias")?)?;
        if output == name {
            return None;
        }
        aliases.push(output);
        if as_typed(expression).is_some_and(|(typed, _)| {
            typed.pointer("/count/star").and_then(Value::as_bool) == Some(true)
        }) {
            continue;
        }
        let cast = expression.get("cast")?;
        if data_type_name(cast.get("to")?)? != VARCHAR_NAME || column(cast.get("this")?)? != name {
            return None;
        }
    }
    if let Some(order) = select.get("order_by").and_then(Value::as_object) {
        for item in list(order, "expressions") {
            if !aliases.contains(&column(item.get("this")?)?) {
                return None;
            }
        }
    }
    Some(name)
}

fn branch(node: &Value) -> Option<(&Payload, &Value)> {
    let select = node.get("select")?.as_object()?;
    let [item] = list(select, "expressions") else {
        return None;
    };
    let [table] = list(select.get("from")?.as_object()?, "expressions") else {
        return None;
    };
    table.get("table")?;
    if let Some(alias) = item.get("alias")
        && !unexpected_fields(
            alias.as_object()?,
            &["this", "alias", "alias_explicit_as", "alias_keyword"],
        )
        .is_empty()
    {
        return None;
    }
    let expression = item.pointer("/alias/this").unwrap_or(item);
    let call = expression.get("function")?;
    let [value] = list(call.as_object()?, "args") else {
        return None;
    };
    if !unexpected_fields(select, &["expressions", "from"]).is_empty()
        || call_name(call) != BUILDER
        || !unexpected_fields(call.as_object()?, &["name", "args"]).is_empty()
    {
        return None;
    }
    column(value)?;
    Some((select, value))
}

fn branches<'a>(select: &'a Payload, name: &str) -> Option<[(&'a Payload, &'a Value); 2]> {
    let [source] = list(select.get("from")?.as_object()?, "expressions") else {
        return None;
    };
    let subquery = source.get("subquery")?.as_object()?;
    let union = subquery.get("this")?.get("union")?.as_object()?;
    if !unexpected_fields(subquery, &["this"]).is_empty()
        || !flag(union, "all")
        || !unexpected_fields(union, &["all", "left", "right"]).is_empty()
    {
        return None;
    }
    let left = union.get("left")?;
    if identifier_name(left.pointer("/select/expressions/0/alias/alias")?)? != name {
        return None;
    }
    Some([branch(left)?, branch(union.get("right")?)?])
}

pub(super) fn source(
    select: &Payload,
    context: &Context<'_>,
) -> Result<Option<(String, Vec<ScopeRelation>)>, Refusal> {
    let Some(name) = text_key(select) else {
        return Ok(None);
    };
    let Some(inputs) = branches(select, &name) else {
        return Ok(None);
    };
    if context.schema.functions.contains_key(BUILDER)
        || context.options.overrides.contains_key(BUILDER)
    {
        return Ok(None);
    }
    let log = context.log;
    let _source = log.rule(FROM_SUBQUERY);
    let _union = log.rule(SET_OPERATION);
    let _variant = log.rule(TO_VARIANT_RULE);
    let mut types: Vec<SnowflakeType> = Vec::new();
    let mut sql: Vec<String> = Vec::new();
    for (branch, node) in inputs {
        let (from, relations) = convert_from(branch, None, context, false)?;
        let scope = Scope::new(relations, None);
        let operand = convert_held(
            node,
            Site {
                scope: &scope,
                context,
                placement: Placement::ROW,
            },
        )?;
        types.push(operand.data_type);
        let guard =
            raised("Expected a numeric VARIANT group key that round-trips through DECIMAL(8,2)");
        let negative_zero = if operand.data_type == SnowflakeType::Float {
            " OR (v = 0 AND signbit(v))"
        } else {
            ""
        };
        sql.push(format!("SELECT list_transform([{}], lambda v: CASE WHEN v IS NULL THEN NULL \
            WHEN try_cast(v AS DECIMAL(8,2)) IS NULL OR v <> try_cast(v AS DECIMAL(8,2)){negative_zero} THEN {guard} \
            ELSE rtrim(rtrim(CAST(CAST(v AS DECIMAL(8,2)) AS VARCHAR),'0'),'.') END)[1]{from}",operand.sql));
    }
    if !matches!(
        types.as_slice(),
        [
            SnowflakeType::Float,
            SnowflakeType::Number { scale: 0..=2, .. }
        ] | [
            SnowflakeType::Number { scale: 0..=2, .. },
            SnowflakeType::Float
        ]
    ) {
        return Ok(None);
    }
    let alias = format!("{UNALIASED_SUBQUERY_PREFIX}0");
    let from = format!(
        " FROM ({}) AS {}({})",
        sql.join(" UNION ALL "),
        quoted_identifier(&alias, log),
        quoted_identifier(&name, log)
    );
    Ok(Some((
        from,
        vec![ScopeRelation {
            alias,
            columns: vec![ColumnSpec::new(name, SnowflakeType::Varchar)],
            merged: Vec::new(),
        }],
    )))
}

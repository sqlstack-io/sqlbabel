//! Sketch estimates restricted to inputs that need no eviction or compression.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Literal};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    function_construct, integer_literal, list, node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::{
    DIGEST_ACCUMULATE, DIGEST_ESTIMATE, DIGEST_RULE, TOP_K, TOP_K_ACCUMULATE, TOP_K_ESTIMATE,
    TOP_K_RULE,
};

const RECORDED_CAPACITY: u64 = 4;
const MAX_COUNTERS: u64 = 100_000;
const MAX_OUTPUT: u64 = 10;
const MEDIAN_THOUSANDTHS: u32 = 500;

fn frequencies(value: &str, over: &str, k: u64, capacity: u64) -> String {
    let overflow = raised("Top-k input exceeds the proven counter capacity");
    let tied = raised("Top-k frequencies tie within the requested ranks");
    let large = raised("Top-k values exceed the supported output size");
    let boundary = k + 1;
    format!(
        "list_transform([list_reverse_sort(list_transform(coalesce(map_entries(histogram({value}){over}),[]), \
         lambda e: row(e['value'],e['key'])))], lambda entries: CASE \
         WHEN len(entries) > {capacity} THEN {overflow} \
         WHEN list_unique(list_transform(entries[:{boundary}], lambda e: e[1])) < least(len(entries),{boundary}) THEN {tied} \
         WHEN list_max(list_transform(entries[:{k}], lambda e: octet_length(encode(CAST(e[2] AS VARCHAR))))) > 65536 THEN {large} \
         ELSE to_json(list_transform(entries[:{k}], lambda e: json_array(e[2],e[1]))) END)[1]"
    )
}

pub(super) fn accumulated<'a>(
    input: &'a Value,
    name: &str,
    site: Site<'_>,
) -> Result<&'a [Value], Refusal> {
    let construct = function_construct(name);
    let refuse = || outside_conditions(construct.clone(), format!("expected a direct {name} call"));
    let Some(("aggregate_function", call)) = node_kind(input) else {
        return Err(refuse());
    };
    if call_name(call) != name
        || site.context.schema.functions.contains_key(name)
        || site.context.options.overrides.contains_key(name)
    {
        return Err(refuse());
    }
    let call = payload_object(call, &construct)?;
    require_understood(call, &["name", "args"], &construct)?;
    Ok(list(call, "args"))
}

pub(super) fn percentile(
    name: &str,
    args: &[Value],
    site: Site<'_>,
    over: &str,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(DIGEST_RULE);
    let refuse = || {
        outside_conditions(
            function_construct(name),
            "expected a whole number or FLOAT and a literal percentile from 0 to 1".to_owned(),
        )
    };
    let [input, fraction] = args else {
        return Err(refuse());
    };
    let Some(Literal::Number(digits)) = convert_expression(fraction, site)?.literal else {
        return Err(refuse());
    };
    let fraction = super::ordered_aggregates::thousandths(&digits).ok_or_else(refuse)?;
    let input = if name == DIGEST_ESTIMATE {
        if input.get("null").is_some() {
            return Ok(Emitted::new(
                "CAST(NULL AS DOUBLE)".to_owned(),
                SnowflakeType::Float,
            ));
        }
        let [value] = accumulated(input, DIGEST_ACCUMULATE, site)? else {
            return Err(refuse());
        };
        value
    } else {
        input
    };
    let value = convert_expression(input, site)?;
    if !matches!(
        value.data_type,
        SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Float
    ) {
        return Err(refuse());
    }
    let overflow = raised("Percentile exceeds six uncompressed observations");
    let inexact = raised("Percentile requires exactly representable quarter steps within 2^50");
    let quantile = if fraction == MEDIAN_THOUSANDTHS {
        "list_median(xs)".to_owned()
    } else {
        format!(
            "list_transform([list_sort(xs)], lambda sorted: \
             list_transform([(len(sorted) - 1) * {fraction}], lambda pos: \
             sorted[1 + pos // 1000] + (sorted[1 + (pos + 999) // 1000] - sorted[1 + pos // 1000]) \
             * (pos % 1000) / 1000.0)[1])[1]"
        )
    };
    Ok(Emitted::new(
        format!(
            "list_transform([list_filter(list(CAST({} AS DOUBLE)){over}, lambda x: x IS NOT NULL)], \
         lambda xs: CASE WHEN len(xs) > 6 THEN {overflow} \
         WHEN list_bool_or(list_transform(xs, lambda x: abs(x) > 1125899906842624 OR x * 4 <> trunc(x * 4))) THEN {inexact} \
         ELSE {quantile} END)[1]",
            value.sql
        ),
        SnowflakeType::Float,
    ))
}

pub(super) fn top_k(
    name: &str,
    args: &[Value],
    site: Site<'_>,
    over: &str,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TOP_K_RULE);
    let refuse = || {
        outside_conditions(
            function_construct(name),
            "expected text or a whole number, a literal top-k from 1 to 10 and enough counters"
                .to_owned(),
        )
    };
    let (input, k, counters) = match args {
        [input] => (input, 1, None),
        [input, k] => (input, integer_literal(k).ok_or_else(refuse)?, None),
        [input, k, n] if name == TOP_K => (input, integer_literal(k).ok_or_else(refuse)?, Some(n)),
        _ => return Err(refuse()),
    };
    let (input, counters) = if name == TOP_K_ESTIMATE {
        if input.get("null").is_some() && (1..=MAX_OUTPUT).contains(&k) {
            return Ok(Emitted::new(
                "CAST(NULL AS JSON)".to_owned(),
                SnowflakeType::SemiStructured,
            ));
        }
        match accumulated(input, TOP_K_ACCUMULATE, site)? {
            [value, n] => (value, Some(n)),
            _ => return Err(refuse()),
        }
    } else {
        (input, counters)
    };
    let capacity = match counters {
        Some(n) => integer_literal(n).ok_or_else(refuse)?,
        None => RECORDED_CAPACITY,
    };
    if !(1..=MAX_OUTPUT).contains(&k) || !(k..=MAX_COUNTERS).contains(&capacity) {
        return Err(refuse());
    }
    let value = convert_expression(input, site)?;
    let key = match value.data_type {
        SnowflakeType::Varchar => value.sql,
        SnowflakeType::Number { scale: 0, .. } => format!("CAST({} AS HUGEINT)", value.sql),
        _ => return Err(refuse()),
    };
    Ok(Emitted::new(
        frequencies(&key, over, k, capacity),
        SnowflakeType::SemiStructured,
    ))
}

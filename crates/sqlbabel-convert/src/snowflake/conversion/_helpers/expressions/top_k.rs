//! Space-Saving has exact counts while every distinct value fits in the counters.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    function_construct, integer_literal, list, node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::{
    TOP_K, TOP_K_ACCUMULATE, TOP_K_ESTIMATE, TOP_K_RULE,
};

const RECORDED_CAPACITY: u64 = 4;
const MAX_COUNTERS: u64 = 100_000;
const MAX_OUTPUT: u64 = 10;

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

pub(super) fn estimate(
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
        let Some(("aggregate_function", call)) = node_kind(input) else {
            return Err(refuse());
        };
        if call_name(call) != TOP_K_ACCUMULATE
            || site.context.schema.functions.contains_key(TOP_K_ACCUMULATE)
            || site
                .context
                .options
                .overrides
                .contains_key(TOP_K_ACCUMULATE)
        {
            return Err(refuse());
        }
        let construct = function_construct(TOP_K_ACCUMULATE);
        let call = payload_object(call, &construct)?;
        require_understood(call, &["name", "args"], &construct)?;
        match list(call, "args") {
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

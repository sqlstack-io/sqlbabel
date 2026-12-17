//! Read positions directly without exposing a substitute for Snowflake's BINARY layout.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::sketches::accumulated;
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::function_construct;
use crate::snowflake::conversion::constants::{
    BITMAP_BUILD, BITMAP_COUNT, BITMAP_RULE, BITMAP_WIDTH,
};

pub(super) fn read(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(BITMAP_RULE);
    let refuse = || {
        outside_conditions(
            function_construct(name),
            "expected a bitmap built directly from whole-number bit positions".to_owned(),
        )
    };
    let count = name == BITMAP_COUNT;
    let (input, bucket) = match args {
        [input] => (input, None),
        [input, bucket] if !count => (input, Some(bucket)),
        _ => return Err(refuse()),
    };
    let data_type = if count {
        SnowflakeType::Number {
            precision: 9,
            scale: 0,
        }
    } else {
        SnowflakeType::SemiStructured
    };
    if bucket.is_none()
        && input.pointer("/cast/this/null").is_some()
        && convert_expression(input, site)?.data_type == SnowflakeType::Binary
    {
        let sql = if count {
            "CAST(0 AS DECIMAL(9,0))"
        } else {
            "CAST(NULL AS JSON)"
        };
        return Ok(Emitted::new(sql.to_owned(), data_type));
    }
    if !site.placement.aggregates {
        return Err(refuse());
    }
    let site = site.placed(Placement::ROW);
    let [argument] = accumulated(input, BITMAP_BUILD, site)? else {
        return Err(refuse());
    };
    let position = convert_expression(argument, site)?;
    if !matches!(position.data_type, SnowflakeType::Number { scale: 0, .. }) {
        return Err(refuse());
    }
    let invalid = raised("Bitmap bit position outside 0 to 32767");
    let result = if let Some(node) = bucket {
        let bucket = convert_expression(node, site)?;
        if !matches!(
            bucket.data_type,
            SnowflakeType::Null | SnowflakeType::Number { scale: 0, .. }
        ) {
            return Err(refuse());
        }
        let unsupported = raised("Bitmap array requires a positive 32-bit bucket");
        format!(
            "list_transform([CAST({} AS HUGEINT)], lambda b: CASE WHEN b IS NULL THEN NULL \
                 WHEN b NOT BETWEEN 1 AND 2147483647 THEN {unsupported} \
                 ELSE to_json(list_transform(list_sort(coalesce(bits,[])), lambda p: (b - 1) * {BITMAP_WIDTH} + p + 1)) END)[1]",
            bucket.sql
        )
    } else if count {
        "CAST(coalesce(len(bits),0) AS DECIMAL(9,0))".to_owned()
    } else {
        "to_json(list_transform(list_sort(coalesce(bits,[])), lambda p: p + 1))".to_owned()
    };
    Ok(Emitted::new(
        format!(
            "list_transform([list_distinct(list(CAST({} AS HUGEINT)))], lambda bits: CASE \
         WHEN list_min(bits) < 0 OR list_max(bits) >= {BITMAP_WIDTH} THEN {invalid} \
         ELSE {result} END)[1]",
            position.sql
        ),
        data_type,
    ))
}

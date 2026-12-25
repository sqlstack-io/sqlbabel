//! `site_types`: the concrete operand types a site's families name.

use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

/// The NUMBER type each `number(p,s)` family names, in order; empty when no family names one, as for a step of fixed types.
pub fn site_types(families: &[String]) -> Vec<SnowflakeType> {
    families
        .iter()
        .filter_map(|family| {
            let (precision, scale) = family
                .strip_prefix("number(")?
                .strip_suffix(')')?
                .split_once(',')?;
            Some(SnowflakeType::Number {
                precision: precision.parse().ok()?,
                scale: scale.parse().ok()?,
            })
        })
        .collect()
}

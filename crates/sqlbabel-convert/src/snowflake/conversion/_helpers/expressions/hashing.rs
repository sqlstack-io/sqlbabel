//! HASH, a known divergence: a hash that keeps Snowflake's equalities, not its values.

use serde_json::Value;
use sqlbabel_blocks::hashing::main::hash_value::hash_value;
use sqlbabel_blocks::semi_structured::main::json_hash_key::json_hash_key;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::support::divergence::diverge;
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::Site;

use crate::snowflake::conversion::constants::{
    HASH_MODULUS, HASH_RESULT_PRECISION, HASH_RULE, HASH_TYPE,
};
use sqlbabel_blocks::hashing::constants::HASH_OFFSET;
use sqlbabel_policy::policy::constants::HASH_DIVERGENCE;

/// HASH of one or more values, each held so that values Snowflake finds equal hash equally.
pub(crate) fn hash_call(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(HASH_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    if arguments.is_empty() {
        return Err(refuse("HASH without arguments, or of *".to_owned()));
    }
    diverge(site.context, HASH_DIVERGENCE, construct)?;
    let operands = arguments
        .iter()
        .map(|argument| convert_expression(argument, site))
        .collect::<Result<Vec<Emitted>, Refusal>>()?;
    Ok(Emitted::new(
        hash_value(
            &hash_keys("HASH", &operands, construct, site)?,
            site.context.log,
        ),
        HASH_TYPE,
    ))
}

/// HASH_AGG of one or more values: a hash of the group's rows, NULLs included, that no order of the rows changes, and 0 for no rows, as Snowflake's; over a partition when `over` is an OVER clause.
pub(crate) fn hash_agg(
    operands: &[Emitted],
    over: &str,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(HASH_RULE);
    if operands.is_empty() {
        return Err(outside_conditions(
            construct.clone(),
            "HASH_AGG without arguments, or of *".to_owned(),
        ));
    }
    diverge(site.context, HASH_DIVERGENCE, construct)?;
    let keys = hash_keys("HASH_AGG", operands, construct, site)?.join(", ");
    Ok(Emitted::new(
        format!(
            "CAST(coalesce(sum(CAST(hash({keys}) AS HUGEINT)){over} % {HASH_MODULUS} - {HASH_OFFSET}, 0) \
             AS DECIMAL({HASH_RESULT_PRECISION},0))"
        ),
        HASH_TYPE,
    ))
}

/// Each operand held so that values Snowflake finds equal hash equally.
fn hash_keys(
    name: &str,
    operands: &[Emitted],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Vec<String>, Refusal> {
    operands
        .iter()
        .map(|operand| match operand.data_type {
            SnowflakeType::Varchar
            | SnowflakeType::Null
            | SnowflakeType::Boolean
            | SnowflakeType::Date => Ok(operand.sql.clone()),
            SnowflakeType::Number { scale: 0, .. } => {
                Ok(format!("CAST({} AS HUGEINT)", operand.sql))
            }
            SnowflakeType::Float if matches!(name, "HASH") => Ok(format!(
                "list_transform([{}], lambda f: CASE WHEN f IS NULL THEN NULL \
                 WHEN f = trunc(f) AND try_cast(f AS HUGEINT) IS NOT NULL THEN CAST(f AS HUGEINT) \
                 ELSE CAST(hash(f) AS HUGEINT) END)[1]",
                operand.sql
            )),
            SnowflakeType::SemiStructured => Ok(json_hash_key(&operand.sql, site.context.log)),
            other => Err(outside_conditions(
                construct.clone(),
                format!("{name} of {other}, whose equal values no recording shows hashing alike"),
            )),
        })
        .collect()
}

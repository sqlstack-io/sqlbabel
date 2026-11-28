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

use crate::snowflake::conversion::constants::{HASH_RESULT_PRECISION, HASH_RULE};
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
    let mut keys: Vec<String> = Vec::with_capacity(arguments.len());
    for argument in arguments {
        let operand = convert_expression(argument, site)?;
        keys.push(match operand.data_type {
            SnowflakeType::Varchar
            | SnowflakeType::Null
            | SnowflakeType::Boolean
            | SnowflakeType::Date => operand.sql,
            SnowflakeType::Number { scale: 0, .. } => format!("CAST({} AS HUGEINT)", operand.sql),
            SnowflakeType::SemiStructured => json_hash_key(&operand.sql, site.context.log),
            other => {
                return Err(refuse(format!(
                    "HASH of {other}, whose equal values no recording shows hashing alike"
                )));
            }
        });
    }
    Ok(Emitted::new(
        hash_value(&keys, site.context.log),
        SnowflakeType::Number {
            precision: HASH_RESULT_PRECISION,
            scale: 0,
        },
    ))
}

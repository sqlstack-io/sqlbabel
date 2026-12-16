//! System data metrics take a table projection, not a scalar subquery.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::main::count::count;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::queries::query::convert_query;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Emitted};
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, field, identifier_name, list, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::{COUNT, MIN_MAX};

/// Convert a direct, uncorrelated projection of one physical column.
pub(crate) fn data_metric(
    call: &Payload,
    subquery: &Value,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let refuse = || {
        outside_conditions(
            construct.clone(),
            "a data metric needs a supported type and a direct physical table projection"
                .to_owned(),
        )
    };
    let qualifier = &call["this"]["column"];
    if identifier_name(&qualifier["table"]).as_deref() != Some("SNOWFLAKE")
        || identifier_name(&qualifier["name"]).as_deref() != Some("CORE")
    {
        return Err(refuse());
    }
    let name = identifier_name(&call["method"]).ok_or_else(refuse)?;
    let body = payload_object(subquery, construct)?;
    require_understood(body, &["this"], construct)?;
    let query = field(body, "this", construct)?;
    let select = payload_object(&query["select"], construct)?;
    require_understood(select, &["expressions", "from"], construct)?;
    let [projection] = list(select, "expressions") else {
        return Err(refuse());
    };
    let from = payload_object(field(select, "from", construct)?, construct)?;
    let [source] = list(from, "expressions") else {
        return Err(refuse());
    };
    let table = payload_object(&source["table"], construct)?;
    require_understood(table, &["name"], construct)?;
    let relation = identifier_name(&table["name"]).ok_or_else(refuse)?;
    if projection.get("column").is_none() || context.ctes.iter().any(|(cte, _)| cte == &relation) {
        return Err(refuse());
    }
    let (sql, columns) = convert_query(query, None, context, true)?;
    let [column] = columns.as_slice() else {
        return Err(refuse());
    };
    let (aggregate, result, rule) = metric(&name, column.data_type, context).ok_or_else(refuse)?;
    let _rule = context.log.rule(rule);
    let aggregate = cast(&aggregate, result, context.log)
        .map_err(|reason| outside_conditions(construct.clone(), reason))?;
    Ok(Emitted::new(
        format!("(SELECT {aggregate} FROM ({sql}) AS metric_input(v))"),
        result,
    ))
}

fn metric(
    name: &str,
    input: SnowflakeType,
    context: &Context<'_>,
) -> Option<(String, SnowflakeType, &'static str)> {
    use SnowflakeType::{Boolean, Date, Float, Number, Varchar};
    let numeric = matches!(input, Number { .. });
    let comparable = numeric || matches!(input, Date | Float | Varchar);
    let predicate = match (name, input) {
        ("MIN" | "MAX", _) if numeric => return Some((format!("{name}(v)"), input, MIN_MAX)),
        ("STRING_LENGTH_MIN", Varchar) => {
            return Some(("MIN(length(v))".to_owned(), count(context.log), MIN_MAX));
        }
        ("STRING_LENGTH_MAX", Varchar) => {
            return Some(("MAX(length(v))".to_owned(), count(context.log), MIN_MAX));
        }
        ("UNIQUE_COUNT", _) if comparable => {
            return Some(("COUNT(DISTINCT v)".to_owned(), count(context.log), COUNT));
        }
        ("NULL_COUNT", _) if comparable => "v IS NULL",
        ("NOT_NULL_COUNT", _) if comparable => "v IS NOT NULL",
        ("TRUE_COUNT", Boolean) => "v",
        ("FALSE_COUNT", Boolean) => "NOT v",
        ("NAN_COUNT", Float) => "isnan(v)",
        ("ZERO_COUNT", _) if numeric => "v = 0",
        ("NEGATIVE_COUNT", _) if numeric => "v < 0",
        ("INVALID_LATITUDE_COUNT", _) if numeric => "v NOT BETWEEN -90 AND 90",
        ("INVALID_LONGITUDE_COUNT", _) if numeric => "v NOT BETWEEN -180 AND 180",
        ("INVALID_PERCENTAGE_RANGE_COUNT", _) if numeric => "v NOT BETWEEN 0 AND 100",
        ("BLANK_COUNT", Varchar) => "trim(v, ' ') = ''",
        ("EMPTY_STRING_COUNT", Varchar) => "v = ''",
        ("CONTAINS_SPACES_COUNT", Varchar) => {
            "contains(v, ' ') OR contains(v, chr(9)) OR contains(v, chr(160))"
        }
        ("UNIX_ZERO_COUNT", Date) => "v = DATE '1970-01-01'",
        ("NOT_WEEKDAY_COUNT", Date) => "isodow(v) > 5",
        ("NOT_MONDAY_COUNT", Date) => "isodow(v) <> 1",
        ("NOT_TUESDAY_COUNT", Date) => "isodow(v) <> 2",
        ("NOT_WEDNESDAY_COUNT", Date) => "isodow(v) <> 3",
        ("NOT_THURSDAY_COUNT", Date) => "isodow(v) <> 4",
        ("NOT_FRIDAY_COUNT", Date) => "isodow(v) <> 5",
        ("NOT_SATURDAY_COUNT", Date) => "isodow(v) <> 6",
        ("NOT_SUNDAY_COUNT", Date) => "isodow(v) <> 7",
        _ => return None,
    };
    Some((
        format!("COUNT(CASE WHEN {predicate} THEN 1 END)"),
        count(context.log),
        COUNT,
    ))
}

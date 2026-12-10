//! DuckDB's list aggregates, such as `list_sum(list)` or `list_aggregate(list, 'max')`, written as BigQuery's aggregate over an `UNNEST` of the list.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::expressions::lists::{Rows, list_element, unless_null};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::strings::{is_null, known_text};
use crate::duckdb::conversion::_helpers::expressions::text::arity;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::tree::outside_function;
use crate::duckdb::conversion::constants::{INT64_RAISE_DIVERGENCE, LIST_RULE};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// The names `list_aggregate` goes by, which take the aggregate's name as their second argument.
const AGGREGATE_NAMES: &[&str] = &[
    "list_aggregate",
    "array_aggregate",
    "list_aggr",
    "array_aggr",
    "aggregate",
];

/// The list aggregates this module converts, by the aggregate's name: `list_<name>` and `array_<name>` call it.
const AGGREGATES: &[&str] = &[
    "sum", "avg", "min", "max", "count", "bit_and", "bit_or", "bit_xor", "bool_and", "bool_or",
];

/// The list aggregate `name` of converted arguments; `None` where `name` is no list aggregate.
pub(crate) fn list_aggregate(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if AGGREGATE_NAMES.contains(&name) {
        return Some(match args {
            [list, function] => {
                named(function, name).and_then(|aggregate| aggregated(name, aggregate, list, site))
            }
            [_, _, ..] => Err(outside_function(
                name,
                "no rule converts an aggregate given further arguments".to_owned(),
            )),
            _ => Err(arity(name, args.len())),
        });
    }
    let aggregate = name
        .strip_prefix("list_")
        .or_else(|| name.strip_prefix("array_"))
        .and_then(|rest| AGGREGATES.iter().find(|known| **known == rest))?;
    Some(match args {
        [list] => aggregated(name, aggregate, list, site),
        _ => Err(arity(name, args.len())),
    })
}

/// The aggregate `list_aggregate` names in known text.
fn named(function: &Emitted, name: &str) -> Result<&'static str, Refusal> {
    known_text(function)
        .and_then(|text| {
            AGGREGATES
                .iter()
                .find(|known| known.eq_ignore_ascii_case(text))
        })
        .copied()
        .ok_or_else(|| {
            outside_function(
                name,
                format!(
                    "no rule converts an aggregate other than {} named in known text",
                    AGGREGATES.join(", ")
                ),
            )
        })
}

/// `aggregate` over the non-NULL elements of `list`: NULL where none is left, and `count` 0; NULL for a NULL list.
fn aggregated(
    name: &str,
    aggregate: &str,
    list: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let element = list_element(name, list)?;
    let (bigquery, data_type) = typed(name, aggregate, element)?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) {
        return Ok(constant(Constant::Null, data_type));
    }
    if data_type == DuckdbType::Hugeint {
        site.log
            .divergence(INT64_RAISE_DIVERGENCE, &data_type.name());
    }
    let e = Rows::at(site).element;
    let sql = format!("(SELECT {bigquery}({e}) FROM UNNEST({}) AS {e})", list.sql);
    let value = computed(sql, data_type, true);
    Ok(match aggregate {
        "count" => unless_null(&[list], value, site),
        _ => value,
    })
}

/// BigQuery's aggregate for `aggregate` over elements of `element`, and DuckDB's result type; refused where the two could return different values.
fn typed(
    name: &str,
    aggregate: &str,
    element: DuckdbType,
) -> Result<(&'static str, DuckdbType), Refusal> {
    let int64 = element.is_integer()
        && element
            .integer_range()
            .is_some_and(|(low, high)| low >= i128::from(i64::MIN) && high <= i128::from(i64::MAX));
    let refused = |reason: &str| Err(outside_function(name, reason.to_owned()));
    match (aggregate, element) {
        ("count", _) => Ok(("COUNT", DuckdbType::BIGINT)),
        ("sum", _) if int64 => Ok(("SUM", DuckdbType::Hugeint)),
        ("avg", _) if int64 => Ok(("AVG", DuckdbType::Double)),
        ("sum" | "avg", DuckdbType::Double) => {
            refused("BigQuery may add FLOAT64 values in another order, which rounds otherwise")
        }
        ("min", DuckdbType::Double) => {
            refused("DuckDB's min skips NaN, which BigQuery's MIN returns")
        }
        ("min" | "max", DuckdbType::List(_) | DuckdbType::Json | DuckdbType::Null) => {
            refused("no rule orders these elements as DuckDB orders them")
        }
        ("min", _) => Ok(("MIN", element)),
        ("max", _) => Ok(("MAX", element)),
        ("bit_and", _) if int64 => Ok(("BIT_AND", element)),
        ("bit_or", _) if int64 => Ok(("BIT_OR", element)),
        ("bit_xor", _) if int64 => Ok(("BIT_XOR", element)),
        ("bool_and", DuckdbType::Boolean) => Ok(("LOGICAL_AND", element)),
        ("bool_or", DuckdbType::Boolean) => Ok(("LOGICAL_OR", element)),
        _ => refused(&format!(
            "no rule converts {aggregate} over {} elements",
            element.name()
        )),
    }
}

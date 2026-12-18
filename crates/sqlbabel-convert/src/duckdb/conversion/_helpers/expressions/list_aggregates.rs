//! DuckDB's list aggregates, such as `list_sum(list)` or `list_aggregate(list, 'max')`, written as BigQuery's aggregate over an `UNNEST` of the list.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::aggregates::{
    entropy_scores, median, statistic,
};
use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::expressions::list_texts::aggregated_text;
use crate::duckdb::conversion::_helpers::expressions::lists::{Rows, list_element, unless_null};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::strings::{is_null, known_text};
use crate::duckdb::conversion::_helpers::expressions::text::arity;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::duckdb::conversion::constants::{
    AVERAGE_COUNT_LIMIT, AVERAGE_ROUNDING_DIVERGENCE, AVERAGE_ROUNDING_ERROR, EXACT_HALF_LIMIT,
    EXACT_SUM_LIMIT, EXACT_VECTOR_SCALE, FLOAT_RAISE_DIVERGENCE, INT64_RAISE_DIVERGENCE,
    JAVASCRIPT_RULE, LIST_RULE, LIST_SUM_ORDER_ERROR, MAD_HALF_ERROR,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};
use sqlbabel_blocks::floats::constants::{EXACT_DOUBLE_INTEGER, FLOAT_SUM_ORDER};

/// The aggregate `list_aggregate` joins text with.
const STRING_AGG: &str = "string_agg";
/// The separator `string_agg` joins with when given none.
const DEFAULT_SEPARATOR: &str = ",";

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
    "sum",
    "avg",
    "min",
    "max",
    "count",
    "bit_and",
    "bit_or",
    "bit_xor",
    "bool_and",
    "bool_or",
    "median",
    "mode",
    "mad",
    "entropy",
    "product",
    "var_pop",
    "var_samp",
    "stddev_pop",
    "stddev_samp",
    "sem",
    "kurtosis",
    "kurtosis_pop",
    "skewness",
];

/// The list aggregate `name` of converted arguments; `None` where `name` is no list aggregate.
pub(crate) fn list_aggregate(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if AGGREGATE_NAMES.contains(&name) {
        if let [list, function, rest @ ..] = args
            && known_text(function).is_some_and(|text| text.eq_ignore_ascii_case(STRING_AGG))
        {
            return Some(string_aggregated(name, list, rest, site));
        }
        return Some(match args {
            [list, function] => {
                named(function, name).and_then(|aggregate| aggregated(name, aggregate, list, site))
            }
            [_, _, ..] => Err(refused_function(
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

/// `list_aggregate(list, 'string_agg'[, separator])`: the non-NULL elements as text in list order, joined by a separator in known text or a comma.
fn string_aggregated(
    name: &str,
    list: &Emitted,
    rest: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let separator = match rest {
        [] => Some(DEFAULT_SEPARATOR.to_owned()),
        [separator] => known_text(separator).map(str::to_owned),
        _ => None,
    };
    match separator {
        Some(separator) => aggregated_text(name, list, &separator, site),
        None => Err(refused_function(
            name,
            "no rule converts string_agg with a separator other than known text".to_owned(),
        )),
    }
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
            if let Some(refusal) = known_text(function).and_then(statistic) {
                return refusal;
            }
            refused_function(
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
    match aggregate {
        "median" => {
            let _rule = site.log.rule(LIST_RULE);
            let e = Rows::at(site).element;
            let value = median(name, &computed(e.clone(), element, true), site)?;
            let sql = format!("(SELECT {} FROM UNNEST({}) AS {e})", value.sql, list.sql);
            return Ok(computed(sql, value.data_type, true));
        }
        "mad" => return deviation(name, list, element, site),
        "entropy" => {
            let _rule = site.log.rule(LIST_RULE);
            let scores = entropy_scores(list, site, true).ok_or_else(|| {
                refused_function(
                    name,
                    "entropy requires bounded uniform frequencies".to_owned(),
                )
            })?;
            let e = Rows::at(site).element;
            let sql = format!(
                "(SELECT {scores}[OFFSET(COUNT(DISTINCT {e}))] FROM UNNEST({}) AS {e})",
                list.sql
            );
            return Ok(unless_null(
                &[list],
                computed(sql, DuckdbType::Double, true),
                site,
            ));
        }
        "product" | "var_pop" | "var_samp" | "stddev_pop" | "stddev_samp" | "sem" | "kurtosis"
        | "kurtosis_pop" | "skewness" => {
            if !matches!(element, DuckdbType::Signed { .. } | DuckdbType::Double) {
                return Err(outside_function(
                    name,
                    "ordered statistics require signed integers or DOUBLEs".to_owned(),
                ));
            }
            let _rule = site.log.rule(JAVASCRIPT_RULE);
            let rows = Rows::at(site);
            let e = &rows.element;
            let sql = format!(
                "sqlbabel_list_statistic(ARRAY(SELECT CAST({e} AS FLOAT64) {} WHERE {e} IS NOT NULL ORDER BY {}), '{aggregate}')",
                rows.from(list),
                rows.position
            );
            return Ok(computed(sql, DuckdbType::Double, true));
        }
        _ => {}
    }
    let (shape, data_type) = typed(name, aggregate, element)?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) {
        return Ok(constant(Constant::Null, data_type));
    }
    if data_type == DuckdbType::Hugeint {
        site.log
            .divergence(INT64_RAISE_DIVERGENCE, &data_type.name());
    }
    let Rows {
        element: e,
        position: o,
    } = Rows::at(site);
    let raise = |message: &str| format!("ERROR({})", string_literal(message));
    let exact = format!(
        "COUNTIF({e} * {EXACT_VECTOR_SCALE} <> TRUNC({e} * {EXACT_VECTOR_SCALE})) = 0 AND IFNULL(SUM(ABS({e})), 0) < {EXACT_SUM_LIMIT}"
    );
    let select = match shape {
        Shape::Plain(bigquery) => format!("{bigquery}({e})"),
        Shape::Mode => {
            let sql = format!(
                "(SELECT ARRAY_AGG({e} ORDER BY {o} LIMIT 1)[OFFSET(0)] FROM UNNEST({}) AS {e} WITH OFFSET AS {o} WHERE {e} IS NOT NULL GROUP BY {e} ORDER BY COUNT(*) DESC, MIN({o}) LIMIT 1)",
                list.sql
            );
            return Ok(computed(sql, data_type, true));
        }
        Shape::Last { descending } => {
            let order = match descending {
                true => format!("IS_NAN({e}) DESC, {e} DESC"),
                false => format!("IS_NAN({e}), {e}"),
            };
            let sql = format!(
                "(SELECT {e} FROM UNNEST({}) AS {e} WITH OFFSET AS {o} WHERE {e} IS NOT NULL ORDER BY {order}, {o} DESC LIMIT 1)",
                list.sql
            );
            return Ok(computed(sql, data_type, true));
        }
        Shape::Sum => {
            site.log.divergence(FLOAT_SUM_ORDER, name);
            format!("IF({exact}, SUM({e}), {})", raise(LIST_SUM_ORDER_ERROR))
        }
        Shape::Average => {
            site.log.divergence(FLOAT_SUM_ORDER, name);
            format!(
                "IF({exact}, SUM({e}) / COUNT({e}), {})",
                raise(LIST_SUM_ORDER_ERROR)
            )
        }
        Shape::IntegerAverage => {
            site.log.divergence(AVERAGE_ROUNDING_DIVERGENCE, name);
            site.log.divergence(INT64_RAISE_DIVERGENCE, name);
            format!(
                "IF(COUNT({e}) < {AVERAGE_COUNT_LIMIT} AND IFNULL(ABS(SUM({e})), 0) < {EXACT_DOUBLE_INTEGER}, SUM({e}) / COUNT({e}), {})",
                raise(AVERAGE_ROUNDING_ERROR)
            )
        }
    };
    let sql = format!("(SELECT {select} FROM UNNEST({}) AS {e})", list.sql);
    let value = computed(sql, data_type, true);
    Ok(match aggregate {
        "count" => unless_null(&[list], value, site),
        _ => value,
    })
}

/// `list_mad(list)` of integers or DOUBLEs, which DuckDB reads as DOUBLEs: the median of each element's distance from the elements' median, each median the halves of its two middle values added, with NaN sorted last. Halves of integers and of their distances are exact. A DOUBLE's half is exact unless it lies between zero and 2^-1021, where the SQL raises, relying on float_sum_order; a distance past the largest DOUBLE raises in BigQuery, relying on float_raise.
fn deviation(
    name: &str,
    list: &Emitted,
    element: DuckdbType,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let int64 = element
        .integer_range()
        .is_some_and(|(low, high)| low >= i128::from(i64::MIN) && high <= i128::from(i64::MAX));
    if !int64 && element != DuckdbType::Double {
        return Err(outside_function(
            name,
            format!(
                "no rule converts {name} over {} elements; it converts integers and DOUBLEs",
                element.name()
            ),
        ));
    }
    let _rule = site.log.rule(LIST_RULE);
    let (e, center, d, v) = (
        Rows::at(site).element,
        site.scope.fresh("m"),
        site.scope.fresh("d"),
        site.scope.fresh("v"),
    );
    let middle = |x: &str, (nan, cast): (bool, bool)| {
        let order = match nan {
            true => format!("IS_NAN({x}), {x}"),
            false => x.to_owned(),
        };
        let pick = |offset: &str| {
            let picked = format!(
                "ARRAY_AGG({x} IGNORE NULLS ORDER BY {order})[SAFE_OFFSET(DIV({offset}, 2))]"
            );
            match cast {
                true => format!("CAST({picked} AS FLOAT64) * 0.5"),
                false => format!("{picked} * 0.5"),
            }
        };
        format!(
            "{} + {}",
            pick(&format!("COUNT({x}) - 1")),
            pick(&format!("COUNT({x})"))
        )
    };
    let median = format!(
        "(SELECT {} FROM UNNEST({}) AS {center})",
        middle(&center, (!int64, int64)),
        list.sql
    );
    let (distances, select) = match int64 {
        true => (
            format!(
                "SELECT ABS({e} - {median}) AS {d} FROM UNNEST({}) AS {e}",
                list.sql
            ),
            middle(&d, (false, false)),
        ),
        false => {
            site.log.divergence(FLOAT_SUM_ORDER, name);
            site.log.divergence(FLOAT_RAISE_DIVERGENCE, name);
            (
                format!(
                    "SELECT ABS({e} - {median}) AS {d}, {e} AS {v} FROM UNNEST({}) AS {e}",
                    list.sql
                ),
                format!(
                    "IF(COUNTIF({d} <> 0 AND {d} < {EXACT_HALF_LIMIT} OR {v} <> 0 AND ABS({v}) < {EXACT_HALF_LIMIT}) > 0, ERROR({}), {})",
                    string_literal(MAD_HALF_ERROR),
                    middle(&d, (true, false))
                ),
            )
        }
    };
    let sql = format!("(SELECT {select} FROM ({distances}))");
    Ok(computed(sql, DuckdbType::Double, true))
}

/// How the converted SQL aggregates a list's elements.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// BigQuery's aggregate of this name.
    Plain(&'static str),
    /// DOUBLE min or max: DuckDB orders NaN above every number and keeps the last of equal values, so -0.0 and 0.0 keep their list order.
    Last {
        /// Whether the greatest is kept.
        descending: bool,
    },
    /// The most frequent element, the earliest first seen among ties, as DuckDB keeps the first of equal elements it reads in list order.
    Mode,
    /// A DOUBLE sum, where every order of addition is exact.
    Sum,
    /// A DOUBLE average: the sum, where exact, over the count.
    Average,
    /// An integer average: DuckDB divides in long double and rounds again, which one division matches only below the bounds.
    IntegerAverage,
}

/// How the converted SQL aggregates `aggregate` over elements of `element`, and DuckDB's result type; refused where the two could return different values.
fn typed(name: &str, aggregate: &str, element: DuckdbType) -> Result<(Shape, DuckdbType), Refusal> {
    let int64 = element.is_integer()
        && element
            .integer_range()
            .is_some_and(|(low, high)| low >= i128::from(i64::MIN) && high <= i128::from(i64::MAX));
    let untyped = |reason: &str| Err(outside_function(name, reason.to_owned()));
    let plain =
        |bigquery: &'static str, data_type: DuckdbType| Ok((Shape::Plain(bigquery), data_type));
    match (aggregate, element) {
        ("count", _) => plain("COUNT", DuckdbType::BIGINT),
        ("sum", _) if int64 => plain("SUM", DuckdbType::Hugeint),
        ("avg", _) if int64 => Ok((Shape::IntegerAverage, DuckdbType::Double)),
        ("sum", DuckdbType::Double) => Ok((Shape::Sum, element)),
        ("avg", DuckdbType::Double) => Ok((Shape::Average, element)),
        ("min", DuckdbType::Double) => Ok((Shape::Last { descending: false }, element)),
        ("max", DuckdbType::Double) => Ok((Shape::Last { descending: true }, element)),
        ("min" | "max", DuckdbType::List(_) | DuckdbType::Json | DuckdbType::Null) => {
            untyped("no rule orders these elements as DuckDB orders them")
        }
        ("min", _) => plain("MIN", element),
        ("max", _) => plain("MAX", element),
        ("bit_and", _) if int64 => plain("BIT_AND", element),
        ("bit_or", _) if int64 => plain("BIT_OR", element),
        ("bit_xor", _) if int64 => plain("BIT_XOR", element),
        ("bool_and", DuckdbType::Boolean) => plain("LOGICAL_AND", element),
        ("bool_or", DuckdbType::Boolean) => plain("LOGICAL_OR", element),
        (
            "mode",
            DuckdbType::Boolean
            | DuckdbType::Signed { .. }
            | DuckdbType::Unsigned { .. }
            | DuckdbType::Hugeint
            | DuckdbType::Decimal { .. }
            | DuckdbType::Double
            | DuckdbType::Varchar
            | DuckdbType::Blob
            | DuckdbType::Date
            | DuckdbType::Timestamp
            | DuckdbType::TimestampTz
            | DuckdbType::Time,
        ) => Ok((Shape::Mode, element)),
        _ => untyped(&format!(
            "no rule converts {aggregate} over {} elements",
            element.name()
        )),
    }
}

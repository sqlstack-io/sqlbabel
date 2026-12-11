//! Aggregate calls: those with an exact DuckDB equivalent, the rest refused with the reason no rule can be exact.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{expression, rendered};
use crate::bigquery::conversion::_helpers::functions::windows::count;
use crate::bigquery::conversion::_helpers::queries::grouping::keyable;
use crate::bigquery::conversion::_helpers::queries::query::key_order;
use crate::bigquery::conversion::_helpers::support::guards::{quoted_text, typed};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, list, node_kind, outside_function, refused, refused_function, understood,
};
use crate::bigquery::conversion::constants::{
    AGGREGATE_RULE, CORR_ZERO_COVARIANCE_ERROR, FLOAT_AGGREGATE_DIVERGENCE,
    FLOAT_AGGREGATE_OVERFLOW_ERROR, INTEGER_OVERFLOW_ERROR,
};
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// One aggregate call as the parser writes it, its modifiers gathered from the nodes around it.
struct Call<'a> {
    name: String,
    args: &'a [Value],
    distinct: bool,
    order: Option<&'a Value>,
    limit: Option<&'a Value>,
    ignore_nulls: bool,
    /// The ` OVER (...)` each DuckDB aggregate call takes, empty outside a window.
    over: &'a str,
}

/// `F(args)` when `F` is an aggregate the rules know, else `None`.
pub(crate) fn plain_aggregate(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let name = name.to_ascii_uppercase();
    known(&name).then(|| {
        aggregate(
            &Call {
                name,
                args,
                distinct: false,
                order: None,
                limit: None,
                ignore_nulls: false,
                over: "",
            },
            site,
        )
    })
}

/// `F(args) OVER (...)` when `F` is an aggregate the rules know, with `over` the converted window.
pub(crate) fn windowed_aggregate(
    name: &str,
    args: &[Value],
    over: &str,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let name = name.to_ascii_uppercase();
    known(&name).then(|| {
        if matches!(name.as_str(), "STRING_AGG" | "GROUPING") {
            return Err(outside_function(
                &name,
                format!("no rule converts {name} over a window"),
            ));
        }
        aggregate(
            &Call {
                name,
                args,
                distinct: false,
                order: None,
                limit: None,
                ignore_nulls: false,
                over,
            },
            site,
        )
    })
}

/// An `aggregate_function` node, or a `within_group` node holding one with its ORDER BY.
pub(crate) fn aggregate_node(
    kind: &str,
    payload: &Value,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (inner, order) = match kind {
        "within_group" => {
            let within = understood(payload, kind, &["this", "order_by"])?;
            match node_kind(field(within, "this")) {
                Some(("aggregate_function" | "function", inner)) => {
                    (inner, Some(&within["order_by"]))
                }
                _ => return Err(refused(kind, "ORDER BY applies to no aggregate".to_owned())),
            }
        }
        _ => (payload, None),
    };
    let call = understood(
        inner,
        "aggregate_function",
        &["name", "args", "set_quantifier", "limit", "ignore_nulls"],
    )?;
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if !known(&name) {
        return Err(refused_function(
            &name,
            format!("no rule converts the aggregate {name}"),
        ));
    }
    aggregate(
        &Call {
            distinct: field(call, "set_quantifier").as_str() == Some("distinct"),
            limit: Some(field(call, "limit")).filter(|limit| !limit.is_null()),
            ignore_nulls: field(call, "ignore_nulls").as_bool() == Some(true),
            args: list(call, "args"),
            order,
            name,
            over: "",
        },
        site,
    )
}

/// Whether `name` is an aggregate this module converts or refuses.
fn known(name: &str) -> bool {
    matches!(
        name,
        "COUNT"
            | "COUNTIF"
            | "SUM"
            | "MIN"
            | "MAX"
            | "LOGICAL_AND"
            | "LOGICAL_OR"
            | "BIT_AND"
            | "BIT_OR"
            | "BIT_XOR"
            | "STRING_AGG"
            | "ARRAY_AGG"
            | "ARRAY_CONCAT_AGG"
            | "GROUPING"
            | "AVG"
            | "VARIANCE"
            | "VAR_POP"
            | "VAR_SAMP"
            | "STDDEV"
            | "STDDEV_POP"
            | "STDDEV_SAMP"
            | "COVAR_POP"
            | "COVAR_SAMP"
            | "CORR"
    )
}

fn aggregate(call: &Call<'_>, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(AGGREGATE_RULE);
    let name = call.name.as_str();
    let collects = matches!(name, "ARRAY_AGG" | "ARRAY_CONCAT_AGG");
    let limit = match (call.limit, collects) {
        (None, _) => String::new(),
        (Some(limit), true) => match count(limit) {
            Some(rows) => format!("[1:{rows}]"),
            None => {
                return Err(outside_function(
                    name,
                    format!("no rule converts {name} with a LIMIT other than a row count"),
                ));
            }
        },
        (Some(_), false) => {
            return Err(outside_function(
                name,
                format!("DuckDB's {name} takes no LIMIT"),
            ));
        }
    };
    if call.ignore_nulls && !matches!(name, "ARRAY_AGG") {
        return Err(outside_function(
            name,
            format!("no rule converts {name} with IGNORE NULLS"),
        ));
    }
    if call.order.is_none() && (collects || matches!(name, "STRING_AGG")) {
        return Err(outside_function(
            name,
            format!("BigQuery's {name} without ORDER BY collects its values in no stated order"),
        ));
    }
    if call.order.is_some() && !collects && !matches!(name, "STRING_AGG") {
        return Err(outside_function(
            name,
            format!("no rule orders the input of {name}"),
        ));
    }
    if let [star] = call.args
        && let Some(("star", _)) = node_kind(star)
    {
        return match (name, call.distinct) {
            ("COUNT", false) => Ok(typed(format!("COUNT(*){}", call.over), BigqueryType::Int64)),
            _ => Err(refused_function(
                name,
                format!("no rule converts {name}(*)"),
            )),
        };
    }
    let values: Vec<Emitted> = call
        .args
        .iter()
        .map(|argument| expression(argument, site))
        .collect::<Result<_, _>>()?;
    let distinct = ["", "DISTINCT "][usize::from(call.distinct)];
    let mismatch = || {
        refused_function(
            name,
            format!(
                "no rule converts {name} of {}",
                values
                    .iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    };
    let [value, rest @ ..] = values.as_slice() else {
        return Err(mismatch());
    };
    if call.distinct {
        keyable(value.data_type)?;
    }
    let argument = sql_of(value);
    let data_type = value.data_type;
    let over = call.over;
    let ordering = match call.order {
        Some(keys) => format!(" ORDER BY {}", key_order(keys, site)?),
        None => String::new(),
    };
    match (name, data_type, rest) {
        ("COUNT", _, []) => Ok(typed(
            format!("COUNT({distinct}{argument}){over}"),
            BigqueryType::Int64,
        )),
        ("COUNTIF", BigqueryType::Bool | BigqueryType::Null, []) if !call.distinct => Ok(typed(
            format!("COUNT(*) FILTER (WHERE {argument}){over}"),
            BigqueryType::Int64,
        )),
        ("SUM", BigqueryType::Int64, []) => Ok(summed(&argument, distinct, over)),
        ("SUM", BigqueryType::Numeric, []) => Ok(typed(
            format!(
                "CAST(sum({distinct}{argument}){over} AS {})",
                BigqueryType::Numeric.duckdb_name()
            ),
            BigqueryType::Numeric,
        )),
        ("SUM", BigqueryType::Float64, []) => Err(outside_function(
            name,
            "a FLOAT64 sum rounds as the engine orders its additions, which differs".to_owned(),
        )),
        ("MIN" | "MAX", BigqueryType::Float64, []) => Err(outside_function(
            name,
            "BigQuery's MIN and MAX return NaN for a NaN input, while DuckDB orders NaN last"
                .to_owned(),
        )),
        (
            "MIN" | "MAX",
            BigqueryType::Int64
            | BigqueryType::Numeric
            | BigqueryType::String
            | BigqueryType::Bytes
            | BigqueryType::Bool
            | BigqueryType::Date,
            [],
        ) => Ok(typed(format!("{name}({argument}){over}"), data_type)),
        ("LOGICAL_AND" | "LOGICAL_OR", BigqueryType::Bool, []) => {
            let duckdb = ["bool_and", "bool_or"][usize::from(matches!(name, "LOGICAL_OR"))];
            Ok(typed(
                format!("{duckdb}({argument}){over}"),
                BigqueryType::Bool,
            ))
        }
        ("BIT_AND" | "BIT_OR" | "BIT_XOR", BigqueryType::Int64, []) => Ok(typed(
            format!("{}({distinct}{argument}){over}", name.to_ascii_lowercase()),
            BigqueryType::Int64,
        )),
        ("STRING_AGG", BigqueryType::String, rest) => {
            let delimiter = match rest {
                [] => quoted_text(","),
                [delimiter]
                    if delimiter.data_type == BigqueryType::String
                        && delimiter.constant.is_some() =>
                {
                    rendered(delimiter)
                }
                _ => return Err(mismatch()),
            };
            Ok(typed(
                format!("string_agg({distinct}{argument}, {delimiter}{ordering})"),
                BigqueryType::String,
            ))
        }
        ("ARRAY_AGG", element, []) if BigqueryType::array_of(element).is_some() => {
            let kept = match call.ignore_nulls {
                true => format!(" FILTER (WHERE {argument} IS NOT NULL)"),
                false => String::new(),
            };
            Ok(typed(
                collected(
                    format!("list({distinct}{argument}{ordering}){kept}{over}"),
                    &limit,
                ),
                BigqueryType::array_of(element).unwrap_or(BigqueryType::ArrayInt64),
            ))
        }
        ("ARRAY_CONCAT_AGG", array, []) if array.array_element().is_some() && !call.distinct => {
            Ok(typed(
                format!(
                    "flatten({})",
                    collected(
                        format!(
                            "list({argument}{ordering}) FILTER (WHERE {argument} IS NOT NULL){over}"
                        ),
                        &limit
                    )
                ),
                array,
            ))
        }
        ("AVG", BigqueryType::Int64 | BigqueryType::Float64, []) => Ok(float_aggregate(
            "avg",
            &[(&argument, data_type)],
            distinct,
            site,
            call,
        )),
        (
            "VARIANCE" | "VAR_POP" | "VAR_SAMP" | "STDDEV" | "STDDEV_POP" | "STDDEV_SAMP",
            BigqueryType::Int64 | BigqueryType::Float64 | BigqueryType::Numeric,
            [],
        ) => {
            let duckdb = match name {
                "VARIANCE" => "var_samp".to_owned(),
                "STDDEV" => "stddev_samp".to_owned(),
                other => other.to_ascii_lowercase(),
            };
            Ok(float_aggregate(
                &duckdb,
                &[(&argument, data_type)],
                distinct,
                site,
                call,
            ))
        }
        ("COVAR_POP" | "COVAR_SAMP" | "CORR", first, [second])
            if !call.distinct
                && [first, second.data_type]
                    .iter()
                    .all(|kind| statistical(*kind)) =>
        {
            let pair = [
                (argument.as_str(), first),
                (&sql_of(second), second.data_type),
            ];
            let value = float_aggregate(&name.to_ascii_lowercase(), &pair, "", site, call);
            Ok(match name {
                "CORR" => correlated(value, &pair, over),
                _ => value,
            })
        }
        ("GROUPING", _, []) if !call.distinct => {
            Ok(typed(format!("GROUPING({argument})"), BigqueryType::Int64))
        }
        _ => Err(mismatch()),
    }
}

/// Whether BigQuery's statistical aggregates read `kind`, as a FLOAT64.
fn statistical(kind: BigqueryType) -> bool {
    matches!(
        kind,
        BigqueryType::Int64 | BigqueryType::Float64 | BigqueryType::Numeric
    )
}

/// A FLOAT64 aggregate DuckDB computes from running sums in its own order, relying on the divergence that lets its last bits differ; over FLOAT64 values, raising where finite values give no finite result.
fn float_aggregate(
    duckdb: &str,
    arguments: &[(&str, BigqueryType)],
    distinct: &str,
    site: Site<'_>,
    call: &Call<'_>,
) -> Emitted {
    site.log
        .divergence(FLOAT_AGGREGATE_DIVERGENCE, &format!("fn:{}", call.name));
    let over = call.over;
    let values: Vec<&str> = arguments.iter().map(|(sql, _)| *sql).collect();
    let value = format!("{duckdb}({distinct}{}){over}", values.join(", "));
    if !arguments
        .iter()
        .any(|(_, kind)| *kind == BigqueryType::Float64)
    {
        return typed(value, BigqueryType::Float64);
    }
    let finite = values
        .iter()
        .map(|sql| format!("isfinite({sql})"))
        .collect::<Vec<_>>()
        .join(" AND ");
    let pairs = match values.as_slice() {
        [_] => String::new(),
        _ => format!(
            " FILTER (WHERE {})",
            values
                .iter()
                .map(|sql| format!("{sql} IS NOT NULL"))
                .collect::<Vec<_>>()
                .join(" AND ")
        ),
    };
    typed(
        format!(
            "(CASE WHEN NOT isfinite({value}) AND bool_and({finite}){pairs}{over} THEN error({}) ELSE {value} END)",
            quoted_text(FLOAT_AGGREGATE_OVERFLOW_ERROR)
        ),
        BigqueryType::Float64,
    )
}

/// CORR as BigQuery returns it: NULL over fewer than two pairs, and raising at a zero covariance, where BigQuery documents NaN.
fn correlated(value: Emitted, pair: &[(&str, BigqueryType)], over: &str) -> Emitted {
    let pair = pair
        .iter()
        .map(|(sql, _)| *sql)
        .collect::<Vec<_>>()
        .join(", ");
    typed(
        format!(
            "(CASE WHEN regr_count({pair}){over} < 2 THEN NULL WHEN covar_pop({pair}){over} = 0 THEN error({}) ELSE {} END)",
            quoted_text(CORR_ZERO_COVARIANCE_ERROR),
            value.sql
        ),
        BigqueryType::Float64,
    )
}

/// A `list(...)` aggregate cut to its first rows by a `[1:n]` LIMIT, if any.
fn collected(list: String, limit: &str) -> String {
    match limit.is_empty() {
        true => list,
        false => format!("({list}){limit}"),
    }
}

/// An argument's SQL, a known value written as a literal.
fn sql_of(value: &Emitted) -> String {
    match value.constant.is_some() {
        true => rendered(value),
        false => value.sql.clone(),
    }
}

/// INT64 `SUM` raising when the positive or the negative values alone leave INT64, as BigQuery's addition in input order then may.
fn summed(argument: &str, distinct: &str, over: &str) -> Emitted {
    let (low, high) = (i64::MIN, i64::MAX);
    let part =
        |sign: &str| format!("sum({distinct}{argument}) FILTER (WHERE {argument} {sign} 0){over}");
    typed(
        format!(
            "CAST((CASE WHEN {} > {high} OR {} < {low} THEN error({}) ELSE sum({distinct}{argument}){over} END) AS {})",
            part(">"),
            part("<"),
            quoted_text(INTEGER_OVERFLOW_ERROR),
            BigqueryType::Int64.duckdb_name()
        ),
        BigqueryType::Int64,
    )
}

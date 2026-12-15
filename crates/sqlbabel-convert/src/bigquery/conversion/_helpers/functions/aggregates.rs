//! Aggregate calls: those with an exact DuckDB equivalent, the rest refused with the reason no rule can be exact.

use serde_json::Value;
use sqlbabel_blocks::floats::constants::FLOAT_SUM_ORDER;
use sqlbabel_blocks::floats::main::exact_float_sum::exact_float_sum;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{expression, rendered};
use crate::bigquery::conversion::_helpers::expressions::literals::bytes;
use crate::bigquery::conversion::_helpers::functions::windows::count;
use crate::bigquery::conversion::_helpers::queries::grouping::keyable;
use crate::bigquery::conversion::_helpers::queries::query::key_order;
use crate::bigquery::conversion::_helpers::support::aggregate_options;
use crate::bigquery::conversion::_helpers::support::guards::{quoted_text, typed};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, list, node_kind, outside_function, refused, refused_function, understood,
};
use crate::bigquery::conversion::constants::{
    AGGREGATE_RULE, ANY_VALUE_NAME, APPROX_QUANTILES_NAME, APPROXIMATE_AGGREGATES,
    ARRAY_AGG_ANY_ORDER, ARRAY_AGG_ORDER, CORR_ZERO_COVARIANCE_ERROR, ESTIMATE, ESTIMATE_REFUSAL,
    FLOAT_AGGREGATE_DIVERGENCE, FLOAT_AGGREGATE_OVERFLOW_ERROR, FLOAT_ORDER_ERROR,
    FLOAT_OVERFLOW_ERROR, FLOAT_SUM_ANY_ORDER, INTEGER_OVERFLOW_ERROR, LISTAGG_ANY_ORDER,
    LISTAGG_ORDER, MAX_BY_NAME, STRING_AGG_NAME, SUM_RANGE_DIVERGENCE,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted, StructShape};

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
    (known(&name) || APPROXIMATE_AGGREGATES.contains(&name.as_str())).then(|| {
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
    if !known(&name) && !APPROXIMATE_AGGREGATES.contains(&name.as_str()) {
        return Err(refused_function(
            &name,
            format!("no rule converts the aggregate {name}"),
        ));
    }
    let ignore_nulls = field(call, "ignore_nulls").as_bool();
    if name == APPROX_QUANTILES_NAME && ignore_nulls == Some(false) {
        return Err(outside_function(
            &name,
            "DuckDB's quantile_disc skips NULLs and cannot preserve RESPECT NULLS".to_owned(),
        ));
    }
    aggregate(
        &Call {
            distinct: field(call, "set_quantifier").as_str() == Some("distinct"),
            limit: Some(field(call, "limit")).filter(|limit| !limit.is_null()),
            ignore_nulls: ignore_nulls == Some(true),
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
            | "ANY_VALUE"
            | "MAX_BY"
            | "MIN_BY"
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

/// Collect pairs before counting top groups to retain NULL keys inside each outer group.
fn estimate(call: &Call<'_>, site: Site<'_>) -> Result<Emitted, Refusal> {
    let name = call.name.as_str();
    let unsupported = || outside_function(name, ESTIMATE_REFUSAL.to_owned());
    if !aggregate_options::current().estimate
        || call.limit.is_some()
        || call.order.is_some()
        || ((call.ignore_nulls || call.distinct) && name != APPROX_QUANTILES_NAME)
    {
        return Err(unsupported());
    }
    let (first, rest) = call.args.split_first().ok_or_else(unsupported)?;
    let value = expression(first, site)?;
    let x = sql_of(&value);
    let kind = value.data_type;
    keyable(kind)?;
    let result = match (name, rest) {
        ("APPROX_COUNT_DISTINCT", []) => typed(format!("count(DISTINCT {x})"), BigqueryType::Int64),
        (APPROX_QUANTILES_NAME, [size])
            if matches!(
                kind,
                BigqueryType::Int64 | BigqueryType::Float64 | BigqueryType::String
            ) =>
        {
            let n = count(size)
                .filter(|n| *n > 0 && *n < i64::MAX as u64)
                .ok_or_else(unsupported)?;
            let distinct = if call.distinct { "DISTINCT " } else { "" };
            let array = BigqueryType::array_of(kind).ok_or_else(unsupported)?;
            typed(
                format!(
                    "quantile_disc({distinct}{x}, list_transform(range({}), lambda i: i / {n}))",
                    n + 1
                ),
                array,
            )
        }
        ("APPROX_TOP_COUNT", [_]) | ("APPROX_TOP_SUM", [_, _]) => {
            let n = rest
                .last()
                .and_then(count)
                .filter(|n| *n > 0 && *n <= i64::MAX as u64)
                .ok_or_else(unsupported)?;
            let (field, pair, total) = match rest {
                [weight, _] => {
                    let weight = expression(weight, site)?;
                    if weight.data_type != BigqueryType::Int64 {
                        return Err(unsupported());
                    }
                    let w = sql_of(&weight);
                    (
                        "sum",
                        format!(
                            ", w := CASE WHEN ({w}) < 0 THEN error('APPROX_TOP_SUM requires nonnegative weights') ELSE {w} END"
                        ),
                        "CAST(sum(item.w) AS BIGINT)",
                    )
                }
                _ => ("count", String::new(), "count(*)"),
            };
            let BigqueryType::Struct(shape) = StructShape::of(vec![
                (Some("value".to_owned()), kind),
                (Some(field.to_owned()), BigqueryType::Int64),
            ]) else {
                return Err(unsupported());
            };
            typed(
                format!(
                    "(SELECT list(struct_pack(f1 := v, f2 := total) ORDER BY total DESC NULLS LAST, v NULLS LAST)[:{n}] FROM (SELECT item.v AS v, {total} AS total FROM unnest(list(struct_pack(v := {x}{pair}))) AS entries(item) GROUP BY item.v))"
                ),
                BigqueryType::ArrayStruct(shape),
            )
        }
        _ => return Err(unsupported()),
    };
    site.log.divergence(ESTIMATE, &format!("fn:{name}"));
    Ok(result)
}

/// One aggregate call as DuckDB SQL: DuckDB's any_value skips NULLs as BigQuery's does, which value of several it returns being unspecified in both; DuckDB orders NaN above every number, so its FLOAT64 max is NaN for a NaN input as BigQuery's MIN and MAX are; BigQuery's LIMIT counts the values left once NULLs are skipped, and DuckDB's string_agg takes no BLOB.
fn aggregate(call: &Call<'_>, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(AGGREGATE_RULE);
    let name = call.name.as_str();
    if APPROXIMATE_AGGREGATES.contains(&name) {
        return estimate(call, site);
    }
    let collects = matches!(name, "ARRAY_AGG" | "ARRAY_CONCAT_AGG");
    let limit = match (call.limit, collects || name == STRING_AGG_NAME) {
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
    if let [only] = call.args
        && let Some(("having_max", having)) = node_kind(only)
    {
        return having_extreme(call, having, site);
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
    if call.distinct
        && !matches!(
            name,
            "VARIANCE" | "VAR_POP" | "VAR_SAMP" | "STDDEV" | "STDDEV_POP" | "STDDEV_SAMP"
        )
    {
        keyable(value.data_type)?;
    }
    let argument = sql_of(value);
    let data_type = value.data_type;
    let over = call.over;
    let ordering = match call.order {
        Some(keys) => format!(" ORDER BY {}", key_order(keys, site)?),
        None => String::new(),
    };
    let result = match (name, data_type, rest) {
        ("COUNT", _, []) => Ok(typed(
            format!("COUNT({distinct}{argument}){over}"),
            BigqueryType::Int64,
        )),
        ("COUNTIF", BigqueryType::Bool | BigqueryType::Null, []) => Ok(typed(
            match call.distinct {
                true => format!("COUNT(DISTINCT {argument}) FILTER (WHERE {argument}){over}"),
                false => format!("COUNT(*) FILTER (WHERE {argument}){over}"),
            },
            BigqueryType::Int64,
        )),
        ("ANY_VALUE", _, []) => Ok(typed(format!("any_value({argument}){over}"), data_type)),
        ("MAX_BY" | "MIN_BY", _, [by]) => Ok(extreme_by(value, by, name == MAX_BY_NAME, over)?),
        ("SUM", BigqueryType::Int64 | BigqueryType::Numeric, []) => {
            site.log
                .divergence(SUM_RANGE_DIVERGENCE, &format!("fn:{name}"));
            Ok(match data_type {
                BigqueryType::Int64 => summed(&argument, distinct, over),
                _ => typed(
                    format!(
                        "CAST(sum({distinct}{argument}){over} AS {})",
                        BigqueryType::Numeric.duckdb_name()
                    ),
                    BigqueryType::Numeric,
                ),
            })
        }
        ("MAX", BigqueryType::Float64, []) => {
            Ok(typed(format!("max({argument}){over}"), data_type))
        }
        ("MIN", BigqueryType::Float64, []) => {
            let negated = match argument.starts_with('-') {
                true => format!("-({argument})"),
                false => format!("-{argument}"),
            };
            Ok(typed(format!("(-max({negated}){over})"), data_type))
        }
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
        ("STRING_AGG", BigqueryType::String | BigqueryType::Bytes, rest) => {
            let delimiter = match rest {
                [] if data_type == BigqueryType::String => quoted_text(","),
                [] => bytes(b",".to_vec()).sql,
                [delimiter] if delimiter.data_type == data_type && delimiter.constant.is_some() => {
                    rendered(delimiter)
                }
                _ => return Err(mismatch()),
            };
            if data_type == BigqueryType::String && limit.is_empty() {
                Ok(typed(
                    format!("string_agg({distinct}{argument}, {delimiter}{ordering})"),
                    data_type,
                ))
            } else {
                let values = collected(
                    format!(
                        "list({distinct}{argument}{ordering}) FILTER (WHERE {argument} IS NOT NULL)"
                    ),
                    &limit,
                );
                Ok(typed(
                    match data_type {
                        BigqueryType::String => format!("array_to_string({values}, {delimiter})"),
                        _ => format!("list_reduce({values}, lambda a, b: a || {delimiter} || b)"),
                    },
                    data_type,
                ))
            }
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
        ("AVG", BigqueryType::Int64, []) if !over.is_empty() => Ok(typed(
            format!(
                "(CAST(CAST(sum({argument}){over} AS VARCHAR) AS DOUBLE) / count({argument}){over})"
            ),
            BigqueryType::Float64,
        )),
        ("SUM", BigqueryType::Float64, [])
        | ("AVG", BigqueryType::Int64 | BigqueryType::Float64, []) => {
            Ok(floating_total(call, &argument, distinct, site))
        }
        (
            "VARIANCE" | "VAR_POP" | "VAR_SAMP" | "STDDEV" | "STDDEV_POP" | "STDDEV_SAMP",
            BigqueryType::Int64 | BigqueryType::Float64,
            [],
        ) => {
            let duckdb = match name {
                "VARIANCE" => "var_samp".to_owned(),
                "STDDEV" => "stddev_samp".to_owned(),
                other => other.to_ascii_lowercase(),
            };
            Ok(float_aggregate(&duckdb, &[value], site, call))
        }
        ("COVAR_POP" | "COVAR_SAMP" | "CORR", first, [second])
            if !call.distinct
                && [first, second.data_type]
                    .iter()
                    .all(|kind| statistical(*kind)) =>
        {
            let pair = [argument.clone(), sql_of(second)];
            let aggregated =
                float_aggregate(&name.to_ascii_lowercase(), &[value, second], site, call);
            Ok(match name {
                "CORR" => correlated(aggregated, &pair, over),
                _ => aggregated,
            })
        }
        ("GROUPING", _, []) if !call.distinct => {
            Ok(typed(format!("GROUPING({argument})"), BigqueryType::Int64))
        }
        _ => Err(mismatch()),
    }?;
    if collects || name == STRING_AGG_NAME {
        return collection_order(call, value, result, site);
    }
    Ok(result)
}

/// Adding values to the order keys increases the distinct tuple count exactly when tied rows contribute different values. A row wrapper retains NULL elements.
fn collection_order(
    call: &Call<'_>,
    value: &Emitted,
    mut result: Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let x = sql_of(value);
    let mut keys: Vec<String> = Vec::new();
    if let Some(order) = call.order.and_then(Value::as_array) {
        for key in order {
            keys.push(sql_of(&expression(&key["this"], site)?));
        }
    }
    let floating = matches!(
        value.data_type,
        BigqueryType::Float64 | BigqueryType::ArrayFloat64
    );
    if !floating && keys.contains(&x) {
        return Ok(result);
    }
    let options = aggregate_options::current();
    let (allowed, relaxed, guarded) = if call.name == STRING_AGG_NAME {
        (options.listagg_any_order, LISTAGG_ANY_ORDER, LISTAGG_ORDER)
    } else {
        (
            options.array_agg_any_order,
            ARRAY_AGG_ANY_ORDER,
            ARRAY_AGG_ORDER,
        )
    };
    site.log.divergence(
        if allowed { relaxed } else { guarded },
        &format!("fn:{}", call.name),
    );
    if allowed {
        return Ok(result);
    }
    let filter = if matches!(call.name.as_str(), "ARRAY_AGG") && !call.ignore_nulls {
        String::new()
    } else {
        format!(" FILTER (WHERE {x} IS NOT NULL)")
    };
    let count = |fields: &str| format!("count(DISTINCT row({fields})){filter}{}", call.over);
    let groups = if keys.is_empty() {
        "1".to_owned()
    } else {
        count(&keys.join(", "))
    };
    keys.push(if floating {
        format!("CAST({x} AS VARCHAR)")
    } else {
        x
    });
    let pairs = count(&keys.join(", "));
    result.sql = format!(
        "CASE WHEN {pairs} > {groups} THEN error('{guarded}: tied rows have different values; add a unique ORDER BY key or allow {relaxed}') ELSE {} END",
        result.sql
    );
    Ok(result)
}

/// `ANY_VALUE(x HAVING MAX y)` or `HAVING MIN y`: `x` of a row where `y` is greatest or least, as MAX_BY and MIN_BY are.
fn having_extreme(call: &Call<'_>, having: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let having = understood(having, "having_max", &["this", "expression", "max"])?;
    if call.name != ANY_VALUE_NAME || call.distinct {
        return Err(refused(
            "having_max",
            format!("no rule converts {} with HAVING MAX or MIN", call.name),
        ));
    }
    let max = match node_kind(field(having, "max")) {
        Some(("boolean", flag)) => flag.get("value").and_then(Value::as_bool) == Some(true),
        _ => {
            return Err(refused(
                "having_max",
                "HAVING names neither MAX nor MIN".to_owned(),
            ));
        }
    };
    let value = expression(field(having, "this"), site)?;
    let by = expression(field(having, "expression"), site)?;
    extreme_by(&value, &by, max, call.over)
}

/// `value` of a row where `by` is greatest (`max`) or least: rows of a NULL `by` are skipped, and among the rows tied there a non-NULL `value` is preferred, so the result is NULL only where every such row's `value` is, as BigQuery's ANY_VALUE over those rows gives.
fn extreme_by(value: &Emitted, by: &Emitted, max: bool, over: &str) -> Result<Emitted, Refusal> {
    let name = ["MIN_BY", "MAX_BY"][usize::from(max)];
    if !matches!(
        by.data_type,
        BigqueryType::Int64
            | BigqueryType::Numeric
            | BigqueryType::String
            | BigqueryType::Bytes
            | BigqueryType::Bool
            | BigqueryType::Date
            | BigqueryType::Datetime
            | BigqueryType::Time
            | BigqueryType::Timestamp
    ) {
        return Err(outside_function(
            name,
            format!(
                "no rule orders {} values to find the row",
                by.data_type.name()
            ),
        ));
    }
    let (x, y) = (sql_of(value), sql_of(by));
    let (function, preferred) = match max {
        true => ("arg_max_null", "IS NOT NULL"),
        false => ("arg_min_null", "IS NULL"),
    };
    Ok(typed(
        format!("{function}({x}, ({y}, {x} {preferred})) FILTER (WHERE {y} IS NOT NULL){over}"),
        value.data_type,
    ))
}

/// A running mean can round even for an exact sum; two multiples of 2^-16 bounded by 2^34 have an exact difference and midpoint in either order.
fn floating_total(call: &Call<'_>, x: &str, distinct: &str, site: Site<'_>) -> Emitted {
    let name = call.name.as_str();
    let over = call.over;
    let native = format!("{name}({distinct}{x}){over}");
    if aggregate_options::current().float_sum_any_order {
        site.log
            .divergence(FLOAT_SUM_ANY_ORDER, &format!("fn:{name}"));
        return typed(native, BigqueryType::Float64);
    }
    site.log.divergence(FLOAT_SUM_ORDER, &format!("fn:{name}"));
    let error = quoted_text(FLOAT_ORDER_ERROR);
    let sql = match name {
        "SUM" => {
            let sum = exact_float_sum(&format!("({x})"), distinct, over, site.log);
            format!("(CASE WHEN NOT isfinite({native}) THEN error({error}) ELSE {sum} END)")
        }
        _ => {
            let value = format!("CAST({x} AS DOUBLE)");
            let overflow = quoted_text(FLOAT_OVERFLOW_ERROR);
            format!(
                "(CASE WHEN count({x}){over} = 0 THEN NULL \
                WHEN bool_and(isfinite({value})){over} AND NOT isfinite(max({value}){over} - min({value}){over}) THEN error({overflow}) \
                WHEN max(abs({value})){over} <= 17179869184 AND min({x}){over} = max({x}){over} THEN min({value}){over} \
                WHEN count({distinct}{x}){over} <= 2 AND max(abs({value})){over} <= 17179869184 \
                AND bool_and({value} * 65536 = trunc({value} * 65536)){over} THEN {native} \
                ELSE error({error}) END)"
            )
        }
    };
    typed(sql, BigqueryType::Float64)
}

/// Whether BigQuery's statistical aggregates read `kind` as a FLOAT64 computed from FLOAT64 sums; NUMERIC, which BigQuery sums exactly, is left out.
fn statistical(kind: BigqueryType) -> bool {
    matches!(kind, BigqueryType::Int64 | BigqueryType::Float64)
}

/// A FLOAT64 aggregate DuckDB computes from running sums in its own order, relying on the divergence that lets its last bits differ. Over FLOAT64 values that may be infinite or NaN it is NaN where any is, as BigQuery documents, and raises where finite values give no finite result.
fn float_aggregate(
    duckdb: &str,
    arguments: &[&Emitted],
    site: Site<'_>,
    call: &Call<'_>,
) -> Emitted {
    let distinct = ["", "DISTINCT "][usize::from(call.distinct)];
    let difference = if aggregate_options::current().float_sum_any_order {
        FLOAT_SUM_ANY_ORDER
    } else {
        FLOAT_AGGREGATE_DIVERGENCE
    };
    site.log
        .divergence(difference, &format!("fn:{}", call.name));
    let over = call.over;
    let values: Vec<String> = arguments.iter().map(|argument| sql_of(argument)).collect();
    let value = format!("{duckdb}({distinct}{}){over}", values.join(", "));
    let checked: Vec<&String> = arguments
        .iter()
        .zip(&values)
        .filter(|(argument, _)| unbounded(argument))
        .map(|(_, sql)| sql)
        .collect();
    if checked.is_empty() {
        return typed(value, BigqueryType::Float64);
    }
    let finite = checked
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
    let all_finite = format!("bool_and({finite}){pairs}{over}");
    let overflow = format!("error({})", quoted_text(FLOAT_AGGREGATE_OVERFLOW_ERROR));
    typed(
        format!(
            "(CASE WHEN NOT {all_finite} THEN {value} + CAST('NaN' AS DOUBLE) WHEN NOT isfinite({value}) THEN {overflow} ELSE {value} END)"
        ),
        BigqueryType::Float64,
    )
}

/// Whether a FLOAT64 `argument` may be infinite or NaN: a column or expression, or a known non-finite value.
fn unbounded(argument: &Emitted) -> bool {
    match (&argument.constant, argument.data_type) {
        (_, kind) if kind != BigqueryType::Float64 => false,
        (Some(Constant::Null), _) => false,
        (Some(Constant::Float(value)), _) => !value.is_finite(),
        _ => true,
    }
}

/// CORR as BigQuery returns it: NULL over fewer than two pairs, where DuckDB's covar_samp is NULL too, and raising at a zero covariance, where BigQuery documents NaN that no recording shows.
fn correlated(value: Emitted, pair: &[String; 2], over: &str) -> Emitted {
    let covariance = format!("covar_samp({}, {}){over}", pair[0], pair[1]);
    typed(
        format!(
            "(CASE WHEN {covariance} = 0 THEN error({}) WHEN {covariance} IS NOT NULL THEN {} END)",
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

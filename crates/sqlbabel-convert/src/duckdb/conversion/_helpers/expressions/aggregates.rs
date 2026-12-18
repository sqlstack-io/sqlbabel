//! DuckDB's aggregate functions over a group's rows, written as BigQuery's aggregates; `FILTER (WHERE c)` becomes `IF(c, x, NULL)` inside the call.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::expressions::json::structure;
use crate::duckdb::conversion::_helpers::expressions::json_builders::{
    key_member, member as json_member,
};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::strings::known_text;
use crate::duckdb::conversion::_helpers::expressions::text::arity;
use crate::duckdb::conversion::_helpers::queries::query::aggregate_ordering;
use crate::duckdb::conversion::_helpers::support::guards::doubled;
use crate::duckdb::conversion::_helpers::support::scope::{Grouping, Site};
use crate::duckdb::conversion::_helpers::support::text::{quoted, string_literal};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside_function, refused, refused_function, understood,
};
use crate::duckdb::conversion::constants::{
    ACCUMULATION_ORDER_REASON, AGGREGATE_RULE, ARG_TIES_DIVERGENCE, ARG_TIES_ERROR,
    ARRAY_AGG_ANY_ORDER, AVERAGE_COUNT_LIMIT, AVERAGE_ERROR, AVERAGE_MAX_SCALE,
    AVERAGE_ROUNDING_DIVERGENCE, DECIMAL_AVERAGE_DIGITS, DECIMAL_AVERAGE_SCALE, ENTROPY,
    EXACT_HALF_LIMIT, EXACT_SUM_LIMIT, EXACT_VECTOR_SCALE, FLOAT_SUM_ANY_ORDER, FUNCTION_KIND,
    INT64_RAISE_DIVERGENCE, JAVASCRIPT_RULE, JSON_GROUP_NULL_KEY_ERROR, LAST_FUNCTION,
    LISTAGG_ANY_ORDER, MEDIAN_BIGINT_DIGITS, MEDIAN_DIGITS, MEDIAN_HALF_ERROR,
    MEDIAN_ZERO_SIGN_ERROR, MODE_TIES_DIVERGENCE, NUMERIC_RANGE_DIVERGENCE, NUMERIC_SCALE,
    QUANTILE_ZERO_SIGN_ERROR, RESERVOIR_DENOMINATOR, RESERVOIR_DIVERGENCE, RESERVOIR_ERROR,
    RESERVOIR_FUNCTION, RESERVOIR_SIZE, ROW_CHOICE_DIVERGENCE, ROW_ORDER_DIVERGENCE,
    ROW_ORDER_ERROR, STATISTIC_ROUNDING, STATISTICS, SUM_ORDER_ERROR, UNCOMPENSATED_SUM,
    WITHIN_GROUP_KIND, ZERO_SIGN_DIVERGENCE, ZERO_SIGN_ERROR,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Element, Emitted};
use sqlbabel_blocks::floats::constants::{EXACT_DOUBLE_INTEGER, FLOAT_SUM_ORDER};

/// The aggregates this module converts, by DuckDB's names.
pub(crate) const AGGREGATES: &[&str] = &[
    "count",
    "countif",
    "count_if",
    "min",
    "max",
    "bit_and",
    "bit_or",
    "bit_xor",
    "bool_and",
    "bool_or",
    "string_agg",
    "json_group_array",
    "json_group_structure",
    "json_group_object",
    "listagg",
    "group_concat",
    "regr_count",
    "sum",
    "grouping",
    "grouping_id",
    "quantile_disc",
    "quantile",
    "first",
    "arbitrary",
    "last",
    "any_value",
    "arg_max",
    "arg_min",
    "max_by",
    "min_by",
    "arg_max_null",
    "arg_min_null",
    "arg_max_nulls_last",
    "arg_min_nulls_last",
    "list",
    "array_agg",
    "median",
    "quantile_cont",
    "reservoir_quantile",
    "avg",
    "mean",
    "decimal_average",
    "regr_avgx",
    "regr_avgy",
    "weighted_avg",
    "wavg",
    "mode",
    "mad",
];

/// The quantile 0.5 as a fraction in lowest terms.
const HALF: (i128, i128) = (1, 2);

/// The separator DuckDB's `string_agg` joins with when given none.
const DEFAULT_SEPARATOR: &str = ",";

/// The refusal of a statistic, or of a `list_` or `array_` function computing one over a list's elements; `None` for any other name.
pub(crate) fn statistic(name: &str) -> Option<Refusal> {
    let name = name.to_ascii_lowercase();
    let base = name
        .strip_prefix("list_")
        .or_else(|| name.strip_prefix("array_"))
        .unwrap_or(&name);
    STATISTICS
        .contains(&base)
        .then(|| refused_function(&name, ACCUMULATION_ORDER_REASON.to_owned()))
}

/// Whether `name` is an aggregate this module converts.
pub(crate) fn is_aggregate(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    AGGREGATES.contains(&name.as_str()) || STATISTICS.contains(&name.as_str())
}

/// Whether `node` computes an aggregate of a group outside any window, as `GROUP BY ALL` leaves such items out of the keys.
pub(crate) fn holds_aggregate(node: &Value) -> bool {
    match node {
        Value::Object(map) => map.iter().any(|(key, value)| match key.as_str() {
            "window_function" => false,
            "aggregate_function" | WITHIN_GROUP_KIND => true,
            "function" => field_name(value).is_some_and(is_aggregate) || holds_aggregate(value),
            _ => holds_aggregate(value),
        }),
        Value::Array(items) => items.iter().any(holds_aggregate),
        _ => false,
    }
}

/// How many aggregate calls `node` holds outside window functions, an aggregate's own arguments not counted again.
pub(crate) fn aggregate_calls(node: &Value) -> usize {
    match node {
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| match key.as_str() {
                "window_function" => 0,
                "aggregate_function" | WITHIN_GROUP_KIND => 1,
                "function" if field_name(value).is_some_and(is_aggregate) => 1,
                _ => aggregate_calls(value),
            })
            .sum(),
        Value::Array(items) => items.iter().map(aggregate_calls).sum(),
        _ => 0,
    }
}

fn field_name(payload: &Value) -> Option<&str> {
    payload.get("name").and_then(Value::as_str)
}

/// The parts of an aggregate call besides its name and arguments.
#[derive(Default)]
struct Modifiers {
    distinct: bool,
    filter: Option<Emitted>,
    order: Option<String>,
    /// Whether a `WITHIN GROUP (ORDER BY x DESC)` ranks values from the largest.
    descending: bool,
    /// The ` OVER (...)` written after each aggregate call of a window function, else empty.
    over: String,
}

/// An aggregate call: a `function` node naming an aggregate, or an `aggregate_function` node with `FILTER`, `ORDER BY` or `DISTINCT`.
pub(crate) fn aggregate(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    aggregated(kind, payload, site, (false, ""))
}

/// An aggregate call over a window, `over` written after each aggregate call it converts to.
pub(crate) fn windowed(
    kind: &str,
    payload: &Value,
    site: Site<'_>,
    over: &str,
) -> Result<Emitted, Refusal> {
    aggregated(kind, payload, site, (false, over))
}

/// `percentile_cont(q)` and `percentile_disc(q) WITHIN GROUP (ORDER BY x)`: DuckDB's quantile of `x`, from the largest where the key is DESC.
pub(crate) fn within_group(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, WITHIN_GROUP_KIND, &["this", "order_by"])?;
    let (kind, call) = match node_kind(field(node, "this")) {
        Some((kind @ ("aggregate_function" | FUNCTION_KIND), call)) => (kind, call),
        _ => {
            return Err(refused(
                WITHIN_GROUP_KIND,
                "no rule converts WITHIN GROUP after something other than a call".to_owned(),
            ));
        }
    };
    let name = field_name(call).unwrap_or_default().to_ascii_lowercase();
    let [key] = list(node, "order_by") else {
        return Err(refused_function(
            &name,
            "no rule converts WITHIN GROUP ordered by other than one key".to_owned(),
        ));
    };
    let key = understood(key, "ordered", &["this", "desc", "nulls_first"])?;
    if !matches!(name.as_str(), "percentile_cont" | "percentile_disc") {
        return Err(refused_function(
            &name,
            format!("no rule converts {name} WITHIN GROUP"),
        ));
    }
    let mut call = call.clone();
    if let Some(args) = call.get_mut("args").and_then(Value::as_array_mut) {
        args.insert(0, field(key, "this").clone());
    }
    aggregated(kind, &call, site, (flag(key, "desc"), ""))
}

/// An aggregate call as `aggregate` converts it, ranking a quantile's values from the largest where `descending`, `over` after each aggregate call.
fn aggregated(
    kind: &str,
    payload: &Value,
    site: Site<'_>,
    (descending, over): (bool, &str),
) -> Result<Emitted, Refusal> {
    let node = understood(
        payload,
        kind,
        &["name", "args", "set_quantifier", "filter", "order_by"],
    )?;
    let name = field(node, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !site.aggregates {
        return Err(refused_function(
            &name,
            "an aggregate here computes over no group".to_owned(),
        ));
    }
    let _rule = site.log.rule(AGGREGATE_RULE);
    let inner = Site {
        aggregates: false,
        outputs: false,
        ..site
    };
    let raw = list(node, "args");
    let star = matches!(raw, [only] if matches!(node_kind(only), Some(("star", _))));
    let args: Vec<Emitted> = match star {
        true => Vec::new(),
        false => raw
            .iter()
            .map(|arg| expression(arg, inner))
            .collect::<Result<_, _>>()?,
    };
    let filter = match field(node, "filter") {
        Value::Null => None,
        condition => {
            let condition = expression(condition, inner)?;
            if !matches!(condition.data_type, DuckdbType::Boolean | DuckdbType::Null) {
                return Err(outside_function(
                    &name,
                    "FILTER reads a BOOLEAN, and DuckDB casts other types first".to_owned(),
                ));
            }
            Some(condition)
        }
    };
    let order = match list(node, "order_by") {
        [] => None,
        keys => Some(sorted(
            &name,
            (keys, name == LAST_FUNCTION),
            args.first(),
            inner,
        )?),
    };
    let modifiers = Modifiers {
        distinct: matches!(field(node, "set_quantifier").as_str(), Some("distinct")),
        filter,
        order,
        descending,
        over: match over {
            "" => String::new(),
            over => format!(" {over}"),
        },
    };
    if star {
        return counted_rows(&name, &modifiers);
    }
    if modifiers.order.is_some()
        && !matches!(
            name.as_str(),
            "string_agg"
                | "json_group_array"
                | "json_group_structure"
                | "json_group_object"
                | "listagg"
                | "group_concat"
                | "first"
                | "arbitrary"
                | "last"
                | "list"
                | "array_agg"
        )
    {
        return Err(refused_function(
            &name,
            "no rule converts ORDER BY in this aggregate, whose result it cannot change".to_owned(),
        ));
    }
    if name == ENTROPY
        && modifiers.over.is_empty()
        && !modifiers.distinct
        && let [x] = args.as_slice()
        && (x.data_type == DuckdbType::Varchar || x.data_type.integer_range().is_some())
        && let Some(scores) = entropy_scores(x, inner, false)
    {
        let value = filtered(x, &modifiers);
        return Ok(computed(
            format!("{scores}[OFFSET(COUNT(DISTINCT {value}))]"),
            DuckdbType::Double,
            true,
        ));
    }
    if !modifiers.distinct && modifiers.over.is_empty() && !modifiers.descending
        && modifiers.filter.is_none() && site.scope.sources.is_empty() && site.scope.bound.is_empty()
        && !site.outputs && matches!(raw.first().and_then(node_kind), Some(("column", _)))
        && let Some(sql) = exact_statistic(&name, &args, site)?
    {
        return Ok(computed(sql, DuckdbType::Double, true));
    }
    if site.options.statistic_rounding && !modifiers.distinct && modifiers.over.is_empty() {
        let helper = match (name.as_str(), args.as_slice()) {
            ("entropy", [x])
                if x.data_type == DuckdbType::Varchar || x.data_type.integer_range().is_some() =>
            {
                let value = filtered(x, &modifiers);
                Some(format!(
                    "sqlbabel_entropy(ARRAY_AGG(CAST({value} AS STRING) IGNORE NULLS))"
                ))
            }
            ("product" | "kurtosis" | "kurtosis_pop" | "skewness" | "mad", [x])
                if x.data_type == DuckdbType::Double || x.data_type.integer_range().is_some() =>
            {
                let value = filtered(&doubled(&name, x)?, &modifiers);
                Some(format!(
                    "sqlbabel_statistic(ARRAY_AGG({value} IGNORE NULLS), '{name}', 0.5)"
                ))
            }
            ("quantile_cont", [x, q])
                if (x.data_type == DuckdbType::Double || x.data_type.integer_range().is_some())
                    && fraction(q).is_some_and(|ratio| ratio != HALF) =>
            {
                let value = filtered(&doubled(&name, x)?, &modifiers);
                Some(format!(
                    "sqlbabel_statistic(ARRAY_AGG({value} IGNORE NULLS), 'quantile_cont', {})",
                    doubled(&name, q)?.sql
                ))
            }
            _ => None,
        };
        if let Some(sql) = helper {
            let _rule = site.log.rule(JAVASCRIPT_RULE);
            site.log.divergence(STATISTIC_ROUNDING, &name);
            return Ok(computed(sql, DuckdbType::Double, true));
        }
    }
    if let Some(refusal) = statistic(&name) {
        let (allowed, difference) = match name.as_str() {
            "fsum" | "sumkahan" | "kahan_sum" | "favg" => {
                (site.options.uncompensated_sum, UNCOMPENSATED_SUM)
            }
            "sem" | "geomean" | "geometric_mean" => {
                (site.options.statistic_rounding, STATISTIC_ROUNDING)
            }
            _ => (site.options.float_sum_any_order, FLOAT_SUM_ANY_ORDER),
        };
        if allowed
            && STATISTICS.contains(&name.as_str())
            && !modifiers.distinct
            && modifiers.over.is_empty()
        {
            let sql = match args.as_slice() {
                [y, x] => paired_statistic(
                    &name,
                    &filtered(&doubled(&name, y)?, &modifiers),
                    &filtered(&doubled(&name, x)?, &modifiers),
                )?,
                [x] => {
                    let x = filtered(&doubled(&name, x)?, &modifiers);
                    match name.as_str() {
                        "stddev" | "stddev_samp" => format!("STDDEV_SAMP({x})"),
                        "variance" | "var_samp" => format!("VAR_SAMP({x})"),
                        "var_pop" | "stddev_pop" => format!("{}({x})", name.to_ascii_uppercase()),
                        "fsum" | "sumkahan" | "kahan_sum" => format!("SUM({x})"),
                        "favg" => format!("AVG({x})"),
                        "geomean" | "geometric_mean" => format!("EXP(AVG(LN({x})))"),
                        "sem" => format!("SAFE_DIVIDE(STDDEV_POP({x}), SQRT(COUNT({x})))"),
                        _ => return Err(refusal),
                    }
                }
                _ => return Err(refusal),
            };
            site.log.divergence(difference, &name);
            return Ok(computed(sql, DuckdbType::Double, true));
        }
        return Err(refusal);
    }
    match name.as_str() {
        "grouping" | "grouping_id" => grouping(&name, &args, &modifiers),
        "countif" | "count_if" => counted_if(&name, &args, &modifiers),
        "string_agg" | "listagg" | "group_concat" => joined(&name, &args, &modifiers, site),
        "json_group_array" | "json_group_object" | "json_group_structure" => json_grouped(&name, &args, &modifiers, site),
        "quantile_disc" | "quantile" | "percentile_disc" => {
            quantiled(&name, (&args, raw), &modifiers, inner)
        }
        "first" | "arbitrary" | "last" => picked(&name, &args, &modifiers, site),
        "list" | "array_agg" => collected(&name, &args, &modifiers, site),
        "median" => interpolated(&name, args.first(), &modifiers, site),
        "mode" => {
            let [x] = args.as_slice() else {
                return Err(arity(&name, args.len()));
            };
            let integer = x.data_type.integer_range().is_some_and(|(low, high)| {
                low >= i128::from(i64::MIN) && high <= i128::from(i64::MAX)
            });
            if (!integer && x.data_type != DuckdbType::Varchar) || modifiers.distinct || !modifiers.over.is_empty() {
                return Err(outside_function(&name, "unordered mode requires text or INT64 values without DISTINCT or a window".to_owned()));
            }
            let _rule = site.log.rule(JAVASCRIPT_RULE);
            site.log.divergence(MODE_TIES_DIVERGENCE, &name);
            let value = filtered(x, &modifiers);
            let sql = format!("sqlbabel_mode(ARRAY_AGG(CAST({value} AS STRING) IGNORE NULLS))");
            Ok(computed(if integer { format!("CAST({sql} AS INT64)") } else { sql }, x.data_type, true))
        }
        "mad" => Err(refused_function(
            &name,
            "no rule converts this aggregate: it computes over a group's values once collected, which BigQuery does only in a second query level, as it refuses an aggregate inside UNNEST, and no rule writes that level".to_owned(),
        )),
        "reservoir_quantile" => sampled(&args, &modifiers, site),
        "avg" | "mean" => match args.as_slice() {
            [x] => summed((&name, true), x, &modifiers, site),
            _ => Err(arity(&name, args.len())),
        },
        "sum" if matches!(args.as_slice(), [x] if x.data_type == DuckdbType::Double) => {
            summed((&name, false), &args[0], &modifiers, site)
        }
        "decimal_average" => match args.as_slice() {
            [x] => decimal_averaged(&name, x, &modifiers),
            _ => Err(arity(&name, args.len())),
        },
        "regr_avgx" | "regr_avgy" => paired_average(&name, &args, &modifiers, site),
        "weighted_avg" | "wavg" => match raw {
            [value, weight] if no_modifiers(&modifiers) => weighted(value, weight, site),
            [_, _] => Err(refused_function(
                &name,
                "no rule converts weighted_avg with DISTINCT, FILTER or a window".to_owned(),
            )),
            _ => Err(arity(&name, args.len())),
        },
        "quantile_cont" | "percentile_cont" => match args.as_slice() {
            [x, q] if fraction(q) == Some(HALF) => interpolated(&name, Some(x), &modifiers, site),
            [_, _] => Err(refused_function(
                &name,
                "no rule converts a quantile other than 0.5: DuckDB interpolates between two values in floating point, and whether it fuses the multiply and add depends on how it was built".to_owned(),
            )),
            _ => Err(arity(&name, args.len())),
        },
        "any_value" => any_value(&name, &args, &modifiers, site),
        "arg_max" | "arg_min" | "max_by" | "min_by" | "arg_max_null" | "arg_min_null"
        | "arg_max_nulls_last" | "arg_min_nulls_last" => extreme(&name, &args, &modifiers, site),
        "regr_count" => match args.as_slice() {
            [y, x] => {
                let both = format!(
                    "{} IS NOT NULL AND {} IS NOT NULL",
                    y.operand(),
                    x.operand()
                );
                counted_if(
                    &name,
                    &[computed(both, DuckdbType::Boolean, false)],
                    &modifiers,
                )
            }
            _ => Err(arity(&name, args.len())),
        },
        _ => match args.as_slice() {
            [x] => plain(&name, x, &modifiers, site),
            _ => Err(arity(&name, args.len())),
        },
    }
}

/// The only division in a two-point running mean is by two. With bounded eighths both
/// arrival orders give the same exact centered products, including a singleton partition.
fn exact_statistic(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Option<String>, Refusal> {
    let [first, rest @ ..] = args else { return Ok(None) };
    if !site.scope.exact_groups.contains(&first.sql) { return Ok(None); }
    let pair = site.scope.pairs.iter().any(|(column, _)| column == &first.sql);
    let value = doubled(name, first)?.sql;
    let sql = match (name, rest) {
        ("fsum" | "kahan_sum" | "sumkahan", []) => format!("SUM({value})"),
        ("favg", []) => format!("SAFE_DIVIDE(SUM({value}), COUNT({value}))"),
        ("mad" | "product", []) => {
            let _rule = site.log.rule(JAVASCRIPT_RULE);
            format!("sqlbabel_statistic(ARRAY_AGG({value} IGNORE NULLS), '{name}', 0.5)")
        }
        ("quantile_cont", [q]) if matches!(fraction(q), Some((1 | 3, 4))) => {
            let _rule = site.log.rule(JAVASCRIPT_RULE);
            format!("sqlbabel_statistic(ARRAY_AGG({value} IGNORE NULLS), 'quantile_cont', {})", doubled(name, q)?.sql)
        }
        ("var_pop" | "var_samp" | "stddev_pop" | "stddev_samp" | "sem" | "kurtosis_pop" | "skewness" | "kurtosis", []) if pair => {
            let _rule = site.log.rule(JAVASCRIPT_RULE);
            format!("sqlbabel_list_statistic(ARRAY_AGG({value} IGNORE NULLS), '{name}')")
        }
        ("corr" | "covar_pop" | "covar_samp" | "regr_slope" | "regr_r2" | "regr_sxx" | "regr_sxy" | "regr_syy", [other]) if pair && site.scope.exact_groups.contains(&other.sql) => {
            two_point_statistic(name, &value, &doubled(name, other)?.sql)
        }
        _ => return Ok(None),
    };
    Ok(Some(sql))
}

/// For one or two complete pairs the raw sums and the correction term are exact.
fn two_point_statistic(name: &str, y: &str, x: &str) -> String {
    let px = format!("IF({y} IS NULL, NULL, {x})");
    let py = format!("IF({x} IS NULL, NULL, {y})");
    let n = format!("COUNT({px})");
    let centered = |a: &str, b: &str| format!("(SUM({a} * {b}) - SAFE_DIVIDE(SUM({a}) * SUM({b}), {n}))");
    let xx = centered(&px, &px);
    let yy = centered(&py, &py);
    let xy = centered(&px, &py);
    match name {
        "covar_pop" => format!("SAFE_DIVIDE({xy}, {n})"),
        "covar_samp" => format!("SAFE_DIVIDE({xy}, {n} - 1)"),
        "regr_sxx" => xx,
        "regr_syy" => yy,
        "regr_sxy" => xy,
        "regr_slope" => format!("IEEE_DIVIDE({xy}, {xx})"),
        "regr_r2" => format!("IF({xx} > 0, 1.0, NULL)"),
        _ => format!("IEEE_DIVIDE({xy}, SQRT({xx} * {yy}))"),
    }
}

/// Regression drops the whole pair when either coordinate is NULL, including in the marginal means and variances.
fn paired_statistic(name: &str, y: &str, x: &str) -> Result<String, Refusal> {
    let px = format!("IF(({y}) IS NULL, NULL, {x})");
    let py = format!("IF(({x}) IS NULL, NULL, {y})");
    let cov = format!("COVAR_POP({y}, {x})");
    let slope = format!("IEEE_DIVIDE({cov}, VAR_POP({px}))");
    Ok(match name {
        "covar_pop" => cov,
        "covar_samp" => format!("COVAR_SAMP({y}, {x})"),
        "corr" => format!("IF(COUNT({px}) = 1, CAST('NaN' AS FLOAT64), CORR({y}, {x}))"),
        "regr_sxx" => format!("(COUNT({px}) * VAR_POP({px}))"),
        "regr_syy" => format!("(COUNT({py}) * VAR_POP({py}))"),
        "regr_sxy" => format!("(COUNT({px}) * {cov})"),
        "regr_slope" => slope,
        "regr_intercept" => format!("IF(VAR_POP({px}) = 0, NULL, AVG({py}) - {slope} * AVG({px}))"),
        "regr_r2" => format!(
            "CASE WHEN VAR_POP({px}) = 0 THEN NULL WHEN VAR_POP({py}) = 0 THEN 1 ELSE POW(CORR({y}, {x}), 2) END"
        ),
        _ => return Err(arity(name, 2)),
    })
}

/// For uniform keys DuckDB groups take log2 of the cardinality, but lists accumulate one fused term per key.
pub(super) fn entropy_scores(x: &Emitted, site: Site<'_>, list: bool) -> Option<String> {
    if site.outputs || !site.scope.bound.is_empty() || !site.scope.sources.is_empty() {
        return None;
    }
    let (_, limit) = site
        .scope
        .uniform_keys
        .iter()
        .find(|(column, _)| column == &x.sql)?;
    let mut scores = vec!["0.0".to_owned()];
    for count in 1..=*limit {
        let n = f64::from(count);
        let bits = n.log2();
        let score = if list {
            (0..count).fold(0.0, |sum, _| (1.0 / n).mul_add(bits, sum))
        } else {
            bits
        };
        scores.push(format!("{score:?}"));
    }
    Some(format!("[{}]", scores.join(", ")))
}

/// `x` where the call's `FILTER` holds, else NULL, which every aggregate here skips.
fn filtered(x: &Emitted, modifiers: &Modifiers) -> String {
    match &modifiers.filter {
        None => x.sql.clone(),
        Some(condition) => format!("IF({}, {}, NULL)", condition.sql, x.sql),
    }
}

fn distinct(modifiers: &Modifiers) -> &'static str {
    match modifiers.distinct {
        true => "DISTINCT ",
        false => "",
    }
}

/// `count(*)`: the group's rows, or those `FILTER` keeps.
fn counted_rows(name: &str, modifiers: &Modifiers) -> Result<Emitted, Refusal> {
    let only_count = matches!(name, "count") && !modifiers.distinct && modifiers.order.is_none();
    if !only_count {
        return Err(refused_function(
            name,
            "no rule converts * as an argument other than count(*)'s".to_owned(),
        ));
    }
    let sql = match &modifiers.filter {
        None => "COUNT(*)".to_owned(),
        Some(condition) => format!("COUNTIF({})", condition.sql),
    };
    Ok(computed(
        format!("{sql}{}", modifiers.over),
        DuckdbType::BIGINT,
        true,
    ))
}

/// `countif(c)`: the rows where `c` is true, NULL where no row's `c` is TRUE or FALSE, as DuckDB returns; DuckDB types the count HUGEINT, whose values a count of rows keeps within INT64. `regr_count` counts like COUNT, 0 for no rows.
fn counted_if(name: &str, args: &[Emitted], modifiers: &Modifiers) -> Result<Emitted, Refusal> {
    let [condition] = args else {
        return Err(arity(name, args.len()));
    };
    if modifiers.distinct || !matches!(condition.data_type, DuckdbType::Boolean | DuckdbType::Null)
    {
        return Err(outside_function(
            name,
            "no rule converts countif of DISTINCT or of a value other than a BOOLEAN".to_owned(),
        ));
    }
    let over = &modifiers.over;
    let sql = match (name, &modifiers.filter) {
        ("regr_count", None) => format!("COUNTIF({}){over}", condition.sql),
        ("regr_count", Some(keep)) => format!(
            "COUNTIF({} AND {}){over}",
            keep.operand(),
            condition.operand()
        ),
        (_, None) => format!("SUM(CAST({} AS INT64)){over}", condition.sql),
        (_, Some(keep)) => format!(
            "SUM(IF({}, CAST({} AS INT64), NULL)){over}",
            keep.sql, condition.sql
        ),
    };
    let data_type = match name {
        "regr_count" => DuckdbType::Unsigned { bits: 32 },
        _ => DuckdbType::Hugeint,
    };
    Ok(computed(sql, data_type, true))
}

/// `grouping(a, b, ...)` and `grouping_id`: a bit per argument, the first the highest, set where the row's grouping set leaves that key out.
fn grouping(name: &str, args: &[Emitted], modifiers: &Modifiers) -> Result<Emitted, Refusal> {
    if args.is_empty() || modifiers.distinct || modifiers.filter.is_some() {
        return Err(arity(name, args.len()));
    }
    let last = args.len() - 1;
    let bits: Vec<String> = args
        .iter()
        .enumerate()
        .map(|(index, key)| match last - index {
            0 => format!("GROUPING({})", key.sql),
            shift => format!("(GROUPING({}) << {shift})", key.sql),
        })
        .collect();
    let atomic = last == 0;
    Ok(computed(bits.join(" | "), DuckdbType::BIGINT, atomic))
}

/// `string_agg(x[, separator] ORDER BY ...)`: the text joined in an order ties cannot change.
fn joined(
    name: &str,
    args: &[Emitted],
    modifiers: &Modifiers,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (x, separator) = match args {
        [x] => (x, DEFAULT_SEPARATOR.to_owned()),
        [x, separator] => match known_text(separator) {
            Some(text) => (x, text.to_owned()),
            None => {
                return Err(refused_function(
                    name,
                    "no rule converts a separator other than known text".to_owned(),
                ));
            }
        },
        _ => return Err(arity(name, args.len())),
    };
    if !matches!(x.data_type, DuckdbType::Varchar) || modifiers.distinct {
        return Err(outside_function(
            name,
            "no rule converts string_agg of DISTINCT or of a value other than VARCHAR".to_owned(),
        ));
    }
    let ordering =
        match &modifiers.order {
            Some(order) => format!(" ORDER BY {order}"),
            None if site.options.listagg_any_order => {
                site.log.divergence(LISTAGG_ANY_ORDER, name);
                String::new()
            }
            None => return Err(refused_function(
                name,
                "DuckDB joins the text in the order rows arrive, which no rule fixes; add ORDER BY"
                    .to_owned(),
            )),
        };
    let sql = format!(
        "STRING_AGG({}, {}{ordering})",
        filtered(x, modifiers),
        string_literal(&separator)
    );
    Ok(computed(sql, DuckdbType::Varchar, true))
}

/// `json_group_array(x)` and `json_group_object(k, v)`: the group's values, or key and value pairs, as one JSON array or object, NULL for no rows; DuckDB writes them in the order rows arrive, so the converted SQL raises where they differ, relying on row_order_raise.
fn json_grouped(
    name: &str,
    args: &[Emitted],
    modifiers: &Modifiers,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if modifiers.distinct
        || modifiers.filter.is_some()
        || modifiers.order.is_some()
        || !modifiers.over.is_empty()
    {
        return Err(refused_function(
            name,
            "DuckDB JSON group functions are macros, which take no DISTINCT, FILTER, ORDER BY or OVER".to_owned(),
        ));
    }
    let (item, open, close) = match (name, args) {
        ("json_group_structure", [x]) if x.data_type == DuckdbType::Json => {
            site.log.divergence(ROW_ORDER_DIVERGENCE, name);
            return structure(name, x, site);
        }
        ("json_group_structure", _) => {
            return Err(outside_function(
                name,
                "only a single JSON argument converts".to_owned(),
            ));
        }
        ("json_group_array", [x]) => (json_member(name, x, site)?, "[", "]"),
        ("json_group_object", [key, value]) if key.data_type == DuckdbType::Varchar => (
            format!(
                "CONCAT({}, ':', {})",
                key_member(name, key, JSON_GROUP_NULL_KEY_ERROR, site)?,
                json_member(name, value, site)?
            ),
            "{",
            "}",
        ),
        _ => {
            return Err(outside_function(
                name,
                "no rule converts these arguments; json_group_object takes a VARCHAR key and a value".to_owned(),
            ));
        }
    };
    site.log.divergence(ROW_ORDER_DIVERGENCE, name);
    Ok(computed(
        format!(
            "IF(COUNT(DISTINCT {item}) > 1, ERROR({}), CONCAT('{open}', STRING_AGG({item}, ','), '{close}'))",
            string_literal(ROW_ORDER_ERROR)
        ),
        DuckdbType::Json,
        true,
    ))
}

/// `quantile_disc(x, q)`: the `max(ceil(n * q), 1)`th smallest of the `n` non-NULL values, which DuckDB computes exactly for a known decimal `q`, as the converted SQL does in integers. DOUBLE values order NaN after every number, as DuckDB orders them; zeros of both signs tie and DuckDB picks either, so the SQL raises where it picks a zero and the values hold both signs, relying on zero_sign_ties. A list of known quantiles gives the list of their picks, NULL where no value is left.
fn quantiled(
    name: &str,
    (args, raw): (&[Emitted], &[Value]),
    modifiers: &Modifiers,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [x, q] = args else {
        return Err(arity(name, args.len()));
    };
    if modifiers.distinct || !(orders_alike(x.data_type) || x.data_type == DuckdbType::Double) {
        return Err(outside_function(
            name,
            format!(
                "no rule orders {} values as DuckDB orders them, or converts DISTINCT here",
                x.data_type.name()
            ),
        ));
    }
    let value = filtered(x, modifiers);
    let rank =
        |q: &Emitted| picked_rank(name, (&value, x.data_type), q, (modifiers.descending, site));
    if !matches!(q.data_type, DuckdbType::List(_)) {
        return Ok(computed(rank(q)?, x.data_type, true));
    }
    let items = match raw {
        [_, quantiles] => match node_kind(quantiles) {
            Some(("array", payload)) => list(
                understood(payload, "array", &["expressions"])?,
                "expressions",
            ),
            _ => &[],
        },
        _ => &[],
    };
    if items.is_empty() {
        return Err(refused_function(
            name,
            "no rule converts a list of quantiles other than a list literal of known numbers"
                .to_owned(),
        ));
    }
    let picks: Vec<String> = items
        .iter()
        .map(|item| expression(item, site).and_then(|q| rank(&q)))
        .collect::<Result<_, _>>()?;
    let sql = format!("IF(COUNT({value}) = 0, NULL, [{}])", picks.join(", "));
    Ok(computed(sql, DuckdbType::list_of(x.data_type), true))
}

/// The `max(ceil(n * q), 1)`th smallest non-NULL `value`, or largest where `descending`, for one known quantile `q`.
fn picked_rank(
    name: &str,
    (value, data_type): (&str, DuckdbType),
    q: &Emitted,
    (descending, site): (bool, Site<'_>),
) -> Result<String, Refusal> {
    let Some((numerator, denominator)) = fraction(q) else {
        return Err(refused_function(
            name,
            "no rule converts a quantile other than one known number from 0 to 1, written as a decimal".to_owned(),
        ));
    };
    let count = format!("COUNT({value})");
    let rank = match (numerator, denominator) {
        (0, _) => "1".to_owned(),
        (1, 1) => count,
        (numerator, denominator) => {
            let scaled = match numerator {
                1 => count,
                numerator => format!("{count} * {numerator}"),
            };
            format!(
                "GREATEST(DIV({scaled} + {}, {denominator}), 1)",
                denominator - 1
            )
        }
    };
    let direction = match descending {
        true => " DESC",
        false => "",
    };
    if data_type != DuckdbType::Double {
        return Ok(format!(
            "ARRAY_AGG({value} IGNORE NULLS ORDER BY {value}{direction})[ORDINAL({rank})]"
        ));
    }
    site.log.divergence(ZERO_SIGN_DIVERGENCE, name);
    let pick = format!(
        "ARRAY_AGG({value} IGNORE NULLS ORDER BY IS_NAN({value}){direction}, {value}{direction})[ORDINAL({rank})]"
    );
    let zero = format!("IF({value} = 0, IEEE_DIVIDE(1, {value}), NULL)");
    Ok(format!(
        "IF({pick} = 0 AND MIN({zero}) <> MAX({zero}), ERROR({}), {pick})",
        string_literal(QUANTILE_ZERO_SIGN_ERROR)
    ))
}

/// Whether BigQuery orders and compares values of `data_type` as DuckDB does.
fn orders_alike(data_type: DuckdbType) -> bool {
    matches!(
        data_type,
        DuckdbType::Boolean
            | DuckdbType::Signed { .. }
            | DuckdbType::Unsigned { .. }
            | DuckdbType::Hugeint
            | DuckdbType::Decimal { .. }
            | DuckdbType::Varchar
            | DuckdbType::Date
            | DuckdbType::Timestamp
            | DuckdbType::TimestampTz
            | DuckdbType::Time
    )
}

/// `first(x ORDER BY k)` and `last(x ORDER BY k)`: the value, NULL or not, of the first row by `k`, or by `k` reversed; without ORDER BY, any row's value, relying on row_choice.
fn picked(
    name: &str,
    args: &[Emitted],
    modifiers: &Modifiers,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let Some(order) = &modifiers.order else {
        return any_value(name, args, modifiers, site);
    };
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    if modifiers.distinct || modifiers.filter.is_some() || !picks(x) {
        return Err(outside_function(
            name,
            format!(
                "no rule converts {name} with ORDER BY of DISTINCT, FILTER or {} values",
                x.data_type.name()
            ),
        ));
    }
    let sql = format!(
        "ARRAY_AGG({} ORDER BY {order} LIMIT 1)[SAFE_OFFSET(0)]",
        x.sql
    );
    Ok(computed(sql, x.data_type, true))
}

/// `list(x ORDER BY k)`: the group's values, NULLs among them, in an order ties cannot change; a result column's list raises on a NULL element, as BigQuery's arrays hold none.
fn collected(
    name: &str,
    args: &[Emitted],
    modifiers: &Modifiers,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    let element = match x.data_type {
        DuckdbType::Null => None,
        data_type => Element::of(data_type),
    };
    let Some(element) = element.filter(|_| !modifiers.distinct && modifiers.filter.is_none())
    else {
        return Err(outside_function(
            name,
            format!(
                "no rule converts {name} with DISTINCT or FILTER, or of {} values",
                x.data_type.name()
            ),
        ));
    };
    let Some(order) = &modifiers.order else {
        if site.options.array_agg_any_order {
            site.log.divergence(ARRAY_AGG_ANY_ORDER, name);
            return Ok(computed(
                format!("ARRAY_AGG({})", x.sql),
                DuckdbType::List(element),
                true,
            ));
        }
        return Err(refused_function(
            name,
            "DuckDB lists the values in the order rows arrive, which no rule fixes; add ORDER BY"
                .to_owned(),
        ));
    };
    let sql = format!("ARRAY_AGG({} ORDER BY {order})", x.sql);
    Ok(computed(sql, DuckdbType::List(element), true))
}

/// Whether BigQuery can collect values of `x`'s type in an array: a scalar of a known type.
fn picks(x: &Emitted) -> bool {
    !matches!(x.data_type, DuckdbType::List(_) | DuckdbType::Null)
}

/// `any_value(x)`, and `first` and `last` without ORDER BY: one of the group's values, relying on row_choice; `ANY_VALUE` returns a non-NULL one where the group holds one.
fn any_value(
    name: &str,
    args: &[Emitted],
    modifiers: &Modifiers,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    if modifiers.distinct || !picks(x) {
        return Err(outside_function(
            name,
            format!(
                "no rule converts {name} of DISTINCT or of {} values",
                x.data_type.name()
            ),
        ));
    }
    site.log.divergence(ROW_CHOICE_DIVERGENCE, name);
    let sql = format!("ANY_VALUE({})", filtered(x, modifiers));
    Ok(computed(sql, x.data_type, true))
}

/// `arg_max(a, v)` and its kin: `a` at the row of greatest or least `v`. Plain calls skip rows where `a` or `v` is NULL, `_null` calls keep a NULL `a`, and `_nulls_last` calls also rank a NULL `v` last. A DOUBLE `v` ranks NaN above every number, as DuckDB does, and ties -0.0 with 0.0 in both engines. With a count `n`, the list of `a` at the `n` greatest or least rows, greatest or least first. Where `v` may tie, the SQL raises where breaking ties by `a` up or down picks different values, relying on arg_max_ties: when both agree, every order of the tied rows does.
fn extreme(
    name: &str,
    args: &[Emitted],
    modifiers: &Modifiers,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (a, v, count) = match args {
        [a, v] => (a, v, None),
        [a, v, n] if !name.ends_with("_null") => match n.constant {
            Some(Constant::Int(n)) if n > 0 && n <= i128::from(i64::MAX) => (a, v, Some(n)),
            _ => {
                return Err(refused_function(
                    name,
                    "no rule converts a count of top values other than a known positive integer"
                        .to_owned(),
                ));
            }
        },
        _ => return Err(arity(name, args.len())),
    };
    let double = v.data_type == DuckdbType::Double;
    if modifiers.distinct
        || modifiers.filter.is_some()
        || !picks(a)
        || !(double || orders_alike(v.data_type))
    {
        return Err(outside_function(
            name,
            format!(
                "no rule converts {name} with DISTINCT or FILTER, of {} values or deciding by {} values",
                a.data_type.name(),
                v.data_type.name()
            ),
        ));
    }
    let names = |columns: &[String]| columns.iter().any(|column| quoted(column) == v.sql);
    let tie_free = names(&site.scope.distinct);
    let nullable = !tie_free && !names(&site.scope.never_null);
    let keeps_null = name.ends_with("_null") || name.ends_with("_nulls_last");
    let element = match nullable && !name.ends_with("_nulls_last") {
        true => format!("IF({} IS NULL, NULL, {})", v.operand(), a.sql),
        false => a.sql.clone(),
    };
    let ignore = match keeps_null {
        true => "",
        false => " IGNORE NULLS",
    };
    let nan = |direction: &str| match double {
        true => format!("IS_NAN({}){direction}, ", v.sql),
        false => String::new(),
    };
    let order = match (name.contains("max"), nullable && keeps_null) {
        (true, _) => format!("{}{} DESC", nan(" DESC"), v.sql),
        (false, true) => format!("{} IS NULL, {}{}", v.operand(), nan(""), v.sql),
        (false, false) => format!("{}{}", nan(""), v.sql),
    };
    let pick = |tiebreak: &str| match count {
        None => format!(
            "ARRAY_AGG({element}{ignore} ORDER BY {order}{tiebreak} LIMIT 1)[SAFE_OFFSET(0)]"
        ),
        Some(n) => format!("ARRAY_AGG({element}{ignore} ORDER BY {order}{tiebreak} LIMIT {n})"),
    };
    let data_type = match count {
        None => a.data_type,
        Some(_) => match Element::of(a.data_type) {
            Some(element) => DuckdbType::List(element),
            None => {
                return Err(outside_function(
                    name,
                    format!("no rule lists {} values", a.data_type.name()),
                ));
            }
        },
    };
    if tie_free {
        return Ok(computed(pick(""), data_type, true));
    }
    if !orders_alike(a.data_type) {
        return Err(outside_function(
            name,
            format!(
                "no rule tells tied rows' {} values apart as DuckDB does",
                a.data_type.name()
            ),
        ));
    }
    site.log.divergence(ARG_TIES_DIVERGENCE, name);
    let (low, high) = (
        pick(&format!(", {}", a.sql)),
        pick(&format!(", {} DESC", a.sql)),
    );
    let differ = match count {
        None => format!("{low} IS DISTINCT FROM {high}"),
        Some(_) => format!("TO_JSON_STRING({low}) <> TO_JSON_STRING({high})"),
    };
    let sql = format!(
        "IF({differ}, ERROR({}), {low})",
        string_literal(ARG_TIES_ERROR)
    );
    Ok(computed(sql, data_type, true))
}

/// `median(x)`: the mean of the two middle values, or the middle one, of the distinct values with DISTINCT. DuckDB averages integers as DOUBLEs, `lo / 2 + hi / 2` with both halves exact, and a decimal of at most 18 digits, where the count is even, as `lo + (hi - lo) * 0.5` in doubles over the unscaled BIGINTs, truncated to an integer: exact as `TRUNC((lo + hi) / 2, scale)` while they hold at most 15 digits, and written in FLOAT64 steps past that.
fn interpolated(
    name: &str,
    x: Option<&Emitted>,
    modifiers: &Modifiers,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let Some(x) = x else {
        return Err(arity(name, 0));
    };
    if x.data_type == DuckdbType::Double && !modifiers.distinct {
        return Ok(double_median(name, x, modifiers, site));
    }
    let int64 = x
        .data_type
        .integer_range()
        .is_some_and(|(low, high)| low >= i128::from(i64::MIN) && high <= i128::from(i64::MAX));
    let decimal = match x.data_type {
        DuckdbType::Decimal { precision, scale }
            if precision <= MEDIAN_DIGITS && scale < MEDIAN_DIGITS - 6 =>
        {
            Some((scale, false))
        }
        DuckdbType::Decimal { precision, scale }
            if precision <= MEDIAN_BIGINT_DIGITS && scale <= NUMERIC_SCALE =>
        {
            Some((scale, true))
        }
        _ => None,
    };
    if !(int64 || decimal.is_some()) {
        return Err(outside_function(
            name,
            format!(
                "no rule converts {name} of {} values; it converts integers and decimals of at most 18 digits and 9 after the point",
                x.data_type.name()
            ),
        ));
    }
    let value = filtered(x, modifiers);
    let distinct = distinct(modifiers);
    let middle = |offset: &str| {
        format!(
            "ARRAY_AGG({distinct}{value} IGNORE NULLS ORDER BY {value})[SAFE_OFFSET(DIV({offset}, 2))]"
        )
    };
    let (low, high) = (
        middle(&format!("COUNT({distinct}{value}) - 1")),
        middle(&format!("COUNT({distinct}{value})")),
    );
    let (sql, data_type) = match decimal {
        Some((scale, false)) => (format!("TRUNC(({low} + {high}) / 2, {scale})"), x.data_type),
        Some((scale, true)) => {
            let unscaled = |middle: &str| {
                format!(
                    "CAST(CAST({middle} * {} AS INT64) AS FLOAT64)",
                    10_i64.pow(scale.into())
                )
            };
            let (low_double, high_double) = (unscaled(&low), unscaled(&high));
            (
                format!(
                    "IF(MOD(COUNT({distinct}{value}), 2) = 1, {low}, CAST(TRUNC({low_double} + ({high_double} - {low_double}) * 0.5) AS NUMERIC) / {})",
                    10_i64.pow(scale.into())
                ),
                x.data_type,
            )
        }
        None => (
            format!("(CAST({low} AS FLOAT64) + CAST({high} AS FLOAT64)) / 2"),
            DuckdbType::Double,
        ),
    };
    Ok(computed(sql, data_type, false))
}

/// The median of `x`'s non-NULL values, as `median(x)` converts with no DISTINCT, FILTER or window.
pub(crate) fn median(name: &str, x: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    interpolated(name, Some(x), &Modifiers::default(), site)
}

/// `median(x)` of DOUBLE values: DuckDB orders NaN after every number and returns `lo * 0.5 + hi * 0.5` of the two middle values, the middle one standing for both where the count is odd. Each half is exact unless a value lies between zero and 2^-1021, so a fused multiply-add cannot change the sum elsewhere; the SQL raises there, relying on float_sum_order. Zeros of both signs tie and DuckDB picks either, so the SQL raises where both middle values are zero and the values hold both signs, relying on zero_sign_ties.
fn double_median(name: &str, x: &Emitted, modifiers: &Modifiers, site: Site<'_>) -> Emitted {
    site.log.divergence(ZERO_SIGN_DIVERGENCE, name);
    site.log.divergence(FLOAT_SUM_ORDER, name);
    let value = filtered(x, modifiers);
    let middle = |offset: &str| {
        format!(
            "ARRAY_AGG({value} IGNORE NULLS ORDER BY IS_NAN({value}), {value})[SAFE_OFFSET(DIV({offset}, 2))]"
        )
    };
    let (low, high) = (
        middle(&format!("COUNT({value}) - 1")),
        middle(&format!("COUNT({value})")),
    );
    let zero = format!("IF({value} = 0, IEEE_DIVIDE(1, {value}), NULL)");
    let sql = format!(
        "CASE WHEN {low} = 0 AND {high} = 0 AND MIN({zero}) <> MAX({zero}) THEN ERROR({}) WHEN COUNTIF({value} <> 0 AND ABS({value}) < {EXACT_HALF_LIMIT}) > 0 THEN ERROR({}) ELSE {low} * 0.5 + {high} * 0.5 END",
        string_literal(MEDIAN_ZERO_SIGN_ERROR),
        string_literal(MEDIAN_HALF_ERROR)
    );
    computed(sql, DuckdbType::Double, true)
}

/// `reservoir_quantile(x, q[, size])`: while the group holds at most `size` values, DuckDB keeps them all and returns the one at offset `floor((n - 1) * q)`, the product taken in doubles; past that it samples at random, so the SQL raises there, relying on reservoir_raise.
fn sampled(args: &[Emitted], modifiers: &Modifiers, site: Site<'_>) -> Result<Emitted, Refusal> {
    let name = RESERVOIR_FUNCTION;
    let (x, q, size) = match args {
        [x, q] => (x, q, Some(RESERVOIR_SIZE)),
        [x, q, size] => (
            x,
            q,
            size.constant.as_ref().and_then(|size| match size {
                Constant::Int(size) if *size > 0 => Some(*size),
                _ => None,
            }),
        ),
        _ => return Err(arity(name, args.len())),
    };
    let int64 = x
        .data_type
        .integer_range()
        .is_some_and(|(low, high)| low >= i128::from(i64::MIN) && high <= i128::from(i64::MAX));
    let known = fraction(q).filter(|(_, denominator)| *denominator <= RESERVOIR_DENOMINATOR);
    let (Some((numerator, denominator)), Some(size)) = (known, size) else {
        return Err(refused_function(
            name,
            "no rule converts a quantile or sample size other than a known number, the quantile of at most 15 decimal digits".to_owned(),
        ));
    };
    if modifiers.distinct || !(int64 || matches!(x.data_type, DuckdbType::Decimal { .. })) {
        return Err(outside_function(
            name,
            format!(
                "no rule converts {name} of DISTINCT or of {} values",
                x.data_type.name()
            ),
        ));
    }
    let value = filtered(x, modifiers);
    let count = format!("COUNT({value})");
    let offset = match (numerator, denominator) {
        (0, _) => "0".to_owned(),
        (1, 1) => format!("{count} - 1"),
        (1, denominator) if denominator.count_ones() == 1 => {
            format!("DIV({count} - 1, {denominator})")
        }
        (numerator, denominator) if denominator.count_ones() == 1 => {
            format!("DIV(({count} - 1) * {numerator}, {denominator})")
        }
        _ => format!(
            "CAST(FLOOR(({count} - 1) * {}) AS INT64)",
            decimal_text(numerator, denominator)
        ),
    };
    site.log.divergence(RESERVOIR_DIVERGENCE, name);
    let message = format!("{RESERVOIR_ERROR} of {size} values, and this group holds more");
    let sql = format!(
        "IF({count} > {size}, ERROR({}), ARRAY_AGG({value} IGNORE NULLS ORDER BY {value})[SAFE_OFFSET({offset})])",
        string_literal(&message)
    );
    Ok(computed(sql, x.data_type, true))
}

/// `numerator / denominator`, a decimal fraction from 0 to 1, as its decimal text, which BigQuery reads as the same FLOAT64 DuckDB reads.
fn decimal_text(numerator: i128, denominator: i128) -> String {
    let mut digits = String::from("0.");
    let mut rest = numerator;
    while rest != 0 {
        rest *= 10;
        digits.push(char::from(
            b'0' + u8::try_from(rest / denominator).unwrap_or_default(),
        ));
        rest %= denominator;
    }
    digits
}

/// A known quantile from 0 to 1 as a fraction in lowest terms, from its decimal or integer literal.
fn fraction(q: &Emitted) -> Option<(i128, i128)> {
    let (numerator, denominator) = match (&q.constant, q.data_type) {
        (Some(Constant::Int(value)), _) => (*value, 1),
        (Some(Constant::Decimal(unscaled)), DuckdbType::Decimal { scale, .. }) => {
            (*unscaled, 10_i128.checked_pow(u32::from(scale))?)
        }
        _ => return None,
    };
    if !(0..=denominator).contains(&numerator) {
        return None;
    }
    let divisor = gcd(numerator, denominator);
    Some((numerator / divisor, denominator / divisor))
}

/// The greatest common divisor of `a` and `b`, `b` positive.
fn gcd(a: i128, b: i128) -> i128 {
    match a {
        0 => b,
        _ => gcd(b % a, a),
    }
}

/// The aggregates BigQuery computes alike under one name, over the argument types where they agree.
fn plain(
    name: &str,
    x: &Emitted,
    modifiers: &Modifiers,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let int64 = x
        .data_type
        .integer_range()
        .is_some_and(|(low, high)| low >= i128::from(i64::MIN) && high <= i128::from(i64::MAX));
    let (bigquery, data_type) = match (name, x.data_type) {
        ("count", _) => ("COUNT", DuckdbType::BIGINT),
        ("min" | "max", DuckdbType::Double) => return Ok(double_extreme(name, x, modifiers, site)),
        ("min" | "max", DuckdbType::Interval | DuckdbType::Json) => {
            return Err(outside_function(
                name,
                format!(
                    "no rule orders {} values as DuckDB orders them",
                    x.data_type.name()
                ),
            ));
        }
        ("min", data_type) => ("MIN", data_type),
        ("max", data_type) => ("MAX", data_type),
        ("bit_and", data_type) if int64 => ("BIT_AND", data_type),
        ("bit_or", data_type) if int64 => ("BIT_OR", data_type),
        ("bit_xor", data_type) if int64 => ("BIT_XOR", data_type),
        ("bool_and", DuckdbType::Boolean) => ("LOGICAL_AND", DuckdbType::Boolean),
        ("bool_or", DuckdbType::Boolean) => ("LOGICAL_OR", DuckdbType::Boolean),
        ("sum", _) if int64 => {
            site.log.divergence(INT64_RAISE_DIVERGENCE, name);
            ("SUM", DuckdbType::Hugeint)
        }
        ("sum", DuckdbType::Decimal { scale, .. }) => {
            site.log.divergence(NUMERIC_RANGE_DIVERGENCE, name);
            (
                "SUM",
                DuckdbType::Decimal {
                    precision: 38,
                    scale,
                },
            )
        }
        _ => {
            return Err(outside_function(
                name,
                format!("no rule converts {name} of {}", x.data_type.name()),
            ));
        }
    };
    let sql = format!(
        "{bigquery}({}{}){}",
        distinct(modifiers),
        filtered(x, modifiers),
        modifiers.over
    );
    Ok(computed(sql, data_type, true))
}

/// `min(x)` or `max(x)` of DOUBLE values as DuckDB orders them: NaN after every number, so `min` skips NaN unless no number is left. Zeros of both signs tie and DuckDB returns either, so the SQL raises where the result is zero and the values hold both, relying on zero_sign_ties.
fn double_extreme(name: &str, x: &Emitted, modifiers: &Modifiers, site: Site<'_>) -> Emitted {
    site.log.divergence(ZERO_SIGN_DIVERGENCE, name);
    let (value, over) = (filtered(x, modifiers), &modifiers.over);
    let result = match name {
        "min" => {
            format!("IFNULL(MIN(IF(IS_NAN({value}), NULL, {value})){over}, MAX({value}){over})")
        }
        _ => format!("MAX({value}){over}"),
    };
    let zero = format!("IF({value} = 0, IEEE_DIVIDE(1, {value}), NULL)");
    let sql = format!(
        "IF({result} = 0 AND MIN({zero}){over} <> MAX({zero}){over}, ERROR({}), {result})",
        string_literal(ZERO_SIGN_ERROR)
    );
    computed(sql, DuckdbType::Double, true)
}

/// Whether the call has no DISTINCT, FILTER, ORDER BY or window.
fn no_modifiers(modifiers: &Modifiers) -> bool {
    !modifiers.distinct
        && modifiers.filter.is_none()
        && modifiers.order.is_none()
        && modifiers.over.is_empty()
}

/// `sum(x)` of DOUBLE values and, where `average`, `avg(x)`. DuckDB adds DOUBLE values in the order it reads them, so the SQL sums only where every order is exact, relying on float_sum_order. It divides an integer sum by the count in long double and rounds again, which agrees with BigQuery's one rounding below 2,048 values and a sum of 2^53. A DECIMAL average takes one of two paths. Where DuckDB's optimizer rewrites `avg` as `sum / count`, with no GROUP BY, FILTER, DISTINCT, ORDER BY or window, DuckDB turns the sum into a DOUBLE, a division by ten per decimal place, then divides by the count, each step one IEEE rounding BigQuery takes alike while the scaled sum stays below 2^53. Elsewhere DuckDB divides the scaled sum by the count, scaled alike, in long double and rounds again, which agrees with one rounding while the count times 5 per decimal place stays below 2,048; in a grouped block it converts only as the block's one aggregate call, since the optimizer rewrites an `avg` beside another. Both rely on average_rounding_raise.
fn summed(
    (name, average): (&str, bool),
    x: &Emitted,
    modifiers: &Modifiers,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (over, quantifier) = (&modifiers.over, distinct(modifiers));
    let value = filtered(x, modifiers);
    let factor = match modifiers.filter {
        None => x.operand(),
        Some(_) => value.clone(),
    };
    let sum = format!("SUM({quantifier}{value}){over}");
    let count = format!("COUNT({quantifier}{value}){over}");
    let guarded = |exact: String, result: String, message: &str| {
        let sql = format!("IF({exact}, {result}, ERROR({}))", string_literal(message));
        computed(sql, DuckdbType::Double, true)
    };
    let int64 = x
        .data_type
        .integer_range()
        .is_some_and(|(low, high)| low >= i128::from(i64::MIN) && high <= i128::from(i64::MAX));
    let (scale, bound) = match x.data_type {
        DuckdbType::Double if site.options.float_sum_any_order => {
            site.log.divergence(FLOAT_SUM_ANY_ORDER, name);
            let sql = if average {
                format!("AVG({quantifier}{value}){over}")
            } else {
                sum
            };
            return Ok(computed(sql, DuckdbType::Double, true));
        }
        DuckdbType::Double => {
            site.log.divergence(FLOAT_SUM_ORDER, name);
            let exact = format!(
                "COUNTIF({factor} * {EXACT_VECTOR_SCALE} <> TRUNC({factor} * {EXACT_VECTOR_SCALE})){over} = 0 AND IFNULL(SUM(ABS({value})){over}, 0) < {EXACT_SUM_LIMIT}"
            );
            let result = match average {
                true => format!("{sum} / {count}"),
                false => sum,
            };
            return Ok(guarded(exact, result, SUM_ORDER_ERROR));
        }
        _ if int64 && average => {
            site.log.divergence(INT64_RAISE_DIVERGENCE, name);
            (0, EXACT_DOUBLE_INTEGER.to_owned())
        }
        DuckdbType::Decimal { scale, .. } if scale <= AVERAGE_MAX_SCALE => {
            let digits = EXACT_DOUBLE_INTEGER.len() - usize::from(scale);
            let bound = format!(
                "{}.{}",
                &EXACT_DOUBLE_INTEGER[..digits],
                &EXACT_DOUBLE_INTEGER[digits..]
            );
            (scale, bound.trim_end_matches('.').to_owned())
        }
        data_type => {
            return Err(outside_function(
                name,
                format!(
                    "no rule converts {name} of {}; it converts DOUBLE, integers within INT64 and decimals of at most {AVERAGE_MAX_SCALE} places",
                    data_type.name()
                ),
            ));
        }
    };
    site.log.divergence(AVERAGE_ROUNDING_DIVERGENCE, name);
    let plain = modifiers.over.is_empty()
        && !modifiers.distinct
        && modifiers.filter.is_none()
        && modifiers.order.is_none();
    let rewritten = match (x.data_type, plain, site.scope.grouping) {
        (DuckdbType::Decimal { .. }, true, Grouping::Whole) => true,
        (DuckdbType::Decimal { .. }, true, Grouping::Keys(1)) | (_, false, _) => false,
        (DuckdbType::Decimal { .. }, true, _) => {
            return Err(outside_function(
                name,
                format!(
                    "DuckDB's optimizer may rewrite {name} of a DECIMAL beside another aggregate or under grouping sets as sum / count, which rounds differently, so no rule converts it there"
                ),
            ));
        }
        _ => false,
    };
    let (exact, result) = match x.data_type {
        DuckdbType::Decimal { .. } if !rewritten => {
            let limit = (AVERAGE_COUNT_LIMIT - 1) / 5u32.pow(u32::from(scale)) + 1;
            let factor = 10u64.pow(u32::from(scale));
            (
                format!("{count} < {limit} AND IFNULL(ABS({sum}), 0) < {bound}"),
                format!("CAST({sum} * {factor} AS FLOAT64) / ({count} * {factor})"),
            )
        }
        DuckdbType::Decimal { .. } => {
            let whole = match scale {
                0 => sum.clone(),
                scale => format!("{sum} * {}", 10u64.pow(u32::from(scale))),
            };
            let scaled = match scale {
                0 => String::new(),
                scale => format!(" / {}", 10u64.pow(u32::from(scale))),
            };
            (
                format!("IFNULL(ABS({sum}), 0) < {bound}"),
                format!("CAST({whole} AS FLOAT64){scaled} / {count}"),
            )
        }
        _ => (
            format!("{count} < {AVERAGE_COUNT_LIMIT} AND IFNULL(ABS({sum}), 0) < {bound}"),
            format!("{sum} / {count}"),
        ),
    };
    Ok(guarded(exact, result, AVERAGE_ERROR))
}

/// `decimal_average(x)`: DuckDB divides the exact sum by the count and rounds half to even at x's scale, as BigQuery's ROUND does on a BIGNUMERIC quotient, whose 38 places cannot land on a tie the exact quotient misses.
fn decimal_averaged(name: &str, x: &Emitted, modifiers: &Modifiers) -> Result<Emitted, Refusal> {
    let DuckdbType::Decimal { precision, scale } = x.data_type else {
        return Err(outside_function(
            name,
            format!("DuckDB raises on decimal_average of {}", x.data_type.name()),
        ));
    };
    if precision > DECIMAL_AVERAGE_DIGITS || scale > DECIMAL_AVERAGE_SCALE {
        return Err(outside_function(
            name,
            format!(
                "no rule converts decimal_average of {}; it converts decimals of at most {DECIMAL_AVERAGE_DIGITS} digits and {DECIMAL_AVERAGE_SCALE} places",
                x.data_type.name()
            ),
        ));
    }
    let (quantifier, value) = (distinct(modifiers), filtered(x, modifiers));
    let sql = format!(
        "CAST(ROUND(SUM({quantifier}CAST({value} AS BIGNUMERIC)){over} / COUNT({quantifier}{value}){over}, {scale}, 'ROUND_HALF_EVEN') AS NUMERIC)",
        over = modifiers.over
    );
    Ok(computed(sql, x.data_type, true))
}

/// `regr_avgx(y, x)` and `regr_avgy(y, x)`: the average of x, or y, as a DOUBLE over the rows where both are not NULL, which DuckDB computes as `avg` of a DOUBLE does.
fn paired_average(
    name: &str,
    args: &[Emitted],
    modifiers: &Modifiers,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [y, x] = args else {
        return Err(arity(name, args.len()));
    };
    let (averaged, other) = match name {
        "regr_avgx" => (x, y),
        _ => (y, x),
    };
    if modifiers.distinct {
        return Err(refused_function(
            name,
            format!("no rule converts {name} of DISTINCT"),
        ));
    }
    let both = format!("{} IS NOT NULL", other.operand());
    let keep = match &modifiers.filter {
        None => both,
        Some(condition) => format!("{} AND {both}", condition.operand()),
    };
    let paired = Modifiers {
        distinct: false,
        filter: Some(computed(keep, DuckdbType::Boolean, false)),
        order: None,
        descending: false,
        over: modifiers.over.clone(),
    };
    summed((name, true), &doubled(name, averaged)?, &paired, site)
}

/// `weighted_avg(value, weight)`, which DuckDB defines as `sum(value * weight) / sum(CASE WHEN value IS NOT NULL THEN weight ELSE 0 END)`, converted as `sum(value * weight) / sum(weight) FILTER (WHERE value IS NOT NULL)`. The two denominators differ only where the numerator is NULL, or in the sign of a zero over a numerator of zero, where the quotient is NaN either way.
fn weighted(value: &Value, weight: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let tree = json!({"div": {
        "left": {"function": {
            "name": "sum",
            "args": [{"mul": {"left": value, "right": weight}}],
            "set_quantifier": "none",
        }},
        "right": {"aggregate_function": {
            "name": "sum",
            "args": [weight],
            "set_quantifier": "none",
            "filter": {"is_null": {"not": true, "this": value}},
        }},
    }});
    expression(&tree, site)
}

/// An aggregate's `ORDER BY`, in reverse where `reversed`, where ties among its keys cannot change the result: a key is the aggregated value itself or a column whose fixture values are distinct.
fn sorted(
    name: &str,
    (keys, reversed): (&[Value], bool),
    aggregated: Option<&Emitted>,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let (sql, emitted) = aggregate_ordering(keys, site, reversed)?;
    if !emitted.iter().any(|key| decides(key, aggregated, site)) {
        return Err(refused_function(
            name,
            "the ORDER BY leaves ties whose order DuckDB takes from how rows arrive; order by the aggregated value or a column of distinct values"
                .to_owned(),
        ));
    }
    Ok(sql)
}

/// Whether ties in `key` leave the aggregate's result alone: it is the aggregated value, or a column of distinct values.
fn decides(key: &Emitted, aggregated: Option<&Emitted>, site: Site<'_>) -> bool {
    let distinct: Vec<String> = site
        .scope
        .distinct
        .iter()
        .map(|column| quoted(column))
        .collect();
    aggregated.is_some_and(|x| x.sql == key.sql) || distinct.contains(&key.sql)
}

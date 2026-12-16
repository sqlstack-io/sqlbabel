//! Statistical data metrics over a table column or a prediction and its observed value.

use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::blocks::main::exact_decimal_divide::exact_decimal_divide;
use sqlbabel_blocks::blocks::models::Divisor;
use sqlbabel_semantics::snowflake::typing::constants::COUNT_PRECISION;
use sqlbabel_semantics::snowflake::typing::main::average::average;
use sqlbabel_semantics::snowflake::typing::main::sum::sum;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_semantics::snowflake::typing::types::ColumnSpec;

use crate::snowflake::conversion::_helpers::support::scope::{Context, Emitted};
use crate::snowflake::conversion::constants::{AVERAGE, COUNT, MEDIAN_RULE, SUM, VARIANCE_RULE};

/// Keep the observed decimal scales in the intermediate means and variances.
pub(crate) fn statistic_metric(
    name: &str,
    sql: &str,
    columns: &[ColumnSpec],
    context: &Context<'_>,
) -> Result<Option<Emitted>, String> {
    use SnowflakeType::{Float, Number, Varchar};
    let log = context.log;
    let [first, ..] = columns else {
        return Ok(None);
    };
    let input = first.data_type;
    let source = format!("({sql}) AS metric_input(v)");
    let decimal = matches!(
        input,
        Number {
            precision: 12,
            scale: 2
        }
    );
    let (value, rule) = match (name, columns) {
        ("SUM", [_]) if decimal => {
            let _rule = log.rule(SUM);
            let result = sum(input, log)?;
            let total = cast("sum(v)", result, log)?;
            return Ok(Some(Emitted::new(
                format!("(SELECT {total} FROM {source})"),
                result,
            )));
        }
        ("AVG", [_]) if decimal => {
            let _rule = log.rule(AVERAGE);
            let result = average(input, log)?;
            let total = sum(input, log)?;
            let Number { precision, scale } = total else {
                return Ok(None);
            };
            let (mean, false) = exact_decimal_divide(
                ("s", precision, scale),
                ("n", COUNT_PRECISION, 0),
                (result, false, Divisor::Guarded),
                log,
            )?
            else {
                return Ok(None);
            };
            let sum = cast("sum(v)", total, log)?;
            let query = format!(
                "SELECT CASE WHEN n > 0 THEN {mean} END FROM (SELECT {sum} AS s, count(v) AS n FROM {source}) AS totals"
            );
            return Ok(Some(Emitted::new(format!("({query})"), result)));
        }
        ("STRING_LENGTH_AVG", [_]) if input == Varchar => (
            format!("SELECT round(avg(length(v)), 6) FROM {source}"),
            AVERAGE,
        ),
        ("STRING_LENGTH_STDDEV", [_]) if input == Varchar => (
            format!("SELECT sqrt(round(var_samp(length(v)), 6)) FROM {source}"),
            VARIANCE_RULE,
        ),
        ("MEDIAN", [_]) if decimal => (
            format!("SELECT median(CAST(v AS DOUBLE)) FROM {source}"),
            MEDIAN_RULE,
        ),
        ("GEOMETRIC_MEAN", [_]) if decimal => (
            format!("SELECT exp(avg(ln(CASE WHEN v > 0 THEN v END))) FROM {source}"),
            AVERAGE,
        ),
        ("HARMONIC_MEAN", [_]) if decimal => (
            format!(
                "SELECT count(*) / nullif(sum(CAST(round(1 / v, 6) AS DECIMAL(18,6))), 0) FROM {source} WHERE v <> 0"
            ),
            AVERAGE,
        ),
        ("STDDEV" | "VARIANCE", [_]) if decimal => {
            let variance = "round(var_samp(cents) / 10000, 10)";
            let expression = match name {
                "STDDEV" => format!("sqrt({variance})"),
                _ => variance.to_owned(),
            };
            (
                format!(
                    "SELECT {expression} FROM (SELECT (v - min(v) OVER ()) * 100 AS cents FROM {source}) AS centered"
                ),
                VARIANCE_RULE,
            )
        }
        ("R_SQUARED", [_, second]) if decimal && second.data_type == input => {
            let values = format!(
                "SELECT CAST(prediction AS DOUBLE) AS p, CAST(actual AS DOUBLE) AS a, avg(actual) OVER () AS m FROM ({sql}) AS pairs(prediction, actual) WHERE prediction IS NOT NULL AND actual IS NOT NULL"
            );
            (
                format!(
                    "SELECT CASE WHEN min(a) <> max(a) THEN 1 - sum(power(a - p, 2)) / nullif(sum(power(a - m, 2)), 0) END FROM ({values}) AS observations"
                ),
                VARIANCE_RULE,
            )
        }
        (_, [_]) if decimal => {
            let Some((hits, sample)) = outliers(name, &source) else {
                return Ok(None);
            };
            if name.ends_with("_COUNT") {
                let _rule = log.rule(COUNT);
                let result = Number {
                    precision: 13,
                    scale: 0,
                };
                let total = cast(&hits, result, log)?;
                return Ok(Some(Emitted::new(
                    format!("(SELECT {total} FROM {sample})"),
                    result,
                )));
            }
            (
                format!("SELECT 100 * {hits} / nullif(count(*), 0) FROM {sample}"),
                COUNT,
            )
        }
        (_, [_, second]) if decimal && second.data_type == input => {
            let expression = match name {
                "ACCURACY" => "100 * avg(CASE WHEN prediction = actual THEN 1 ELSE 0 END)",
                "MEAN_ERROR" => "avg(actual - prediction)",
                "MAE" => "avg(abs(actual - prediction))",
                "MAPE" => "100 * avg(abs((actual - prediction) / nullif(actual, 0)))",
                "RMSE" => "sqrt(avg(power(actual - prediction, 2)))",
                _ => return Ok(None),
            };
            (
                format!(
                    "SELECT {expression} FROM ({sql}) AS pairs(prediction, actual) WHERE prediction IS NOT NULL AND actual IS NOT NULL"
                ),
                AVERAGE,
            )
        }
        _ => return Ok(None),
    };
    let _rule = log.rule(rule);
    let query = format!(
        "(SELECT round(x, CASE WHEN x = 0 THEN 9 ELSE greatest(9, 9 - CAST(floor(log10(abs(x))) AS INTEGER)) END) FROM ({value}) AS measured(x))"
    );
    Ok(Some(Emitted::new(query, Float)))
}

/// NULLs count towards the percentage denominator but not the 100-observation minimum.
fn outliers(name: &str, source: &str) -> Option<(String, String)> {
    let measure = name
        .strip_suffix("_COUNT")
        .or_else(|| name.strip_suffix("_PERCENT"))?;
    let extreme = measure.strip_prefix("EXTREME_");
    let (stats, predicate) = match extreme.unwrap_or(measure) {
        "OUTLIER_ZSCORE" => {
            let limit = if extreme.is_some() { "4.5" } else { "3" };
            (
                "avg(v) OVER () AS center, stddev_samp(v) OVER () AS spread",
                format!("spread > 0 AND abs(v - center) > {limit} * spread"),
            )
        }
        kind @ ("OUTLIER_IQR" | "OUTLIER") => {
            let fences = if matches!(kind, "OUTLIER_IQR") {
                let k = if extreme.is_some() { "3" } else { "1.5" };
                format!("v NOT BETWEEN q1 - {k} * (q3 - q1) AND q3 + {k} * (q3 - q1)")
            } else {
                let k = if extreme.is_some() { "6" } else { "3" };
                format!("v NOT BETWEEN q1 - {k} * (q2 - q1) AND q3 + {k} * (q3 - q2)")
            };
            (
                "quantile_cont(v, 0.25) OVER () AS q1, median(v) OVER () AS q2, quantile_cont(v, 0.75) OVER () AS q3",
                fences,
            )
        }
        _ => return None,
    };
    let rows = format!(
        "(SELECT CAST((v - min(v) OVER ()) * 100 AS DOUBLE) AS v FROM {source}) AS observations"
    );
    let sample = format!("(SELECT v, count(v) OVER () AS n, {stats} FROM {rows}) AS measured_rows");
    Some((
        format!("count(CASE WHEN n >= 100 AND ({predicate}) THEN 1 END)"),
        sample,
    ))
}

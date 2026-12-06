//! Databricks's statistics aggregates of DOUBLE values: the running count, means and moments Spark's Covariance, PearsonCorrelation and CentralMomentAgg update row by row, repeated with Spark's own arithmetic in the order DuckDB collects the rows, and their final formulas.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::expressions::operators::as_type;
use crate::databricks::conversion::_helpers::expressions::texts::as_number;
use crate::databricks::conversion::_helpers::functions::calls::{arguments, mean};
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::refused_function;
use crate::databricks::conversion::constants::{
    AGGREGATE_RULE, DOUBLE_EXACT_DIGITS, LAMBDA_ELEMENT, LAMBDA_INDEX, LAMBDA_TOTAL, MOMENT_ORDER,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// One statistic over the pairs or values of a group, as Spark computes it.
enum Statistic {
    /// Covariance's count, means of both arguments and co-moment.
    Covariance(&'static str),
    /// PearsonCorrelation's count, means, co-moment and both second moments.
    Correlation(&'static str),
    /// CentralMomentAgg's count, mean and moments up to the order, of one value.
    Moment(usize, &'static str),
    /// Covariance of `(x, y)` beside CentralMomentAgg of `x`, as RegrSlope and RegrIntercept keep them.
    Regression(&'static str),
}

/// CORR, COVAR_POP, COVAR_SAMP, SKEWNESS, KURTOSIS or a REGR_ statistic other than REGR_COUNT of numbers read as DOUBLE, as Databricks computes it; `None` for other names.
pub(crate) fn statistic(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let statistic = match name {
        "COVAR_POP" => Statistic::Covariance("CASE WHEN s[1] = 0 THEN NULL ELSE s[4] / s[1] END"),
        "COVAR_SAMP" => Statistic::Covariance(
            "CASE WHEN s[1] = 0 THEN NULL WHEN s[1] = 1 THEN NULL ELSE s[4] / (s[1] - 1.0) END",
        ),
        "REGR_SXY" => Statistic::Covariance("CASE WHEN s[1] = 0 THEN NULL ELSE s[4] END"),
        "CORR" => Statistic::Correlation(
            "CASE WHEN s[1] = 0 THEN NULL WHEN s[1] = 1 THEN NULL \
             WHEN s[5] = 0 OR s[6] = 0 THEN NULL ELSE s[4] / sqrt(s[5] * s[6]) END",
        ),
        "REGR_R2" => Statistic::Correlation(
            "CASE WHEN s[6] = 0 THEN NULL WHEN s[5] = 0 THEN CAST(1.0 AS DOUBLE) \
             ELSE (s[4] / sqrt(s[5] * s[6])) * (s[4] / sqrt(s[5] * s[6])) END",
        ),
        "SKEWNESS" => Statistic::Moment(
            3,
            "CASE WHEN s[1] = 0 THEN NULL WHEN s[3] = 0 THEN NULL \
             ELSE (sqrt(s[1]) * s[4]) / sqrt((s[3] * s[3]) * s[3]) END",
        ),
        "KURTOSIS" => Statistic::Moment(
            4,
            "CASE WHEN s[1] = 0 THEN NULL WHEN s[3] = 0 THEN NULL \
             ELSE ((s[1] * s[5]) / (s[3] * s[3])) - 3.0 END",
        ),
        "REGR_SXX" | "REGR_SYY" => {
            Statistic::Moment(2, "CASE WHEN s[1] = 0 THEN NULL ELSE s[3] END")
        }
        "REGR_SLOPE" => Statistic::Regression("CASE WHEN s[7] = 0 THEN NULL ELSE s[4] / s[7] END"),
        "REGR_INTERCEPT" => Statistic::Regression(
            "CASE WHEN s[7] = 0 THEN NULL ELSE s[3] - ((s[4] / s[7]) * s[2]) END",
        ),
        "REGR_AVGX" | "REGR_AVGY" => return Some(paired_mean(name, args, site)),
        _ => return None,
    };
    Some(converted(name, &statistic, args, site))
}

fn converted(
    name: &str,
    statistic: &Statistic,
    args: &[Value],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let refusal = |reason: String| refused_function(name, reason);
    if !site.aggregates {
        return Err(refusal(format!(
            "no rule converts {name} where an aggregate cannot appear"
        )));
    }
    let values = arguments(args, site.without_aggregates())?;
    let _rule = site.log.rule(AGGREGATE_RULE);
    let double = |value: &Emitted| {
        let value = as_number(value.clone(), DatabricksType::Double);
        exact_double(&value)
            .then(|| as_type(&value, DatabricksType::Double))
            .ok_or_else(|| {
                refusal(format!(
                    "only {name} of integers, FLOAT, DOUBLE or DECIMAL of at most {DOUBLE_EXACT_DIGITS} digits converts"
                ))
            })
    };
    let sql = match (statistic, values.as_slice()) {
        (Statistic::Moment(order, result), [value]) if matches!(name, "SKEWNESS" | "KURTOSIS") => {
            moments(*order, &double(value)?, None, result)
        }
        // RegrSXX and RegrSYY read only one argument as a number and the other only for NULL, so a text the other holds is never cast.
        (Statistic::Moment(order, result), [y, x]) => {
            let (value, other) = match name {
                "REGR_SXX" => (x, y),
                _ => (y, x),
            };
            moments(*order, &double(value)?, Some(&other.sql), result)
        }
        (Statistic::Covariance(result), [left, right]) => {
            covariance(&double(left)?, &double(right)?, result)
        }
        (Statistic::Correlation(result), [left, right]) => {
            correlation(&double(left)?, &double(right)?, result)
        }
        (Statistic::Regression(result), [y, x]) => regression(&double(y)?, &double(x)?, result),
        _ => {
            return Err(refusal(format!(
                "no rule converts {name} of {} arguments",
                values.len()
            )));
        }
    };
    site.log.divergence(MOMENT_ORDER, &format!("fn:{name}"));
    Ok(typed(sql, DatabricksType::Double))
}

/// Whether Databricks's cast of `value` to DOUBLE is the one DuckDB's gives: an integer, a float, or a DECIMAL exact in a DOUBLE's digits.
fn exact_double(value: &Emitted) -> bool {
    match value.data_type {
        DatabricksType::Decimal { precision, .. } => usize::from(precision) <= DOUBLE_EXACT_DIGITS,
        data_type => {
            data_type.is_integral()
                || matches!(data_type, DatabricksType::Double | DatabricksType::Float)
        }
    }
}

/// The DOUBLE state `width` wide, updated by `step` for each element of `rows` in the order DuckDB collected them, then read by `result`, whose `s[i]` is the state's i-th entry.
fn reduced(rows: &str, width: usize, step: &str, result: &str) -> String {
    let (s, t) = (LAMBDA_TOTAL, LAMBDA_INDEX);
    let zeros = vec!["0"; width].join(", ");
    let result = result.replace("s[", &format!("{t}["));
    format!(
        "list_transform([list_reduce({rows}, lambda {s}, {e}: {step}, CAST([{zeros}] AS DOUBLE[]))], \
         lambda {t}: {result})[1]",
        e = LAMBDA_ELEMENT
    )
}

/// The pairs of `left` and `right` of the rows where both are present, as a list of structs.
fn pairs(left: &str, right: &str) -> String {
    format!(
        "list({{'l': {left}, 'r': {right}}}) FILTER (WHERE {left} IS NOT NULL AND {right} IS NOT NULL)"
    )
}

/// Spark's Covariance update of `(n, xAvg, yAvg, ck)` for each pair, and `result` of the final state.
fn covariance(left: &str, right: &str, result: &str) -> String {
    let (s, e) = (LAMBDA_TOTAL, LAMBDA_ELEMENT);
    let (x, y) = (format!("{e}['l']"), format!("{e}['r']"));
    let n = format!("({s}[1] + 1.0)");
    let dx = format!("({x} - {s}[2])");
    let dy = format!("({y} - {s}[3])");
    let y_avg = format!("({s}[3] + ({dy} / {n}))");
    let step =
        format!("[{n}, ({s}[2] + ({dx} / {n})), {y_avg}, ({s}[4] + ({dx} * ({y} - {y_avg})))]");
    reduced(&pairs(left, right), 4, &step, result)
}

/// Spark's PearsonCorrelation update of `(n, xAvg, yAvg, ck, xMk, yMk)` for each pair, and `result` of the final state.
fn correlation(left: &str, right: &str, result: &str) -> String {
    let (s, e) = (LAMBDA_TOTAL, LAMBDA_ELEMENT);
    let (x, y) = (format!("{e}['l']"), format!("{e}['r']"));
    let n = format!("({s}[1] + 1.0)");
    let dx = format!("({x} - {s}[2])");
    let dy = format!("({y} - {s}[3])");
    let x_avg = format!("({s}[2] + ({dx} / {n}))");
    let y_avg = format!("({s}[3] + ({dy} / {n}))");
    let step = format!(
        "[{n}, {x_avg}, {y_avg}, ({s}[4] + ({dx} * ({y} - {y_avg}))), \
         ({s}[5] + ({dx} * ({x} - {x_avg}))), ({s}[6] + ({dy} * ({y} - {y_avg})))]"
    );
    reduced(&pairs(left, right), 6, &step, result)
}

/// The terms of Spark's CentralMomentAgg update of `(n, avg, m2, m3, m4)` by `x` up to `order`, where `slot(i)` reads the state's i-th of them.
fn moment_step(slot: &dyn Fn(usize) -> String, x: &str, order: usize) -> Vec<String> {
    let n = format!("({} + 1.0)", slot(1));
    let delta = format!("({x} - {})", slot(2));
    let delta_n = format!("({delta} / {n})");
    let m2 = format!("({} + ({delta} * ({delta} - {delta_n})))", slot(3));
    let delta2 = format!("({delta} * {delta})");
    let delta_n2 = format!("({delta_n} * {delta_n})");
    let m3 = format!(
        "(({} - ((3.0 * {delta_n}) * {m2})) + ({delta} * ({delta2} - {delta_n2})))",
        slot(4)
    );
    let m4 = format!(
        "((({} - ((4.0 * {delta_n}) * {m3})) - ((6.0 * {delta_n2}) * {m2})) \
         + ({delta} * (({delta} * {delta2}) - ({delta_n} * {delta_n2}))))",
        slot(5)
    );
    let avg = format!("({} + {delta_n})", slot(2));
    [n, avg, m2, m3, m4].into_iter().take(order + 1).collect()
}

/// Spark's CentralMomentAgg of `value` up to `order`, over the rows where `value`, and `other` when given, are present; `result` of the final state.
fn moments(order: usize, value: &str, other: Option<&str>, result: &str) -> String {
    let (s, e) = (LAMBDA_TOTAL, LAMBDA_ELEMENT);
    let rows = match other {
        Some(other) => {
            format!("list({value}) FILTER (WHERE {value} IS NOT NULL AND {other} IS NOT NULL)")
        }
        None => format!("list({value}) FILTER (WHERE {value} IS NOT NULL)"),
    };
    let slot = |i: usize| format!("{s}[{i}]");
    let step = format!("[{}]", moment_step(&slot, e, order).join(", "));
    reduced(&rows, order + 1, &step, result)
}

/// RegrSlope's and RegrIntercept's state: Spark's Covariance of `(x, y)` in `s[1..4]` and CentralMomentAgg of `x` in `s[5..7]`, both updated for each pair; `result` of the final state.
fn regression(y: &str, x: &str, result: &str) -> String {
    let (s, e) = (LAMBDA_TOTAL, LAMBDA_ELEMENT);
    let (px, py) = (format!("{e}['l']"), format!("{e}['r']"));
    let n = format!("({s}[1] + 1.0)");
    let dx = format!("({px} - {s}[2])");
    let dy = format!("({py} - {s}[3])");
    let y_avg = format!("({s}[3] + ({dy} / {n}))");
    let slot = |i: usize| format!("{s}[{}]", i + 4);
    let x_avg = format!("({s}[2] + ({dx} / {n}))");
    let ck = format!("({s}[4] + ({dx} * ({py} - {y_avg})))");
    let mut step = vec![n, x_avg, y_avg, ck];
    step.extend(moment_step(&slot, &px, 2));
    reduced(&pairs(x, y), 7, &format!("[{}]", step.join(", ")), result)
}

/// REGR_AVGX or REGR_AVGY: Databricks's AVG of `x` or `y` over the rows where both are present.
fn paired_mean(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let refusal = |reason: String| refused_function(name, reason);
    if !site.aggregates {
        return Err(refusal(format!(
            "no rule converts {name} where an aggregate cannot appear"
        )));
    }
    let values = arguments(args, site.without_aggregates())?;
    let [y, x] = values.as_slice() else {
        return Err(refusal(format!("only {name} of two arguments converts")));
    };
    let _rule = site.log.rule(AGGREGATE_RULE);
    let averaged = as_number(
        match name {
            "REGR_AVGX" => x.clone(),
            _ => y.clone(),
        },
        DatabricksType::Double,
    );
    let masked = Emitted {
        sql: format!(
            "(CASE WHEN {} IS NOT NULL AND {} IS NOT NULL THEN {} END)",
            y.sql, x.sql, averaged.sql
        ),
        literal: None,
        ..averaged
    };
    mean(name, &masked, false, site).ok_or_else(|| {
        refusal(format!(
            "no rule converts {name} of {}",
            masked.data_type.name()
        ))
    })
}

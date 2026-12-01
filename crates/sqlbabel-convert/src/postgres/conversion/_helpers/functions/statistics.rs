//! PostgreSQL's float statistics aggregates: the running sums its float8_accum and float8_regr_accum keep, and its final formulas, where every order of rows gives one value.
//!
//! PostgreSQL adds each row to N, Sx and Sxx (and Sy, Syy, Sxy for two arguments) in the order it reads
//! the rows, rounding at every step. Every step is exact, so every order agrees, when each finite value
//! is whole and below `EXACT_WHOLE_BOUND` and there are at most two rows or every finite value is the
//! same; a value that is not finite makes the sums of squares NaN in every order. Otherwise the
//! converted SQL raises `float_sum_order`, as the float sum and average do.

use sqlbabel_blocks::floats::constants::FLOAT_SUM_ORDER;
use sqlbabel_blocks::raises::main::raised::raised;

use crate::postgres::conversion::constants::EXACT_WHOLE_BOUND;

/// Writes `function(value)` over the call's rows, with its FILTER and OVER.
type Aggregate<'a> = &'a dyn Fn(&str, &str) -> String;

/// One argument's reads over the group: whether its sums are exact in every order, whether it is all finite, whether its finite values are all one, and its sum of squared deviations as PostgreSQL keeps it.
struct Column {
    exact: String,
    finite: String,
    equal: String,
    sum: String,
    squares: String,
}

fn column(value: &str, count: &str, aggregate: Aggregate<'_>) -> Column {
    let finite = aggregate("bool_and", &format!("isfinite({value})"));
    let (low, high) = (aggregate("min", value), aggregate("max", value));
    let spread = format!("({high} - {low})");
    Column {
        exact: aggregate(
            "bool_and",
            &format!(
                "NOT isfinite({value}) OR ({value} = trunc({value}) AND abs({value}) < {EXACT_WHOLE_BOUND})"
            ),
        ),
        squares: format!(
            "CASE WHEN NOT {finite} THEN CAST('NaN' AS DOUBLE) \
             WHEN {count} = 2 THEN {spread} * {spread} / 2 ELSE 0 END"
        ),
        equal: format!("{low} = {high}"),
        sum: aggregate("sum", value),
        finite,
    }
}

/// `result` where the group's sums are exact in every order, else the `float_sum_order` raise.
fn ordered(order_free: &str, result: &str) -> String {
    let raise = raised(&format!(
        "{FLOAT_SUM_ORDER}: a FLOAT statistic whose value depends on the order of rows"
    ));
    format!("CASE WHEN NOT ({order_free}) THEN CAST({raise} AS DOUBLE) {result} END")
}

/// var_pop, var_samp, variance, stddev_pop, stddev_samp or stddev of the doubles `value`, as PostgreSQL 18's float8_accum and its final functions compute them.
pub(crate) fn single(name: &str, value: &str, aggregate: Aggregate<'_>) -> Option<String> {
    let count = aggregate("count", value);
    let x = column(value, &count, aggregate);
    let squares = &x.squares;
    let result = match name {
        "var_pop" => format!("WHEN {count} > 0 THEN {squares} / {count}"),
        "var_samp" | "variance" => format!("WHEN {count} > 1 THEN {squares} / ({count} - 1)"),
        "stddev_pop" => format!("WHEN {count} > 0 THEN sqrt({squares} / {count})"),
        "stddev_samp" | "stddev" => {
            format!("WHEN {count} > 1 THEN sqrt({squares} / ({count} - 1))")
        }
        _ => return None,
    };
    let order_free = format!(
        "{} AND ({count} <= 2 OR NOT {} OR {})",
        x.exact, x.finite, x.equal
    );
    Some(ordered(&order_free, &result))
}

/// corr, covar_pop, covar_samp or a regr_ statistic of the doubles `y` and `x`, over the rows where both are present, as PostgreSQL 18's float8_regr_accum and its final functions compute them.
pub(crate) fn paired(name: &str, y: &str, x: &str, aggregate: Aggregate<'_>) -> Option<String> {
    let pair =
        |value: &str| format!("CASE WHEN {y} IS NOT NULL AND {x} IS NOT NULL THEN {value} END");
    let (py, px) = (pair(y), pair(x));
    let count = aggregate("count", &px);
    let (cy, cx) = (
        column(&py, &count, aggregate),
        column(&px, &count, aggregate),
    );
    let products = format!(
        "CASE WHEN NOT ({} AND {}) THEN CAST('NaN' AS DOUBLE) \
         WHEN {count} = 2 THEN {} - {} * {} / 2 ELSE 0 END",
        cx.finite,
        cy.finite,
        aggregate("sum", &format!("{px} * {py}")),
        cx.sum,
        cy.sum
    );
    let (sxx, syy, sxy) = (&cx.squares, &cy.squares, &products);
    let result = match name {
        "regr_sxx" => format!("WHEN {count} > 0 THEN {sxx}"),
        "regr_syy" => format!("WHEN {count} > 0 THEN {syy}"),
        "regr_sxy" => format!("WHEN {count} > 0 THEN {sxy}"),
        "covar_pop" => format!("WHEN {count} > 0 THEN {sxy} / {count}"),
        "covar_samp" => format!("WHEN {count} > 1 THEN {sxy} / ({count} - 1)"),
        "corr" => format!(
            "WHEN {count} > 0 AND {sxx} <> 0 AND {syy} <> 0 THEN {sxy} / sqrt({sxx} * {syy})"
        ),
        "regr_slope" => format!("WHEN {count} > 0 AND {sxx} <> 0 THEN {sxy} / {sxx}"),
        "regr_intercept" => format!(
            "WHEN {count} > 0 AND {sxx} <> 0 THEN ({} - {} * {sxy} / {sxx}) / {count}",
            cy.sum, cx.sum
        ),
        "regr_r2" => format!(
            "WHEN {count} > 0 AND {sxx} <> 0 \
             THEN CASE WHEN {syy} = 0 THEN 1 ELSE ({sxy} * {sxy}) / ({sxx} * {syy}) END"
        ),
        _ => return None,
    };
    let order_free = format!(
        "{} AND {} AND ({count} <= 2 OR ((NOT {} OR {}) AND (NOT {} OR {})))",
        cx.exact, cy.exact, cx.finite, cx.equal, cy.finite, cy.equal
    );
    Some(ordered(&order_free, &result))
}

//! How Databricks lowers the aggregate steps over FLOAT pairs: every sum exact in each order of addition, or the step's raise. `{over}` stands for the window after each aggregate, `{guard.0}` for the raise.

use sqlbabel_blocks::floats::constants::{DOMINANCE_MARGIN, EXACT_SUM_SCALES, EXACT_SUM_UNITS};

/// The window placeholder each aggregate of a lowering ends with.
const OVER: &str = "{over}";

/// The smallest normal double; at or below it the next double toward zero is one subnormal step away.
const SMALLEST_NORMAL: &str = "2.2250738585072014E-308D";

/// The subnormal step, 2^-1074.
const SUBNORMAL_STEP: &str = "4.9E-324D";

/// Databricks's lowering of `snowflake.covar_pop` (`population`) or `snowflake.covar_samp`: (Σxy − Σx·Σy / n) / d over complete pairs.
pub(super) fn covariance(population: bool) -> String {
    let kept =
        |sql: &str| format!("CASE WHEN {{y}} IS NOT NULL AND {{x}} IS NOT NULL THEN {sql} END");
    let count = format!("count({}){OVER}", kept("1"));
    let values = format!("CAST({count} AS DOUBLE)");
    let (fewest, divisor) = match population {
        true => (1, values.clone()),
        false => (2, format!("({values} - 1D)")),
    };
    format!(
        "CASE WHEN {count} < {fewest} THEN CAST(NULL AS DOUBLE) ELSE ({} - {} * {} / {values}) / {divisor} END",
        exact_sum(&kept("({y}) * ({x})")),
        exact_sum(&kept("{x}")),
        exact_sum(&kept("{y}")),
    )
}

/// The sum of the DOUBLE `value` over the window, NULL for no value and NaN for a NaN, when every order of addition gives it exactly; otherwise the step's raise.
fn exact_sum(value: &str) -> String {
    let exact: Vec<String> = EXACT_SUM_SCALES
        .iter()
        .map(|scale| {
            let unit = 1_u64 << scale;
            format!(
                "(bool_and(({value}) * {unit}D % 1D = 0D){OVER} AND sum(abs({value})){OVER} <= {}D)",
                EXACT_SUM_UNITS / unit
            )
        })
        .collect();
    format!(
        "CASE WHEN count({value}){OVER} = 0 THEN CAST(NULL AS DOUBLE) \
         WHEN bool_or(isnan({value})){OVER} THEN CAST('NaN' AS DOUBLE) \
         WHEN {} OR {} THEN sum({value}){OVER} + 0D \
         ELSE CAST(RAISE_ERROR({{guard.0}}) AS DOUBLE) END",
        exact.join(" OR "),
        stable(value)
    )
}

/// Whether every order of adding the window's values gives one result: two values or fewer; three whose three first pairs agree; four multiples of 512 bounded by 2^60; or one value whose half gap to the next double toward zero exceeds all the others together.
fn stable(value: &str) -> String {
    let top = format!("slice(sort_array(collect_list(abs({value})){OVER}, false), 1, 2)");
    let triple = format!("slice(sort_array(collect_list({value}){OVER}, false), 1, 3)");
    let aligned = format!("bool_and(({value}) % 512D = 0D){OVER}");
    let a1 = "try_element_at(s.a, 1)";
    let a2 = "try_element_at(s.a, 2)";
    let v = |k: u8| format!("try_element_at(s.v, {k})");
    let (v1, v2, v3) = (v(1), v(2), v(3));
    format!(
        "transform(array(named_struct('n', count({value}){OVER}, 'a', {top}, 'v', {triple}, 'g', {aligned})), \
         s -> s.n <= 2 \
         OR (s.n = 3 AND {v1} + {v2} + {v3} = {v1} + {v3} + {v2} AND {v1} + {v2} + {v3} = {v2} + {v3} + {v1}) \
         OR (s.n <= 4 AND s.g AND {a1} <= 1152921504606846976D) \
         OR CASE WHEN NOT ({a1} < double('infinity') AND {a1} > {a2}) THEN FALSE \
         ELSE (s.n - 1) * {a2} * {DOMINANCE_MARGIN}D < {} / 2D END)[0]",
        gap(a1)
    )
}

/// The gap between the positive finite double `a` and the next double toward zero.
fn gap(a: &str) -> String {
    format!(
        "CASE WHEN {a} <= {SMALLEST_NORMAL} THEN {SUBNORMAL_STEP} ELSE \
         transform(array(FLOOR(LOG2({a}))), e0 -> \
         transform(array(e0 - CASE WHEN POW(2D, e0) > {a} THEN 1 ELSE 0 END + CASE WHEN POW(2D, e0 + 1) <= {a} THEN 1 ELSE 0 END), \
         e -> POW(2D, e - 52) * CASE WHEN {a} = POW(2D, e) THEN 0.5D ELSE 1D END)[0])[0] END"
    )
}

//! How BigQuery lowers the aggregate step over FLOAT values: the sum when every order of addition gives it exactly, or the step's raise. `{value}` stands for the summed value, `{over}` for the window after each aggregate and `{guard.0}` for the raise.

use sqlbabel_blocks::floats::constants::{DOMINANCE_MARGIN, EXACT_SUM_SCALES, EXACT_SUM_UNITS};

/// The window placeholder each aggregate of a lowering ends with.
const OVER: &str = "{over}";

/// The summed value's placeholder.
const VALUE: &str = "{value}";

/// The smallest normal double; at or below it the next double toward zero is one subnormal step away.
const SMALLEST_NORMAL: &str = "2.2250738585072014e-308";

/// The subnormal step, 2^-1074.
const SUBNORMAL_STEP: &str = "4.9406564584124654e-324";

/// BigQuery's lowering of `snowflake.float_sum`: NULL for no value, NaN for a NaN, else the sum when every order of addition gives it exactly; otherwise the step's raise.
pub(super) fn float_sum() -> String {
    let exact: Vec<String> = EXACT_SUM_SCALES
        .iter()
        .map(|scale| {
            let unit = 1_u64 << scale;
            format!(
                "(LOGICAL_AND({VALUE} * {unit} = TRUNC({VALUE} * {unit})){OVER} AND SUM(ABS({VALUE})){OVER} <= {})",
                EXACT_SUM_UNITS / unit
            )
        })
        .collect();
    format!(
        "CASE WHEN COUNT({VALUE}){OVER} = 0 THEN CAST(NULL AS FLOAT64) \
         WHEN LOGICAL_OR(IS_NAN({VALUE})){OVER} THEN CAST('NaN' AS FLOAT64) \
         WHEN {} OR {} THEN SUM({VALUE}){OVER} + 0 \
         ELSE ERROR({{guard.0}}) END",
        exact.join(" OR "),
        stable()
    )
}

/// Whether every order of adding the values gives one result: two values or fewer; three whose three orders agree, NaN agreeing with NaN as in DuckDB; four multiples of 512 bounded by 2^60; or one value whose half gap to the next double toward zero exceeds all the others together. The values are sorted in a subquery, since BigQuery orders no aggregate over a window.
fn stable() -> String {
    let (a1, a2) = ("a[SAFE_OFFSET(0)]", "a[SAFE_OFFSET(1)]");
    let v = |k: u8| format!("t[SAFE_OFFSET({k})]");
    let (v1, v2, v3) = (v(0), v(1), v(2));
    let first = format!("(({v1} + {v2}) + {v3})");
    let same =
        |other: String| format!("({first} = {other} OR (IS_NAN({first}) AND IS_NAN({other})))");
    format!(
        "(SELECT n <= 2 \
         OR (n = 3 AND {} AND {}) \
         OR (n <= 4 AND g AND {a1} <= 1152921504606846976) \
         OR CASE WHEN NOT ({a1} < CAST('inf' AS FLOAT64) AND {a1} > {a2}) THEN FALSE \
         ELSE (n - 1) * {a2} * {DOMINANCE_MARGIN} < {} / 2 END \
         FROM (SELECT COUNT(x) AS n, ARRAY_AGG(ABS(x) ORDER BY ABS(x) DESC LIMIT 2) AS a, \
         ARRAY_AGG(x ORDER BY x DESC LIMIT 3) AS t, \
         LOGICAL_AND(NOT IS_INF(x) AND x = 512 * TRUNC(x / 512)) AS g \
         FROM UNNEST(ARRAY_AGG({VALUE} IGNORE NULLS){OVER}) AS x))",
        same(format!("(({v1} + {v3}) + {v2})")),
        same(format!("(({v2} + {v3}) + {v1})")),
        gap(a1)
    )
}

/// The gap between the positive finite double `a` and the next double toward zero; `SAFE.POW` keeps 2^1024 from raising.
fn gap(a: &str) -> String {
    format!(
        "IF({a} <= {SMALLEST_NORMAL}, {SUBNORMAL_STEP}, \
         (SELECT POW(2, e - 52) * IF({a} = POW(2, e), 0.5, 1) \
         FROM (SELECT e0 - IF(SAFE.POW(2, e0) > {a}, 1, 0) + IF(SAFE.POW(2, e0 + 1) <= {a}, 1, 0) AS e \
         FROM (SELECT FLOOR(LOG({a}, 2)) AS e0))))"
    )
}

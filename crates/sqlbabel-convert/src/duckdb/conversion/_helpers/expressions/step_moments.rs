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
                "(LOGICAL_AND(y * {unit} = TRUNC(y * {unit})) AND SUM(ABS(y)) <= {})",
                EXACT_SUM_UNITS / unit
            )
        })
        .collect();
    format!(
        "WITH(vals AS ARRAY_AGG(STRUCT({VALUE} AS x)){OVER}, \
         (SELECT CASE WHEN n = 0 THEN CAST(NULL AS FLOAT64) \
         WHEN has_nan THEN CAST('NaN' AS FLOAT64) \
         WHEN bounded AND (aligned OR (n <= 4 AND g)) THEN total + 0 \
         WHEN n = 1 THEN a[OFFSET(0)] + 0 \
         WHEN n = 2 THEN {} + 0 \
         WHEN n = 3 AND {} THEN {} + 0 \
         WHEN {} THEN a[OFFSET(0)] \
         ELSE ERROR({{guard.0}}) END \
         FROM (SELECT COUNT(x) AS n, LOGICAL_OR(IS_NAN(x)) AS has_nan, \
         ARRAY_AGG(x ORDER BY ABS(x) DESC LIMIT 3) AS a, COUNT(x) = COUNT(y) AS bounded, \
         LOGICAL_AND(y = 512 * TRUNC(y / 512)) AS g, {} AS aligned, SUM(y) AS total \
         FROM (SELECT x, IF(ABS(x) <= 1152921504606846976, x, NULL) AS y \
         FROM UNNEST(vals) WHERE x IS NOT NULL))))",
        add("a[OFFSET(0)]", "a[OFFSET(1)]"),
        stable(),
        triple(0, 1, 2),
        dominant(),
        exact.join(" OR ")
    )
}

/// Covariance products and subtraction overflow to signed infinity in DuckDB.
pub(super) fn float_arithmetic(left: &str, op: char, right: &str) -> String {
    let operation = match op {
        '*' => "COALESCE(SAFE_MULTIPLY(p.a, p.b), IEEE_DIVIDE(SIGN(p.a) * SIGN(p.b), 0.0))",
        _ => "IF(p.b IS NULL, NULL, COALESCE(SAFE_SUBTRACT(p.a, p.b), IEEE_DIVIDE(p.a, 0.0)))",
    };
    format!("WITH(p AS STRUCT({left} AS a, {right} AS b), {operation})")
}

/// A finite overflow gives a signed infinity in DuckDB, whereas BigQuery raises.
fn add(left: &str, right: &str) -> String {
    format!("COALESCE(SAFE_ADD({left}, {right}), IEEE_DIVIDE({left}, 0.0))")
}

/// One of the three possible first pairs in a three-value sum.
fn triple(i: u8, j: u8, k: u8) -> String {
    let v = |index| format!("a[SAFE_OFFSET({index})]");
    add(&add(&v(i), &v(j)), &v(k))
}

/// All three orders agree, including NaN agreeing with NaN as in DuckDB.
fn stable() -> String {
    let first = triple(0, 1, 2);
    let same =
        |other: String| format!("({first} = {other} OR (IS_NAN({first}) AND IS_NAN({other})))");
    format!("{} AND {}", same(triple(0, 2, 1)), same(triple(1, 2, 0)))
}

/// The smaller values together cannot move the largest value by half a gap.
fn dominant() -> String {
    let (a1, a2) = ("ABS(a[SAFE_OFFSET(0)])", "ABS(a[SAFE_OFFSET(1)])");
    format!(
        "CASE WHEN NOT ({a1} < CAST('inf' AS FLOAT64) AND {a1} > {a2}) THEN FALSE \
         ELSE SAFE_MULTIPLY(SAFE_MULTIPLY(n - 1, {a2}), {DOMINANCE_MARGIN}) < {} / 2 END",
        gap(a1)
    )
}

/// The gap between the positive finite double `a` and the next double toward zero. LOG rounds up to 1024 at the largest double; no finite exponent exceeds 1023.
fn gap(a: &str) -> String {
    format!(
        "IF({a} <= {SMALLEST_NORMAL}, {SUBNORMAL_STEP}, \
         (SELECT POW(2, e - 52) * IF({a} = POW(2, e), 0.5, 1) \
         FROM (SELECT e0 - IF(SAFE.POW(2, e0) > {a}, 1, 0) + IF(SAFE.POW(2, e0 + 1) <= {a}, 1, 0) AS e \
         FROM (SELECT LEAST(1023, FLOOR(SAFE.LOG({a}, 2))) AS e0))))"
    )
}

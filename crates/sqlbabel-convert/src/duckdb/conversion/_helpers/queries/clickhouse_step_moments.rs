//! How ClickHouse lowers the aggregate step over FLOAT values: the sum when every order of addition gives it exactly, or the step's raise. `{value}` stands for the summed value, `{over}` for the window after each aggregate and `{guard.0}` for the raise.

use sqlbabel_blocks::floats::constants::{DOMINANCE_MARGIN, EXACT_SUM_SCALES, EXACT_SUM_UNITS};

/// The window placeholder each aggregate of a lowering ends with.
const OVER: &str = "{over}";

/// The summed value's placeholder.
const VALUE: &str = "{value}";

/// The smallest normal double; at or below it the next double toward zero is one subnormal step away.
const SMALLEST_NORMAL: &str = "2.2250738585072014e-308";

/// The subnormal step, 2^-1074.
const SUBNORMAL_STEP: &str = "4.9406564584124654e-324";

/// ClickHouse's lowering of `snowflake.float_sum`: NULL for no value, NaN for a NaN, else the sum when every order of addition gives it exactly; otherwise the step's raise.
pub(super) fn float_sum() -> String {
    let exact: Vec<String> = EXACT_SUM_SCALES
        .iter()
        .map(|scale| {
            let unit = 1_u64 << scale;
            format!(
                "(min(({VALUE}) * {unit} = trunc(({VALUE}) * {unit})){OVER} = 1 AND sum(abs({VALUE})){OVER} <= {})",
                EXACT_SUM_UNITS / unit
            )
        })
        .collect();
    format!(
        "multiIf(count({VALUE}){OVER} = 0, CAST(NULL AS Nullable(Float64)), \
         max(isNaN({VALUE})){OVER} = 1, CAST(nan AS Nullable(Float64)), \
         {} OR {}, CAST(sum({VALUE}){OVER} + 0 AS Nullable(Float64)), \
         CAST(throwIf(1, {{guard.0}}) AS Nullable(Float64)))",
        exact.join(" OR "),
        stable()
    )
}

/// Whether every order of adding the values gives one result: two values or fewer; three whose three orders agree, NaN agreeing with NaN as in DuckDB; four multiples of 512 bounded by 2^60; or one value whose half gap to the next double toward zero exceeds all the others together.
fn stable() -> String {
    let n = format!("count({VALUE}){OVER}");
    let top = |k: u8| format!("arrayReverseSort(groupArray(abs({VALUE})){OVER})[{k}]");
    let v = |k: u8| format!("arrayReverseSort(groupArray({VALUE}){OVER})[{k}]");
    let (a1, a2) = (top(1), top(2));
    let (v1, v2, v3) = (v(1), v(2), v(3));
    let aligned =
        format!("min(isFinite({VALUE}) AND ({VALUE}) = 512 * trunc(({VALUE}) / 512)){OVER} = 1");
    let first = format!("{v1} + {v2} + {v3}");
    let same =
        |other: String| format!("({first} = {other} OR (isNaN({first}) AND isNaN({other})))");
    format!(
        "({n} <= 2 \
         OR ({n} = 3 AND {} AND {}) \
         OR ({n} <= 4 AND {aligned} AND {a1} <= 1152921504606846976) \
         OR ({n} >= 2 AND isFinite({a1}) AND {a1} > {a2} \
         AND ({n} - 1) * {a2} * {DOMINANCE_MARGIN} < {} / 2))",
        same(format!("{v1} + {v3} + {v2}")),
        same(format!("{v2} + {v3} + {v1}")),
        gap(&a1)
    )
}

/// The gap between the positive finite double `a` and the next double toward zero.
fn gap(a: &str) -> String {
    format!(
        "if({a} <= {SMALLEST_NORMAL}, {SUBNORMAL_STEP}, \
         arrayMap(e0 -> arrayMap(e -> pow(2, e - 52) * if({a} = pow(2, e), 0.5, 1), \
         [e0 - if(pow(2, e0) > {a}, 1, 0) + if(pow(2, e0 + 1) <= {a}, 1, 0)])[1], [floor(log2({a}))])[1])"
    )
}

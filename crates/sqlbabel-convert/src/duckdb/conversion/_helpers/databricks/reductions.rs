//! Ordered reductions over DuckDB lists and fixed arrays in Databricks SQL.

use crate::duckdb::conversion::constants::DOUBLE_ZERO;
use crate::duckdb::conversion::models::DuckdbType;

/// Strict reads of compacted pairs reject both NULL elements and ZIP_WITH padding.
pub(super) fn vector(name: &str, left: &str, right: &str, ty: DuckdbType) -> Option<String> {
    let op = match name.split_once('_')? {
        ("list", op) => op,
        ("array", op) if matches!(ty, DuckdbType::Array { .. }) => op,
        _ => return None,
    };
    let pairs = format!("ZIP_WITH({left}, {right}, (x, y) -> ARRAY_COMPACT(ARRAY(x, y)))");
    let fold = |term: &str| format!("AGGREGATE({pairs}, 0D, (s, p) -> s + {term})");
    let dot = || fold("p[0] * p[1]");
    Some(match op {
        "inner_product" | "dot_product" => dot(),
        "negative_inner_product" => format!("(-{})", dot()),
        "distance" => format!("SQRT({})", fold("(p[0] - p[1]) * (p[0] - p[1])")),
        "cosine_distance" | "cosine_similarity" => {
            let ratio = "s.xy / SQRT(s.xx * s.yy)";
            let similarity =
                format!("IF(ISNAN({ratio}), {ratio}, GREATEST(-1D, LEAST(1D, {ratio})))");
            let result = if matches!(op, "cosine_distance") {
                format!("1D - {similarity}")
            } else {
                similarity
            };
            format!(
                "IF(ARRAY_SIZE({left}) = 0 AND ARRAY_SIZE({right}) = 0, NULL, AGGREGATE({pairs}, NAMED_STRUCT('xy', 0D, 'xx', 0D, 'yy', 0D), (s, p) -> NAMED_STRUCT('xy', s.xy + p[0] * p[1], 'xx', s.xx + p[0] * p[0], 'yy', s.yy + p[1] * p[1]), s -> IF(s.xx * s.yy = 0D, CAST('NaN' AS DOUBLE), {result})))"
            )
        }
        _ => return None,
    })
}

/// Check that splitting the slope reproduces DuckDB's fused final subtraction for every possible group.
pub(super) fn exact_intercept(pairs: &[(f64, f64)], grouped: bool) -> bool {
    const MAX_GROUP_BITS: usize = 8;
    if pairs.len() > MAX_GROUP_BITS || !pairs.windows(2).any(|w| w[0].0 != w[1].0) {
        return false;
    }
    let all = (1 << pairs.len()) - 1;
    for mask in (if grouped { 1 } else { all })..=all {
        let (mut x, mut y, mut xx, mut xy, mut n) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let (mut sx, mut sy) = (0.0, 0.0);
        for (i, &(a, b)) in pairs.iter().enumerate() {
            if mask & (1 << i) == 0 {
                continue;
            }
            xx += (a - x) * (a - x) * n / (n + 1.0);
            xy += (a - x) * (b - y) * n / (n + 1.0);
            x = (a + x * n) / (n + 1.0);
            y = (b + y * n) / (n + 1.0);
            sx += a;
            sy += b;
            n += 1.0;
        }
        if xx == DOUBLE_ZERO {
            continue;
        }
        let slope = (xy / n) / (xx / n);
        let high = f64::from(slope as f32);
        let split = (y - high * x) - (slope - high) * x;
        if !split.is_finite() || split.to_bits() != (-slope).mul_add(sx / n, sy / n).to_bits() {
            return false;
        }
    }
    true
}

/// Each UNION ALL branch supplies one partial state. Combining means rounds differently from updating a single vector.
pub(super) fn bivariate(name: &str, values: &str) -> String {
    if matches!(name, "WEIGHTED_AVG" | "WAVG") {
        return format!(
            "AGGREGATE({values}, NAMED_STRUCT('w', 0D, 'v', 0D), (s, p) -> NAMED_STRUCT('w', s.w + p.x, 'v', s.v + p.x * p.y), s -> IF(ARRAY_SIZE({values}) = 0, NULL, IF(s.w = 0D, IF(s.v = 0D, CAST('NaN' AS DOUBLE), SIGN(s.v) * CAST('Infinity' AS DOUBLE)), s.v / s.w)))"
        );
    }
    let mx = "(p.x + s.x * s.n) / (s.n + 1)";
    let my = "(p.y + s.y * s.n) / (s.n + 1)";
    let corr = "COALESCE(TRY_DIVIDE(s.xy / s.n, SQRT(s.xx / s.n) * SQRT(s.yy / s.n)), CAST('NaN' AS DOUBLE))";
    let finish = match name {
        "COVAR_POP" => "s.xy / s.n".to_owned(),
        "COVAR_SAMP" => "TRY_DIVIDE(s.xy, s.n - 1)".to_owned(),
        "REGR_SXY" => "s.n * (s.xy / s.n)".to_owned(),
        "REGR_INTERCEPT" => {
            let high = "CAST(CAST(m AS FLOAT) AS DOUBLE)";
            format!(
                "GET(TRANSFORM(ARRAY(TRY_DIVIDE(s.xy / s.n, s.xx / s.n)), m -> (s.y - {high} * s.x) - (m - {high}) * s.x), 0)"
            )
        }
        "REGR_SLOPE" => {
            "COALESCE(TRY_DIVIDE(s.xy / s.n, s.xx / s.n), CAST('NaN' AS DOUBLE))".to_owned()
        }
        "REGR_R2" => format!("IF(s.xx = 0D, NULL, IF(s.yy = 0D, 1D, POWER({corr}, 2)))"),
        _ => corr.to_owned(),
    };
    format!(
        "AGGREGATE({values}, NAMED_STRUCT('n', 0, 'x', 0D, 'y', 0D, 'xx', 0D, 'yy', 0D, 'xy', 0D), (s, p) -> NAMED_STRUCT('n', s.n + 1, 'x', {mx}, 'y', {my}, 'xx', s.xx + (p.x - s.x) * (p.x - s.x) * s.n / (s.n + 1), 'yy', s.yy + (p.y - s.y) * (p.y - s.y) * s.n / (s.n + 1), 'xy', s.xy + (p.x - s.x) * (p.y - s.y) * s.n / (s.n + 1)), s -> IF(s.n = 0, NULL, {finish}))"
    )
}

/// Central moments share the old mean and the previous row's lower moments.
pub(super) fn moments(name: &str, values: &str) -> String {
    let n = "(s.n + 1D)";
    let step = format!("((x - s.m) / {n})");
    let square = format!("({step} * {step})");
    let term = format!("((x - s.m) * {step} * s.n)");
    let ratio = "(s.n * (s.m4 / s.m2) / s.m2)";
    let (min, finish) = match name {
        "SKEWNESS" | "list_skewness" => (
            3,
            "SQRT(s.n * (s.n - 1)) / (s.n - 2) * (SQRT(s.n) * (s.m3 / s.m2) / SQRT(s.m2))"
                .to_owned(),
        ),
        "KURTOSIS" | "list_kurtosis" => (
            4,
            format!(
                "(s.n - 1) * ((s.n + 1) * ({ratio} - 2D) + (5D - s.n)) / ((s.n - 2) * (s.n - 3))"
            ),
        ),
        _ => (2, format!("{ratio} - 3")),
    };
    format!(
        "AGGREGATE({values}, NAMED_STRUCT('n', 0D, 'm', 0D, 'm2', 0D, 'm3', 0D, 'm4', 0D), (s, x) -> NAMED_STRUCT('n', {n}, 'm', s.m + {step}, 'm2', s.m2 + {term}, 'm3', s.m3 + ({term} * {step} * ({n} - 2) - 3 * {step} * s.m2), 'm4', s.m4 + ({term} * {square} * ({n} * {n} - 3 * {n} + 3) + 6 * {square} * s.m2 - 4 * {step} * s.m3)), s -> IF(s.n < {min} OR s.m2 <= 0D, NULL, {finish}))"
    )
}

fn median(values: &str) -> String {
    format!(
        "GET(TRANSFORM(ARRAY(ARRAY_SORT({values})), v -> IF(ARRAY_SIZE(v) % 2 = 1, GET(v, ARRAY_SIZE(v) DIV 2), GET(v, ARRAY_SIZE(v) DIV 2 - 1) / 2D + GET(v, ARRAY_SIZE(v) DIV 2) / 2D)), 0)"
    )
}

/// Welford's update keeps the same order of operations as DuckDB's variance aggregate.
fn variance(name: &str, values: &str) -> String {
    let denominator = if name.ends_with("_samp") {
        "s.n - 1"
    } else {
        "s.n"
    };
    let variance = format!("TRY_DIVIDE(s.m2, {denominator})");
    let finish = match name {
        "list_sem" => format!("TRY_DIVIDE(SQRT({variance}), SQRT(s.n))"),
        "list_stddev_pop" | "list_stddev_samp" => format!("SQRT({variance})"),
        _ => variance,
    };
    let mean = "s.m + (x - s.m) / (s.n + 1)";
    format!(
        "AGGREGATE({values}, NAMED_STRUCT('n', 0, 'm', 0D, 'm2', 0D), (s, x) -> NAMED_STRUCT('n', s.n + 1, 'm', {mean}, 'm2', s.m2 + (x - s.m) * (x - ({mean}))), s -> IF(s.n = 0, NULL, {finish}))"
    )
}

pub(super) fn statistic(name: &str, values: &str, element: DuckdbType) -> Option<String> {
    let count = format!("ARRAY_SIZE({values})");
    Some(match name {
        "list_product" => {
            format!("IF({count} = 0, NULL, AGGREGATE({values}, 1D, (a, x) -> a * x))")
        }
        "list_avg" | "list_sum" if element == DuckdbType::Double => {
            let sum = format!("AGGREGATE({values}, 0D, (a, x) -> a + x)");
            if matches!(name, "list_sum") {
                format!("IF({count} = 0, NULL, {sum})")
            } else {
                format!("TRY_DIVIDE({sum}, {count})")
            }
        }
        "list_avg" => format!("TRY_DIVIDE(AGGREGATE({values}, 0L, (a, x) -> a + x), {count})"),
        "list_skewness" | "list_kurtosis" | "list_kurtosis_pop" => {
            let sql = moments(name, values);
            format!(
                "IF(EXISTS({values}, x -> ABS(CAST(x AS DOUBLE)) > 1E60), RAISE_ERROR('Moment input out of range'), {sql})"
            )
        }
        "list_median" => median(values),
        "list_mad" => median(&format!(
            "TRANSFORM({values}, x -> ABS(x - {}))",
            median(values)
        )),
        "list_stddev_pop" | "list_stddev_samp" | "list_var_pop" | "list_var_samp" | "list_sem" => {
            variance(name, values)
        }
        _ => return None,
    })
}

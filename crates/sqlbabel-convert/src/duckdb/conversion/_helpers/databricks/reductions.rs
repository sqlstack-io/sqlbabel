//! Ordered reductions over DuckDB lists and fixed arrays in Databricks SQL.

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

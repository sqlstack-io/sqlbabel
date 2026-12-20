//! Interpolation over uncompressed percentile observations.

use crate::aggregates::constants::MEDIAN_THOUSANDTHS;
use crate::raises::main::raised::raised;

/// Preserve exact quarter steps and bound the number of observations before interpolation.
pub fn guarded_percentile(value: &str, over: &str, fraction: u32) -> String {
    let overflow = raised("Percentile exceeds six uncompressed observations");
    let inexact = raised("Percentile requires exactly representable quarter steps within 2^50");
    let quantile = if fraction == MEDIAN_THOUSANDTHS {
        "list_median(xs)".to_owned()
    } else {
        format!(
            "list_transform([list_sort(xs)], lambda sorted: \
             list_transform([(len(sorted) - 1) * {fraction}], lambda pos: \
             sorted[1 + pos // 1000] + (sorted[1 + (pos + 999) // 1000] - sorted[1 + pos // 1000]) \
             * (pos % 1000) / 1000.0)[1])[1]"
        )
    };
    format!(
        "list_transform([list_filter(list(CAST({} AS DOUBLE)){over}, lambda x: x IS NOT NULL)], \
         lambda xs: CASE WHEN len(xs) > 6 THEN {overflow} \
         WHEN list_bool_or(list_transform(xs, lambda x: abs(x) > 1125899906842624 OR x * 4 <> trunc(x * 4))) THEN {inexact} \
         ELSE {quantile} END)[1]",
        value
    )
}

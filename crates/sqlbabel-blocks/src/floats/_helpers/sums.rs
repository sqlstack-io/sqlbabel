//! The two ways of summing FLOATs whose order of addition cannot change the result.

use crate::blocks::constants::INLINE_ARGUMENT_LIMIT;
use crate::floats::constants::{
    DOMINANCE_MARGIN, EXACT_SUM_SCALES, EXACT_SUM_UNITS, FLOAT_SUM_ORDER,
};
use crate::raises::main::raised::raised;

pub(crate) fn guarded_sum(value: &str, distinct: &str, over: &str, operation: &str) -> String {
    let raise = raised(&format!(
        "{FLOAT_SUM_ORDER}: {operation} whose value depends on the order of addition"
    ));
    match value.len() > INLINE_ARGUMENT_LIMIT {
        true => listed_sum(value, !distinct.is_empty(), over, &raise),
        false => aggregated_sum(value, distinct, over, &raise),
    }
}

/// The sum from aggregates over `value`, which each repeats.
pub(crate) fn aggregated_sum(value: &str, distinct: &str, over: &str, raise: &str) -> String {
    let exact: Vec<String> = EXACT_SUM_SCALES
        .iter()
        .map(|scale| {
            let unit = 1_u64 << scale;
            format!(
                "(bool_and(({value}) * {unit} % 1 = 0){over} AND sum(abs({value})){over} <= {})",
                EXACT_SUM_UNITS / unit
            )
        })
        .collect();
    let stable = stable_sum(
        &format!("max(abs({value}), 2){over}"),
        &format!("count({value}){over}"),
        &format!("max({value},3){over}"),
        &format!("bool_and(({value}) % 512 = 0){over}"),
    );
    format!(
        "(CASE WHEN count({value}){over} = 0 THEN NULL \
         WHEN bool_or(isnan({value})){over} THEN CAST('nan' AS DOUBLE) \
         WHEN {} OR {stable} \
         THEN sum({distinct}{value}){over} \
         + 0.0 ELSE {raise} END)",
        exact.join(" OR "),
    )
}

/// The sum from one list of the values, so a long `value` is written once.
pub(crate) fn listed_sum(value: &str, distinct: bool, over: &str, raise: &str) -> String {
    values_sum(&listed_values(value, over), distinct, raise)
}

/// The list of a group's non-NULL `value`s as doubles.
pub(crate) fn listed_values(value: &str, over: &str) -> String {
    format!(
        "list_filter(coalesce(list(CAST({value} AS DOUBLE)){over}, \
         CAST([] AS DOUBLE[])), lambda fx: fx IS NOT NULL)"
    )
}

/// The sum of the list `values`, which holds no NULL.
pub(crate) fn values_sum(values: &str, distinct: bool, raise: &str) -> String {
    let each = |body: &str| format!("list_transform(fs, lambda fx: {body})");
    let exact: Vec<String> = EXACT_SUM_SCALES
        .iter()
        .map(|scale| {
            let unit = 1_u64 << scale;
            format!(
                "(list_bool_and({}) AND list_sum({}) <= {})",
                each(&format!("fx * {unit} = trunc(fx * {unit})")),
                each("abs(fx)"),
                EXACT_SUM_UNITS / unit
            )
        })
        .collect();
    let summed = match distinct {
        true => "list_distinct(fs)",
        false => "fs",
    };
    format!(
        "list_transform([{values}], \
         lambda fs: CASE WHEN len(fs) = 0 THEN NULL \
         WHEN list_bool_or({}) THEN CAST('nan' AS DOUBLE) \
         WHEN {} OR {} THEN list_sum({summed}) + 0.0 \
         ELSE {raise} END)[1]",
        each("isnan(fx)"),
        exact.join(" OR "),
        stable_sum(
            &format!("list_sort({}, 'DESC')[1:2]", each("abs(fx)")),
            "len(fs)",
            "fs[:3]",
            &format!("list_bool_and({})", each("fx % 512 = 0")),
        ),
    )
}

/// Three values have only three possible first pairs. For large moments, up to four
/// multiples of 512 of magnitude at most 2^60 sum within 2^53 such units. Otherwise
/// the greatest magnitude must absorb every partial sum of the rest. Bind aggregates
/// outside the lambda body to avoid duckdb/duckdb#27720.
fn stable_sum(top: &str, count: &str, triple: &str, aligned: &str) -> String {
    format!(
        "list_transform([{{'a': {top}, 'n': {count}, 'v': {triple}, 'g': {aligned}}}], lambda s: \
         s['n'] <= 2 OR (s['n'] = 3 AND list_transform([s['v']], lambda v: \
         v[1] + v[2] + v[3] = v[1] + v[3] + v[2] AND v[1] + v[2] + v[3] = v[2] + v[3] + v[1])[1]) OR \
         list_transform([s['a']], lambda a: (s['n'] <= 4 AND s['g'] AND a[1] <= 1152921504606846976) OR \
         (isfinite(a[1]) AND a[1] > a[2] AND (s['n'] - 1) * a[2] * {DOMINANCE_MARGIN} \
         < (a[1] - nextafter(a[1], 0)) / 2))[1])[1]"
    )
}

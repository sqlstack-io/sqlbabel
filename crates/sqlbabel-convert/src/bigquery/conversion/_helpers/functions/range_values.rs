//! `RANGE`, `RANGE_INTERSECT` and `GENERATE_RANGE_ARRAY`: the functions building ranges, each a DuckDB struct of its bounds, a NULL bound unbounded.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::is_null;
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::expressions::temporal::{temporal, utc_micros};
use crate::bigquery::conversion::_helpers::functions::ranges::{
    Bound, End, bound_sql, bounds, ordered,
};
use crate::bigquery::conversion::_helpers::support::guards::{guarded, quoted_text, typed};
use crate::bigquery::conversion::_helpers::support::tree::outside_function;
use crate::bigquery::conversion::constants::{
    ALWAYS_FALSE, MICROS_PER_DAY, RANGE_ARRAY_ERROR, RANGE_ARRAY_LIMIT, RANGE_DISJOINT_ERROR,
    RANGE_ORDER_ERROR, RANGE_UNBOUNDED_ERROR,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// The lambda parameter indexing a range's steps, a name no column of a case takes.
const STEP_INDEX: &str = "\"i#\"";

/// `RANGE(start, end)`: the struct of its bounds, a NULL bound unbounded; it raises, or with `safe` gives NULL, where the start is not before the end.
pub(crate) fn constructed(values: &[Emitted], safe: bool) -> Result<Emitted, Refusal> {
    let refuse = |reason: String| Err(outside_function("RANGE", reason));
    let [lo, hi] = values else {
        return refuse("RANGE takes a start and an end".to_owned());
    };
    let element = match (lo.data_type, hi.data_type) {
        (BigqueryType::Null, other) | (other, BigqueryType::Null) => other,
        (start, end) if start == end => start,
        (start, end) => {
            return refuse(format!(
                "RANGE takes bounds of one type, not {} and {}",
                start.name(),
                end.name()
            ));
        }
    };
    let Some(data_type) = range_of(element) else {
        return refuse(format!("no rule builds a RANGE of {}", element.name()));
    };
    let bound = |value: &Emitted| match is_null(value) {
        true => format!("CAST(NULL AS {})", element.duckdb_name()),
        false => value.sql.clone(),
    };
    let body = format!("{{'lo': {}, 'hi': {}}}", bound(lo), bound(hi));
    let known = |value: &Emitted| match &value.constant {
        Some(Constant::Temporal(text)) => Some(Some(text.clone())),
        Some(Constant::Null) => Some(None),
        _ => None,
    };
    let check = match (known(lo), known(hi)) {
        _ if is_null(lo) || is_null(hi) => None,
        (Some(Some(start)), Some(Some(end))) => match before(element, &start, &end) {
            Some(true) => None,
            Some(false) => Some(Vec::new()),
            None => Some(vec![format!("{} >= {}", lo.sql, hi.sql)]),
        },
        _ => Some(vec![format!("{} >= {}", lo.sql, hi.sql)]),
    };
    let folded = check.is_none().then(|| known(lo).zip(known(hi))).flatten();
    let mut emitted = guarded(vec![(check, RANGE_ORDER_ERROR)], body, data_type, safe);
    emitted.constant = folded.map(|(start, end)| Constant::Range(start, end));
    Ok(emitted)
}

/// Whether the canonical text `start` comes before `end`; `None` when a timestamp names a zone, which converting cannot order.
fn before(element: BigqueryType, start: &str, end: &str) -> Option<bool> {
    match element {
        BigqueryType::Timestamp => Some(utc_micros(start)? < utc_micros(end)?),
        _ => Some(start < end),
    }
}

/// The range of `element`; `None` for a type BigQuery ranges do not hold.
fn range_of(element: BigqueryType) -> Option<BigqueryType> {
    match element {
        BigqueryType::Date => Some(BigqueryType::RangeDate),
        BigqueryType::Datetime => Some(BigqueryType::RangeDatetime),
        BigqueryType::Timestamp => Some(BigqueryType::RangeTimestamp),
        _ => None,
    }
}

/// The one range type of a function's two range arguments, a NULL taking the other's.
fn range_pair(name: &str, a: &Emitted, b: &Emitted) -> Result<BigqueryType, Refusal> {
    let data_type = match (a.data_type, b.data_type) {
        (BigqueryType::Null, other) | (other, BigqueryType::Null) => other,
        (first, second) if first == second => first,
        _ => BigqueryType::Null,
    };
    match data_type.range_element() {
        Some(_) => Ok(data_type),
        None => Err(outside_function(
            name,
            format!(
                "no rule converts {name} of {} and {}",
                a.data_type.name(),
                b.data_type.name()
            ),
        )),
    }
}

/// `RANGE_INTERSECT(a, b)`: the later start and the earlier end, NULL when either is NULL; it raises, or with `safe` gives NULL, where the ranges do not overlap.
pub(crate) fn intersected(values: &[Emitted], safe: bool) -> Result<Emitted, Refusal> {
    let name = "RANGE_INTERSECT";
    let [a, b] = values else {
        return Err(outside_function(name, format!("{name} takes two ranges")));
    };
    let data_type = range_pair(name, a, b)?;
    if is_null(a) || is_null(b) {
        return Ok(null_of(data_type));
    }
    let element = data_type.range_element().unwrap_or(BigqueryType::Date);
    let outcome = match safe {
        true => format!("CAST(NULL AS {})", data_type.duckdb_name()),
        false => format!(
            "CAST(error({}) AS {})",
            quoted_text(RANGE_DISJOINT_ERROR),
            data_type.duckdb_name()
        ),
    };
    if let Some(intersection) = literal_intersection(element, a, b) {
        return Ok(match intersection {
            Some((lo, hi)) => range_constant(element, data_type, lo, hi),
            None => typed(outcome, data_type),
        });
    }
    let ((a_lo, a_hi), (b_lo, b_hi)) = (bounds(a), bounds(b));
    let terms: Vec<String> = [
        ordered((&a_lo, End::Start), (&b_hi, End::Finish)),
        ordered((&b_lo, End::Start), (&a_hi, End::Finish)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let body = format!(
        "{{'lo': {}, 'hi': {}}}",
        nearer("greatest", (&a_lo, &b_lo), element),
        nearer("least", (&a_hi, &b_hi), element)
    );
    let nulls: Vec<String> = [a, b]
        .iter()
        .filter(|range| range.constant.is_none())
        .map(|range| format!("{} IS NULL", range.sql))
        .collect();
    let mut whens: Vec<String> = Vec::new();
    if !nulls.is_empty() {
        whens.push(format!("WHEN {} THEN NULL", nulls.join(" OR ")));
    }
    let result = match terms.as_slice() {
        [] => body,
        terms if terms.iter().any(|term| term == ALWAYS_FALSE) => outcome,
        terms => {
            whens.push(format!("WHEN NOT ({}) THEN {outcome}", terms.join(" AND ")));
            body
        }
    };
    Ok(typed(
        match whens.is_empty() {
            true => result,
            false => format!("(CASE {} ELSE {result} END)", whens.join(" ")),
        },
        data_type,
    ))
}

/// The intersection of two range literals, `Some(None)` where they do not overlap; `None` unless both are literals whose bounds converting orders.
fn literal_intersection(
    element: BigqueryType,
    a: &Emitted,
    b: &Emitted,
) -> Option<Option<(Option<String>, Option<String>)>> {
    let (Some(Constant::Range(a_lo, a_hi)), Some(Constant::Range(b_lo, b_hi))) =
        (&a.constant, &b.constant)
    else {
        return None;
    };
    let pick = |first: &Option<String>, second: &Option<String>, later: bool| match (first, second)
    {
        (None, other) | (other, None) => Some(other.clone()),
        (Some(first), Some(second)) => Some(Some(match before(element, first, second)? == later {
            true => second.clone(),
            false => first.clone(),
        })),
    };
    let (lo, hi) = (pick(a_lo, b_lo, true)?, pick(a_hi, b_hi, false)?);
    let overlaps = match (&lo, &hi) {
        (Some(lo), Some(hi)) => before(element, lo, hi)?,
        _ => true,
    };
    Some(overlaps.then_some((lo, hi)))
}

/// A range literal's struct, a missing bound NULL.
fn range_constant(
    element: BigqueryType,
    data_type: BigqueryType,
    lo: Option<String>,
    hi: Option<String>,
) -> Emitted {
    let bound = |value: &Option<String>| match value {
        Some(value) => temporal(element, value.clone()).sql,
        None => format!("CAST(NULL AS {})", element.duckdb_name()),
    };
    Emitted {
        sql: format!("{{'lo': {}, 'hi': {}}}", bound(&lo), bound(&hi)),
        data_type,
        constant: Some(Constant::Range(lo, hi)),
    }
}

/// The bound of an intersection on one side: the other where one is unbounded, else `pick` of the two, which skips a bound a struct holds as NULL.
fn nearer(pick: &str, (first, second): (&Bound, &Bound), element: BigqueryType) -> String {
    match (first, second) {
        (Bound::Unbounded, Bound::Unbounded) => format!("CAST(NULL AS {})", element.duckdb_name()),
        (Bound::Unbounded, other) | (other, Bound::Unbounded) => bound_sql(other),
        _ => format!("{pick}({}, {})", bound_sql(first), bound_sql(second)),
    }
}

/// `GENERATE_RANGE_ARRAY(range, step[, include_last_partial_range])`: the range cut every `step` from its start, the last cut ending at the range's end and kept unless the flag is FALSE and it is shorter than `step`. NULL when any argument is; it raises, or with `safe` gives NULL, for an unbounded range, and fails closed past a length BigQuery's limit is not known for.
pub(crate) fn split(values: &[Emitted], safe: bool) -> Result<Emitted, Refusal> {
    let name = "GENERATE_RANGE_ARRAY";
    let refuse = |reason: String| Err(outside_function(name, reason));
    let (range, step, last) = match values {
        [range, step] => (range, step, None),
        [range, step, last] => (range, step, Some(last)),
        _ => return refuse(format!("{name} takes a range, a step and a flag")),
    };
    let (Some(element), Some(array)) = (
        range.data_type.range_element(),
        BigqueryType::array_of(range.data_type),
    ) else {
        return refuse(format!("no rule splits {}", range.data_type.name()));
    };
    let keep_last = match last.map(|last| &last.constant) {
        None => true,
        Some(Some(Constant::Bool(keep))) => *keep,
        Some(Some(Constant::Null)) => return Ok(null_of(array)),
        Some(_) => {
            return refuse(
                "no rule reads include_last_partial_range other than a literal".to_owned(),
            );
        }
    };
    let (unit, count, interval) = match &step.constant {
        Some(Constant::Null) => return Ok(null_of(array)),
        Some(Constant::Interval {
            months,
            days,
            micros,
        }) => match step_part(element, (*months, *days, *micros)) {
            Some(part) => part,
            None => {
                return refuse(format!(
                    "BigQuery splits a {} by one positive part it allows",
                    range.data_type.name()
                ));
            }
        },
        _ => {
            return refuse(
                "no rule splits a range by a step other than a literal interval".to_owned(),
            );
        }
    };
    if is_null(range) {
        return Ok(null_of(array));
    }
    let (lo, hi) = bounds(range);
    let raise = |message: &str| match safe {
        true => format!("CAST(NULL AS {})", array.duckdb_name()),
        false => format!(
            "CAST(error({}) AS {})",
            quoted_text(message),
            array.duckdb_name()
        ),
    };
    if matches!(lo, Bound::Unbounded) || matches!(hi, Bound::Unbounded) {
        return Ok(typed(raise(RANGE_UNBOUNDED_ERROR), array));
    }
    let (lo, hi) = (bound_sql(&lo), bound_sql(&hi));
    let at = |index: &str| match element {
        BigqueryType::Date => format!("CAST({lo} + {index} * {interval} AS DATE)"),
        _ => format!("{lo} + {index} * {interval}"),
    };
    let next = format!("({STEP_INDEX} + 1)");
    let partial = match keep_last {
        true => String::new(),
        false => format!(" AND {} <= {hi}", at(&next)),
    };
    let steps = format!("date_diff('{unit}', {lo}, {hi}) // {count}");
    let list = format!(
        "list_transform(list_filter(range(0, {steps} + 2), lambda {STEP_INDEX}: {} < {hi}{partial}), lambda {STEP_INDEX}: {{'lo': {}, 'hi': least({}, {hi})}})",
        at(STEP_INDEX),
        at(STEP_INDEX),
        at(&next)
    );
    let mut whens: Vec<String> = Vec::new();
    if range.constant.is_none() {
        whens.push(format!("WHEN {} IS NULL THEN NULL", range.sql));
        whens.push(format!(
            "WHEN {lo} IS NULL OR {hi} IS NULL THEN {}",
            raise(RANGE_UNBOUNDED_ERROR)
        ));
    }
    if !within_limit(&range.constant, unit, count) {
        whens.push(format!(
            "WHEN {steps} >= {RANGE_ARRAY_LIMIT} THEN {}",
            raise(RANGE_ARRAY_ERROR)
        ));
    }
    Ok(typed(
        match whens.is_empty() {
            true => list,
            false => format!("(CASE {} ELSE {list} END)", whens.join(" ")),
        },
        array,
    ))
}

/// Whether a range literal's bounds lie few enough years apart that splitting it by `count` of `unit` makes fewer ranges than the limit: each year spanned, and one more for a zone offset moving a bound across a new year, holds at most 12 months, 366 days or 366 days of microseconds.
fn within_limit(constant: &Option<Constant>, unit: &str, count: i64) -> bool {
    let Some(Constant::Range(Some(lo), Some(hi))) = constant else {
        return false;
    };
    let year = |text: &str| text.split('-').next()?.parse::<i128>().ok();
    let per_year: i128 = match unit {
        "month" => 12,
        "day" => 366,
        _ => 366 * i128::from(MICROS_PER_DAY),
    };
    year(lo).zip(year(hi)).is_some_and(|(lo, hi)| {
        (hi - lo + 2) * per_year < i128::from(RANGE_ARRAY_LIMIT) * i128::from(count)
    })
}

/// The unit `date_diff` counts a step in, how many of it the step is, and the step as a DuckDB interval: months or days for a DATE range, months or microseconds for a DATETIME one, microseconds for a TIMESTAMP one, a day of a timestamp being 24 hours as BigQuery adds it. `None` for a step of several parts, of none, or of a part the range's type does not take.
fn step_part(
    element: BigqueryType,
    (months, days, micros): (i64, i64, i64),
) -> Option<(&'static str, i64, String)> {
    match (element, months, days, micros) {
        (BigqueryType::Date | BigqueryType::Datetime, months, 0, 0) if months > 0 => {
            Some(("month", months, format!("INTERVAL {months} MONTH")))
        }
        (BigqueryType::Date, 0, days, 0) if days > 0 => {
            Some(("day", days, format!("INTERVAL {days} DAY")))
        }
        (BigqueryType::Datetime | BigqueryType::Timestamp, 0, days, micros)
            if days >= 0 && micros >= 0 && (days > 0) != (micros > 0) =>
        {
            let total = days.checked_mul(MICROS_PER_DAY)?.checked_add(micros)?;
            Some((
                "microsecond",
                total,
                format!("INTERVAL {total} MICROSECOND"),
            ))
        }
        _ => None,
    }
}

//! Arithmetic over dates and intervals: a date, datetime or timestamp plus or minus an INTERVAL, the difference of two, and an INTERVAL times or divided by an INT64.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{int_constant, is_null};
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::expressions::temporal::interval_value;
use crate::bigquery::conversion::_helpers::functions::dates::{
    date_plus_days, in_range, type_range,
};
use crate::bigquery::conversion::_helpers::support::guards::{guarded, typed};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::outside;
use crate::bigquery::conversion::constants::{
    DATE_RANGE_ERROR, DAY_LIMIT, DIVISION_BY_ZERO_ERROR, INTERVAL_ERROR, MICROS_LIMIT, MONTH_LIMIT,
    TEMPORAL_RULE, TIMESTAMP_MONTHS_ERROR,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// Days a month's remainder carries into, and microseconds a day's remainder carries into, when an INTERVAL is divided.
const DAYS_PER_MONTH: i128 = 30;
const MICROS_PER_DAY: i128 = 86_400_000_000;

/// The DuckDB rule for `left <kind> right` when either operand is a date, a time or an INTERVAL; `None` otherwise.
pub(crate) fn temporal_arithmetic(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let temporal = |value: &Emitted| {
        matches!(
            value.data_type,
            BigqueryType::Date
                | BigqueryType::Datetime
                | BigqueryType::Timestamp
                | BigqueryType::Time
                | BigqueryType::Interval
        )
    };
    if !temporal(left) && !temporal(right) {
        return None;
    }
    let _rule = site.log.rule(TEMPORAL_RULE);
    use BigqueryType::{Date, Datetime, Int64, Interval, Null, Timestamp};
    Some(match (kind, left.data_type, right.data_type) {
        (_, Null, _) | (_, _, Null) => Err(outside(
            kind,
            format!("BigQuery rejects a literal NULL operand of {kind} beside a date or interval"),
        )),
        ("add" | "sub", Date | Datetime | Timestamp, Interval) => Ok(shifted(kind, left, right)),
        ("add", Interval, Date | Datetime | Timestamp) => Ok(shifted(kind, right, left)),
        ("add" | "sub", Date, Int64) => Ok(date_plus_days(left, right, operator(kind))),
        ("add", Int64, Date) => Ok(date_plus_days(right, left, operator(kind))),
        ("sub", Date, Date) => Ok(difference(left, right, Date)),
        ("sub", Datetime, Datetime) => Ok(difference(left, right, Datetime)),
        ("sub", Timestamp, Timestamp) => Ok(difference(left, right, Timestamp)),
        ("mul", Interval, Int64) => Ok(multiplied(left, right)),
        ("mul", Int64, Interval) => Ok(multiplied(right, left)),
        ("div", Interval, Int64) => Ok(divided(left, right)),
        _ => Err(outside(
            kind,
            format!(
                "no rule applies {kind} to {} and {}",
                left.data_type.name(),
                right.data_type.name()
            ),
        )),
    })
}

/// The SQL operator of an `add` or `sub` operation.
fn operator(kind: &str) -> &'static str {
    match kind {
        "sub" => "-",
        _ => "+",
    }
}

/// An INTERVAL's months, days and microseconds as DuckDB reads them back out of its value.
pub(crate) fn fields(interval: &str) -> [String; 3] {
    [
        format!("(datepart('year', {interval}) * 12 + datepart('month', {interval}))"),
        format!("datepart('day', {interval})"),
        format!(
            "(datepart('hour', {interval}) * 3600000000 + datepart('minute', {interval}) * 60000000 + datepart('microseconds', {interval}))"
        ),
    ]
}

/// A known INTERVAL's months, days and microseconds.
pub(crate) fn known(value: &Emitted) -> Option<[i128; 3]> {
    match value.constant {
        Some(Constant::Interval {
            months,
            days,
            micros,
        }) => Some([months, days, micros].map(i128::from)),
        _ => None,
    }
}

/// A known INTERVAL, or BigQuery's range error when a field is past its limit.
pub(crate) fn interval_of([months, days, micros]: [i128; 3]) -> Emitted {
    let field = |value: i128, limit: i64| match i64::try_from(value) {
        Ok(value) if value.unsigned_abs() <= limit.unsigned_abs() => Some(value),
        Ok(_) | Err(_) => None,
    };
    match (
        field(months, MONTH_LIMIT),
        field(days, DAY_LIMIT),
        field(micros, MICROS_LIMIT),
    ) {
        (Some(months), Some(days), Some(micros)) => interval_value(months, days, micros),
        _ => guarded(
            vec![(Some(Vec::new()), INTERVAL_ERROR)],
            String::new(),
            BigqueryType::Interval,
            false,
        ),
    }
}

/// `point ± interval`: a DATE becomes a DATETIME; a TIMESTAMP moves on UTC's clock, its days 24 hours, and takes no months.
fn shifted(kind: &str, point: &Emitted, interval: &Emitted) -> Emitted {
    let result_type = match point.data_type {
        BigqueryType::Date => BigqueryType::Datetime,
        other => other,
    };
    if is_null(point) || is_null(interval) {
        return null_of(result_type);
    }
    let op = operator(kind);
    let (p, i) = (&point.sql, &interval.sql);
    if point.data_type != BigqueryType::Timestamp {
        let result = in_range(format!("({p} {op} {i})"), result_type);
        return step_checked(result, &steps(p, op, interval, false));
    }
    let months = match known(interval) {
        Some([0, ..]) => None,
        Some(_) => Some(Vec::new()),
        None => {
            let [months, ..] = fields(i);
            Some(vec![format!("{months} <> 0")])
        }
    };
    let moved = in_range(
        format!("timezone('UTC', timezone('UTC', {p}) {op} {i})"),
        BigqueryType::Timestamp,
    );
    let moved = step_checked(moved, &steps(p, op, interval, true));
    guarded(
        vec![(months, TIMESTAMP_MONTHS_ERROR)],
        moved.sql,
        BigqueryType::Timestamp,
        false,
    )
}

/// The values after each step ZetaSQL takes, the months added and then the days, when the interval's fields may differ in sign; with one sign every step lies between the point and the result.
fn steps(point: &str, op: &str, interval: &Emitted, timestamp: bool) -> Vec<String> {
    let [months, days, _] = match known(interval) {
        Some(parts) if parts.iter().all(|p| *p >= 0) || parts.iter().all(|p| *p <= 0) => {
            return Vec::new();
        }
        Some(parts) => parts.map(|part| part.to_string()),
        None => fields(&interval.sql).map(|field| format!("CAST({field} AS INTEGER)")),
    };
    match timestamp {
        true => vec![format!(
            "timezone('UTC', timezone('UTC', {point}) {op} to_days({days}))"
        )],
        false => {
            let after_months = format!("({point} {op} to_months({months}))");
            let after_days = format!("({after_months} {op} to_days({days}))");
            vec![after_months, after_days]
        }
    }
}

/// `result` raising BigQuery's range error first when a step leaves the range of its type.
fn step_checked(result: Emitted, steps: &[String]) -> Emitted {
    let Some((low, high)) = type_range(result.data_type).filter(|_| !steps.is_empty()) else {
        return result;
    };
    let checks: Vec<String> = steps
        .iter()
        .map(|step| format!("NOT ({step} BETWEEN {low} AND {high})"))
        .collect();
    guarded(
        vec![(Some(vec![checks.join(" OR ")]), DATE_RANGE_ERROR)],
        result.sql,
        result.data_type,
        false,
    )
}

/// `later - earlier` as an INTERVAL: days for DATEs, days and microseconds for DATETIMEs, microseconds alone for TIMESTAMPs.
fn difference(later: &Emitted, earlier: &Emitted, kind: BigqueryType) -> Emitted {
    if is_null(later) || is_null(earlier) {
        return null_of(BigqueryType::Interval);
    }
    let (a, b) = (&later.sql, &earlier.sql);
    let sql = match kind {
        BigqueryType::Date => format!("to_days(CAST({a} - {b} AS INTEGER))"),
        BigqueryType::Timestamp => format!("to_microseconds(epoch_us({a}) - epoch_us({b}))"),
        _ => format!("({a} - {b})"),
    };
    typed(sql, BigqueryType::Interval)
}

/// `interval * count`: each field multiplied, raising when one passes BigQuery's limit.
fn multiplied(interval: &Emitted, count: &Emitted) -> Emitted {
    if is_null(interval) || is_null(count) {
        return null_of(BigqueryType::Interval);
    }
    let n = int_constant(count);
    if let (Some(parts), Some(n)) = (known(interval), n) {
        return interval_of(parts.map(|part| part * i128::from(n)));
    }
    let product = format!("({} * {})", interval.sql, count.sql);
    if n.is_some_and(|n| n.abs() <= 1) {
        return typed(product, BigqueryType::Interval);
    }
    let limits = [MONTH_LIMIT, DAY_LIMIT, MICROS_LIMIT];
    let past: Vec<String> = fields(&interval.sql)
        .iter()
        .zip(limits)
        .map(|(part, limit)| format!("abs({part} * {}::HUGEINT) > {limit}", count.sql))
        .collect();
    guarded(
        vec![(
            Some(vec![format!("({})", past.join(" OR "))]),
            INTERVAL_ERROR,
        )],
        product,
        BigqueryType::Interval,
        false,
    )
}

/// `interval / count` as BigQuery divides: each field truncated, its remainder carried into the next; DuckDB's own goes through a double.
fn divided(interval: &Emitted, count: &Emitted) -> Emitted {
    if is_null(interval) || is_null(count) {
        return null_of(BigqueryType::Interval);
    }
    let n = int_constant(count);
    match (known(interval), n) {
        (_, Some(0)) => {
            return guarded(
                vec![(Some(Vec::new()), DIVISION_BY_ZERO_ERROR)],
                String::new(),
                BigqueryType::Interval,
                false,
            );
        }
        (Some([months, days, micros]), Some(n)) => {
            let n = i128::from(n);
            let carried = days + months % n * DAYS_PER_MONTH;
            let rest = micros + carried % n * MICROS_PER_DAY;
            return interval_of([months / n, carried / n, rest / n]);
        }
        _ => {}
    }
    let n_sql = &count.sql;
    let parts = known(interval);
    let has_months = !matches!(parts, Some([0, ..]));
    let has_days = !matches!(parts, Some([0, 0, _]));
    let [months, days, micros] = match parts {
        Some(parts) => parts.map(|part| match part < 0 {
            true => format!("({part})"),
            false => part.to_string(),
        }),
        None => fields(&interval.sql),
    };
    let carried = match has_months {
        true => format!("({days} + {months} % {n_sql} * {DAYS_PER_MONTH})"),
        false => days,
    };
    let micros_term = match has_days {
        true => format!(
            "to_microseconds(CAST(({micros} + {carried} % {n_sql} * {MICROS_PER_DAY}::HUGEINT) // {n_sql} AS BIGINT))"
        ),
        false => format!("to_microseconds({micros} // {n_sql})"),
    };
    let terms: Vec<String> = [
        has_months.then(|| format!("to_months(CAST({months} // {n_sql} AS INTEGER))")),
        has_days.then(|| format!("to_days(CAST({carried} // {n_sql} AS INTEGER))")),
        Some(micros_term),
    ]
    .into_iter()
    .flatten()
    .collect();
    let quotient = match terms.as_slice() {
        [only] => only.clone(),
        _ => format!("({})", terms.join(" + ")),
    };
    let zero = match n {
        Some(_) => None,
        None => Some(vec![format!("{n_sql} = 0")]),
    };
    guarded(
        vec![(zero, DIVISION_BY_ZERO_ERROR)],
        quotient,
        BigqueryType::Interval,
        false,
    )
}

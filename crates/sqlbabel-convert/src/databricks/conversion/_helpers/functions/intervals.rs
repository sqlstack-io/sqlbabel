//! Interval functions: MAKE_DT_INTERVAL, MAKE_YM_INTERVAL, MAKE_INTERVAL and TRY_MAKE_INTERVAL, and the text Databricks writes for an interval.

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::rewrites::{Rewrite, small_integer};
use crate::databricks::conversion::constants::{
    CALENDAR_FIELDS, DAY_TIME_FIELDS, DAY_TO_SECOND, DAYS_PER_WEEK, INT_RANGE,
    INTERVAL_OVERFLOW_ERROR, INTERVAL_SECONDS_SCALE, INTERVAL_WHOLE_SECONDS_DIGITS, LAMBDA_ELEMENT,
    MICROS_PER_DAY, MICROS_PER_HOUR, MICROS_PER_MINUTE, MICROS_PER_SECOND, MONTHS_PER_YEAR,
    YEAR_MONTH_FIELDS, YEAR_TO_MONTH,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted, IntervalField};

/// The rewrite of the interval function `name`.
pub(crate) fn interval_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "MAKE_DT_INTERVAL" => day_time,
        "MAKE_YM_INTERVAL" => year_month,
        "MAKE_INTERVAL" => |values| calendar(values, false),
        "TRY_MAKE_INTERVAL" => |values| calendar(values, true),
        _ => return None,
    };
    Some(rewrite)
}

/// The INT field at `position` as BIGINT, 0 when it is left out, `None` for another type.
fn whole_field(values: &[Emitted], position: usize) -> Option<String> {
    match values.get(position) {
        None => Some("CAST(0 AS BIGINT)".to_owned()),
        Some(value)
            if small_integer(value.data_type) || value.data_type == DatabricksType::Null =>
        {
            Some(format!("CAST({} AS BIGINT)", value.sql))
        }
        Some(_) => None,
    }
}

/// The seconds field at `position` as BIGINT microseconds: an INT, or a DECIMAL that DECIMAL(18,6) holds exactly.
fn micros_field(values: &[Emitted], position: usize) -> Option<String> {
    let Some(value) = values.get(position) else {
        return Some("CAST(0 AS BIGINT)".to_owned());
    };
    match value.data_type {
        data_type if small_integer(data_type) || data_type == DatabricksType::Null => Some(
            format!("(CAST({} AS BIGINT) * {MICROS_PER_SECOND})", value.sql),
        ),
        DatabricksType::Decimal { precision, scale }
            if scale <= INTERVAL_SECONDS_SCALE
                && precision - scale <= INTERVAL_WHOLE_SECONDS_DIGITS =>
        {
            Some(format!(
                "CAST(CAST({} AS DECIMAL(38, {INTERVAL_SECONDS_SCALE})) * {MICROS_PER_SECOND} AS BIGINT)",
                value.sql
            ))
        }
        _ => None,
    }
}

/// Whether any argument is NULL, which makes the interval NULL before any field is added.
fn any_null(values: &[Emitted]) -> String {
    match values.is_empty() {
        true => "FALSE".to_owned(),
        false => values
            .iter()
            .map(|value| format!("{} IS NULL", value.sql))
            .collect::<Vec<_>>()
            .join(" OR "),
    }
}

/// Whether the BIGINT `sql` is outside INT.
fn past_int(sql: &str) -> String {
    format!(
        "{sql} NOT BETWEEN -{INT_RANGE} AND {high}",
        high = INT_RANGE - 1
    )
}

/// `MAKE_DT_INTERVAL([days [, hours [, mins [, secs]]]])`: microseconds added in Databricks's order, raising on BIGINT overflow as it does.
fn day_time(values: &[Emitted]) -> Option<Emitted> {
    if values.len() > DAY_TIME_FIELDS {
        return None;
    }
    let (days, hours, minutes) = (
        whole_field(values, 0)?,
        whole_field(values, 1)?,
        whole_field(values, 2)?,
    );
    let seconds = micros_field(values, 3)?;
    Some(typed(
        format!(
            "(CASE WHEN {nulls} THEN CAST(NULL AS BIGINT) \
             ELSE {seconds} + {days} * {MICROS_PER_DAY} + {hours} * {MICROS_PER_HOUR} \
             + {minutes} * {MICROS_PER_MINUTE} END)",
            nulls = any_null(values)
        ),
        DAY_TO_SECOND,
    ))
}

/// `MAKE_YM_INTERVAL([years [, months]])`: months, raising when the years' months or the total leave INT.
fn year_month(values: &[Emitted]) -> Option<Emitted> {
    if values.len() > YEAR_MONTH_FIELDS {
        return None;
    }
    let (years, months) = (whole_field(values, 0)?, whole_field(values, 1)?);
    let in_years = format!("{years} * {MONTHS_PER_YEAR}");
    let total = format!("({months} + {in_years})");
    Some(typed(
        format!(
            "(CASE WHEN {nulls} THEN CAST(NULL AS INTEGER) \
             WHEN {} OR {} THEN CAST(error('{INTERVAL_OVERFLOW_ERROR}') AS INTEGER) \
             ELSE CAST({total} AS INTEGER) END)",
            past_int(&in_years),
            past_int(&total),
            nulls = any_null(values)
        ),
        YEAR_TO_MONTH,
    ))
}

/// `MAKE_INTERVAL` or `TRY_MAKE_INTERVAL([years [, months [, weeks [, days [, hours [, mins [, secs]]]]]]])`: months and days must stay INT, raising or with TRY NULL.
fn calendar(values: &[Emitted], try_make: bool) -> Option<Emitted> {
    if values.len() > CALENDAR_FIELDS {
        return None;
    }
    let mut fields: Vec<String> = Vec::with_capacity(6);
    for position in 0..6 {
        fields.push(whole_field(values, position)?);
    }
    let [years, months, weeks, days, hours, minutes] = fields.as_slice() else {
        return None;
    };
    let seconds = micros_field(values, 6)?;
    let (in_years, in_weeks) = (
        format!("{years} * {MONTHS_PER_YEAR}"),
        format!("{weeks} * {DAYS_PER_WEEK}"),
    );
    let (all_months, all_days) = (
        format!("({months} + {in_years})"),
        format!("({days} + {in_weeks})"),
    );
    let overflow = [&in_years, &all_months, &in_weeks, &all_days]
        .map(|sql| past_int(sql))
        .join(" OR ");
    let failed = match try_make {
        true => "CAST(NULL AS INTERVAL)".to_owned(),
        false => format!("CAST(error('{INTERVAL_OVERFLOW_ERROR}') AS INTERVAL)"),
    };
    Some(typed(
        format!(
            "(CASE WHEN {nulls} THEN CAST(NULL AS INTERVAL) WHEN {overflow} THEN {failed} \
             ELSE to_months(CAST({all_months} AS INTEGER)) + to_days(CAST({all_days} AS INTEGER)) \
             + to_microseconds({seconds} + {hours} * {MICROS_PER_HOUR} + {minutes} * {MICROS_PER_MINUTE}) END)",
            nulls = any_null(values)
        ),
        DatabricksType::CalendarInterval,
    ))
}

/// Seconds as Java's `BigDecimal.valueOf(micros, 6).stripTrailingZeros().toPlainString()` writes the non-negative `micros` below a minute, with two whole digits when `padded`.
fn seconds_text(micros: &str, padded: bool) -> String {
    let whole = format!("CAST({micros} // {MICROS_PER_SECOND} AS VARCHAR)");
    let whole = match padded {
        true => format!("lpad({whole}, 2, '0')"),
        false => whole,
    };
    format!(
        "{whole} \
         || CASE WHEN {micros} % {MICROS_PER_SECOND} = 0 THEN '' \
         ELSE '.' || rtrim(lpad(CAST({micros} % {MICROS_PER_SECOND} AS VARCHAR), 6, '0'), '0') END"
    )
}

/// A leading field's non-negative `count` as Java's `%02d` writes it: at least two digits, never cut.
fn two_digits(count: &str) -> String {
    format!("{} || CAST({count} AS VARCHAR)", leading_zero(count, 10))
}

/// A trailing field's count, below 60, as `%02d` writes it.
fn padded(count: &str) -> String {
    format!("lpad(CAST({count} AS VARCHAR), 2, '0')")
}

/// A `0` when the non-negative `value` is below `bound`, else nothing.
fn leading_zero(value: &str, bound: i64) -> String {
    format!("CASE WHEN {value} < {bound} THEN '0' ELSE '' END")
}

/// The fields from `start` to `end` as Spark's `toDayTimeIntervalString` writes the absolute microseconds `a`.
fn day_time_fields(a: &str, (start, end): (IntervalField, IntervalField)) -> String {
    let mut text = match start {
        IntervalField::Hour => two_digits(&format!("{a} // {MICROS_PER_HOUR}")),
        IntervalField::Minute => two_digits(&format!("{a} // {MICROS_PER_MINUTE}")),
        IntervalField::Second => format!(
            "{} || {}",
            leading_zero(a, 10 * MICROS_PER_SECOND),
            seconds_text(a, false)
        ),
        _ => format!("CAST({a} // {MICROS_PER_DAY} AS VARCHAR)"),
    };
    let within = |field: IntervalField| start < field && field <= end;
    if within(IntervalField::Hour) {
        let hours = padded(&format!("({a} % {MICROS_PER_DAY}) // {MICROS_PER_HOUR}"));
        text.push_str(&format!(" || ' ' || {hours}"));
    }
    if within(IntervalField::Minute) {
        let minutes = padded(&format!("({a} % {MICROS_PER_HOUR}) // {MICROS_PER_MINUTE}"));
        text.push_str(&format!(" || ':' || {minutes}"));
    }
    if within(IntervalField::Second) {
        let seconds = seconds_text(&format!("({a} % {MICROS_PER_MINUTE})"), true);
        text.push_str(&format!(" || ':' || {seconds}"));
    }
    text
}

/// The text Databricks returns for an interval result, `None` for another type.
pub(crate) fn interval_text(emitted: &Emitted) -> Option<String> {
    let e = LAMBDA_ELEMENT;
    let sign = format!("CASE WHEN {e} < 0 THEN '-' ELSE '' END");
    let (bound, text) = match emitted.data_type {
        DatabricksType::DayTimeInterval { start, end } => (
            format!("CAST({} AS HUGEINT)", emitted.sql),
            format!(
                "'INTERVAL ''' || {sign} || {} || ''' {}'",
                day_time_fields(&format!("abs({e})"), (start, end)),
                IntervalField::qualifier(start, end)
            ),
        ),
        DatabricksType::YearMonthInterval { start, end } => {
            let years = format!("{sign} || CAST(abs({e}) // {MONTHS_PER_YEAR} AS VARCHAR)");
            let fields = match (start, end) {
                (IntervalField::Year, IntervalField::Year) => years,
                (IntervalField::Month, _) => format!("CAST({e} AS VARCHAR)"),
                _ => format!("{years} || '-' || CAST(abs({e}) % {MONTHS_PER_YEAR} AS VARCHAR)"),
            };
            (
                format!("CAST({} AS BIGINT)", emitted.sql),
                format!(
                    "'INTERVAL ''' || {fields} || ''' {}'",
                    IntervalField::qualifier(start, end)
                ),
            )
        }
        DatabricksType::CalendarInterval => {
            let unit = |part: &str, word: &str| {
                format!(
                    "CASE WHEN datepart('{part}', {e}) <> 0 \
                     THEN CAST(datepart('{part}', {e}) AS VARCHAR) || ' {word}' END"
                )
            };
            let rest = format!("datepart('microseconds', {e})");
            let seconds = format!(
                "CASE WHEN {rest} <> 0 THEN CASE WHEN {rest} < 0 THEN '-' ELSE '' END || {} || ' seconds' END",
                seconds_text(&format!("abs({rest})"), false)
            );
            (
                emitted.sql.clone(),
                format!(
                    "coalesce(nullif(concat_ws(' ', {}, {}, {}, {}, {}, {seconds}), ''), '0 seconds')",
                    unit("year", "years"),
                    unit("month", "months"),
                    unit("day", "days"),
                    unit("hour", "hours"),
                    unit("minute", "minutes"),
                ),
            )
        }
        _ => return None,
    };
    Some(format!(
        "list_transform([{bound}], lambda {e}: CASE WHEN {e} IS NULL THEN NULL ELSE {text} END)[1]"
    ))
}

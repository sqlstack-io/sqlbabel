//! Intervals: their literals, casts, arithmetic and aggregates, MAKE_DT_INTERVAL, MAKE_YM_INTERVAL, MAKE_INTERVAL and TRY_MAKE_INTERVAL, and the text Databricks writes for one.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::clocks::constants::MICROS_PER_SECOND;
use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::dates::date_rewrite;
use crate::databricks::conversion::_helpers::functions::rewrites::{Rewrite, small_integer};
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    digits_value, field, node_kind, refused, understood,
};
use crate::databricks::conversion::constants::{
    CALENDAR_FIELDS, DAY_TIME_FIELDS, DAY_TO_SECOND, DAYS_PER_WEEK, INEXACT_INTERVAL_SUM_ERROR,
    INT_RANGE, INTERVAL_LEADING_DIGITS, INTERVAL_OVERFLOW_ERROR, INTERVAL_SECONDS_SCALE,
    INTERVAL_WHOLE_SECONDS_DIGITS, LAMBDA_ELEMENT, LITERAL_RULE, MICROS_PER_DAY, MICROS_PER_HOUR,
    MICROS_PER_MINUTE, MONTHS_PER_YEAR, YEAR_MONTH_FIELDS, YEAR_TO_MONTH,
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

/// An `INTERVAL '<text>' <qualifier>` literal of one ANSI qualifier, its text read as Databricks reads it; any other text is refused.
pub(crate) fn interval_literal(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let interval = understood(payload, "interval", &["this", "unit"])?;
    let _rule = site.log.rule(LITERAL_RULE);
    let unread = || {
        refused(
            "interval",
            "no rule reads this interval literal as Databricks does".to_owned(),
        )
    };
    let text = match node_kind(field(interval, "this")) {
        Some(("literal", literal)) => {
            let literal = understood(literal, "literal", &["literal_type", "value"])?;
            match field(literal, "literal_type").as_str() {
                Some("string") => field(literal, "value").as_str().unwrap_or_default(),
                _ => return Err(unread()),
            }
        }
        _ => return Err(unread()),
    };
    let unit = field(interval, "unit");
    let named = |name: &str| {
        unit.get(name)
            .and_then(Value::as_str)
            .and_then(IntervalField::named)
    };
    let plural = unit.get("use_plural").and_then(Value::as_bool) == Some(true);
    let (start, end) = match unit.get("type").and_then(Value::as_str) {
        Some("simple") if !plural => (named("unit"), named("unit")),
        Some("span") => (named("this"), named("expression")),
        _ => (None, None),
    };
    let data_type = start
        .zip(end)
        .and_then(|(start, end)| DatabricksType::ansi_interval(start, end))
        .ok_or_else(unread)?;
    let value = interval_value(text, data_type).ok_or_else(unread)?;
    Ok(typed(
        format!("CAST({value} AS {})", data_type.duckdb_name()),
        data_type,
    ))
}

/// The separator before a trailing field, the bound it stays below, and its size in the interval's unit.
fn field_shape(field: IntervalField) -> (&'static str, i128, i128) {
    match field {
        IntervalField::Year => ("", 0, i128::from(MONTHS_PER_YEAR)),
        IntervalField::Month => ("-", i128::from(MONTHS_PER_YEAR), 1),
        IntervalField::Day => ("", 0, i128::from(MICROS_PER_DAY)),
        IntervalField::Hour => (" ", 24, i128::from(MICROS_PER_HOUR)),
        IntervalField::Minute => (":", 60, i128::from(MICROS_PER_MINUTE)),
        IntervalField::Second => (":", 60, i128::from(MICROS_PER_SECOND)),
    }
}

/// The months or microseconds of an interval text: a sign, the leading field without leading zeros, each trailing field in one or two digits below its bound, and at most six fraction digits on seconds; `None` for other text or a value outside the type.
fn interval_value(text: &str, data_type: DatabricksType) -> Option<i128> {
    let (start, end) = match data_type {
        DatabricksType::DayTimeInterval { start, end }
        | DatabricksType::YearMonthInterval { start, end } => (start, end),
        _ => return None,
    };
    let (low, high) = interval_bounds(data_type)?;
    let (negative, mut rest) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let fields = [
        IntervalField::Year,
        IntervalField::Month,
        IntervalField::Day,
        IntervalField::Hour,
        IntervalField::Minute,
        IntervalField::Second,
    ];
    let mut total: i128 = 0;
    for field in fields
        .into_iter()
        .filter(|field| start <= *field && *field <= end)
    {
        let (separator, bound, size) = field_shape(field);
        let leading = field == start;
        if !leading {
            rest = rest.strip_prefix(separator)?;
        }
        let length = rest.bytes().take_while(u8::is_ascii_digit).count();
        let (whole, after) = rest.split_at(length);
        let well_formed = match leading {
            true => {
                (1..=INTERVAL_LEADING_DIGITS).contains(&length)
                    && (length == 1 || !whole.starts_with('0'))
            }
            false => (1..=2).contains(&length),
        };
        let value = i128::from(digits_value(whole).filter(|_| well_formed)?);
        if !leading && value >= bound {
            return None;
        }
        rest = after;
        let mut fraction = 0;
        if let Some(digits) = rest
            .strip_prefix('.')
            .filter(|_| field == IntervalField::Second)
        {
            let length = digits.bytes().take_while(u8::is_ascii_digit).count();
            if !(1..=usize::from(INTERVAL_SECONDS_SCALE)).contains(&length) {
                return None;
            }
            let padded = format!("{:0<6}", &digits[..length]);
            fraction = i128::from(digits_value(&padded)?);
            rest = &digits[length..];
        }
        total += value * size + fraction;
    }
    let signed = match negative {
        true => -total,
        false => total,
    };
    (rest.is_empty() && (low..=high).contains(&signed)).then_some(signed)
}

/// The smallest and largest value of an interval type as DuckDB holds it: BIGINT microseconds or INT months.
fn interval_bounds(data_type: DatabricksType) -> Option<(i128, i128)> {
    match data_type {
        DatabricksType::DayTimeInterval { .. } => {
            Some((i128::from(i64::MIN), i128::from(i64::MAX)))
        }
        DatabricksType::YearMonthInterval { .. } => {
            Some((i128::from(i32::MIN), i128::from(i32::MAX)))
        }
        _ => None,
    }
}

/// The interval type Databricks gives a product, quotient or mean of `data_type`: DAY TO SECOND or YEAR TO MONTH.
fn widest(data_type: DatabricksType) -> DatabricksType {
    match data_type {
        DatabricksType::YearMonthInterval { .. } => YEAR_TO_MONTH,
        _ => DAY_TO_SECOND,
    }
}

/// The HUGEINT `exact` as `data_type`: raising past its range as Databricks's exact arithmetic does, or with `try_` NULL.
fn fitted(exact: &str, data_type: DatabricksType, try_: bool) -> String {
    let cast = match try_ {
        true => "TRY_CAST",
        false => "CAST",
    };
    format!("{cast}({exact} AS {})", data_type.duckdb_name())
}

/// The HUGEINT `p / n` rounded half away from zero, as Guava's `LongMath.divide` with `HALF_UP` rounds it.
pub(crate) fn half_up_quotient(p: &str, n: &str) -> String {
    format!(
        "({p} // {n} + CASE WHEN 2 * abs({p} % {n}) >= abs({n}) THEN sign({p}) * sign({n}) ELSE 0 END)"
    )
}

/// `source` cast to an interval of its own family, the fields past the target's end dropped toward zero as Databricks drops them; `None` for any other cast of an interval.
pub(crate) fn interval_cast(source: &Emitted, target: DatabricksType) -> Option<Emitted> {
    use DatabricksType as T;
    let unit = match (source.data_type, target) {
        (T::DayTimeInterval { .. }, T::DayTimeInterval { end, .. }) => match end {
            IntervalField::Day => Some(MICROS_PER_DAY),
            IntervalField::Hour => Some(MICROS_PER_HOUR),
            IntervalField::Minute => Some(MICROS_PER_MINUTE),
            _ => None,
        },
        (T::YearMonthInterval { .. }, T::YearMonthInterval { end, .. }) => {
            (end == IntervalField::Year).then_some(MONTHS_PER_YEAR)
        }
        _ => return None,
    };
    let sql = match unit {
        Some(unit) => format!("({x} - {x} % {unit})", x = source.sql),
        None => source.sql.clone(),
    };
    Some(typed(sql, target))
}

/// An interval times an integer, either way round: exact, raising past the range or with `try_` NULL, as DAY TO SECOND or YEAR TO MONTH.
pub(crate) fn interval_product(left: &Emitted, right: &Emitted, try_: bool) -> Option<Emitted> {
    let (interval, number) = match (
        left.data_type.is_ansi_interval(),
        right.data_type.is_ansi_interval(),
    ) {
        (true, false) => (left, right),
        (false, true) => (right, left),
        _ => return None,
    };
    if !number.data_type.is_integral() {
        return None;
    }
    let result = widest(interval.data_type);
    let exact = format!(
        "(CAST({} AS HUGEINT) * CAST({} AS HUGEINT))",
        interval.sql, number.sql
    );
    Some(typed(fitted(&exact, result, try_), result))
}

/// An interval divided by an integer, rounded half up: raising on a zero divisor and past the range, or with `try_` NULL for both.
pub(crate) fn interval_quotient(left: &Emitted, right: &Emitted, try_: bool) -> Option<Emitted> {
    if !left.data_type.is_ansi_interval() || !right.data_type.is_integral() {
        return None;
    }
    let result = widest(left.data_type);
    let (p, n) = (
        format!("CAST({} AS HUGEINT)", left.sql),
        format!("CAST({} AS HUGEINT)", right.sql),
    );
    let rounded = fitted(&half_up_quotient(&p, &n), result, try_);
    let sql = match try_ {
        true => format!("(CASE WHEN {n} = 0 THEN NULL ELSE {rounded} END)"),
        false => format!(
            "(CASE WHEN {p} IS NULL THEN NULL WHEN {n} = 0 \
             THEN CAST(0 % CAST({n} AS INTEGER) AS {duckdb}) ELSE {rounded} END)",
            duckdb = result.duckdb_name()
        ),
    };
    Some(typed(sql, result))
}

/// SUM, TRY_SUM, AVG, MEAN, TRY_AVG or MEDIAN of the interval `x`; a total whose partial sums may leave the range in some order raises, as no rule shows which order Databricks sums in. MEDIAN interpolates the middle values as DOUBLE, `lo + 0.5 * (hi - lo)` as Spark does, and drops the fraction.
pub(crate) fn interval_aggregate(
    name: &str,
    x: &str,
    data_type: DatabricksType,
) -> Option<Emitted> {
    let (low, high) = interval_bounds(data_type)?;
    let duckdb = data_type.duckdb_name();
    let total = format!("sum(CAST({x} AS HUGEINT))");
    let fits = format!("{total} BETWEEN {low} AND {high}");
    let unordered = format!(
        "WHEN sum(abs(CAST({x} AS HUGEINT))) > {high} AND {fits} \
         THEN CAST(error('{INEXACT_INTERVAL_SUM_ERROR}') AS {duckdb})"
    );
    match name {
        "SUM" | "TRY_SUM" => Some(typed(
            format!(
                "(CASE {unordered} ELSE {} END)",
                fitted(&total, data_type, name == "TRY_SUM")
            ),
            data_type,
        )),
        "AVG" | "MEAN" | "TRY_AVG" => {
            let overflowed = match name {
                "TRY_AVG" => format!("CAST(NULL AS {duckdb})"),
                _ => fitted(&total, data_type, false),
            };
            let mean = fitted(
                &half_up_quotient(&total, &format!("CAST(count({x}) AS HUGEINT)")),
                data_type,
                false,
            );
            Some(typed(
                format!(
                    "(CASE WHEN count({x}) = 0 THEN CAST(NULL AS {duckdb}) {unordered} \
                     WHEN NOT ({fits}) THEN {overflowed} ELSE {mean} END)"
                ),
                widest(data_type),
            ))
        }
        "MEDIAN" => {
            let e = LAMBDA_ELEMENT;
            let median = format!(
                "list_transform([list_sort(list(CAST({x} AS DOUBLE)) FILTER (WHERE {x} IS NOT NULL))], \
                 lambda {e}: {e}[(len({e}) + 1) // 2] \
                 + 0.5 * ({e}[len({e}) // 2 + 1] - {e}[(len({e}) + 1) // 2]))[1]"
            );
            Some(typed(
                format!(
                    "(CASE WHEN {median} >= {high} THEN CAST({high} AS {duckdb}) \
                     ELSE CAST(trunc({median}) AS {duckdb}) END)"
                ),
                widest(data_type),
            ))
        }
        _ => None,
    }
}

/// `DATE - DATE`: the days between them as an `INTERVAL DAY`, as Databricks subtracts dates.
pub(crate) fn date_difference(left: &Emitted, right: &Emitted) -> Option<Emitted> {
    (left.data_type == DatabricksType::Date && right.data_type == DatabricksType::Date).then(|| {
        typed(
            format!(
                "(CAST({} - {} AS BIGINT) * {MICROS_PER_DAY})",
                left.sql, right.sql
            ),
            DatabricksType::DayTimeInterval {
                start: IntervalField::Day,
                end: IntervalField::Day,
            },
        )
    })
}

/// A date plus an interval, either way round: whole days as DATE_ADD adds them, months as ADD_MONTHS adds them; `None` for an interval with time fields.
pub(crate) fn date_plus_interval(left: &Emitted, right: &Emitted) -> Option<Emitted> {
    let (date, interval) = match (left.data_type, right.data_type) {
        (DatabricksType::Date, _) => (left, right),
        (_, DatabricksType::Date) => (right, left),
        _ => return None,
    };
    let (function, amount) = match interval.data_type {
        DatabricksType::DayTimeInterval {
            start: IntervalField::Day,
            end: IntervalField::Day,
        } => (
            "DATE_ADD",
            format!("CAST({} // {MICROS_PER_DAY} AS INTEGER)", interval.sql),
        ),
        DatabricksType::YearMonthInterval { .. } => ("ADD_MONTHS", interval.sql.clone()),
        _ => return None,
    };
    date_rewrite(function)?(&[date.clone(), typed(amount, DatabricksType::Int)])
}

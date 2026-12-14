//! Date and timestamp functions: fields such as DAY and HOUR, and arithmetic in whole days and months.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::clocks::constants::{
    CLOCK_PRECISION, MICROS_PER_MILLI, MICROS_PER_SECOND, NANOS_DIGITS, NANOS_PER_MICRO,
    NANOS_PER_SECOND, TIMESTAMP_NANOS_NAME,
};
use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{
    cast_value, quoted_text, typed,
};
use crate::databricks::conversion::_helpers::expressions::operators::as_type;
use crate::databricks::conversion::_helpers::expressions::patterns::case_mapped;
use crate::databricks::conversion::_helpers::expressions::texts::read_text;
use crate::databricks::conversion::_helpers::functions::rewrites::{Rewrite, small_integer};
use crate::databricks::conversion::_helpers::functions::units::time_difference;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    digits_value, field as member, flag, list, node_kind, refused, understood,
};
use crate::databricks::conversion::constants::{
    BIGINT_WHOLE_DIGITS, DATE_FUNCTION_RULE, DATE_ONLY_FORMAT, DATE_PART_DAYS, DATE_PART_FIELDS,
    DATE_PART_SECONDS, DATE_READING_ERROR, DATE_SENTINEL_DAYS, DATE_TRUNC_UNITS, DATE_YEARS,
    DAY_RANGE_ERROR, DEFAULT_FORMAT_TIMESTAMP_TEXT, DEFAULT_TIMESTAMP_FORMAT,
    DIGITLESS_TIMESTAMP_ERROR, EPOCH_DATE, EPOCH_DECIMAL_SCALE, EPOCH_RANGE_ERROR,
    EPOCH_SECONDS_BOUND, EXTRACT_KIND, FIELD_BOUNDS_ERROR, FUNCTION_KIND, INT_RANGE, INT_SPAN,
    INVALID_TIMESTAMP_ERROR, ISO_DATE_FORMAT, JAVA_YEAR_MAX, MAKE_TIME_SECONDS_PRECISION,
    MICROS_PER_DAY, MONTHS_BETWEEN_SCALE, NEGATIVE_EPOCH_ERROR, PLAIN_DATE_TEXT, PLAIN_TIME_TEXT,
    PLAIN_TIMESTAMP_TEXT, SECONDS_PER_DAY, SECONDS_PER_HOUR, SECONDS_PER_MINUTE, SECONDS_PER_MONTH,
    SPECIAL_DATETIME_WORDS, TIME_BUCKET_ORIGIN_ERROR, TIME_PRECISION, TIME_READING_ERROR,
    TIME_ROUNDING_ERROR, TIME_TRUNC_UNITS, TIME_UNIT_ERROR, TIME_UNIT_SPELLING_ERROR,
    TIMELESS_TEXT_ERROR, TIMESTAMP_READING_ERROR, TIMESTAMP_TEXT_FRAGMENT, TIMESTAMP_TRUNC_UNITS,
    TIMESTAMP_YEARS, UNFORMATTED_TIMESTAMP_ERROR, UNFORMATTED_YEAR_ERROR,
    UNIX_SECONDS_YEARS_1_TO_9999, UNPARSED_TIMESTAMP_ERROR, UPPERED_CHARACTERS, WEEKDAY_ERROR,
    WEEKDAY_NAMES,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted, IntervalField, Literal};
use sqlbabel_policy::policy::constants::DATABRICKS_SESSION_ZONE;

/// Keep the count only for direct consumers. A standalone timestamp would lose its last three digits.
pub(crate) fn nanos_count(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    let Some((FUNCTION_KIND, payload)) = node_kind(node) else {
        return Ok(None);
    };
    if !payload["name"]
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case(TIMESTAMP_NANOS_NAME))
    {
        return Ok(None);
    }
    let call = understood(payload, FUNCTION_KIND, &["name", "args", "set_quantifier"])?;
    let ([arg], None | Some("none")) =
        (list(call, "args"), member(call, "set_quantifier").as_str())
    else {
        return Ok(None);
    };
    let value = expression(arg, site)?;
    let count = match value.data_type {
        kind if kind.is_integral() => as_type(&value, DatabricksType::BigInt),
        DatabricksType::Decimal { precision, scale }
            if precision - scale <= BIGINT_WHOLE_DIGITS =>
        {
            format!("CAST(floor({}) AS BIGINT)", value.sql)
        }
        _ => return Ok(None),
    };
    let _rule = site.log.rule(DATE_FUNCTION_RULE);
    Ok(Some(count))
}

/// Split at the preceding whole second, widening before subtraction for BIGINT minimum.
pub(crate) fn nanos_text(count: &str, site: Site<'_>) -> String {
    site.log.divergence(
        DATABRICKS_SESSION_ZONE,
        &format!("fn:{TIMESTAMP_NANOS_NAME}"),
    );
    let fraction =
        format!("(((n % {NANOS_PER_SECOND}) + {NANOS_PER_SECOND}) % {NANOS_PER_SECOND})");
    let micros = format!("CAST((CAST(n AS HUGEINT) - {fraction}) // {NANOS_PER_MICRO} AS BIGINT)");
    format!(
        "list_transform([{count}], lambda n: strftime(make_timestamp({micros}) AT TIME ZONE 'UTC', '%Y-%m-%d %H:%M:%S') || rtrim(rtrim('.' || lpad(CAST({fraction} AS VARCHAR), {NANOS_DIGITS}, '0'), '0'), '.'))[1]"
    )
}

/// The rewrite of the date function `name`; DAYOFWEEK counts from Sunday = 1, WEEKDAY from Monday = 0, weeks as ISO 8601.
pub(crate) fn date_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "YEAR" => |values| field(values, "year({x})", false),
        "QUARTER" => |values| field(values, "quarter({x})", false),
        "MONTH" => |values| field(values, "month({x})", false),
        "DAY" | "DAYOFMONTH" => |values| field(values, "day({x})", false),
        "DAYOFYEAR" => |values| field(values, "dayofyear({x})", false),
        "DAYOFWEEK" => |values| field(values, "dayofweek({x}) + 1", false),
        "WEEKDAY" => |values| field(values, "isodow({x}) - 1", false),
        "WEEKOFYEAR" => |values| field(values, "weekofyear({x})", false),
        "HOUR" => |values| field(values, "hour({x})", true),
        "MINUTE" => |values| field(values, "minute({x})", true),
        "SECOND" => |values| field(values, "second({x})", true),
        "DAYNAME" => |values| name_of(values, "%a"),
        "MONTHNAME" => |values| name_of(values, "%b"),
        "LAST_DAY" => last_day,
        "DATE_PART" | "DATEPART" => date_part,
        "NOW" | "GETDATE" | "CURRENT_TIMESTAMP" => {
            |values| clock(values, "get_current_timestamp()", DatabricksType::Timestamp)
        }
        "CURDATE" | "CURRENT_DATE" => |values| clock(values, "current_date", DatabricksType::Date),
        "LOCALTIMESTAMP" => |values| {
            clock(
                values,
                "current_localtimestamp()",
                DatabricksType::TimestampNtz,
            )
        },
        "CURRENT_TIME" | "LOCALTIME" => {
            |values| clock(values, "current_localtime()", DatabricksType::Time)
        }
        "TIME_BUCKET" => time_bucket,
        "DATEDIFF" | "DATE_DIFF" => date_diff,
        "TIME_DIFF" => time_difference,
        "DATE_ADD" | "DATEADD" => |values| days_added(values, ""),
        "DATE_SUB" => |values| days_added(values, "- "),
        "ADD_MONTHS" => add_months,
        "MONTHS_BETWEEN" => months_between,
        "UNIX_SECONDS" => |values| since_epoch(values, MICROS_PER_SECOND),
        "UNIX_MILLIS" => |values| since_epoch(values, MICROS_PER_MILLI),
        "UNIX_MICROS" => |values| since_epoch(values, 1),
        "UNIX_DATE" => unix_date,
        "TIMESTAMP_SECONDS" => |values| from_epoch(values, MICROS_PER_SECOND),
        "TIMESTAMP_MILLIS" => |values| from_epoch(values, MICROS_PER_MILLI),
        "TIMESTAMP_MICROS" => |values| from_epoch(values, 1),
        "DATE_FROM_UNIX_DATE" => date_from_unix_date,
        "DATE_TRUNC" => |values| truncated(values, true),
        "TRUNC" => |values| truncated(values, false),
        "TIME_TRUNC" => time_truncated,
        "TRY_MAKE_TIMESTAMP" | "TRY_MAKE_TIMESTAMP_LTZ" => {
            |values| made_timestamp(values, DatabricksType::Timestamp, false)
        }
        "TRY_MAKE_TIMESTAMP_NTZ" => {
            |values| made_timestamp(values, DatabricksType::TimestampNtz, false)
        }
        "MAKE_TIMESTAMP" | "MAKE_TIMESTAMP_LTZ" => {
            |values| made_timestamp(values, DatabricksType::Timestamp, true)
        }
        "MAKE_TIMESTAMP_NTZ" => |values| made_timestamp(values, DatabricksType::TimestampNtz, true),
        "MAKE_DATE" => made_date,
        "MAKE_TIME" => made_time,
        "NEXT_DAY" => next_day,
        "FROM_UNIXTIME" => from_unixtime,
        "TO_DATE" => |values| to_date(values, false),
        "TRY_TO_DATE" => |values| to_date(values, true),
        "TO_TIMESTAMP" | "TO_TIMESTAMP_LTZ" => |values| to_timestamp(values, false),
        "TRY_TO_TIMESTAMP" => |values| to_timestamp(values, true),
        "TO_TIMESTAMP_NTZ" => to_timestamp_ntz,
        "TIME_FROM_MICROS" => |values| time_from_count(values, 1),
        "TIME_FROM_MILLIS" => |values| time_from_count(values, MICROS_PER_MILLI),
        "TIME_FROM_SECONDS" => |values| time_from_count(values, MICROS_PER_SECOND),
        "TIME_TO_MICROS" => |values| time_count(values, 1),
        "TIME_TO_MILLIS" => |values| time_count(values, MICROS_PER_MILLI),
        "TIME_TO_SECONDS" => time_seconds,
        "TO_TIME" => |values| to_time(values, false),
        "TRY_TO_TIME" => |values| to_time(values, true),
        "TO_UNIX_TIMESTAMP" | "UNIX_TIMESTAMP" => to_unix_timestamp,
        "PARSE_TIMESTAMP" => |values| parse_timestamp(values, false),
        "TRY_PARSE_TIMESTAMP" => |values| parse_timestamp(values, true),
        _ => return None,
    };
    Some(rewrite)
}

/// The clock read once at the statement's start, as DuckDB reads it at its transaction's start, typed `data_type`; a timestamp, with or without time zone, or a time also takes precision 6, its microseconds, and nothing else.
fn clock(values: &[Emitted], sql: &str, data_type: DatabricksType) -> Option<Emitted> {
    let kept = match values {
        [] => true,
        [precision] => {
            data_type != DatabricksType::Date
                && matches!(&precision.literal, Some(Literal::Number(digits)) if digits == CLOCK_PRECISION)
        }
        _ => false,
    };
    kept.then(|| typed(sql.to_owned(), data_type))
}

/// A field of a date, timestamp or time as INT; a time field takes no date, a date field no time.
fn field(values: &[Emitted], template: &str, time: bool) -> Option<Emitted> {
    let [value] = values else { return None };
    match (value.data_type, time) {
        (DatabricksType::Date, false)
        | (DatabricksType::Time, true)
        | (DatabricksType::Timestamp | DatabricksType::TimestampNtz, _) => Some(typed(
            format!("CAST({} AS INTEGER)", template.replace("{x}", &value.sql)),
            DatabricksType::Int,
        )),
        _ => None,
    }
}

/// `DATE_PART(field, t)` for a literal field, matched as Spark matches it, ignoring case, of a TIME only its hour, minute and second; any other field is refused.
fn date_part(values: &[Emitted]) -> Option<Emitted> {
    let [unit, value] = values else { return None };
    let Some(Literal::Text(name)) = &unit.literal else {
        return None;
    };
    let name = name.to_ascii_uppercase();
    if DATE_PART_SECONDS.contains(&name.as_str()) {
        return matches!(
            value.data_type,
            DatabricksType::Timestamp | DatabricksType::TimestampNtz | DatabricksType::Time
        )
        .then(|| {
            typed(
                format!(
                    "CAST(CAST(microsecond({}) AS DECIMAL(18, 0)) * CAST(0.000001 AS DECIMAL(7, 6)) AS DECIMAL(8, 6))",
                    value.sql
                ),
                DatabricksType::Decimal {
                    precision: 8,
                    scale: 6,
                },
            )
        });
    }
    if let DatabricksType::DayTimeInterval {
        start: IntervalField::Day,
        ..
    } = value.data_type
    {
        return DATE_PART_DAYS.contains(&name.as_str()).then(|| {
            typed(
                format!(
                    "CAST(({x} - {x} % {MICROS_PER_DAY}) // {MICROS_PER_DAY} AS INTEGER)",
                    x = value.sql
                ),
                DatabricksType::Int,
            )
        });
    }
    let (_, template, time) = DATE_PART_FIELDS
        .iter()
        .find(|(names, ..)| names.contains(&name.as_str()))?;
    field(std::slice::from_ref(value), template, *time)
}

/// `TIME_BUCKET(size, t)` for a positive day-time interval literal: the start of `t`'s bucket counted from 1970-01-01 00:00:00, raising before that origin, which no recording shows.
fn time_bucket(values: &[Emitted]) -> Option<Emitted> {
    let [size, value] = values else { return None };
    let DatabricksType::DayTimeInterval { .. } = size.data_type else {
        return None;
    };
    let micros = digits_value(
        size.sql
            .strip_prefix("CAST(")?
            .strip_suffix(" AS BIGINT)")?,
    )
    .filter(|micros| *micros > 0)?;
    let origin = match value.data_type {
        DatabricksType::Timestamp => format!("TIMESTAMPTZ '{EPOCH_DATE} 00:00:00+00'"),
        DatabricksType::TimestampNtz => format!("TIMESTAMP '{EPOCH_DATE} 00:00:00'"),
        _ => return None,
    };
    Some(typed(
        format!(
            "(CASE WHEN {x} IS NULL THEN NULL WHEN {x} >= {origin} \
             THEN time_bucket(to_microseconds({micros}), {x}, {origin}) \
             ELSE CAST(error('{TIME_BUCKET_ORIGIN_ERROR}') AS {name}) END)",
            x = value.sql,
            name = value.data_type.duckdb_name()
        ),
        value.data_type,
    ))
}

/// `DAYNAME` or `MONTHNAME`: the three-letter English name, as `strftime` writes it.
fn name_of(values: &[Emitted], format: &str) -> Option<Emitted> {
    let [value] = values else { return None };
    match value.data_type {
        DatabricksType::Date | DatabricksType::Timestamp | DatabricksType::TimestampNtz => {
            Some(typed(
                format!("strftime({}, '{format}')", value.sql),
                DatabricksType::String,
            ))
        }
        _ => None,
    }
}

/// `LAST_DAY(d)`: the month's last date.
fn last_day(values: &[Emitted]) -> Option<Emitted> {
    let [date] = values else { return None };
    (date.data_type == DatabricksType::Date)
        .then(|| typed(format!("last_day({})", date.sql), DatabricksType::Date))
}

/// `DATEDIFF(end, start)`: the days from `start` to `end` as INT.
fn date_diff(values: &[Emitted]) -> Option<Emitted> {
    let [end, start] = values else { return None };
    let dates = [end, start]
        .iter()
        .all(|date| date.data_type == DatabricksType::Date);
    dates.then(|| {
        typed(
            format!("CAST({} - {} AS INTEGER)", end.sql, start.sql),
            DatabricksType::Int,
        )
    })
}

/// A date `+` an integer of at most INT either way round, or `-` one, as Databricks rewrites them to `DATE_ADD` and `DATE_SUB`.
pub(crate) fn date_plus_days(symbol: &str, left: &Emitted, right: &Emitted) -> Option<Emitted> {
    match (symbol, left.data_type, right.data_type) {
        ("+", _, DatabricksType::Date) => days_added(&[right.clone(), left.clone()], ""),
        ("+", DatabricksType::Date, _) => days_added(&[left.clone(), right.clone()], ""),
        ("-", DatabricksType::Date, _) => days_added(&[left.clone(), right.clone()], "- "),
        _ => None,
    }
}

/// Whether Databricks rejects `left` `+` or `-` `right` when it compiles the query: a timestamp or an interval beside an integer.
pub(crate) fn rejected_days(left: &Emitted, right: &Emitted) -> bool {
    let timed = |data_type: DatabricksType| {
        matches!(
            data_type,
            DatabricksType::Timestamp | DatabricksType::TimestampNtz
        ) || data_type.is_ansi_interval()
    };
    (timed(left.data_type) && right.data_type.is_integral())
        || (left.data_type.is_integral() && timed(right.data_type))
}

/// `DATE_ADD(d, n)` or `DATE_SUB(d, n)`: whole days, wrapping as Databricks's INT day count wraps.
fn days_added(values: &[Emitted], sign: &str) -> Option<Emitted> {
    let [date, days] = values else { return None };
    if date.data_type != DatabricksType::Date || !small_integer(days.data_type) {
        return None;
    }
    let total = format!(
        "CAST({} - DATE '{EPOCH_DATE}' AS BIGINT) {} {}",
        date.sql,
        match sign {
            "" => "+",
            _ => "-",
        },
        as_type(days, DatabricksType::BigInt)
    );
    let wrapped =
        format!("((({total}) + {INT_RANGE}) % {INT_SPAN} + {INT_SPAN}) % {INT_SPAN} - {INT_RANGE}");
    Some(typed(
        format!("DATE '{EPOCH_DATE}' + CAST({wrapped} AS INTEGER)"),
        DatabricksType::Date,
    ))
}

/// Whether any of `fields` is NULL, tested in argument order so an argument raises unless an earlier one is NULL, as in Databricks.
fn any_null(fields: &[&str]) -> String {
    let tests: Vec<String> = fields
        .iter()
        .map(|field| format!("{field} IS NULL"))
        .collect();
    format!("({})", tests.join(" OR "))
}

/// Whether day `d` lies past the end of month `m` of year `y` without DuckDB's `try`, the year and month clamped so a folded literal cannot raise.
fn past_month_end(y: &str, m: &str, d: &str, (first, last): (i32, i32)) -> String {
    format!(
        "{d} > day(last_day(make_date(least(greatest(CAST({y} AS BIGINT), {first}), {last}), \
         least(greatest(CAST({m} AS BIGINT), 1), 12), 1)))"
    )
}

/// `MAKE_TIMESTAMP` of integers, raising for an invalid field, or with `TRY_` NULL, which raises only in the edge years DuckDB holds less of.
fn made_timestamp(values: &[Emitted], result: DatabricksType, strict: bool) -> Option<Emitted> {
    let [year, month, day, hour, minute, second] = values else {
        return None;
    };
    if !values.iter().all(|value| small_integer(value.data_type)) {
        return None;
    }
    let (y, m, d, h, mi, s) = (
        &year.sql,
        &month.sql,
        &day.sql,
        &hour.sql,
        &minute.sql,
        &second.sql,
    );
    let made = format!(
        "make_timestamp(CAST({y} AS BIGINT), CAST({m} AS BIGINT), CAST({d} AS BIGINT), CAST({h} AS BIGINT), \
         CAST({mi} AS BIGINT), CAST({s} AS DOUBLE))"
    );
    let (first, last) = TIMESTAMP_YEARS;
    let past_end = past_month_end(y, m, d, TIMESTAMP_YEARS);
    let nulls = any_null(&[y, m, d, h, mi, s]);
    let sql = match strict {
        false => format!(
            "CASE WHEN {nulls} THEN NULL WHEN NOT ({h} BETWEEN 0 AND 23 AND {mi} BETWEEN 0 AND 59 AND {s} BETWEEN 0 AND 60) \
             OR NOT ({m} BETWEEN 1 AND 12 AND {d} BETWEEN 1 AND 31) OR {y} < {} OR {y} > {} THEN NULL \
             WHEN {y} BETWEEN {first} AND {last} THEN CASE WHEN {past_end} THEN NULL ELSE {made} END \
             ELSE {made} END",
            first - 1,
            last + 1
        ),
        true => format!(
            "CASE WHEN {nulls} THEN NULL \
             WHEN NOT ({m} BETWEEN 1 AND 12 AND {d} BETWEEN 1 AND 31 AND {h} BETWEEN 0 AND 23 \
             AND {mi} BETWEEN 0 AND 59 AND {s} BETWEEN 0 AND 60) OR abs(CAST({y} AS BIGINT)) > {JAVA_YEAR_MAX} \
             THEN error('{ARGUMENT_REJECTED}: {FIELD_BOUNDS_ERROR}') \
             WHEN {y} BETWEEN {first} AND {last} \
             THEN CASE WHEN {past_end} THEN error('{ARGUMENT_REJECTED}: {FIELD_BOUNDS_ERROR}') ELSE {made} END \
             ELSE {made} END"
        ),
    };
    Some(typed(
        format!("CAST({sql} AS {})", result.duckdb_name()),
        result,
    ))
}

/// `MAKE_DATE(y, m, d)`, raising for a field out of bounds or a day its month lacks, as Databricks does.
fn made_date(values: &[Emitted]) -> Option<Emitted> {
    let [year, month, day] = values else {
        return None;
    };
    if !values.iter().all(|value| small_integer(value.data_type)) {
        return None;
    }
    let (y, m, d) = (&year.sql, &month.sql, &day.sql);
    let made = format!("make_date(CAST({y} AS BIGINT), CAST({m} AS BIGINT), CAST({d} AS BIGINT))");
    let (first, last) = DATE_YEARS;
    let past_end = past_month_end(y, m, d, DATE_YEARS);
    let nulls = any_null(&[y, m, d]);
    Some(typed(
        format!(
            "CASE WHEN {nulls} THEN NULL \
             WHEN NOT ({m} BETWEEN 1 AND 12 AND {d} BETWEEN 1 AND 31) OR abs(CAST({y} AS BIGINT)) > {JAVA_YEAR_MAX} \
             THEN error('{ARGUMENT_REJECTED}: {FIELD_BOUNDS_ERROR}') \
             WHEN {y} BETWEEN {first} AND {last} \
             THEN CASE WHEN {past_end} THEN error('{ARGUMENT_REJECTED}: {FIELD_BOUNDS_ERROR}') ELSE {made} END \
             ELSE {made} END"
        ),
        DatabricksType::Date,
    ))
}

/// `UNIX_SECONDS`, `UNIX_MILLIS` or `UNIX_MICROS` of a timestamp: whole units since 1970, rounded down.
fn since_epoch(values: &[Emitted], unit: i64) -> Option<Emitted> {
    let [value] = values else { return None };
    if !matches!(
        value.data_type,
        DatabricksType::Timestamp | DatabricksType::TimestampNtz
    ) {
        return None;
    }
    let micros = format!("epoch_us({})", value.sql);
    let sql = match unit {
        1 => micros,
        unit => format!("(({micros} - (({micros} % {unit}) + {unit}) % {unit}) // {unit})"),
    };
    Some(typed(sql, DatabricksType::BigInt))
}

/// `UNIX_DATE(d)`: the days since 1970-01-01 as INT.
fn unix_date(values: &[Emitted]) -> Option<Emitted> {
    let [date] = values else { return None };
    (date.data_type == DatabricksType::Date).then(|| {
        typed(
            format!("CAST({} - DATE '{EPOCH_DATE}' AS INTEGER)", date.sql),
            DatabricksType::Int,
        )
    })
}

/// Whether an epoch function's conversion of `values` can reach the bound's raise: a count wider than INT, as an INT count stays inside the bound and text is read without it.
pub(crate) fn epoch_bounded(values: &[Emitted]) -> bool {
    let [count] = values else { return false };
    !small_integer(count.data_type) && count.data_type != DatabricksType::String
}

/// `TIMESTAMP_SECONDS`, `_MILLIS` or `_MICROS` of an INT; of a BIGINT, and for seconds a DECIMAL to microseconds or a truncated DOUBLE, within the epoch bound.
pub(crate) fn from_epoch(values: &[Emitted], unit: i64) -> Option<Emitted> {
    let [count] = values else { return None };
    let x = &count.sql;
    let timestamp = |micros: String| {
        typed(
            format!("(make_timestamp({micros}) AT TIME ZONE 'UTC')"),
            DatabricksType::Timestamp,
        )
    };
    if small_integer(count.data_type) {
        return Some(timestamp(format!("CAST({x} AS BIGINT) * {unit}")));
    }
    let bound = EPOCH_SECONDS_BOUND * (MICROS_PER_SECOND / unit);
    let epoch_raise = raised(EPOCH_RANGE_ERROR);
    let bounded = |test: String, micros: String| {
        timestamp(format!(
            "(CASE WHEN {x} IS NULL THEN NULL WHEN {test} THEN {micros} \
             ELSE {epoch_raise} END)"
        ))
    };
    match count.data_type {
        DatabricksType::BigInt => Some(bounded(
            format!("{x} BETWEEN -{bound} AND {bound}"),
            format!("{x} * {unit}"),
        )),
        DatabricksType::Decimal { scale, .. }
            if unit == MICROS_PER_SECOND && scale <= EPOCH_DECIMAL_SCALE =>
        {
            Some(bounded(
                format!("{x} BETWEEN -{bound} AND {bound}"),
                format!("CAST({x} * {unit} AS BIGINT)"),
            ))
        }
        DatabricksType::Double if unit == MICROS_PER_SECOND => Some(timestamp(format!(
            "(CASE WHEN {x} IS NULL OR isnan({x}) OR isinf({x}) THEN NULL \
             WHEN abs({x}) < {bound} THEN CAST(trunc({x} * {unit}) AS BIGINT) \
             ELSE {epoch_raise} END)"
        ))),
        _ => None,
    }
}

/// `TO_DATE(x)` or `TRY_TO_DATE(x)` without a format: text read as a date, a timestamp's date; TRY gives NULL for text holding no date, and raises for text no rule reads.
fn to_date(values: &[Emitted], try_read: bool) -> Option<Emitted> {
    if let [text, format] = values {
        return formatted_date(text, format, try_read);
    }
    let [value] = values else { return None };
    let x = &value.sql;
    match value.data_type {
        DatabricksType::Date => Some(typed(x.clone(), DatabricksType::Date)),
        DatabricksType::Timestamp | DatabricksType::TimestampNtz => {
            Some(typed(format!("CAST({x} AS DATE)"), DatabricksType::Date))
        }
        DatabricksType::String if try_read => Some(typed(
            format!(
                "(CASE WHEN {x} IS NULL OR NOT regexp_matches({x}, '[0-9]') THEN CAST(NULL AS DATE) \
                 WHEN regexp_full_match({x}, '{PLAIN_DATE_TEXT}') THEN TRY_CAST({x} AS DATE) \
                 ELSE CAST(error('{DATE_READING_ERROR}') AS DATE) END)"
            ),
            DatabricksType::Date,
        )),
        DatabricksType::String => read_text(value, DatabricksType::Date),
        _ => None,
    }
}

/// `TO_DATE('text', 'yyyy-MM-dd')` of literal text written as four, two and two digits, decided as conversion reads it: the date it names, or for a day its month does not hold, the raise Databricks raises for text its format does not parse. Other text or another format is left to no rule.
fn formatted_date(text: &Emitted, format: &Emitted, try_read: bool) -> Option<Emitted> {
    let (Some(Literal::Text(text)), Some(Literal::Text(format))) = (&text.literal, &format.literal)
    else {
        return None;
    };
    if format != ISO_DATE_FORMAT || try_read {
        return None;
    }
    Some(match iso_date_holds(text)? {
        true => typed(format!("DATE '{text}'"), DatabricksType::Date),
        false => typed(
            format!("CAST(error('{TIMESTAMP_TEXT_FRAGMENT}: {INVALID_TIMESTAMP_ERROR}') AS DATE)"),
            DatabricksType::Date,
        ),
    })
}

/// Whether `text`, written `yyyy-MM-dd` as four, two and two digits of a month from 1 to 12, names a day its month holds in the proleptic Gregorian calendar; `None` for other text.
pub(crate) fn iso_date_holds(text: &str) -> Option<bool> {
    let digits = |part: &str, width: usize| {
        part.len() == width && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    let parts: Vec<&str> = text.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return None;
    };
    if !(digits(year, 4) && digits(month, 2) && digits(day, 2)) {
        return None;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        year.parse::<i32>(),
        month.parse::<u32>(),
        day.parse::<u32>(),
    ) else {
        return None;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    Some((1..=last).contains(&day))
}

/// `TO_TIMESTAMP(x)` without a format, an INT as epoch seconds and a date at midnight UTC; with `try_read` NULL for text without a digit or an invalid field.
fn to_timestamp(values: &[Emitted], try_read: bool) -> Option<Emitted> {
    let [value] = values else { return None };
    match value.data_type {
        DatabricksType::Timestamp => Some(value.clone()),
        DatabricksType::Date | DatabricksType::TimestampNtz => Some(typed(
            as_type(value, DatabricksType::Timestamp),
            DatabricksType::Timestamp,
        )),
        DatabricksType::String if try_read => {
            let x = &value.sql;
            Some(typed(
                format!(
                    "(CASE WHEN {x} IS NULL OR NOT regexp_matches({x}, '[0-9]') THEN CAST(NULL AS TIMESTAMPTZ) \
                     WHEN regexp_full_match({x}, '{PLAIN_TIMESTAMP_TEXT}') \
                     THEN TRY_CAST({x} AS TIMESTAMPTZ) \
                     ELSE CAST(error('{TIMESTAMP_READING_ERROR}') AS TIMESTAMPTZ) END)"
                ),
                DatabricksType::Timestamp,
            ))
        }
        DatabricksType::String => read_text(value, DatabricksType::Timestamp),
        data_type if small_integer(data_type) => from_epoch(values, MICROS_PER_SECOND),
        _ => None,
    }
}

/// `TO_TIMESTAMP_NTZ(x)` without a format: text read as a timestamp, a date at midnight, a timestamp's wall time in the UTC session.
fn to_timestamp_ntz(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    match value.data_type {
        DatabricksType::TimestampNtz => Some(value.clone()),
        DatabricksType::Date | DatabricksType::Timestamp => Some(typed(
            as_type(value, DatabricksType::TimestampNtz),
            DatabricksType::TimestampNtz,
        )),
        DatabricksType::String => read_text(value, DatabricksType::TimestampNtz),
        _ => None,
    }
}

/// `MAKE_TIME(hour, minute, second)` of integers: NULL when any is NULL, else a field out of bounds raises, as Java's `LocalTime` does.
fn made_time(values: &[Emitted]) -> Option<Emitted> {
    let [hour, minute, second] = values else {
        return None;
    };
    let integral = |value: &Emitted| {
        small_integer(value.data_type) || value.data_type == DatabricksType::BigInt
    };
    let fractional = matches!(
        second.data_type,
        DatabricksType::Decimal { precision, scale }
            if precision <= MAKE_TIME_SECONDS_PRECISION && u64::from(scale) <= TIME_PRECISION
    );
    if !(integral(hour) && integral(minute) && (integral(second) || fractional)) {
        return None;
    }
    let (h, m, s) = (&hour.sql, &minute.sql, &second.sql);
    let nulls = any_null(&[h, m, s]);
    let (seconds_bound, made) = match fractional {
        false => (
            "BETWEEN 0 AND 59".to_owned(),
            format!("make_time(CAST({h} AS BIGINT), CAST({m} AS BIGINT), CAST({s} AS DOUBLE))"),
        ),
        true => (
            "BETWEEN 0 AND 59.999999".to_owned(),
            format!(
                "CAST(make_time(CAST({h} AS BIGINT), CAST({m} AS BIGINT), 0) \
                 + to_microseconds(CAST({s} * {MICROS_PER_SECOND} AS BIGINT)) AS TIME)"
            ),
        ),
    };
    Some(typed(
        format!(
            "(CASE WHEN {nulls} THEN CAST(NULL AS TIME) \
             WHEN {h} BETWEEN 0 AND 23 AND {m} BETWEEN 0 AND 59 AND {s} {seconds_bound} \
             THEN {made} \
             ELSE CAST(error('{ARGUMENT_REJECTED}: {FIELD_BOUNDS_ERROR}') AS TIME) END)"
        ),
        DatabricksType::Time,
    ))
}

/// `DATE_FROM_UNIX_DATE(n)` of an integer, or of text cast to INT as Databricks casts it; DuckDB keeps days 2^31-1 and -(2^31-1) for its infinite dates, so those raise, relying on EPOCH_RANGE.
fn date_from_unix_date(values: &[Emitted]) -> Option<Emitted> {
    let [days] = values else { return None };
    if matches!(
        days.data_type,
        DatabricksType::TinyInt | DatabricksType::SmallInt
    ) {
        return Some(typed(
            format!("DATE '{EPOCH_DATE}' + CAST({} AS INTEGER)", days.sql),
            DatabricksType::Date,
        ));
    }
    if !matches!(
        days.data_type,
        DatabricksType::Int | DatabricksType::BigInt | DatabricksType::String
    ) {
        return None;
    }
    let days = cast_value(days, DatabricksType::Int)?;
    Some(typed(
        format!(
            "(CASE WHEN {d} IN ({DATE_SENTINEL_DAYS}, -{DATE_SENTINEL_DAYS}) THEN {} ELSE DATE '{EPOCH_DATE}' + {d} END)",
            raised(DAY_RANGE_ERROR),
            d = days.sql
        ),
        DatabricksType::Date,
    ))
}

/// `DATE_TRUNC(unit, t)` as a TIMESTAMP or `TRUNC(d, unit)` as a DATE: NULL for a unit Databricks does not name.
fn truncated(values: &[Emitted], timestamp: bool) -> Option<Emitted> {
    let (unit, value) = match (values, timestamp) {
        ([unit, value], true) | ([value, unit], false) => (unit, value),
        _ => return None,
    };
    let texts = matches!(
        unit.data_type,
        DatabricksType::String | DatabricksType::Null
    );
    let source = match (value.data_type, timestamp) {
        (DatabricksType::Date, false) => value.sql.clone(),
        (DatabricksType::Date | DatabricksType::Timestamp | DatabricksType::TimestampNtz, true) => {
            as_type(value, DatabricksType::Timestamp)
        }
        _ => return None,
    };
    if !texts {
        return None;
    }
    let (units, result) = match timestamp {
        true => (TIMESTAMP_TRUNC_UNITS, DatabricksType::Timestamp),
        false => (DATE_TRUNC_UNITS, DatabricksType::Date),
    };
    let mut sql = "CASE".to_owned();
    for (part, names) in units {
        let names: Vec<String> = names.iter().map(|name| format!("'{name}'")).collect();
        sql.push_str(&format!(
            " WHEN upper({}) IN ({}) THEN CAST(date_trunc('{part}', {source}) AS {})",
            unit.sql,
            names.join(", "),
            result.duckdb_name()
        ));
    }
    sql.push_str(" END");
    Some(typed(sql, result))
}

/// `TIME_TRUNC(unit, t)` of a TIME: NULL for a NULL argument before the unit is read, the time of day cut to a whole unit, an argument rejection for a unit it does not name.
fn time_truncated(values: &[Emitted]) -> Option<Emitted> {
    let [unit, value] = values else { return None };
    if !matches!(
        unit.data_type,
        DatabricksType::String | DatabricksType::Null
    ) || !matches!(value.data_type, DatabricksType::Time | DatabricksType::Null)
    {
        return None;
    }
    let (u, t) = (&unit.sql, &value.sql);
    let micros = format!(
        "(CAST(hour({t}) AS BIGINT) * 3600000000 + CAST(minute({t}) AS BIGINT) * 60000000 \
         + date_part('microseconds', {t}))"
    );
    let mut sql = format!("(CASE WHEN {u} IS NULL OR {t} IS NULL THEN CAST(NULL AS TIME)");
    for (name, size) in TIME_TRUNC_UNITS {
        sql.push_str(&format!(
            " WHEN {u} = '{name}' THEN CAST(TIME '00:00:00' + to_microseconds({micros} // {size} * {size}) AS TIME)"
        ));
    }
    let names: Vec<String> = TIME_TRUNC_UNITS
        .iter()
        .map(|(name, _)| format!("'{name}'"))
        .collect();
    sql.push_str(&format!(
        " WHEN upper(trim({u})) IN ({}) THEN CAST(error({}) AS TIME) \
         ELSE CAST(error({}) AS TIME) END)",
        names.join(", "),
        quoted_text(TIME_UNIT_SPELLING_ERROR),
        quoted_text(&format!("{ARGUMENT_REJECTED}: {TIME_UNIT_ERROR}"))
    ));
    Some(typed(sql, DatabricksType::Time))
}

/// `ADD_MONTHS(d, n)`: the same day `n` months on, the month's last day when it has fewer.
fn add_months(values: &[Emitted]) -> Option<Emitted> {
    let [date, months] = values else { return None };
    if date.data_type != DatabricksType::Date || !months.data_type.is_integral() {
        return None;
    }
    Some(typed(
        format!(
            "CAST({} + to_months({}) AS DATE)",
            date.sql,
            as_type(months, DatabricksType::Int)
        ),
        DatabricksType::Date,
    ))
}

/// `MONTHS_BETWEEN(a, b[, round])`: whole months on the same or both last days, else plus 31-day months of seconds, rounded to 8 places as Java's `Math.round` does.
fn months_between(values: &[Emitted]) -> Option<Emitted> {
    let (later, earlier, rounded) = match values {
        [later, earlier] => (later, earlier, true),
        [later, earlier, round] => match round.sql.as_str() {
            "TRUE" => (later, earlier, true),
            "FALSE" => (later, earlier, false),
            _ => return None,
        },
        _ => return None,
    };
    let local = |value: &Emitted| match value.data_type {
        DatabricksType::Date | DatabricksType::Timestamp | DatabricksType::TimestampNtz => {
            Some(as_type(value, DatabricksType::TimestampNtz))
        }
        _ => None,
    };
    let (a, b) = (local(later)?, local(earlier)?);
    let (da, db) = (format!("CAST({a} AS DATE)"), format!("CAST({b} AS DATE)"));
    let months = format!(
        "CAST((year({da}) * 12 + month({da})) - (year({db}) * 12 + month({db})) AS DOUBLE)"
    );
    let seconds = |t: &str| format!("(hour({t}) * 3600 + minute({t}) * 60 + second({t}))");
    let fraction = format!(
        "({months} + CAST((day({da}) - day({db})) * {SECONDS_PER_DAY} + {sa} - {sb} AS DOUBLE) / {SECONDS_PER_MONTH})",
        sa = seconds(&a),
        sb = seconds(&b)
    );
    let fraction = match rounded {
        true => {
            let scaled = format!("({fraction} * {MONTHS_BETWEEN_SCALE})");
            format!(
                "((floor({scaled}) + CASE WHEN {scaled} - floor({scaled}) >= 0.5 THEN 1 ELSE 0 END) / {MONTHS_BETWEEN_SCALE})"
            )
        }
        false => fraction,
    };
    Some(typed(
        format!(
            "CASE WHEN day({da}) = day({db}) OR ({da} = last_day({da}) AND {db} = last_day({db})) \
             THEN {months} ELSE {fraction} END"
        ),
        DatabricksType::Double,
    ))
}

/// `NEXT_DAY(d, w)`: the first date after `d` on the weekday `w` names, read without case; raising for another name.
fn next_day(values: &[Emitted]) -> Option<Emitted> {
    let [date, name] = values else { return None };
    if date.data_type != DatabricksType::Date || name.data_type != DatabricksType::String {
        return None;
    }
    let upper = case_mapped(name, "upper", UPPERED_CHARACTERS);
    let mut weekday = format!("CASE {upper}");
    for (day, names) in WEEKDAY_NAMES.iter().enumerate() {
        for name in *names {
            weekday.push_str(&format!(" WHEN '{name}' THEN {}", day + 1));
        }
    }
    weekday.push_str(" END");
    Some(typed(
        format!(
            "CASE WHEN {d} IS NULL OR {n} IS NULL THEN NULL \
             WHEN {weekday} IS NULL THEN CAST(error('{ARGUMENT_REJECTED}: {WEEKDAY_ERROR}') AS DATE) \
             ELSE CAST({d} + CAST(((({weekday}) - isodow({d}) + 6) % 7) + 1 AS INTEGER) AS DATE) END",
            d = date.sql,
            n = name.sql
        ),
        DatabricksType::Date,
    ))
}

/// `FROM_UNIXTIME(n)` of an integer in Databricks's default `yyyy-MM-dd HH:mm:ss`, written in the session's zone, raising outside years 1 to 9999 there.
fn from_unixtime(values: &[Emitted]) -> Option<Emitted> {
    let [seconds] = values else { return None };
    if !seconds.data_type.is_integral() {
        return None;
    }
    let (first, last) = UNIX_SECONDS_YEARS_1_TO_9999;
    let n = as_type(seconds, DatabricksType::BigInt);
    let instant = format!("(make_timestamp({n} * {MICROS_PER_SECOND}) AT TIME ZONE 'UTC')");
    Some(typed(
        format!(
            "CASE WHEN {n} IS NULL THEN NULL WHEN {n} BETWEEN {first} AND {last} \
             AND year({instant}) BETWEEN 1 AND 9999 \
             THEN strftime({instant}, '%Y-%m-%d %H:%M:%S') \
             ELSE CAST(error('{UNFORMATTED_YEAR_ERROR}') AS VARCHAR) END"
        ),
        DatabricksType::String,
    ))
}

/// `TIME_FROM_MICROS`, `_MILLIS` or `_SECONDS`: a count of `unit` microseconds since midnight as a TIME, raising outside one day; seconds may be a DECIMAL or a DOUBLE holding whole microseconds.
fn time_from_count(values: &[Emitted], unit: i64) -> Option<Emitted> {
    let [count] = values else { return None };
    let x = &count.sql;
    let bounds = format!("CAST(error('{ARGUMENT_REJECTED}: {FIELD_BOUNDS_ERROR}') AS TIME)");
    let time = |micros: String| format!("CAST(make_timestamp({micros}) AS TIME)");
    let sql = match count.data_type {
        data_type if small_integer(data_type) || data_type == DatabricksType::BigInt => format!(
            "(CASE WHEN {x} IS NULL THEN CAST(NULL AS TIME) WHEN {x} BETWEEN 0 AND {last} THEN {made} \
             ELSE {bounds} END)",
            last = MICROS_PER_DAY / unit - 1,
            made = time(format!("CAST({x} AS BIGINT) * {unit}")),
        ),
        DatabricksType::Decimal { scale, .. }
            if unit == MICROS_PER_SECOND && scale <= EPOCH_DECIMAL_SCALE =>
        {
            format!(
                "(CASE WHEN {x} IS NULL THEN CAST(NULL AS TIME) WHEN {x} >= 0 AND {x} < {day} THEN {made} \
                 ELSE {bounds} END)",
                day = SECONDS_PER_DAY,
                made = time(format!("CAST({x} * {unit} AS BIGINT)")),
            )
        }
        DatabricksType::Double if unit == MICROS_PER_SECOND => format!(
            "(CASE WHEN {x} IS NULL THEN CAST(NULL AS TIME) \
             WHEN isnan({x}) OR isinf({x}) THEN CAST(error('{TIME_ROUNDING_ERROR}') AS TIME) \
             WHEN trunc({x} * {NANOS_PER_SECOND}) < 0 OR trunc({x} * {NANOS_PER_SECOND}) >= {nanos_per_day} THEN {bounds} \
             WHEN CAST(trunc({x} * {NANOS_PER_SECOND}) AS BIGINT) % {NANOS_PER_MICRO} = 0 THEN {made} \
             ELSE CAST(error('{TIME_ROUNDING_ERROR}') AS TIME) END)",
            nanos_per_day = MICROS_PER_DAY * NANOS_PER_MICRO,
            made = time(format!(
                "CAST(trunc({x} * {NANOS_PER_SECOND}) AS BIGINT) // {NANOS_PER_MICRO}"
            )),
        ),
        _ => return None,
    };
    Some(typed(sql, DatabricksType::Time))
}

/// The microseconds since midnight of a TIME, as DuckDB SQL.
fn day_micros(time: &str) -> String {
    format!(
        "(CAST(hour({time}) AS BIGINT) * {} + CAST(minute({time}) AS BIGINT) * {} + microsecond({time}))",
        MICROS_PER_SECOND * SECONDS_PER_HOUR,
        MICROS_PER_SECOND * SECONDS_PER_MINUTE
    )
}

/// `TIME_TO_MICROS` or `TIME_TO_MILLIS` of a TIME: the whole units since midnight as BIGINT.
fn time_count(values: &[Emitted], unit: i64) -> Option<Emitted> {
    let [time] = values else { return None };
    (time.data_type == DatabricksType::Time).then(|| {
        let micros = day_micros(&time.sql);
        let sql = match unit {
            1 => micros,
            unit => format!("({micros} // {unit})"),
        };
        typed(sql, DatabricksType::BigInt)
    })
}

/// `TIME_TO_SECONDS` of a TIME: the seconds since midnight with their microseconds, as DECIMAL(14, 6).
fn time_seconds(values: &[Emitted]) -> Option<Emitted> {
    let [time] = values else { return None };
    (time.data_type == DatabricksType::Time).then(|| {
        typed(
            format!(
                "CAST(CAST({} AS DECIMAL(18, 0)) * CAST(0.000001 AS DECIMAL(7, 6)) AS DECIMAL(14, 6))",
                day_micros(&time.sql)
            ),
            DatabricksType::Decimal {
                precision: 14,
                scale: 6,
            },
        )
    })
}

/// `TO_TIME(x)` or `TRY_TO_TIME(x)` without a format, a cast of text to TIME: text without a `:` holds no time, so it raises or with TRY is NULL; `HH:MM:SS[.ffffff]` converts; other text raises, as no rule reads it.
fn to_time(values: &[Emitted], try_read: bool) -> Option<Emitted> {
    let [value] = values else { return None };
    if value.data_type != DatabricksType::String {
        return None;
    }
    let x = &value.sql;
    let sql = match try_read {
        true => format!(
            "(CASE WHEN {x} IS NULL OR strpos({x}, ':') = 0 THEN CAST(NULL AS TIME) \
             WHEN regexp_full_match({x}, '{PLAIN_TIME_TEXT}') THEN CAST({x} AS TIME) \
             ELSE CAST(error('{TIME_READING_ERROR}') AS TIME) END)"
        ),
        false => format!(
            "(CASE WHEN {x} IS NULL THEN CAST(NULL AS TIME) \
             WHEN regexp_full_match({x}, '{PLAIN_TIME_TEXT}') THEN CAST({x} AS TIME) \
             WHEN strpos({x}, ':') = 0 THEN CAST(error('{TIMELESS_TEXT_ERROR}') AS TIME) \
             ELSE CAST(error('{TIME_READING_ERROR}') AS TIME) END)"
        ),
    };
    Some(typed(sql, DatabricksType::Time))
}

/// `TO_UNIX_TIMESTAMP` or `UNIX_TIMESTAMP` as BIGINT seconds in the UTC session: of a timestamp truncated toward zero, as recorded; of text in the default format `yyyy-MM-dd HH:mm:ss`, where text without a `:` raises as the format needs a time; of text with the literal format `yyyy-MM-dd`, a valid date at midnight, text without a digit raising timestamp text and other text raising loudly as no rule reads it.
fn to_unix_timestamp(values: &[Emitted]) -> Option<Emitted> {
    let (value, format) = match values {
        [value] => (value, None),
        [value, format] => match &format.literal {
            Some(Literal::Text(format)) => (value, Some(format.as_str())),
            _ => return None,
        },
        _ => return None,
    };
    if value.data_type == DatabricksType::Timestamp && format.is_none() {
        return Some(typed(
            format!("(epoch_us({}) // {MICROS_PER_SECOND})", value.sql),
            DatabricksType::BigInt,
        ));
    }
    if value.data_type != DatabricksType::String {
        return None;
    }
    let x = &value.sql;
    let sql = match format {
        None | Some(DEFAULT_TIMESTAMP_FORMAT) => format!(
            "(CASE WHEN {x} IS NULL THEN CAST(NULL AS BIGINT) \
             WHEN regexp_full_match({x}, '{DEFAULT_FORMAT_TIMESTAMP_TEXT}') \
             THEN CAST(epoch(coalesce(TRY_CAST({x} AS TIMESTAMP), \
             CAST(error('{TIMESTAMP_TEXT_FRAGMENT}: {INVALID_TIMESTAMP_ERROR}') AS TIMESTAMP))) AS BIGINT) \
             WHEN strpos({x}, ':') = 0 \
             THEN CAST(error('{TIMESTAMP_TEXT_FRAGMENT}: {UNFORMATTED_TIMESTAMP_ERROR}') AS BIGINT) \
             ELSE CAST(error('{TIMESTAMP_READING_ERROR}') AS BIGINT) END)"
        ),
        Some(DATE_ONLY_FORMAT) => format!(
            "(CASE WHEN {x} IS NULL THEN CAST(NULL AS BIGINT) \
             WHEN regexp_full_match({x}, '{PLAIN_DATE_TEXT}') \
             THEN CAST(coalesce(TRY_CAST({x} AS DATE), CAST(error('{TIMESTAMP_TEXT_FRAGMENT}: {INVALID_TIMESTAMP_ERROR}') AS DATE)) \
             - DATE '{EPOCH_DATE}' AS BIGINT) * {SECONDS_PER_DAY} \
             WHEN NOT regexp_matches({x}, '[0-9]') \
             THEN CAST(error('{TIMESTAMP_TEXT_FRAGMENT}: {DIGITLESS_TIMESTAMP_ERROR}') AS BIGINT) \
             ELSE CAST(error('{TIMESTAMP_READING_ERROR}') AS BIGINT) END)"
        ),
        Some(_) => return None,
    };
    Some(typed(sql, DatabricksType::BigInt))
}

/// `PARSE_TIMESTAMP(x)` or `TRY_PARSE_TIMESTAMP(x)` without a format: a number is seconds from the epoch and must not be negative; text in `YYYY-MM-DD[ HH:MM:SS[.ffffff]]` is a timestamp, and text with no digit, other than a special datetime word, is none. A failed reading raises timestamp text, or with TRY is NULL; other text raises loudly, as no rule reads it.
fn parse_timestamp(values: &[Emitted], try_read: bool) -> Option<Emitted> {
    let [value] = values else { return None };
    let x = &value.sql;
    let failed = |message: &str| match try_read {
        true => "CAST(NULL AS TIMESTAMPTZ)".to_owned(),
        false => format!("CAST(error('{TIMESTAMP_TEXT_FRAGMENT}: {message}') AS TIMESTAMPTZ)"),
    };
    let micros = match value.data_type {
        data_type if data_type.is_integral() => {
            format!("CAST({x} AS BIGINT) * {MICROS_PER_SECOND}")
        }
        DatabricksType::Decimal { scale, .. } if scale <= EPOCH_DECIMAL_SCALE => {
            format!(
                "CAST(CAST({x} AS DECIMAL(38, {EPOCH_DECIMAL_SCALE})) * {MICROS_PER_SECOND} AS BIGINT)"
            )
        }
        DatabricksType::String => {
            let words = SPECIAL_DATETIME_WORDS
                .iter()
                .map(|word| format!("'{word}'"))
                .collect::<Vec<_>>()
                .join(", ");
            let read = match try_read {
                true => format!(
                    "coalesce(TRY_CAST({x} AS TIMESTAMPTZ), CAST(error('{TIMESTAMP_READING_ERROR}') AS TIMESTAMPTZ))"
                ),
                false => format!(
                    "coalesce(TRY_CAST({x} AS TIMESTAMPTZ), \
                     CAST(error('{TIMESTAMP_TEXT_FRAGMENT}: {INVALID_TIMESTAMP_ERROR}') AS TIMESTAMPTZ))"
                ),
            };
            return Some(typed(
                format!(
                    "(CASE WHEN {x} IS NULL THEN CAST(NULL AS TIMESTAMPTZ) \
                     WHEN regexp_full_match({x}, '{PLAIN_TIMESTAMP_TEXT}') THEN {read} \
                     WHEN NOT regexp_matches({x}, '[0-9]') AND lower(trim({x})) NOT IN ({words}) THEN {} \
                     ELSE CAST(error('{TIMESTAMP_READING_ERROR}') AS TIMESTAMPTZ) END)",
                    failed(UNPARSED_TIMESTAMP_ERROR)
                ),
                DatabricksType::Timestamp,
            ));
        }
        _ => return None,
    };
    Some(typed(
        format!(
            "(CASE WHEN {x} IS NULL THEN CAST(NULL AS TIMESTAMPTZ) WHEN {x} < 0 THEN {} \
             WHEN {x} <= {EPOCH_SECONDS_BOUND} THEN (make_timestamp({micros}) AT TIME ZONE 'UTC') \
             ELSE {epoch_raise} END)",
            failed(NEGATIVE_EPOCH_ERROR),
            epoch_raise = raised(EPOCH_RANGE_ERROR)
        ),
        DatabricksType::Timestamp,
    ))
}

/// `EXTRACT(field FROM x)`, which Databricks defines as `DATE_PART('field', x)`.
pub(crate) fn extract(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let extract = understood(payload, EXTRACT_KIND, &["this", "field", "field_quoted"])?;
    let refusal = |reason: String| refused(EXTRACT_KIND, reason);
    if flag(extract, "field_quoted") {
        return Err(refusal("no rule reads a quoted EXTRACT field".to_owned()));
    }
    let name = match member(extract, "field") {
        Value::String(name) => Some(name.as_str()),
        Value::Object(custom) if custom.len() == 1 => {
            custom.values().next().and_then(Value::as_str)
        }
        _ => None,
    };
    let Some(name) = name else {
        return Err(refusal("no rule reads this EXTRACT field".to_owned()));
    };
    let value = expression(member(extract, "this"), site)?;
    let _rule = site.log.rule(DATE_FUNCTION_RULE);
    let unit = Emitted {
        sql: quoted_text(name),
        data_type: DatabricksType::String,
        literal: Some(Literal::Text(name.to_owned())),
        srid: None,
    };
    date_part(&[unit, value.clone()]).ok_or_else(|| {
        refusal(format!(
            "no rule extracts {} from {}",
            name.to_ascii_uppercase(),
            value.data_type.name()
        ))
    })
}

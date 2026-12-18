//! DuckDB's functions over dates, times and timestamps beyond their parts: differences, truncation, day and month names, epoch counts, buckets, formatting, parsing and the values built from numbers, in a session whose time zone is UTC.

use std::cmp::Ordering;

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::datetimes::{clock, temporal_arithmetic};
use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::expressions::lists::{never_null, unless_null};
use crate::duckdb::conversion::_helpers::expressions::operators::{Arithmetic, computed};
use crate::duckdb::conversion::_helpers::expressions::strings::{is_null, known_integer};
use crate::duckdb::conversion::_helpers::expressions::temporal::{
    days_in_month, digit_value, range_error,
};
use crate::duckdb::conversion::_helpers::expressions::text::arity;
use crate::duckdb::conversion::_helpers::support::guards::doubled;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::duckdb::conversion::constants::{
    BUCKET_DAYS_ERROR, BUCKET_MONTHS_ERROR, BUCKET_PERIOD_ERROR, FEBRUARY, HOURS_PER_DAY,
    LAST_LOOKAHEAD, MARCH_TO_DECEMBER, MAX_YEAR, MICROS_PER_DAY, MICROS_PER_HOUR,
    MICROS_PER_MINUTE, MICROS_PER_SECOND, MINUTES_PER_HOUR, MONTHS_PER_YEAR, NANOSECOND_ERROR,
    NON_FINITE_INTERVAL_DIVERGENCE, PARSE_LOOSE_ERROR, PARSE_RANGE_ERROR, PARSE_REJECTED_ERROR,
    REPEAT_LOOKAHEAD_HOURS, SECONDS_PER_MINUTE, SECONDS_RANGE_ERROR, SESSION_ZONE_DIVERGENCE,
    TEMPORAL_RANGE_DIVERGENCE, TEMPORAL_RANGE_ERROR, TEMPORAL_RULE, TEXT_RAISE_DIVERGENCE,
    TIME_RANGE_ERROR, TRY_STRPTIME_FUNCTION, TRY_TEXT_REFUSAL, UNKNOWN_ZONE, UTC_ZONE,
    ZONE_NAME_DIVERGENCE, ZONE_NAME_ERROR, ZONE_NAME_TEXT,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// How `date_diff` and `date_sub` count: the boundaries crossed, or the whole units elapsed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Count {
    Boundaries,
    Whole,
}

/// The BigQuery part and the number of microseconds in one of DuckDB's units shorter than a day.
const CLOCK_UNITS: &[(&str, &str, i64)] = &[
    ("hour", "HOUR", 3_600_000_000),
    ("minute", "MINUTE", 60_000_000),
    ("second", "SECOND", 1_000_000),
    ("millisecond", "MILLISECOND", 1_000),
    ("microsecond", "MICROSECOND", 1),
];

/// The months in each of DuckDB's calendar units counted in whole months.
const MONTH_UNITS: &[(&str, i64)] = &[
    ("month", 1),
    ("quarter", 3),
    ("year", 12),
    ("decade", 120),
    ("century", 1_200),
    ("millennium", 12_000),
];

/// DuckDB's `strftime` specifiers BigQuery's FORMAT_* writes alike, and the BigQuery spelling; `%Y` pads to four digits as DuckDB's does.
const FORMAT_SPECIFIERS: &[(char, &str)] = &[
    ('a', "%a"),
    ('A', "%A"),
    ('b', "%b"),
    ('B', "%B"),
    ('d', "%d"),
    ('H', "%H"),
    ('I', "%I"),
    ('j', "%j"),
    ('m', "%m"),
    ('M', "%M"),
    ('p', "%p"),
    ('S', "%S"),
    ('u', "%u"),
    ('U', "%U"),
    ('w', "%w"),
    ('W', "%W"),
    ('y', "%y"),
    ('Y', "%E4Y"),
    ('%', "%%"),
];

/// Microseconds from 1970 to 2000-01-01, the origin of DuckDB's buckets of months.
const MONTH_ORIGIN_MICROS: i64 = 946_684_800_000_000;

/// The most days an offset may move a month bucket's origin for its buckets to start on one day of every month.
const MONTH_OFFSET_DAYS: i64 = 28;

/// Microseconds from 1970 to 2000-01-03, a Monday, the origin of DuckDB's buckets of days and less.
const DAY_ORIGIN_MICROS: i64 = 946_857_600_000_000;
/// The microseconds since 1970 of BigQuery's first and last TIMESTAMP.
pub(crate) const EPOCH_MICROS_RANGE: (i64, i64) =
    (-62_135_596_800_000_000, 253_402_300_799_999_999);

/// DuckDB's functions over dates, times and timestamps written here; `None` for any other name or arguments.
pub(crate) fn date_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if let Some(result) = built(name, args, site) {
        return Some(result);
    }
    let refused = |reason: &str| Some(Err(refused_function(name, reason.to_owned())));
    let untyped = |reason: &str| Some(Err(outside_function(name, reason.to_owned())));
    let result = match (name, args) {
        ("date_diff" | "datediff" | "date_sub" | "datesub", [part, a, b]) => {
            difference(name, part, (a, b), site)
        }
        ("date_trunc" | "datetrunc", [part, x]) => truncated(name, part, x, site),
        ("dayname" | "monthname", [x]) => named(name, x, site),
        ("last_day" | "days_in_month", [x]) => month_end(name, x, site),
        ("epoch_ms" | "epoch_us" | "epoch_ns", [x]) if calendar(x) => epoch_count(name, x, site),
        ("isinf", [x]) if calendar(x) => Ok(finite(false, x, site)),
        ("isfinite", [x]) if calendar(x) => Ok(finite(true, x, site)),
        ("date_add", [x, by]) => temporal_arithmetic(name, Arithmetic::Add, (x, by), site),
        ("strftime", [x, format]) => formatted(name, x, format, site),
        ("strptime" | "try_strptime", [text, format]) => match &format.constant {
            Some(Constant::Text(format)) => parsed(name, text, std::slice::from_ref(format), site),
            _ => Err(refused_function(
                name,
                "no rule reads a format known only when the query runs".to_owned(),
            )),
        },
        ("timezone", [z, x]) => shifted(name, (z, x), site),
        ("time_bucket", _) => bucketed(name, args, site),
        ("today" | "current_date", []) => Ok(clocked("current_date", site)),
        ("current_localtimestamp", []) => Ok(clocked("localtimestamp", site)),
        ("current_localtime", []) => Ok(clocked("localtime", site)),
        ("ago", [by]) => {
            let now = computed(
                "CURRENT_TIMESTAMP()".to_owned(),
                DuckdbType::TimestampTz,
                true,
            );
            temporal_arithmetic(name, Arithmetic::Subtract, (&now, by), site)
        }
        ("age", _) => aged(name, args, site),
        ("get_current_time", _) => {
            return refused(
                "DuckDB's get_current_time is a TIME WITH TIME ZONE, which BigQuery has no type for",
            );
        }
        ("make_time", [h, mi, s]) if integers(&[h, mi]) => made_time(name, [h, mi, s], site),
        ("make_time", [_, _, _]) => {
            return untyped(
                "DuckDB casts a non-integer hour or minute first, which no rule writes",
            );
        }
        ("date_diff" | "datediff" | "date_sub" | "datesub", _) => Err(arity(name, args.len())),
        ("date_trunc" | "datetrunc" | "date_add", _) => Err(arity(name, args.len())),
        _ => return None,
    };
    Some(result)
}

/// Whether the value is a date or a timestamp, with or without a zone.
fn calendar(x: &Emitted) -> bool {
    matches!(
        x.data_type,
        DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz
    )
}

/// The clock DuckDB's function reads, as its bare word.
fn clocked(word: &str, site: Site<'_>) -> Emitted {
    clock(word, site).unwrap_or_else(|| computed(String::new(), DuckdbType::Null, true))
}

/// The unit a part names, from a text constant; DuckDB reads the part's other spellings alike.
fn unit(name: &str, part: &Emitted) -> Result<&'static str, Refusal> {
    let Some(Constant::Text(word)) = &part.constant else {
        return Err(refused_function(
            name,
            "no rule reads a part named by text known only when the query runs".to_owned(),
        ));
    };
    let unit = match word.to_ascii_lowercase().as_str() {
        "year" | "years" | "yr" | "yrs" | "y" => "year",
        "quarter" | "quarters" => "quarter",
        "month" | "months" | "mon" | "mons" => "month",
        "week" | "weeks" | "w" => "week",
        "day" | "days" | "d" | "dayofmonth" => "day",
        "decade" | "decades" | "dec" | "decs" => "decade",
        "century" | "centuries" | "cent" | "c" => "century",
        "millennium" | "millennia" | "millenniums" | "mil" | "mils" => "millennium",
        "hour" | "hours" | "hr" | "hrs" | "h" => "hour",
        "minute" | "minutes" | "min" | "mins" | "m" => "minute",
        "second" | "seconds" | "sec" | "secs" | "s" => "second",
        "millisecond" | "milliseconds" | "ms" | "msec" | "msecs" => "millisecond",
        "microsecond" | "microseconds" | "us" | "usec" | "usecs" => "microsecond",
        _ => {
            return Err(refused_function(
                name,
                format!("no rule counts or truncates by the part `{word}`"),
            ));
        }
    };
    Ok(unit)
}

/// The value as a BigQuery DATETIME: a date at midnight, a timestamp with a zone at its UTC wall time.
fn wall(x: &Emitted, name: &str, site: Site<'_>) -> String {
    match x.data_type {
        DuckdbType::Date => format!("CAST({} AS DATETIME)", x.sql),
        DuckdbType::TimestampTz => {
            site.log.divergence(SESSION_ZONE_DIVERGENCE, name);
            format!("DATETIME({})", x.sql)
        }
        _ => x.sql.clone(),
    }
}

/// The value as a BigQuery TIMESTAMP, a date or timestamp without a zone read in UTC.
fn instant(x: &Emitted) -> String {
    match x.data_type {
        DuckdbType::TimestampTz => x.sql.clone(),
        _ => format!("TIMESTAMP({})", x.sql),
    }
}

/// `date_diff(part, a, b)` and `date_sub(part, a, b)`: the boundaries of `part` crossed from `a` to `b`, or the whole units elapsed.
fn difference(
    name: &str,
    part: &Emitted,
    (a, b): (&Emitted, &Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    let count = match name {
        "date_diff" | "datediff" => Count::Boundaries,
        _ => Count::Whole,
    };
    let unit = unit(name, part)?;
    let data_type = match (a.data_type, b.data_type) {
        (DuckdbType::Null, other) | (other, DuckdbType::Null) => other,
        (x, y) if x == y => x,
        (x, y) => {
            return Err(outside_function(
                name,
                format!(
                    "DuckDB casts a {} and a {} to one type first, which no rule writes",
                    x.name(),
                    y.name()
                ),
            ));
        }
    };
    if [a, b].iter().any(|x| x.constant == Some(Constant::Null)) {
        return Ok(constant(Constant::Null, DuckdbType::BIGINT));
    }
    let clock_unit = CLOCK_UNITS.iter().find(|(duckdb, ..)| *duckdb == unit);
    let sql = match (data_type, clock_unit, count) {
        (DuckdbType::Time, Some((_, part, _)), Count::Boundaries) => {
            format!("TIME_DIFF({}, {}, {part})", b.sql, a.sql)
        }
        (DuckdbType::Time, Some((_, _, micros)), Count::Whole) => format!(
            "DIV(TIME_DIFF({}, {}, MICROSECOND), {micros})",
            b.sql, a.sql
        ),
        (DuckdbType::Time, None, _) => {
            return Err(outside_function(
                name,
                format!("DuckDB counts no {unit} between two times"),
            ));
        }
        (DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz, _, _) => {
            calendar_difference(name, (unit, count), (a, b), site)
        }
        (other, ..) => {
            return Err(outside_function(
                name,
                format!(
                    "no rule counts the {unit}s between two {} values",
                    other.name()
                ),
            ));
        }
    };
    Ok(computed(sql, DuckdbType::BIGINT, true))
}

/// The difference between two dates or timestamps, counted as DuckDB counts it in UTC.
fn calendar_difference(
    name: &str,
    (unit, count): (&str, Count),
    (a, b): (&Emitted, &Emitted),
    site: Site<'_>,
) -> String {
    let date = a.data_type == DuckdbType::Date && b.data_type != DuckdbType::TimestampTz;
    let (x, y) = match date {
        true => (a.sql.clone(), b.sql.clone()),
        false => (wall(a, name, site), wall(b, name, site)),
    };
    let diff = match date {
        true => "DATE_DIFF",
        false => "DATETIME_DIFF",
    };
    let days = match date {
        true => format!("DATE_DIFF({y}, {x}, DAY)"),
        false => format!("DATE_DIFF(DATE({y}), DATE({x}), DAY)"),
    };
    if let Some((_, part, micros)) = CLOCK_UNITS.iter().find(|(duckdb, ..)| *duckdb == unit) {
        return match count {
            Count::Boundaries => format!(
                "DATETIME_DIFF({}, {}, {part})",
                as_wall(&y, date),
                as_wall(&x, date)
            ),
            Count::Whole if *micros == 1 => format!(
                "TIMESTAMP_DIFF({}, {}, MICROSECOND)",
                instant(b),
                instant(a)
            ),
            Count::Whole => format!("TIMESTAMP_DIFF({}, {}, {part})", instant(b), instant(a)),
        };
    }
    match (unit, count) {
        ("day", Count::Boundaries) => days,
        ("day", Count::Whole) if date => days,
        ("day", Count::Whole) => format!("TIMESTAMP_DIFF({}, {}, DAY)", instant(b), instant(a)),
        ("week", Count::Whole) if !date => format!(
            "DIV(TIMESTAMP_DIFF({}, {}, DAY), 7)",
            instant(b),
            instant(a)
        ),
        ("week", _) => format!("DIV({days}, 7)"),
        ("month" | "quarter" | "year", Count::Boundaries) => {
            format!("{diff}({y}, {x}, {})", unit.to_ascii_uppercase())
        }
        (_, Count::Boundaries) => {
            let years = MONTH_UNITS
                .iter()
                .find(|(duckdb, _)| *duckdb == unit)
                .map_or(1, |(_, months)| months / 12);
            format!("DIV(EXTRACT(YEAR FROM {y}), {years}) - DIV(EXTRACT(YEAR FROM {x}), {years})")
        }
        (_, Count::Whole) => {
            let months = MONTH_UNITS
                .iter()
                .find(|(duckdb, _)| *duckdb == unit)
                .map_or(1, |(_, months)| *months);
            let add = match date {
                true => "DATE_ADD",
                false => "DATETIME_ADD",
            };
            let whole = format!(
                "WITH(a AS {x}, b AS {y}, n AS {diff}(b, a, MONTH), CASE WHEN a <= b AND {add}(a, INTERVAL n MONTH) > b THEN n - 1 WHEN a > b AND {add}(b, INTERVAL -n MONTH) > a THEN n + 1 ELSE n END)"
            );
            match months {
                1 => whole,
                months => format!("DIV({whole}, {months})"),
            }
        }
    }
}

/// A date written as a DATETIME at midnight; any other wall time unchanged.
fn as_wall(sql: &str, date: bool) -> String {
    match date {
        true => format!("CAST({sql} AS DATETIME)"),
        false => sql.to_owned(),
    }
}

/// `date_trunc(part, x)`: a timestamp, or a timestamp with a zone truncated in UTC; DuckDB truncates a date to a timestamp.
fn truncated(name: &str, part: &Emitted, x: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    let unit = unit(name, part)?;
    let result = match x.data_type {
        DuckdbType::Date | DuckdbType::Null => DuckdbType::Timestamp,
        DuckdbType::Timestamp | DuckdbType::TimestampTz => x.data_type,
        other => {
            return Err(outside_function(
                name,
                format!("no rule truncates a {}", other.name()),
            ));
        }
    };
    if x.constant == Some(Constant::Null) {
        return Ok(constant(Constant::Null, result));
    }
    let bigquery = match unit {
        "week" => "ISOWEEK",
        "year" | "quarter" | "month" | "day" => &unit.to_ascii_uppercase(),
        clock if CLOCK_UNITS.iter().any(|(duckdb, ..)| *duckdb == clock) => {
            &clock.to_ascii_uppercase()
        }
        _ => {
            return Err(refused_function(
                name,
                format!("no rule truncates to the {unit} as DuckDB does"),
            ));
        }
    };
    let sql = match x.data_type {
        DuckdbType::Date
            if matches!(
                bigquery,
                "DAY" | "HOUR" | "MINUTE" | "SECOND" | "MILLISECOND" | "MICROSECOND"
            ) =>
        {
            format!("CAST({} AS DATETIME)", x.sql)
        }
        DuckdbType::Date => format!("DATETIME(DATE_TRUNC({}, {bigquery}))", x.sql),
        DuckdbType::Timestamp => format!("DATETIME_TRUNC({}, {bigquery})", x.sql),
        _ => {
            site.log.divergence(SESSION_ZONE_DIVERGENCE, name);
            format!("TIMESTAMP_TRUNC({}, {bigquery})", x.sql)
        }
    };
    Ok(computed(sql, result, true))
}

/// `dayname(x)` and `monthname(x)`, in English as both engines write them.
fn named(name: &str, x: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    let specifier = match name {
        "dayname" => "%A",
        _ => "%B",
    };
    let sql = match x.data_type {
        DuckdbType::Date => format!("FORMAT_DATE('{specifier}', {})", x.sql),
        DuckdbType::Timestamp => format!("FORMAT_DATETIME('{specifier}', {})", x.sql),
        DuckdbType::TimestampTz => {
            site.log.divergence(SESSION_ZONE_DIVERGENCE, name);
            format!("FORMAT_TIMESTAMP('{specifier}', {})", x.sql)
        }
        DuckdbType::Null => return Ok(constant(Constant::Null, DuckdbType::Varchar)),
        other => {
            return Err(outside_function(
                name,
                format!("no rule names the day or month of a {}", other.name()),
            ));
        }
    };
    Ok(computed(sql, DuckdbType::Varchar, true))
}

/// `last_day(x)`, a DATE, and `days_in_month(x)`, its day of the month.
fn month_end(name: &str, x: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    let data_type = match name {
        "last_day" => DuckdbType::Date,
        _ => DuckdbType::BIGINT,
    };
    let day = match x.data_type {
        DuckdbType::Date | DuckdbType::Timestamp => x.sql.clone(),
        DuckdbType::TimestampTz => {
            site.log.divergence(SESSION_ZONE_DIVERGENCE, name);
            format!("DATE({})", x.sql)
        }
        DuckdbType::Null => return Ok(constant(Constant::Null, data_type)),
        other => {
            return Err(outside_function(
                name,
                format!("no rule reads the month's last day of a {}", other.name()),
            ));
        }
    };
    let sql = match name {
        "last_day" => format!("LAST_DAY({day})"),
        _ => format!("EXTRACT(DAY FROM LAST_DAY({day}))"),
    };
    Ok(computed(sql, data_type, true))
}

/// `epoch_ms`, `epoch_us` and `epoch_ns` of a date or timestamp: units since 1970, milliseconds rounded half away from zero as DuckDB rounds them; BigQuery raises where nanoseconds pass INT64, as DuckDB does.
fn epoch_count(name: &str, x: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    if x.constant == Some(Constant::Null) {
        return Ok(constant(Constant::Null, DuckdbType::BIGINT));
    }
    let at = instant(x);
    let (sql, atomic) = match name {
        "epoch_ms" => (
            format!("CAST(ROUND(UNIX_MICROS({at}) / NUMERIC '1000') AS INT64)"),
            true,
        ),
        "epoch_us" => (format!("UNIX_MICROS({at})"), true),
        _ => (format!("UNIX_MICROS({at}) * 1000"), false),
    };
    Ok(computed(sql, DuckdbType::BIGINT, atomic))
}

/// `isinf(x)` and `isfinite(x)` of a date or timestamp: BigQuery holds no infinity, so every value it holds is finite; comparing the value with itself keeps a raise that wrote it, which BigQuery drops under IS NULL.
fn finite(finite: bool, x: &Emitted, site: Site<'_>) -> Emitted {
    let _rule = site.log.rule(TEMPORAL_RULE);
    match &x.constant {
        Some(Constant::Null) => constant(Constant::Null, DuckdbType::Boolean),
        Some(Constant::Temporal(sql)) if !sql.starts_with("ERROR") && !sql.contains("ERROR(") => {
            constant(Constant::Bool(finite), DuckdbType::Boolean)
        }
        _ => {
            let operator = if finite { "=" } else { "!=" };
            computed(
                format!("{0} {operator} {0}", x.operand()),
                DuckdbType::Boolean,
                false,
            )
        }
    }
}

/// A time zone as BigQuery SQL: UTC, or a name both engines read alike, guarded where it is known only when the query runs.
enum Zone {
    Utc,
    Named(String),
}

/// The zone `z` names: a literal both engines read alike, or text guarded to raise on any name outside `ZONE_NAME_TEXT`, which DuckDB may read otherwise.
fn zone(name: &str, z: &Emitted, site: Site<'_>) -> Result<Zone, Refusal> {
    match &z.constant {
        Some(Constant::Text(text)) if text == UTC_ZONE => Ok(Zone::Utc),
        Some(Constant::Text(text)) if zone_name(text) && text != UNKNOWN_ZONE => {
            Ok(Zone::Named(string_literal(text)))
        }
        Some(Constant::Text(text)) => Err(refused_function(
            name,
            format!("no rule shows BigQuery reads the time zone `{text}` as DuckDB does"),
        )),
        _ if z.data_type == DuckdbType::Varchar => {
            site.log.divergence(ZONE_NAME_DIVERGENCE, name);
            Ok(Zone::Named(format!(
                "IF(NOT REGEXP_CONTAINS({}, r'^({ZONE_NAME_TEXT})$'), ERROR({}), {})",
                z.sql,
                string_literal(ZONE_NAME_ERROR),
                z.sql
            )))
        }
        _ => Err(outside_function(
            name,
            format!("DuckDB reads no time zone from a {}", z.data_type.name()),
        )),
    }
}

/// Whether `text` is `Area/Place`: the area a capital then lower-case letters, each place a capital then letters and underscores.
fn zone_name(text: &str) -> bool {
    let mut parts = text.split('/');
    let area = parts.next().unwrap_or_default();
    let places: Vec<&str> = parts.collect();
    let capital = |part: &str, rest: fn(char) -> bool| {
        let mut characters = part.chars();
        characters
            .next()
            .is_some_and(|first| first.is_ascii_uppercase())
            && part.len() > 1
            && characters.all(rest)
    };
    capital(area, |c| c.is_ascii_lowercase())
        && !places.is_empty()
        && places
            .iter()
            .all(|place| capital(place, |c| c.is_ascii_alphabetic() || c == '_'))
}

/// The instant the wall time `local` names in `zone`, as DuckDB resolves it: a skipped time read with the offset before the change, as BigQuery's TIMESTAMP reads it, and a repeated time as its later instant, read with the offset in force 25 hours on, which covers every repeat in the time zone database.
fn zoned_instant(local: &str, zone: &Zone) -> String {
    match zone {
        Zone::Utc => format!("TIMESTAMP({local})"),
        Zone::Named(z) => format!(
            "WITH(d AS {local}, z AS {z}, t AS TIMESTAMP(d, z), u AS TIMESTAMP_ADD(LEAST(t, TIMESTAMP '{LAST_LOOKAHEAD}'), INTERVAL {REPEAT_LOOKAHEAD_HOURS} HOUR), \
             later AS TIMESTAMP_SUB(TIMESTAMP(d), INTERVAL DATETIME_DIFF(DATETIME(u, z), DATETIME(u), SECOND) SECOND), IF(DATETIME(later, z) = d, later, t))"
        ),
    }
}

/// The wall time of the instant `at` in `zone`.
fn wall_in(at: &str, zone: &Zone) -> String {
    match zone {
        Zone::Utc => format!("DATETIME({at})"),
        Zone::Named(z) => format!("DATETIME({at}, {z})"),
    }
}

/// `timezone(zone, x)` and `x AT TIME ZONE zone`: a timestamp's instant in the zone, or an instant's wall time there; outside UTC either can leave years 1 to 9999, where BigQuery raises.
pub(crate) fn shifted(
    name: &str,
    (z, x): (&Emitted, &Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    let data_type = match x.data_type {
        DuckdbType::Timestamp => DuckdbType::TimestampTz,
        DuckdbType::TimestampTz => DuckdbType::Timestamp,
        other => {
            return Err(outside_function(
                name,
                format!(
                    "no rule moves a {} to a time zone as DuckDB does",
                    other.name()
                ),
            ));
        }
    };
    if [z, x]
        .iter()
        .any(|arg| arg.constant == Some(Constant::Null))
    {
        return Ok(constant(Constant::Null, data_type));
    }
    let zone = zone(name, z, site)?;
    if matches!(zone, Zone::Named(_)) {
        site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, name);
    }
    let sql = match data_type {
        DuckdbType::TimestampTz => zoned_instant(&x.sql, &zone),
        _ => wall_in(&x.sql, &zone),
    };
    Ok(computed(sql, data_type, true))
}

/// Whether every argument is an integer or NULL, as DuckDB's builders take them.
fn integers(args: &[&Emitted]) -> bool {
    args.iter()
        .all(|arg| arg.data_type.is_integer() || arg.data_type == DuckdbType::Null)
}

/// DuckDB's microseconds of `seconds`: its whole seconds, and its fraction rounded to the microsecond apart; BigQuery raises outside 0 to 60, as DuckDB does.
fn second_micros(name: &str, seconds: &Emitted) -> Result<String, Refusal> {
    let seconds = &doubled(name, seconds)?;
    let known = match &seconds.constant {
        Some(Constant::Double(value)) => Some(*value),
        Some(Constant::Int(value)) => Some(*value as f64),
        _ => None,
    };
    if let Some(value) = known {
        if !(0.0..=60.0).contains(&value) {
            return Err(refused_function(
                name,
                "DuckDB raises on seconds outside 0 to 60".to_owned(),
            ));
        }
        let whole = value.trunc();
        let micros = whole as i64 * MICROS_PER_SECOND + ((value - whole) * 1e6).round() as i64;
        return Ok(micros.to_string());
    }
    let s = match seconds.data_type {
        DuckdbType::Double => seconds.operand(),
        data_type if data_type.is_integer() => format!("CAST({} AS FLOAT64)", seconds.sql),
        other => {
            return Err(outside_function(
                name,
                format!("no rule reads seconds from a {}", other.name()),
            ));
        }
    };
    Ok(format!(
        "IF(NOT {s} BETWEEN 0 AND 60, ERROR({}), CAST(TRUNC({s}) AS INT64) * 1000000 + CAST(ROUND(({s} - TRUNC({s})) * 1000000) AS INT64))",
        string_literal(SECONDS_RANGE_ERROR)
    ))
}

/// `age(a, b)`: the interval DuckDB counts from `b` to `a` field by field, borrowing a day from the time of day and the earlier value's month's days, negative where `a` is earlier; `age(x)` counts from today's midnight. A TIMESTAMPTZ's fields are read in the session's zone, UTC.
fn aged(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    let today = computed(
        "DATETIME(CURRENT_DATE())".to_owned(),
        DuckdbType::Timestamp,
        true,
    );
    let (a, b) = match args {
        [x] => (&today, x),
        [a, b] => (a, b),
        _ => return Err(arity(name, args.len())),
    };
    let kinds: Vec<DuckdbType> = args
        .iter()
        .map(|arg| arg.data_type)
        .filter(|data_type| *data_type != DuckdbType::Null)
        .collect();
    let zoned = match kinds.as_slice() {
        [] | [DuckdbType::Timestamp] | [DuckdbType::Timestamp, DuckdbType::Timestamp] => false,
        [DuckdbType::TimestampTz] | [DuckdbType::TimestampTz, DuckdbType::TimestampTz] => true,
        _ => {
            return Err(outside_function(
                name,
                "no rule converts age other than of TIMESTAMPs or of TIMESTAMPTZs, which DuckDB casts between first".to_owned(),
            ));
        }
    };
    if args.iter().any(is_null) {
        return Ok(constant(Constant::Null, DuckdbType::Interval));
    }
    if zoned {
        site.log.divergence(SESSION_ZONE_DIVERGENCE, name);
    }
    let wall = |x: &Emitted| match x.data_type {
        DuckdbType::TimestampTz => format!("DATETIME({})", x.sql),
        _ => x.sql.clone(),
    };
    let (wa, wb) = (wall(a), wall(b));
    let [hi, lo, t, d, span] = ["hi", "lo", "t", "d", "span"].map(|base| site.scope.fresh(base));
    let sql = format!(
        "WITH({hi} AS GREATEST({wa}, {wb}), {lo} AS LEAST({wa}, {wb}), \
         {t} AS TIME_DIFF(TIME({hi}), TIME({lo}), MICROSECOND), \
         {d} AS EXTRACT(DAY FROM {hi}) - EXTRACT(DAY FROM {lo}) - IF({t} < 0, 1, 0), \
         {span} AS MAKE_INTERVAL(month => DATE_DIFF(DATE({hi}), DATE({lo}), MONTH) - IF({d} < 0, 1, 0), \
         day => IF({d} < 0, {d} + EXTRACT(DAY FROM LAST_DAY(DATE({lo}))), {d})) \
         + INTERVAL IF({t} < 0, {t} + {MICROS_PER_DAY}, {t}) MICROSECOND, \
         IF({wa} < {wb}, -{span}, {span}))"
    );
    Ok(computed(sql, DuckdbType::Interval, true))
}

/// `make_time(hour, minute, seconds)`: the microseconds of the day DuckDB adds up, raising where DuckDB does and on exactly 24:00:00, which BigQuery's TIME cannot hold; folded where every field is known.
fn made_time(name: &str, fields: [&Emitted; 3], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    let [h, mi, s] = fields;
    if fields.iter().any(|field| is_null(field)) {
        return Ok(constant(Constant::Null, DuckdbType::Time));
    }
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, name);
    let micros = second_micros(name, s)?;
    if let (Some(hour), Some(minute), Ok(micros)) =
        (known_integer(h), known_integer(mi), micros.parse::<i128>())
    {
        let total = (hour * MINUTES_PER_HOUR as i128 + minute)
            * (SECONDS_PER_MINUTE * MICROS_PER_SECOND) as i128
            + micros;
        let fields_fit = (0..=HOURS_PER_DAY as i128).contains(&hour)
            && (0..MINUTES_PER_HOUR as i128).contains(&minute);
        let sql = match (fields_fit, total.cmp(&(MICROS_PER_DAY as i128))) {
            (true, Ordering::Less) => format!("TIME '{}'", civil(total as i64).1),
            (true, Ordering::Equal) => range_error(DuckdbType::Time, TEMPORAL_RANGE_ERROR),
            _ => range_error(DuckdbType::Time, TIME_RANGE_ERROR),
        };
        return Ok(computed(sql, DuckdbType::Time, true));
    }
    let raise = range_error(DuckdbType::Time, TIME_RANGE_ERROR);
    let (seconds_known, seconds_zero) = match micros.parse::<i64>() {
        Ok(0) => (true, true),
        Ok(_) => (true, false),
        Err(_) => (false, false),
    };
    let ranges = [(h, HOURS_PER_DAY), (mi, MINUTES_PER_HOUR - 1)];
    let known_outside = ranges.iter().any(|(field, last)| {
        known_integer(field).is_some_and(|value| !(0..=i128::from(*last)).contains(&value))
    });
    let checks: Vec<String> = ranges
        .iter()
        .filter(|(field, _)| known_integer(field).is_none())
        .map(|(field, last)| format!("{} BETWEEN 0 AND {last}", field.sql))
        .collect();
    let terms: Vec<String> = [(h, MICROS_PER_HOUR), (mi, MICROS_PER_MINUTE)]
        .iter()
        .filter(|(field, _)| !matches!(known_integer(field), Some(0)))
        .map(|(field, scale)| format!("{} * {scale}", field.operand()))
        .chain((!seconds_zero).then_some(micros))
        .collect();
    let t = site.scope.fresh("t");
    let past = match checks.is_empty() {
        true => format!("{t} > {MICROS_PER_DAY}"),
        false => format!("NOT ({}) OR {t} > {MICROS_PER_DAY}", checks.join(" AND ")),
    };
    let sql = match known_outside {
        true => raise,
        false => format!(
            "WITH({t} AS {total}, CASE WHEN {past} THEN {raise} WHEN {t} = {MICROS_PER_DAY} THEN {midnight} ELSE TIME_ADD(TIME '00:00:00', INTERVAL {t} MICROSECOND) END)",
            total = terms.join(" + "),
            midnight = range_error(DuckdbType::Time, TEMPORAL_RANGE_ERROR),
        ),
    };
    let value = computed(sql, DuckdbType::Time, true);
    match known_outside || !seconds_known {
        true => Ok(unless_null(&[h, mi, s], value, site)),
        false => Ok(value),
    }
}

/// The wall time `make_timestamp(year, month, day, hour, minute, seconds)` builds, with BigQuery's own raise where a field leaves its range.
fn wall_time(name: &str, fields: [&Emitted; 6]) -> Result<String, Refusal> {
    let [y, m, d, h, mi, s] = fields;
    if !integers(&[y, m, d, h, mi]) {
        return Err(outside_function(
            name,
            "DuckDB casts a non-integer date or time field first, which no rule writes".to_owned(),
        ));
    }
    let micros = second_micros(name, s)?;
    let base = format!(
        "DATETIME({}, {}, {}, {}, {}, 0)",
        y.sql, m.sql, d.sql, h.sql, mi.sql
    );
    Ok(match micros.as_str() {
        "0" => base,
        _ => format!("DATETIME_ADD({base}, INTERVAL {micros} MICROSECOND)"),
    })
}

/// DuckDB's builders of dates and timestamps from numbers, and `to_timestamp` of epoch seconds.
fn built(name: &str, args: &[Emitted], site: Site<'_>) -> Option<Result<Emitted, Refusal>> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    let data_type = match name {
        "make_date" => DuckdbType::Date,
        "make_timestamptz" | "to_timestamp" => DuckdbType::TimestampTz,
        "make_timestamp" | "make_timestamp_ms" | "make_timestamp_ns" => DuckdbType::Timestamp,
        _ => return None,
    };
    if args.iter().any(|arg| arg.constant == Some(Constant::Null)) {
        return Some(Ok(constant(Constant::Null, data_type)));
    }
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, name);
    let untyped = |reason: &str| Some(Err(outside_function(name, reason.to_owned())));
    let sql = match (name, args) {
        ("make_date", [y, m, d]) if integers(&[y, m, d]) => {
            format!("DATE({}, {}, {})", y.sql, m.sql, d.sql)
        }
        ("make_timestamp" | "make_timestamptz", [micros]) if integers(&[micros]) => {
            let at = format!("TIMESTAMP_MICROS({})", micros.sql);
            match data_type {
                DuckdbType::Timestamp => format!("DATETIME({at})"),
                _ => at,
            }
        }
        ("make_timestamp_ms", [millis]) if integers(&[millis]) => {
            format!("DATETIME(TIMESTAMP_MILLIS({}))", millis.sql)
        }
        ("make_timestamp_ns", [nanos]) if integers(&[nanos]) => format!(
            "DATETIME(TIMESTAMP_MICROS(IF(MOD({0}, 1000) != 0, ERROR({1}), DIV({0}, 1000))))",
            nanos.sql,
            string_literal(NANOSECOND_ERROR)
        ),
        ("make_timestamp", [y, m, d, h, mi, s]) => match wall_time(name, [y, m, d, h, mi, s]) {
            Ok(sql) => sql,
            Err(refusal) => return Some(Err(refusal)),
        },
        ("make_timestamptz", [y, m, d, h, mi, s, rest @ ..]) if rest.len() <= 1 => {
            let local = match wall_time(name, [y, m, d, h, mi, s]) {
                Ok(sql) => sql,
                Err(refusal) => return Some(Err(refusal)),
            };
            let zone = match rest {
                [z] => match zone(name, z, site) {
                    Ok(zone) => zone,
                    Err(refusal) => return Some(Err(refusal)),
                },
                _ => {
                    site.log.divergence(SESSION_ZONE_DIVERGENCE, name);
                    Zone::Utc
                }
            };
            zoned_instant(&local, &zone)
        }
        ("to_timestamp", [seconds]) if seconds.data_type.is_numeric() => {
            let seconds = match doubled(name, seconds) {
                Ok(seconds) => seconds,
                Err(refusal) => return Some(Err(refusal)),
            };
            if let Some(Constant::Double(value)) = seconds.constant
                && value.is_finite()
            {
                let micros = (value * 1e6).round_ties_even();
                let (low, high) = (EPOCH_MICROS_RANGE.0 as f64, EPOCH_MICROS_RANGE.1 as f64);
                let sql = match micros >= low && micros <= high {
                    true => {
                        let (date, clock) = civil(micros as i64);
                        format!("TIMESTAMP '{date} {clock}+00'")
                    }
                    false => range_error(data_type, TEMPORAL_RANGE_ERROR),
                };
                return Some(Ok(computed(sql, data_type, true)));
            }
            site.log.divergence(NON_FINITE_INTERVAL_DIVERGENCE, name);
            let s = seconds.operand();
            format!(
                "TIMESTAMP_MICROS(CAST(ROUND(CAST({s} * 1000000 AS BIGNUMERIC), 0, 'ROUND_HALF_EVEN') AS INT64))"
            )
        }
        (
            "make_date" | "make_timestamp" | "make_timestamptz" | "make_timestamp_ms"
            | "make_timestamp_ns" | "to_timestamp",
            _,
        ) => {
            return untyped("no rule builds this value from these arguments as DuckDB does");
        }
        _ => return None,
    };
    Some(Ok(computed(sql, data_type, true)))
}

/// `strftime(x, format)`: the format's pieces written by BigQuery's FORMAT_DATE, FORMAT_DATETIME or FORMAT_TIMESTAMP, a year and an ISO year padded to four digits as DuckDB pads them.
fn formatted(
    name: &str,
    x: &Emitted,
    format: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    let Some(Constant::Text(text)) = &format.constant else {
        return Err(refused_function(
            name,
            "no rule reads a format known only when the query runs".to_owned(),
        ));
    };
    let zoned = x.data_type == DuckdbType::TimestampTz;
    let function = match x.data_type {
        DuckdbType::Date => "FORMAT_DATE",
        DuckdbType::Timestamp => "FORMAT_DATETIME",
        DuckdbType::TimestampTz => "FORMAT_TIMESTAMP",
        DuckdbType::Null => return Ok(constant(Constant::Null, DuckdbType::Varchar)),
        other => {
            return Err(outside_function(
                name,
                format!("no rule formats a {}", other.name()),
            ));
        }
    };
    if zoned {
        site.log.divergence(SESSION_ZONE_DIVERGENCE, name);
    }
    let mut pieces: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut rest = text.as_str();
    while let Some(character) = rest.chars().next() {
        rest = &rest[character.len_utf8()..];
        if character != '%' {
            current.push(character);
            continue;
        }
        let specifier = rest.chars().next().unwrap_or(' ');
        rest = rest.get(specifier.len_utf8()..).unwrap_or_default();
        match (specifier, zoned) {
            ('S', _) if rest.starts_with(".%f") => {
                current.push_str("%E6S");
                rest = &rest[3..];
            }
            ('z', true) => current.push_str("+00"),
            ('Z', true) => current.push_str(UTC_ZONE),
            ('G', _) => {
                if !current.is_empty() {
                    pieces.push(format!(
                        "{function}({}, {})",
                        string_literal(&current),
                        x.sql
                    ));
                    current.clear();
                }
                pieces.push(format!("LPAD({function}('%G', {}), 4, '0')", x.sql));
            }
            (specifier, _) => match FORMAT_SPECIFIERS
                .iter()
                .find(|(duckdb, _)| *duckdb == specifier)
            {
                Some((_, bigquery)) => current.push_str(bigquery),
                None => {
                    return Err(refused_function(
                        name,
                        format!("no rule writes the specifier `%{specifier}` as DuckDB does"),
                    ));
                }
            },
        }
    }
    if !current.is_empty() || pieces.is_empty() {
        pieces.push(format!(
            "{function}({}, {})",
            string_literal(&current),
            x.sql
        ));
    }
    let sql = match pieces.as_slice() {
        [one] => one.clone(),
        many => format!("CONCAT({})", many.join(", ")),
    };
    Ok(computed(sql, DuckdbType::Varchar, true))
}

/// One `strptime` format as regular expressions and BigQuery's format: text of the strict shape both engines read alike, text DuckDB may read loosely, and whether it reads an offset.
struct Pattern {
    strict: String,
    loose: String,
    bigquery: String,
    zoned: bool,
}

/// The pattern of a DuckDB format made of `%Y %m %d %H %M %S %z` and literal characters; `None` for any other.
fn pattern(format: &str) -> Option<Pattern> {
    let mut strict = String::new();
    let mut loose = String::new();
    let mut zoned = false;
    let mut characters = format.chars();
    while let Some(character) = characters.next() {
        let (exact, lenient) = match character {
            '%' => match characters.next()? {
                'Y' => (
                    "(000[1-9]|00[1-9][0-9]|0[1-9][0-9]{2}|[1-9][0-9]{3})",
                    "-?[0-9]+",
                ),
                'm' => ("(0[1-9]|1[0-2])", "[0-9]{1,2}"),
                'd' => ("(0[1-9]|[12][0-9]|3[01])", "[0-9]{1,2}"),
                'H' => ("([01][0-9]|2[0-3])", "[0-9]{1,2}"),
                'M' | 'S' => ("[0-5][0-9]", "[0-9]{1,2}"),
                'z' => {
                    zoned = true;
                    ("[+-]([01][0-9]|2[0-3])[0-5][0-9]", "\\S*")
                }
                _ => return None,
            },
            ' ' => (" ", "\\s+"),
            '\'' | '\\' => return None,
            other if other.is_ascii_alphanumeric() => {
                strict.push(other);
                loose.push(other);
                continue;
            }
            other => {
                let escaped = format!("\\{other}");
                strict.push_str(&escaped);
                loose.push_str(&escaped);
                continue;
            }
        };
        strict.push_str(exact);
        loose.push_str(lenient);
    }
    Some(Pattern {
        strict: format!("^{strict}$"),
        loose: format!("^\\s*{loose}\\s*$"),
        bigquery: format.to_owned(),
        zoned,
    })
}

/// `strptime(text, formats)` and `try_strptime(text, formats)`: text of a format's strict shape parsed by BigQuery, which reads it as DuckDB does; text DuckDB may read only loosely raises, and so does text neither reads. `try_strptime` converts only known text, since DuckDB returns NULL for text it cannot read, where the strict and loose shapes cannot tell which.
pub(crate) fn parsed(
    name: &str,
    text: &Emitted,
    formats: &[String],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    let patterns = formats
        .iter()
        .map(|format| pattern(format))
        .collect::<Option<Vec<Pattern>>>()
        .ok_or_else(|| {
            refused_function(
                name,
                "no rule shows BigQuery parses this format as DuckDB does".to_owned(),
            )
        })?;
    let zoned = patterns.first().is_some_and(|pattern| pattern.zoned);
    if patterns.is_empty() || patterns.iter().any(|pattern| pattern.zoned != zoned) {
        return Err(refused_function(
            name,
            "no rule parses formats that differ in reading an offset".to_owned(),
        ));
    }
    let (data_type, parse) = match zoned {
        true => (DuckdbType::TimestampTz, "SAFE.PARSE_TIMESTAMP"),
        false => (DuckdbType::Timestamp, "SAFE.PARSE_DATETIME"),
    };
    match text.data_type {
        DuckdbType::Null => return Ok(constant(Constant::Null, data_type)),
        DuckdbType::Varchar => {}
        other => {
            return Err(outside_function(
                name,
                format!("DuckDB parses no {}", other.name()),
            ));
        }
    }
    if let (Some(Constant::Text(value)), [first, ..]) = (&text.constant, formats)
        && let Some(parsed) = literal_parse(value, first)
    {
        match (parsed, name == TRY_STRPTIME_FUNCTION) {
            (Some(sql), _) => return Ok(computed(sql, data_type, true)),
            (None, false) => {
                return Ok(computed(
                    range_error(data_type, PARSE_RANGE_ERROR),
                    data_type,
                    true,
                ));
            }
            (None, true) if formats.len() == 1 => return Ok(constant(Constant::Null, data_type)),
            (None, true) => {}
        }
    }
    if name == TRY_STRPTIME_FUNCTION {
        return Err(refused_function(name, TRY_TEXT_REFUSAL.to_owned()));
    }
    site.log.divergence(TEXT_RAISE_DIVERGENCE, name);
    let raise = |message: &str| range_error(data_type, message);
    let mut chain = raise(PARSE_REJECTED_ERROR);
    for (index, pattern) in patterns.iter().enumerate().rev() {
        let parsed = format!("{parse}({}, s)", string_literal(&pattern.bigquery));
        let hit = format!(
            "WITH(p{index} AS {parsed}, IF(p{index} IS NULL, {}, p{index}))",
            raise(PARSE_RANGE_ERROR)
        );
        chain = format!(
            "IF(REGEXP_CONTAINS(s, r'{}'), {hit}, IF(REGEXP_CONTAINS(s, r'{}'), {}, {chain}))",
            pattern.strict,
            pattern.loose,
            raise(PARSE_LOOSE_ERROR)
        );
    }
    Ok(computed(
        format!("WITH(s AS {}, IF(s IS NULL, NULL, {chain}))", text.sql),
        data_type,
        true,
    ))
}

/// The date and time `micros` after 1970 as `YYYY-MM-DD HH:MM:SS[.ffffff]`, in the proleptic Gregorian calendar.
fn civil(micros: i64) -> (String, String) {
    let days = micros.div_euclid(MICROS_PER_DAY);
    let clock = micros.rem_euclid(MICROS_PER_DAY);
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < MARCH_TO_DECEMBER {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= i64::from(FEBRUARY));
    let seconds = clock / MICROS_PER_SECOND;
    let fraction = match clock % MICROS_PER_SECOND {
        0 => String::new(),
        rest => format!(".{rest:06}").trim_end_matches('0').to_owned(),
    };
    (
        format!("{year:04}-{month:02}-{day:02}"),
        format!(
            "{:02}:{:02}:{:02}{fraction}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        ),
    )
}

/// `time_bucket(width, x[, offset or origin])` with a width known when the query converts: BigQuery's DATE_BUCKET, DATETIME_BUCKET or TIMESTAMP_BUCKET from DuckDB's origin, moved by the offset.
fn bucketed(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    let refused = |reason: &str| Err(refused_function(name, reason.to_owned()));
    let (width, x, third) = match args {
        [width, x] => (width, x, None),
        [width, x, third] => (width, x, Some(third)),
        _ => return Err(arity(name, args.len())),
    };
    let Some(Constant::Interval(span)) = width.constant else {
        return match (width.data_type, third) {
            (DuckdbType::Interval, None) => runtime_bucket(name, width, x, site),
            _ => refused(
                "no rule buckets by a width known only when the query runs from an offset or origin",
            ),
        };
    };
    let months = span.months != 0;
    if span.months < 0
        || span.days < 0
        || span.micros < 0
        || (months && (span.days != 0 || span.micros != 0))
    {
        return refused(
            "DuckDB raises on a width that is not positive or mixes months with days or time",
        );
    }
    let width_micros = span.days * MICROS_PER_DAY + span.micros;
    if !months && width_micros == 0 {
        return refused("DuckDB raises on a width that is not positive");
    }
    if [width, x]
        .into_iter()
        .chain(third)
        .any(|arg| arg.constant == Some(Constant::Null))
    {
        return Ok(constant(Constant::Null, x.data_type));
    }
    if let Some(z) = third
        && matches!(z.constant, Some(Constant::Text(_)))
        && x.data_type == DuckdbType::TimestampTz
        && !months
        && span.days == 1
        && span.micros == 0
    {
        let zone = zone(name, z, site)?;
        site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, name);
        let midnight = format!("DATETIME_TRUNC({}, DAY)", wall_in(&x.sql, &zone));
        return Ok(computed(zoned_instant(&midnight, &zone), x.data_type, true));
    }
    let base = match months {
        true => MONTH_ORIGIN_MICROS,
        false => DAY_ORIGIN_MICROS,
    };
    let origin = match third.map(|third| (third.data_type, &third.constant)) {
        None => Some(base),
        Some((DuckdbType::Interval, Some(Constant::Interval(offset))))
            if offset.months == 0
                && offset.days >= 0
                && offset.micros >= 0
                && (!months || (offset.micros == 0 && offset.days < MONTH_OFFSET_DAYS)) =>
        {
            Some(base + offset.days * MICROS_PER_DAY + offset.micros)
        }
        Some((data_type, _))
            if !months && data_type == x.data_type && data_type != DuckdbType::TimestampTz =>
        {
            None
        }
        _ => {
            return refused("no rule buckets from this offset, origin or time zone as DuckDB does");
        }
    };
    let interval = match (months, span.micros) {
        (true, _) => format!("INTERVAL {} MONTH", span.months),
        (false, 0) => format!("INTERVAL {} DAY", span.days),
        (false, _) if width_micros % MICROS_PER_SECOND == 0 => {
            format!("INTERVAL {} SECOND", width_micros / MICROS_PER_SECOND)
        }
        (false, _) => format!("INTERVAL {width_micros} MICROSECOND"),
    };
    let whole_days =
        (months || span.micros == 0) && origin.is_none_or(|at| at % MICROS_PER_DAY == 0);
    let (date, clock) = civil(origin.unwrap_or_default());
    let origin_sql = |kind: &str| match (origin, third) {
        (None, Some(third)) => third.sql.clone(),
        _ => match kind {
            "DATE" => format!("DATE '{date}'"),
            "TIMESTAMP" => format!("TIMESTAMP '{date} {clock}+00'"),
            _ => format!("DATETIME '{date} {clock}'"),
        },
    };
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, name);
    let sql = match x.data_type {
        DuckdbType::Date if whole_days => {
            format!("DATE_BUCKET({}, {interval}, {})", x.sql, origin_sql("DATE"))
        }
        DuckdbType::Date if origin.is_some() => format!(
            "DATE(DATETIME_BUCKET(CAST({} AS DATETIME), {interval}, {}))",
            x.sql,
            origin_sql("DATETIME")
        ),
        DuckdbType::Timestamp => format!(
            "DATETIME_BUCKET({}, {interval}, {})",
            x.sql,
            origin_sql("DATETIME")
        ),
        DuckdbType::TimestampTz if months => {
            site.log.divergence(SESSION_ZONE_DIVERGENCE, name);
            format!(
                "TIMESTAMP(DATETIME_BUCKET(DATETIME({}), {interval}, {}))",
                x.sql,
                origin_sql("DATETIME")
            )
        }
        DuckdbType::TimestampTz => {
            site.log.divergence(SESSION_ZONE_DIVERGENCE, name);
            format!(
                "TIMESTAMP_BUCKET({}, {interval}, {})",
                x.sql,
                origin_sql("TIMESTAMP")
            )
        }
        other => {
            return Err(outside_function(
                name,
                format!("no rule buckets a {} with this origin", other.name()),
            ));
        }
    };
    Ok(computed(sql, x.data_type, true))
}

/// `time_bucket(width, x)` of a width known only when the query runs: by its microseconds from 2000-01-03 where it has no months, by its months from 2000-01-01 where it has only months, raising as DuckDB does on any other width; a TIMESTAMPTZ's width may not mix days with time, as DuckDB's ICU buckets read days on the calendar.
fn runtime_bucket(
    name: &str,
    width: &Emitted,
    x: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [w, m, d, p, u] = ["w", "m", "d", "p", "u"].map(|base| site.scope.fresh(base));
    let (by_micros, by_months) = match x.data_type {
        DuckdbType::Date => (
            format!(
                "DATE(DATETIME_BUCKET(CAST({} AS DATETIME), INTERVAL {u} MICROSECOND, DATETIME '2000-01-03 00:00:00'))",
                x.sql
            ),
            format!(
                "DATE_BUCKET({}, INTERVAL {m} MONTH, DATE '2000-01-01')",
                x.sql
            ),
        ),
        DuckdbType::Timestamp => (
            format!(
                "DATETIME_BUCKET({}, INTERVAL {u} MICROSECOND, DATETIME '2000-01-03 00:00:00')",
                x.sql
            ),
            format!(
                "DATETIME_BUCKET({}, INTERVAL {m} MONTH, DATETIME '2000-01-01 00:00:00')",
                x.sql
            ),
        ),
        DuckdbType::TimestampTz => {
            site.log.divergence(SESSION_ZONE_DIVERGENCE, name);
            (
                format!(
                    "TIMESTAMP_BUCKET({}, INTERVAL {u} MICROSECOND, TIMESTAMP '2000-01-03 00:00:00+00')",
                    x.sql
                ),
                format!(
                    "TIMESTAMP(DATETIME_BUCKET(DATETIME({}), INTERVAL {m} MONTH, DATETIME '2000-01-01 00:00:00'))",
                    x.sql
                ),
            )
        }
        other => {
            return Err(outside_function(
                name,
                format!("no rule buckets a {}", other.name()),
            ));
        }
    };
    if [width, x].into_iter().any(is_null) {
        return Ok(constant(Constant::Null, x.data_type));
    }
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, name);
    let raise = |message: &str| range_error(x.data_type, message);
    let mut nulls: Vec<String> = Vec::new();
    if !never_null(width, site) {
        nulls.push(format!("{w} IS NULL"));
    }
    if !never_null(x, site) {
        nulls.push(format!("{} IS NULL", x.operand()));
    }
    let null_arm = match nulls.is_empty() {
        true => String::new(),
        false => format!("WHEN {} THEN NULL ", nulls.join(" OR ")),
    };
    let period = raise(BUCKET_PERIOD_ERROR);
    let arms = match x.data_type {
        DuckdbType::TimestampTz => format!(
            "WHEN {m} = 0 AND ({d} = 0 OR {p} = 0) AND {u} > 0 THEN {by_micros} WHEN {m} > 0 AND {d} = 0 AND {p} = 0 THEN {by_months} \
             WHEN {m} = 0 AND ({d} = 0 OR {p} = 0) OR {d} = 0 AND {p} = 0 THEN {period} WHEN {m} = 0 THEN {days}",
            days = raise(BUCKET_DAYS_ERROR),
        ),
        _ => format!(
            "WHEN {m} = 0 AND {u} > 0 THEN {by_micros} WHEN {m} > 0 AND {d} = 0 AND {p} = 0 THEN {by_months} \
             WHEN {m} = 0 OR {d} = 0 AND {p} = 0 THEN {period}"
        ),
    };
    let sql = format!(
        "WITH({w} AS {width}, {m} AS 12 * EXTRACT(YEAR FROM {w}) + EXTRACT(MONTH FROM {w}), {d} AS EXTRACT(DAY FROM {w}), \
         {p} AS EXTRACT(HOUR FROM {w}) * {MICROS_PER_HOUR} + EXTRACT(MINUTE FROM {w}) * {MICROS_PER_MINUTE} + EXTRACT(SECOND FROM {w}) * {MICROS_PER_SECOND} + EXTRACT(MICROSECOND FROM {w}), \
         {u} AS {d} * {MICROS_PER_DAY} + {p}, CASE {null_arm}{arms} ELSE {mixed} END)",
        width = width.sql,
        mixed = raise(BUCKET_MONTHS_ERROR),
    );
    Ok(computed(sql, x.data_type, true))
}

/// The literal `text` parses to under a format naming a full date: a DATETIME or TIMESTAMP literal, or `Some(None)` where its fields fit the format but no calendar day; `None` for text of any other shape or another format.
fn literal_parse(text: &str, format: &str) -> Option<Option<String>> {
    let kind = if format.contains("%z") {
        "TIMESTAMP"
    } else {
        "DATETIME"
    };
    Some(parsed_stamp(text, format)?.map(|stamp| format!("{kind} '{stamp}'")))
}

/// Read a complete fixed-width calendar format, retaining an explicit offset.
pub(crate) fn parsed_stamp(text: &str, format: &str) -> Option<Option<String>> {
    if !["%Y", "%m", "%d"]
        .iter()
        .all(|field| format.contains(field))
    {
        return None;
    }
    let mut fields = [0i64; 6];
    let mut offset: Option<String> = None;
    let mut rest = text;
    let mut characters = format.chars();
    let take = |rest: &mut &str, width: usize| -> Option<i64> {
        let value = digit_value(rest.get(..width)?)?;
        *rest = &rest[width..];
        Some(value)
    };
    while let Some(character) = characters.next() {
        let (index, width) = match character {
            '%' => match characters.next()? {
                'Y' => (0, 4),
                'm' => (1, 2),
                'd' => (2, 2),
                'H' => (3, 2),
                'M' => (4, 2),
                'S' => (5, 2),
                'z' => {
                    let sign = rest
                        .chars()
                        .next()
                        .filter(|sign| matches!(sign, '+' | '-'))?;
                    rest = &rest[1..];
                    let hours = take(&mut rest, 2)?;
                    let minutes = take(&mut rest, 2)?;
                    if hours >= HOURS_PER_DAY || minutes >= MINUTES_PER_HOUR {
                        return None;
                    }
                    offset = Some(format!("{sign}{hours:02}:{minutes:02}"));
                    continue;
                }
                _ => return None,
            },
            literal => {
                rest = rest.strip_prefix(literal)?;
                continue;
            }
        };
        fields[index] = take(&mut rest, width)?;
    }
    let [year, month, day, hour, minute, second] = fields;
    let clock_fits =
        hour < HOURS_PER_DAY && minute < MINUTES_PER_HOUR && second < SECONDS_PER_MINUTE;
    if !rest.is_empty()
        || year < 1
        || !(1..=MONTHS_PER_YEAR).contains(&month)
        || day < 1
        || !clock_fits
    {
        return None;
    }
    let edge_year = year == 1 || year == i64::from(MAX_YEAR);
    if offset.is_some() && edge_year {
        return None;
    }
    let month_days = match (i32::try_from(year), u32::try_from(month)) {
        (Ok(year), Ok(month)) => i64::from(days_in_month(year, month)),
        (Err(_), _) | (_, Err(_)) => return None,
    };
    if day > month_days {
        return Some(None);
    }
    let stamp = format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}");
    Some(Some(match offset {
        Some(offset) => format!("{stamp}{offset}"),
        None => stamp,
    }))
}

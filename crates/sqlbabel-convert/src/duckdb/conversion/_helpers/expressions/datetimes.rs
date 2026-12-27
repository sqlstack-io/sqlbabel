//! Dates, times and timestamps: their parts, arithmetic, casts between them and the clock, in a session whose time zone is UTC.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::date_functions::date_function;
use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::intervals::{
    interval_function, interval_sum,
};
use crate::duckdb::conversion::_helpers::expressions::operators::{Arithmetic, computed, infix};
use crate::duckdb::conversion::_helpers::expressions::text::arity;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::interval_sql;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, outside, outside_function, refused_function, understood,
};
use crate::duckdb::conversion::constants::{
    CUSTOM_FIELD, EPOCH_PART, MICROS_PER_DAY, SESSION_ZONE_DIVERGENCE, TEMPORAL_RANGE_DIVERGENCE,
    TEMPORAL_RULE,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted, Span};

/// DuckDB's functions reading one part of a date, time, timestamp or interval.
const PART_FUNCTIONS: &[&str] = &[
    "year",
    "month",
    "day",
    "dayofmonth",
    "dayofweek",
    "weekday",
    "dayofyear",
    "decade",
    "century",
    "millennium",
    "era",
    "hour",
    "minute",
    "second",
    "millisecond",
    "microsecond",
    "epoch",
    "isodow",
    "isoyear",
    "julian",
    "quarter",
    "week",
    "weekofyear",
    "yearweek",
    "timezone",
    "timezone_hour",
    "timezone_minute",
];

/// The part DuckDB names by `word`, in its canonical spelling; `None` for a word it does not read.
fn canonical_part(word: &str) -> Option<&'static str> {
    match word.to_ascii_lowercase().as_str() {
        "year" | "years" | "yr" | "yrs" | "y" => Some("year"),
        "month" | "months" | "mon" | "mons" => Some("month"),
        "day" | "days" | "d" | "dayofmonth" => Some("day"),
        "decade" | "decades" | "dec" | "decs" => Some("decade"),
        "century" | "centuries" | "cent" | "c" => Some("century"),
        "millennium" | "millennia" | "millenniums" | "mil" | "mils" => Some("millennium"),
        "microsecond" | "microseconds" | "us" | "usec" | "usecs" => Some("microsecond"),
        "millisecond" | "milliseconds" | "ms" | "msec" | "msecs" => Some("millisecond"),
        "second" | "seconds" | "sec" | "secs" | "s" => Some("second"),
        "minute" | "minutes" | "min" | "mins" | "m" => Some("minute"),
        "hour" | "hours" | "hr" | "hrs" | "h" => Some("hour"),
        "dow" | "dayofweek" | "weekday" => Some("dow"),
        "isodow" => Some("isodow"),
        "week" | "weeks" | "w" | "weekofyear" => Some("week"),
        "doy" | "dayofyear" => Some("doy"),
        "quarter" | "quarters" => Some("quarter"),
        "yearweek" => Some("yearweek"),
        "isoyear" => Some("isoyear"),
        "era" => Some("era"),
        "epoch" => Some("epoch"),
        "julian" => Some("julian"),
        "timezone" => Some("timezone"),
        "timezone_hour" | "timezonehour" => Some("timezone_hour"),
        "timezone_minute" | "timezoneminute" => Some("timezone_minute"),
        _ => None,
    }
}

/// `EXTRACT(part FROM x)`.
pub(crate) fn extract_node(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "extract", &["this", "field"])?;
    let word = match field(node, "field") {
        Value::String(word) => word.clone(),
        named => named
            .get(CUSTOM_FIELD)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
    };
    let source = expression(field(node, "this"), site)?;
    part_of(&word, &source, site).map_err(|reason| outside("extract", reason))
}

/// DuckDB's date and time functions: parts, `date_part`, `now` and the functions building an interval; `None` for any other name.
pub(crate) fn temporal_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if let Some(built) =
        interval_function(name, args, site).or_else(|| date_function(name, args, site))
    {
        return Some(built);
    }
    let untyped = |reason: String| outside_function(name, reason);
    match (name, args) {
        ("date_part" | "datepart", [part, source]) => Some(match &part.constant {
            Some(Constant::Text(word)) => part_of(word, source, site).map_err(untyped),
            _ => Err(refused_function(
                name,
                "no rule reads a part named by text known only when the query runs".to_owned(),
            )),
        }),
        ("now" | "get_current_timestamp" | "transaction_timestamp", []) => {
            let _rule = site.log.rule(TEMPORAL_RULE);
            Some(Ok(computed(
                "CURRENT_TIMESTAMP()".to_owned(),
                DuckdbType::TimestampTz,
                true,
            )))
        }
        (name, [source]) if PART_FUNCTIONS.contains(&name) => {
            Some(part_of(name, source, site).map_err(untyped))
        }
        ("date_part" | "datepart" | "now", _) => Some(Err(arity(name, args.len()))),
        _ => None,
    }
}

/// The BigQuery call and type of the clock DuckDB reads as the bare word `word`; `None` for any other word.
pub(crate) fn clock_sql(word: &str) -> Option<(&'static str, DuckdbType)> {
    match word.to_ascii_lowercase().as_str() {
        "current_timestamp" => Some(("CURRENT_TIMESTAMP()", DuckdbType::TimestampTz)),
        "localtimestamp" => Some(("CURRENT_DATETIME()", DuckdbType::Timestamp)),
        "localtime" => Some(("CURRENT_TIME()", DuckdbType::Time)),
        "current_date" => Some(("CURRENT_DATE()", DuckdbType::Date)),
        _ => None,
    }
}

/// The clock DuckDB reads as a bare word, such as `current_timestamp`; `None` for any other word.
pub(crate) fn clock(word: &str, site: Site<'_>) -> Option<Emitted> {
    let (sql, data_type) = clock_sql(word)?;
    let _rule = site.log.rule(TEMPORAL_RULE);
    if data_type != DuckdbType::TimestampTz {
        site.log
            .divergence(SESSION_ZONE_DIVERGENCE, &word.to_ascii_lowercase());
    }
    Some(computed(sql.to_owned(), data_type, true))
}

/// The part `word` names of `source`, as DuckDB reads it: an integer, or a DOUBLE for `epoch` and `julian`.
fn part_of(word: &str, source: &Emitted, site: Site<'_>) -> Result<Emitted, String> {
    let _rule = site.log.rule(TEMPORAL_RULE);
    let part =
        canonical_part(word).ok_or_else(|| format!("DuckDB reads no part named `{word}`"))?;
    let data_type = match part {
        "epoch" | "julian" => DuckdbType::Double,
        _ => DuckdbType::BIGINT,
    };
    if let Some(Constant::Null) = source.constant
        && source.data_type.is_temporal()
    {
        return Ok(constant(Constant::Null, data_type));
    }
    if source.data_type == DuckdbType::TimestampTz && part != EPOCH_PART {
        site.log.divergence(SESSION_ZONE_DIVERGENCE, word);
    }
    let written = match source.data_type {
        DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz => {
            calendar_part(part, source)
        }
        DuckdbType::Time => time_part(part, &source.sql),
        DuckdbType::Interval => interval_part(part, &source.sql),
        _ => None,
    };
    let (sql, atomic) = written.ok_or_else(|| {
        format!(
            "no rule reads the {part} of a {} as DuckDB does",
            source.data_type.name()
        )
    })?;
    Ok(computed(sql, data_type, atomic))
}

/// `EXTRACT(unit FROM x)`.
fn extract(unit: &str, x: &str) -> String {
    format!("EXTRACT({unit} FROM {x})")
}

/// A part of a date or timestamp: its time parts read from midnight for a date, its calendar parts read as ISO 8601 does where DuckDB does.
pub(super) fn calendar_part(part: &str, source: &Emitted) -> Option<(String, bool)> {
    let x = source.sql.as_str();
    let date = source.data_type == DuckdbType::Date;
    let clock = match date {
        true => format!("CAST({x} AS DATETIME)"),
        false => x.to_owned(),
    };
    let year = extract("YEAR", x);
    Some(match part {
        "year" | "month" | "day" | "quarter" | "isoyear" => {
            (extract(&part.to_ascii_uppercase(), x), true)
        }
        "doy" => (extract("DAYOFYEAR", x), true),
        "week" => (extract("ISOWEEK", x), true),
        "dow" => (format!("{} - 1", extract("DAYOFWEEK", x)), false),
        "isodow" => (
            format!("MOD({} + 5, 7) + 1", extract("DAYOFWEEK", x)),
            false,
        ),
        "yearweek" => (
            format!(
                "{} * 100 + {}",
                extract("ISOYEAR", x),
                extract("ISOWEEK", x)
            ),
            false,
        ),
        "decade" => (format!("DIV({year}, 10)"), true),
        "century" => (format!("DIV({year} - 1, 100) + 1"), false),
        "millennium" => (format!("DIV({year} - 1, 1000) + 1"), false),
        "era" => (format!("SIGN({year})"), true),
        "hour" | "minute" | "second" => (extract(&part.to_ascii_uppercase(), &clock), true),
        "millisecond" | "microsecond" => (sub_minute(part, &clock, false), false),
        "epoch" if date => (format!("CAST(UNIX_DATE({x}) * 86400 AS FLOAT64)"), true),
        "epoch" if source.data_type == DuckdbType::Timestamp => {
            (format!("UNIX_MICROS(TIMESTAMP({x})) / 1000000"), false)
        }
        "epoch" => (format!("UNIX_MICROS({x}) / 1000000"), false),
        "julian" if date => (format!("CAST(UNIX_DATE({x}) + 2440588 AS FLOAT64)"), true),
        "julian" => (
            format!(
                "UNIX_DATE(DATE({x})) + 2440588 + TIME_DIFF(TIME({x}), TIME '00:00:00', MICROSECOND) / {MICROS_PER_DAY}"
            ),
            false,
        ),
        "timezone" | "timezone_hour" | "timezone_minute"
            if source.data_type == DuckdbType::TimestampTz =>
        {
            (format!("UNIX_MICROS({x}) * 0"), false)
        }
        _ => return None,
    })
}

/// DuckDB's milliseconds or microseconds within the minute, from the whole seconds and BigQuery's part below a second.
fn sub_minute(part: &str, x: &str, interval: bool) -> String {
    let seconds = extract("SECOND", x);
    match (part, interval) {
        ("millisecond", false) => format!("{seconds} * 1000 + {}", extract("MILLISECOND", x)),
        ("millisecond", true) => format!(
            "{seconds} * 1000 + DIV({}, 1000)",
            extract("MICROSECOND", x)
        ),
        _ => format!("{seconds} * 1000000 + {}", extract("MICROSECOND", x)),
    }
}

/// A part of a time of day.
fn time_part(part: &str, x: &str) -> Option<(String, bool)> {
    Some(match part {
        "hour" | "minute" | "second" => (extract(&part.to_ascii_uppercase(), x), true),
        "millisecond" | "microsecond" => (sub_minute(part, x, false), false),
        "epoch" => (
            format!("TIME_DIFF({x}, TIME '00:00:00', MICROSECOND) / 1000000"),
            false,
        ),
        _ => return None,
    })
}

/// A part of an interval, read from its months, days and microseconds apart as DuckDB reads them.
fn interval_part(part: &str, x: &str) -> Option<(String, bool)> {
    let year = extract("YEAR", x);
    Some(match part {
        "year" | "month" | "day" | "hour" | "minute" | "second" => {
            (extract(&part.to_ascii_uppercase(), x), true)
        }
        "millisecond" | "microsecond" => (sub_minute(part, x, true), false),
        "quarter" => (format!("DIV({}, 3) + 1", extract("MONTH", x)), false),
        "decade" => (format!("DIV({year}, 10)"), true),
        "century" => (format!("DIV({year}, 100)"), true),
        "millennium" => (format!("DIV({year}, 1000)"), true),
        "epoch" => (
            format!(
                "{year} * 31557600 + {} * 2592000 + {} * 86400 + (({} * 3600 + {} * 60 + {}) * 1000000 + {}) / 1000000",
                extract("MONTH", x),
                extract("DAY", x),
                extract("HOUR", x),
                extract("MINUTE", x),
                extract("SECOND", x),
                extract("MICROSECOND", x),
            ),
            false,
        ),
        _ => return None,
    })
}

/// `value` cast to another date, time or timestamp type, reading and writing timestamps with a zone in UTC; DuckDB casts no TIMESTAMPTZ to a TIME.
pub(crate) fn temporal_cast(
    value: Emitted,
    target: DuckdbType,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    use DuckdbType::{Date, Time, Timestamp, TimestampTz};
    let bigquery = match (value.data_type, target) {
        (Date | TimestampTz, Timestamp) => "DATETIME",
        (Date | Timestamp, TimestampTz) => "TIMESTAMP",
        (Timestamp | TimestampTz, Date) => "DATE",
        (Timestamp, Time) => "TIME",
        (source, target) => {
            return Err(outside(
                "cast",
                format!("no rule converts a {} to {}", source.name(), target.name()),
            ));
        }
    };
    if value.data_type == TimestampTz || target == TimestampTz {
        site.log.divergence(SESSION_ZONE_DIVERGENCE, "cast");
    }
    Ok(computed(
        format!("CAST({} AS {bigquery})", value.sql),
        target,
        true,
    ))
}

/// `left ± right` where either is a date, time, timestamp or interval, typed as DuckDB types it.
pub(crate) fn temporal_arithmetic(
    kind: &str,
    operator: Arithmetic,
    (left, right): (&Emitted, &Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    use DuckdbType::{Date, Interval, Time, Timestamp, TimestampTz};
    let _rule = site.log.rule(TEMPORAL_RULE);
    let add = match operator {
        Arithmetic::Add => true,
        Arithmetic::Subtract => false,
        _ => {
            return Err(outside(
                kind,
                format!(
                    "no rule applies {kind} to {} and {}",
                    left.data_type.name(),
                    right.data_type.name()
                ),
            ));
        }
    };
    let symbol = if add { "+" } else { "-" };
    let (a, b) = (left.data_type, right.data_type);
    match (a, b, add) {
        (Date, days, _) if days.is_integer() => Ok(date_days(kind, (left, right), add, site)),
        (days, Date, true) if days.is_integer() => Ok(date_days(kind, (right, left), true, site)),
        (Date, Date, false) => Ok(computed(
            format!("DATE_DIFF({}, {}, DAY)", left.sql, right.sql),
            DuckdbType::BIGINT,
            true,
        )),
        (Date | Timestamp, Interval, _) | (Interval, Date | Timestamp, true) => {
            site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, kind);
            Ok(infix(left, symbol, right, Timestamp))
        }
        (TimestampTz, Interval, _) => Ok(zoned_shift(kind, (left, right), add, site)),
        (Interval, TimestampTz, true) => Ok(zoned_shift(kind, (right, left), true, site)),
        (Date, Time, true) => Ok(computed(
            format!("DATETIME({}, {})", left.sql, right.sql),
            Timestamp,
            true,
        )),
        (Time, Date, true) => Ok(computed(
            format!("DATETIME({}, {})", right.sql, left.sql),
            Timestamp,
            true,
        )),
        (Timestamp, Timestamp, false) => Ok(infix(left, symbol, right, Interval)),
        (TimestampTz, TimestampTz, false) => {
            site.log.divergence(SESSION_ZONE_DIVERGENCE, kind);
            Ok(computed(
                format!("DATETIME({}) - DATETIME({})", left.sql, right.sql),
                Interval,
                false,
            ))
        }
        (Time, Interval, _) => Ok(clock_shift(kind, (left, right), add, site)),
        (Interval, Time, true) => Ok(clock_shift(kind, (right, left), true, site)),
        (Interval, Interval, _) => Ok(interval_sum(kind, (left, right), add, site)),
        _ => Err(outside(
            kind,
            format!("no rule applies {kind} to {} and {}", a.name(), b.name()),
        )),
    }
}

/// A date moved by a whole number of days; BigQuery raises past year 9999, which DuckDB holds.
fn date_days(kind: &str, (date, days): (&Emitted, &Emitted), add: bool, site: Site<'_>) -> Emitted {
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, kind);
    let function = if add { "DATE_ADD" } else { "DATE_SUB" };
    computed(
        format!("{function}({}, INTERVAL {} DAY)", date.sql, days.operand()),
        DuckdbType::Date,
        true,
    )
}

/// A timestamp with a zone moved by an interval in UTC: directly when the interval is known to hold no months, else through a DATETIME, since BigQuery adds no months to a TIMESTAMP.
fn zoned_shift(kind: &str, (at, by): (&Emitted, &Emitted), add: bool, site: Site<'_>) -> Emitted {
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, kind);
    if !matches!(&by.constant, Some(Constant::Interval(span)) if span.months == 0 && span.days == 0)
    {
        site.log.divergence(SESSION_ZONE_DIVERGENCE, kind);
    }
    let symbol = if add { "+" } else { "-" };
    match &by.constant {
        Some(Constant::Interval(span)) if span.months == 0 => {
            infix(at, symbol, by, DuckdbType::TimestampTz)
        }
        _ => computed(
            format!("TIMESTAMP(DATETIME({}) {symbol} {})", at.sql, by.operand()),
            DuckdbType::TimestampTz,
            true,
        ),
    }
}

/// A time of day moved by an interval, wrapping at midnight as DuckDB's does and ignoring its months and days.
fn clock_shift(kind: &str, (at, by): (&Emitted, &Emitted), add: bool, site: Site<'_>) -> Emitted {
    if let Some(Constant::Null) = by.constant {
        return constant(Constant::Null, DuckdbType::Time);
    }
    if let Some(Constant::Interval(span)) = &by.constant {
        let micros = span.micros % MICROS_PER_DAY;
        if micros == 0 {
            return at.clone();
        }
        let function = if add { "TIME_ADD" } else { "TIME_SUB" };
        let by = interval_sql(Span {
            months: 0,
            days: 0,
            micros,
        });
        return computed(
            format!("{function}({}, {by})", at.sql),
            DuckdbType::Time,
            true,
        );
    }
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, kind);
    let symbol = if add { "+" } else { "-" };
    computed(
        format!(
            "TIME(DATETIME(DATE '1970-01-01', {}) {symbol} {})",
            at.sql,
            by.operand()
        ),
        DuckdbType::Time,
        true,
    )
}

//! Date and time functions: `EXTRACT`, the `_ADD`, `_SUB`, `_DIFF` and `_TRUNC` families, `LAST_DAY`, Unix conversions and constructors.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::CURRENT_TIME;

use crate::bigquery::conversion::_helpers::expressions::casts::cast_value;
use crate::bigquery::conversion::_helpers::expressions::dispatch::{
    expression, int_constant, is_null,
};
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::expressions::texts::zoneless_timestamp_text;
use crate::bigquery::conversion::_helpers::support::guards::{guarded, quoted_text, typed};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, list, node_kind, outside_function, refused, refused_function, understood,
};
use crate::bigquery::conversion::_helpers::support::zones::{
    SERVER_ZONE, SERVER_ZONE_ERROR, ZONE_ERROR, either_zone, known_zone, offset_minutes,
    offset_sql, region_name, relies_on_zone_rules, zoned_instant, zoned_wall,
};
use crate::bigquery::conversion::constants::{
    DATE_RANGE_ERROR, LAST_DAY_NAME, MAX_DATE_SQL, MAX_DATETIME_SQL, MAX_TIMESTAMP_SQL,
    MAX_UNIX_MICROS, MICROS_PER_MILLI_TEXT, MICROS_PER_SECOND_TEXT, MIN_DATE_SQL, MIN_DATETIME_SQL,
    MIN_TIMESTAMP_SQL, MIN_UNIX_MICROS, TEMPORAL_RULE, UNIX_DATE_MAX, UNIX_DATE_MIN,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// A date or time part, as `EXTRACT`, the `_DIFF`, `_TRUNC` and `LAST_DAY` functions and `INTERVAL n part` name it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Microsecond,
    Millisecond,
    Second,
    Minute,
    Hour,
    Day,
    Week(u8),
    IsoWeek,
    Month,
    Quarter,
    Year,
    IsoYear,
    DayOfWeek,
    DayOfYear,
    Date,
    Time,
    Datetime,
}

/// Microseconds in a day, and in each part TIME_ADD and TIME_SUB move a TIME by.
const MICROS_PER_DAY: i128 = 86_400_000_000;
const TIME_PART_MICROS: &[(Part, i128)] = &[
    (Part::Microsecond, 1),
    (Part::Millisecond, 1_000),
    (Part::Second, 1_000_000),
    (Part::Minute, 60_000_000),
    (Part::Hour, 3_600_000_000),
];
/// The most of each part that moves a value by at most a year, and the years a known value may start in for such a move to stay in range.
const YEAR_OF_PARTS: &[(Part, i64)] = &[
    (Part::Microsecond, 31_536_000_000_000),
    (Part::Millisecond, 31_536_000_000),
    (Part::Second, 31_536_000),
    (Part::Minute, 525_600),
    (Part::Hour, 8_760),
    (Part::Day, 365),
    (Part::Month, 12),
    (Part::Quarter, 4),
    (Part::Year, 1),
];
const SAFE_YEARS: std::ops::RangeInclusive<i64> = 3..=9997;
const YEAR_DIGITS: usize = 4;
const DAYS_PER_WEEK: i64 = 7;
/// The last value of an hour, a minute and a second field.
const LAST_HOUR: i64 = 23;
const LAST_MINUTE: i64 = 59;
/// The operation of the `_SUB` functions, after the family's name.
const SUBTRACT: &str = "SUB";
/// The low 32 bits of an INT64 and the sign bit among them.
const LOW_32_BITS: i64 = 4_294_967_295;
const SIGN_BIT_32: i64 = 2_147_483_648;

/// The weekdays a `WEEK(<weekday>)` part names, numbered as DuckDB's `dayofweek` numbers them.
const WEEKDAYS: &[(&str, u8)] = &[
    ("SUNDAY", 0),
    ("MONDAY", 1),
    ("TUESDAY", 2),
    ("WEDNESDAY", 3),
    ("THURSDAY", 4),
    ("FRIDAY", 5),
    ("SATURDAY", 6),
];

/// The parts named by one word.
const PART_NAMES: &[(&str, Part)] = &[
    ("MICROSECOND", Part::Microsecond),
    ("MILLISECOND", Part::Millisecond),
    ("SECOND", Part::Second),
    ("MINUTE", Part::Minute),
    ("HOUR", Part::Hour),
    ("DAY", Part::Day),
    ("WEEK", Part::Week(0)),
    ("ISOWEEK", Part::IsoWeek),
    ("MONTH", Part::Month),
    ("QUARTER", Part::Quarter),
    ("YEAR", Part::Year),
    ("ISOYEAR", Part::IsoYear),
    ("DAYOFWEEK", Part::DayOfWeek),
    ("DAYOFYEAR", Part::DayOfYear),
    ("DATE", Part::Date),
    ("TIME", Part::Time),
    ("DATETIME", Part::Datetime),
];

/// The functions this module converts.
const DATE_FUNCTIONS: &[&str] = &[
    "CURRENT_DATE",
    "CURRENT_DATETIME",
    "CURRENT_TIME",
    "CURRENT_TIMESTAMP",
    "DATE_ADD",
    "DATE_SUB",
    "DATETIME_ADD",
    "DATETIME_SUB",
    "TIMESTAMP_ADD",
    "TIMESTAMP_SUB",
    "TIME_ADD",
    "TIME_SUB",
    "DATE_DIFF",
    "DATETIME_DIFF",
    "TIMESTAMP_DIFF",
    "TIME_DIFF",
    "DATE_TRUNC",
    "DATETIME_TRUNC",
    "TIMESTAMP_TRUNC",
    "TIME_TRUNC",
    "LAST_DAY",
    "UNIX_DATE",
    "DATE_FROM_UNIX_DATE",
    "UNIX_SECONDS",
    "UNIX_MILLIS",
    "UNIX_MICROS",
    "TIMESTAMP_SECONDS",
    "TIMESTAMP_MILLIS",
    "TIMESTAMP_MICROS",
    "DATE",
    "DATETIME",
    "TIME",
    "TIMESTAMP",
];

/// A part named by one word, such as `DAY` in `DATE_TRUNC(d, DAY)`.
fn named_part(name: &str) -> Option<Part> {
    PART_NAMES
        .iter()
        .find(|(word, _)| word.eq_ignore_ascii_case(name))
        .map(|(_, part)| *part)
}

/// A weekday by name, as DuckDB numbers it.
fn weekday(name: &str) -> Option<u8> {
    WEEKDAYS
        .iter()
        .find(|(word, _)| word.eq_ignore_ascii_case(name))
        .map(|(_, number)| *number)
}

/// An unquoted column's name: how a part argument reaches conversion.
fn bare_word(node: &Value) -> Option<&str> {
    let ("column", payload) = node_kind(node)? else {
        return None;
    };
    let payload = payload.as_object()?;
    if !field(payload, "table").is_null() {
        return None;
    }
    let name = field(payload, "name").as_object()?;
    match field(name, "quoted").as_bool() {
        Some(true) => None,
        _ => field(name, "name").as_str(),
    }
}

/// A part argument: a bare word, or `WEEK(<weekday>)`.
fn part_argument(node: &Value) -> Option<Part> {
    if let Some(word) = bare_word(node) {
        return named_part(word);
    }
    let ("function", payload) = node_kind(node)? else {
        return None;
    };
    let payload = payload.as_object()?;
    let arguments = list(payload, "args");
    match (field(payload, "name").as_str(), arguments) {
        (Some(name), [day]) if name.eq_ignore_ascii_case("WEEK") => {
            Some(Part::Week(weekday(bare_word(day)?)?))
        }
        _ => None,
    }
}

/// `EXTRACT`'s part field: `{"Custom": "DAY"}` or `{"WeekWithModifier": "MONDAY"}`.
fn extract_field(value: &Value) -> Option<Part> {
    let object = value.as_object()?;
    if let Some(name) = object.get("Custom").and_then(Value::as_str) {
        return named_part(name);
    }
    let day = object.get("WeekWithModifier").and_then(Value::as_str)?;
    Some(Part::Week(weekday(day)?))
}

/// How a time zone argument reaches DuckDB: a zone name both engines read, a fixed offset in minutes east of UTC, one read from the data, or a known zone BigQuery rejects.
pub(crate) enum Zone {
    Named(String),
    Offset(i64),
    Read(String),
    Rejected(String),
}

/// A time zone argument: a known offset folds to arithmetic, a known name both engines read goes to ICU, and BigQuery's error for any other known text; a region name, or a zone read from the data, relies on `zone_rules` at `at`.
pub(crate) fn zone(value: &Emitted, at: (&ProvenanceLog, &str)) -> Zone {
    let zone = match &value.constant {
        Some(Constant::Text(text)) => match (offset_minutes(text), known_zone(text)) {
            (Some(minutes), _) => Zone::Offset(minutes),
            (None, true) => Zone::Named(quoted_text(text)),
            (None, false) if text == SERVER_ZONE => Zone::Rejected(quoted_text(SERVER_ZONE_ERROR)),
            (None, false) => Zone::Rejected(quoted_text(&format!("{ZONE_ERROR}{text}"))),
        },
        _ => Zone::Read(value.sql.clone()),
    };
    let region = match (&zone, &value.constant) {
        (Zone::Named(_), Some(Constant::Text(text))) => region_name(text),
        (Zone::Read(_), None) => true,
        _ => false,
    };
    if region {
        relies_on_zone_rules(at);
    }
    zone
}

/// A TIMESTAMP's wall-clock DATETIME in `zone`, UTC when none is given.
pub(crate) fn local(timestamp: &str, zone: Option<&Zone>) -> String {
    match zone {
        None => format!("timezone('UTC', {timestamp})"),
        Some(Zone::Named(name)) => zoned_wall(name, timestamp),
        Some(Zone::Rejected(message)) => rejected(message, timestamp, "TIMESTAMP"),
        Some(Zone::Offset(minutes)) => {
            format!("(timezone('UTC', {timestamp}) + to_minutes({minutes}))")
        }
        Some(Zone::Read(zone)) => either_zone(
            zone,
            timestamp,
            format!(
                "(timezone('UTC', {timestamp}) + to_minutes({}))",
                offset_sql(zone)
            ),
            zoned_wall(zone, timestamp),
        ),
    }
}

/// BigQuery's error for a zone it rejects, of DuckDB type `kind`, unless `value` is NULL, which BigQuery reads as NULL before the zone; folded for a literal value.
pub(crate) fn rejected(message: &str, value: &str, kind: &str) -> String {
    match value.starts_with("TIMESTAMP") {
        true => format!("CAST(error({message}) AS {kind})"),
        false => format!("CAST(CASE WHEN {value} IS NOT NULL THEN error({message}) END AS {kind})"),
    }
}

/// The TIMESTAMP a wall-clock DATETIME names in `zone`, UTC when none is given.
pub(crate) fn instant(datetime: &str, zone: Option<&Zone>) -> String {
    match zone {
        None => format!("timezone('UTC', {datetime})"),
        Some(Zone::Named(name)) => zoned_instant(name, datetime),
        Some(Zone::Rejected(message)) => rejected(message, datetime, "TIMESTAMPTZ"),
        Some(Zone::Offset(minutes)) => {
            format!("timezone('UTC', {datetime} - to_minutes({minutes}))")
        }
        Some(Zone::Read(zone)) => either_zone(
            zone,
            datetime,
            format!(
                "timezone('UTC', {datetime} - to_minutes({}))",
                offset_sql(zone)
            ),
            zoned_instant(zone, datetime),
        ),
    }
}

/// `EXTRACT(part FROM value [AT TIME ZONE zone])`.
pub(crate) fn extract(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "extract", &["this", "field", "time_zone"])?;
    let _rule = site.log.rule(TEMPORAL_RULE);
    let value = expression(field(node, "this"), site)?;
    let part = extract_field(field(node, "field"))
        .ok_or_else(|| refused("extract", "no rule extracts this part".to_owned()))?;
    let zone_value = match field(node, "time_zone") {
        Value::Null => None,
        zone_node => Some(expression(zone_node, site)?),
    };
    let wrong = || {
        refused(
            "extract",
            format!("no rule extracts {part:?} from {}", value.data_type.name()),
        )
    };
    match (value.data_type, &zone_value) {
        (BigqueryType::Null, _) => Ok(null_of(BigqueryType::Int64)),
        (BigqueryType::Interval, None) => interval_part(&value.sql, part).ok_or_else(wrong),
        (BigqueryType::Timestamp, zone_value) => {
            let zone = zone_value
                .as_ref()
                .map(|value| zone(value, (site.log, "node:extract")));
            let base = local(&value.sql, zone.as_ref());
            let result = part_of(&base, BigqueryType::Timestamp, part).ok_or_else(wrong)?;
            Ok(match result.data_type {
                BigqueryType::Date | BigqueryType::Datetime => {
                    in_range(result.sql, result.data_type)
                }
                _ => result,
            })
        }
        (BigqueryType::Date | BigqueryType::Datetime | BigqueryType::Time, None) => {
            part_of(&value.sql, value.data_type, part).ok_or_else(wrong)
        }
        _ => Err(wrong()),
    }
}

/// `part` of a DATE, a DATETIME, a TIME, or a TIMESTAMP's wall clock (`source` TIMESTAMP); `None` when BigQuery has no such part of it.
fn part_of(base: &str, source: BigqueryType, part: Part) -> Option<Emitted> {
    let date_part = matches!(
        part,
        Part::Day
            | Part::Week(_)
            | Part::IsoWeek
            | Part::Month
            | Part::Quarter
            | Part::Year
            | Part::IsoYear
            | Part::DayOfWeek
            | Part::DayOfYear
    );
    let time_part = matches!(
        part,
        Part::Microsecond | Part::Millisecond | Part::Second | Part::Minute | Part::Hour
    );
    let allowed = match source {
        BigqueryType::Date => date_part,
        BigqueryType::Time => time_part,
        BigqueryType::Datetime => date_part || time_part || matches!(part, Part::Date | Part::Time),
        _ => true,
    };
    if !allowed {
        return None;
    }
    let number = |sql: String| Some(typed(sql, BigqueryType::Int64));
    match part {
        Part::Microsecond => number(format!("(microsecond({base}) % 1000000)")),
        Part::Millisecond => number(format!("(millisecond({base}) % 1000)")),
        Part::Second => number(format!("second({base})")),
        Part::Minute => number(format!("minute({base})")),
        Part::Hour => number(format!("hour({base})")),
        Part::Day => number(format!("day({base})")),
        Part::Month => number(format!("month({base})")),
        Part::Quarter => number(format!("quarter({base})")),
        Part::Year => number(format!("year({base})")),
        Part::IsoYear => number(format!("isoyear({base})")),
        Part::IsoWeek => number(format!("week({base})")),
        Part::DayOfYear => number(format!("dayofyear({base})")),
        Part::DayOfWeek => number(format!("(dayofweek({base}) + 1)")),
        Part::Week(day) => number(week_number(base, day)),
        Part::Date => Some(typed(format!("CAST({base} AS DATE)"), BigqueryType::Date)),
        Part::Time => Some(typed(format!("CAST({base} AS TIME)"), BigqueryType::Time)),
        Part::Datetime => Some(typed(base.to_owned(), BigqueryType::Datetime)),
    }
}

/// The week of the year of weeks starting on `day`, days before the year's first such day in week 0.
fn week_number(base: &str, day: u8) -> String {
    match day {
        0 => format!("CAST(strftime({base}, '%U') AS BIGINT)"),
        1 => format!("CAST(strftime({base}, '%W') AS BIGINT)"),
        _ => format!(
            "((dayofyear({base}) + 6 - (({day} - dayofweek(date_trunc('year', {base})) + 7) % 7)) // 7)"
        ),
    }
}

/// `part` of an INTERVAL: years and months from its months, days from its days, the rest from its microseconds.
fn interval_part(interval: &str, part: Part) -> Option<Emitted> {
    let sql = match part {
        Part::Year => format!("extract(year FROM {interval})"),
        Part::Month => format!("extract(month FROM {interval})"),
        Part::Day => format!("extract(day FROM {interval})"),
        Part::Hour => format!("extract(hour FROM {interval})"),
        Part::Minute => format!("extract(minute FROM {interval})"),
        Part::Second => format!("extract(second FROM {interval})"),
        Part::Millisecond => format!("(extract(millisecond FROM {interval}) % 1000)"),
        Part::Microsecond => format!("(extract(microsecond FROM {interval}) % 1000000)"),
        _ => return None,
    };
    Some(typed(sql, BigqueryType::Int64))
}

/// A date function's DuckDB SQL from its unconverted arguments, whose part arguments are words; `None` when `name` is no date function.
pub(crate) fn date_call(
    name: &str,
    arguments: &[Value],
    safe: bool,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if !DATE_FUNCTIONS.contains(&name) {
        return None;
    }
    let _rule = site.log.rule(TEMPORAL_RULE);
    if safe {
        return Some(Err(refused_function(
            name,
            "no rule converts a date function with the SAFE. prefix".to_owned(),
        )));
    }
    Some(date_function(name, arguments, site))
}

fn date_function(name: &str, arguments: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let unsupported = |why: &str| outside_function(name, format!("no rule converts {name} {why}"));
    let value_at = |index: usize| -> Result<Emitted, Refusal> {
        match arguments.get(index) {
            Some(argument) => expression(argument, site),
            None => Err(unsupported("without this argument")),
        }
    };
    let part_at = |index: usize| -> Result<Part, Refusal> {
        arguments
            .get(index)
            .and_then(part_argument)
            .ok_or_else(|| unsupported("with this date part"))
    };
    let family = name.split('_').next().unwrap_or_default();
    let operation = name.rsplit('_').next().unwrap_or_default();
    let kind = match family {
        "DATE" => BigqueryType::Date,
        "DATETIME" => BigqueryType::Datetime,
        "TIMESTAMP" => BigqueryType::Timestamp,
        _ => BigqueryType::Time,
    };
    let target = Target {
        name,
        kind,
        log: site.log,
    };
    match (operation, arguments.len()) {
        ("ADD" | "SUB", 2) => {
            let value = value_at(0)?;
            let count = shifted_count(target, &arguments[1], site)?;
            shifted(target, &value, count, operation == SUBTRACT)
        }
        ("DIFF", 3) => {
            let (later, earlier) = (value_at(0)?, value_at(1)?);
            difference(target, (&later, &earlier), part_at(2)?)
        }
        ("TRUNC", 2 | 3) => {
            let value = value_at(0)?;
            let zone_value = match arguments.len() {
                3 => Some(value_at(2)?),
                _ => None,
            };
            truncated(target, &value, part_at(1)?, zone_value.as_ref())
        }
        _ => other_function(name, arguments, site),
    }
}

/// A date function being converted: its name and the type its family works on.
#[derive(Clone, Copy)]
struct Target<'a> {
    name: &'a str,
    kind: BigqueryType,
    log: &'a ProvenanceLog,
}

/// The DuckDB name of a part `date_diff`, `date_sub` and `date_trunc` read.
fn duckdb_part(part: Part) -> Option<&'static str> {
    match part {
        Part::Microsecond => Some("microseconds"),
        Part::Millisecond => Some("milliseconds"),
        Part::Second => Some("second"),
        Part::Minute => Some("minute"),
        Part::Hour => Some("hour"),
        Part::Day => Some("day"),
        Part::Month => Some("month"),
        Part::Quarter => Some("quarter"),
        Part::Year => Some("year"),
        Part::IsoYear => Some("isoyear"),
        _ => None,
    }
}

/// The first day of the week starting on `day` that holds the DATE `date`.
fn week_start(date: &str, day: u8) -> String {
    format!("({date} - CAST((dayofweek({date}) - {day} + 7) % 7 AS INTEGER))")
}

/// The weekday a week part starts on: `WEEK(<weekday>)`'s day, Monday for ISOWEEK.
fn week_day(part: Part) -> Option<u8> {
    match part {
        Part::Week(day) => Some(day),
        Part::IsoWeek => Some(1),
        _ => None,
    }
}

/// The lowest and highest value of a date or time type, as DuckDB literals; `None` for TIME, which wraps.
pub(crate) fn type_range(kind: BigqueryType) -> Option<(&'static str, &'static str)> {
    match kind {
        BigqueryType::Date => Some((MIN_DATE_SQL, MAX_DATE_SQL)),
        BigqueryType::Datetime => Some((MIN_DATETIME_SQL, MAX_DATETIME_SQL)),
        BigqueryType::Timestamp => Some((MIN_TIMESTAMP_SQL, MAX_TIMESTAMP_SQL)),
        _ => None,
    }
}

/// `result`, raising as BigQuery does when it leaves its type's range.
pub(crate) fn in_range(result: String, kind: BigqueryType) -> Emitted {
    match type_range(kind) {
        Some((low, high)) => guarded(
            vec![(
                Some(vec![format!("NOT ({result} BETWEEN {low} AND {high})")]),
                DATE_RANGE_ERROR,
            )],
            result,
            kind,
            false,
        ),
        None => typed(result, kind),
    }
}

/// The part and count of an `INTERVAL n part` argument to the `_ADD` and `_SUB` functions.
fn shifted_count(
    target: Target<'_>,
    interval: &Value,
    site: Site<'_>,
) -> Result<(Part, Emitted), Refusal> {
    let name = target.name;
    let unsupported =
        |why: String| outside_function(name, format!("no rule converts {name} {why}"));
    let Some(("interval", payload)) = node_kind(interval) else {
        return Err(unsupported(
            "without an INTERVAL n part argument".to_owned(),
        ));
    };
    let node = understood(payload, "interval", &["this", "unit"])?;
    let unit = field(node, "unit");
    let unit_name = unit.get("unit").and_then(Value::as_str).unwrap_or_default();
    let part = match unit.get("type").and_then(Value::as_str) {
        Some("simple") => named_part(unit_name),
        _ => None,
    }
    .ok_or_else(|| unsupported(format!("with the interval part {unit_name}")))?;
    let count = expression(field(node, "this"), site)?;
    let time_part = matches!(
        part,
        Part::Microsecond | Part::Millisecond | Part::Second | Part::Minute | Part::Hour
    );
    let calendar_part = matches!(
        part,
        Part::Day | Part::Week(_) | Part::Month | Part::Quarter | Part::Year
    );
    let allowed = match target.kind {
        BigqueryType::Date => calendar_part,
        BigqueryType::Timestamp => time_part || part == Part::Day,
        BigqueryType::Time => time_part,
        _ => time_part || calendar_part,
    };
    match allowed && matches!(count.data_type, BigqueryType::Int64 | BigqueryType::Null) {
        true => Ok((part, count)),
        false => Err(unsupported(format!(
            "adding {unit_name} to {}",
            target.kind.name()
        ))),
    }
}

/// `F(value, INTERVAL n part)` for the `_ADD` and `_SUB` functions; a TIME wraps around midnight.
fn shifted(
    target: Target<'_>,
    value: &Emitted,
    (part, count): (Part, Emitted),
    subtract: bool,
) -> Result<Emitted, Refusal> {
    let kind = target.kind;
    if value.data_type == BigqueryType::Null || is_null(value) || is_null(&count) {
        return Ok(null_of(kind));
    }
    if value.data_type != kind {
        return Err(outside_function(
            target.name,
            format!(
                "no rule converts {} of a {}",
                target.name,
                value.data_type.name()
            ),
        ));
    }
    let op = match subtract {
        true => "-",
        false => "+",
    };
    if kind == BigqueryType::Time {
        return Ok(typed(
            format!("({} {op} {})", value.sql, time_step(part, &count)),
            kind,
        ));
    }
    Ok(moved(value, (part, &count), op, kind))
}

/// `date ± days`, BigQuery's DATE and INT64 arithmetic, which moves the date as DATE_ADD and DATE_SUB do.
pub(crate) fn date_plus_days(date: &Emitted, days: &Emitted, op: &str) -> Emitted {
    match is_null(date) || is_null(days) {
        true => null_of(BigqueryType::Date),
        false => moved(date, (Part::Day, days), op, BigqueryType::Date),
    }
}

/// `value op count parts`, raising when it leaves the type's range unless the value is known and the move is too short to leave it.
fn moved(
    value: &Emitted,
    (part, count): (Part, &Emitted),
    op: &str,
    kind: BigqueryType,
) -> Emitted {
    let sum = format!("({} {op} {})", value.sql, interval_step(part, kind, count));
    let result = match kind {
        BigqueryType::Date => format!("CAST({sum} AS DATE)"),
        _ => sum,
    };
    match surely_in_range(value, part, count) {
        true => typed(result, kind),
        false => in_range(result, kind),
    }
}

/// Whether a known value from year 3 to 9997 moves by a known count of at most a year, so it cannot leave its type's range.
fn surely_in_range(value: &Emitted, part: Part, count: &Emitted) -> bool {
    let (Some(Constant::Temporal(text)), Some(Constant::Int(number))) =
        (&value.constant, &count.constant)
    else {
        return false;
    };
    let (part, number) = match part {
        Part::Week(_) => (Part::Day, number.saturating_mul(DAYS_PER_WEEK)),
        other => (other, *number),
    };
    let short = YEAR_OF_PARTS
        .iter()
        .any(|(known, most)| *known == part && number.unsigned_abs() <= most.unsigned_abs());
    short
        && text
            .get(..YEAR_DIGITS)
            .unwrap_or_default()
            .parse::<i64>()
            .is_ok_and(|year| SAFE_YEARS.contains(&year))
}

/// `count` parts as DuckDB's interval of under a day: a TIME moves by the count modulo a day, which no count overflows.
fn time_step(part: Part, count: &Emitted) -> String {
    let scale = TIME_PART_MICROS
        .iter()
        .find(|(known, _)| *known == part)
        .map_or(1, |(_, micros)| *micros);
    match &count.constant {
        Some(Constant::Int(number)) => format!(
            "INTERVAL {} MICROSECOND",
            (i128::from(*number) * scale) % MICROS_PER_DAY
        ),
        _ => format!(
            "to_microseconds(CAST(({}::HUGEINT * {scale}) % {MICROS_PER_DAY} AS BIGINT))",
            count.sql
        ),
    }
}

/// DuckDB's interval of `count` parts; a TIMESTAMP's day is 24 hours, whatever the zone.
fn interval_step(part: Part, kind: BigqueryType, count: &Emitted) -> String {
    let (unit, scale) = match (part, kind) {
        (Part::Microsecond, _) => ("MICROSECOND", 1),
        (Part::Millisecond, _) => ("MICROSECOND", 1_000),
        (Part::Second, _) => ("MICROSECOND", 1_000_000),
        (Part::Minute, _) => ("MINUTE", 1),
        (Part::Hour, _) => ("HOUR", 1),
        (Part::Day, BigqueryType::Timestamp) => ("HOUR", 24),
        (Part::Day, _) => ("DAY", 1),
        (Part::Week(_), _) => ("DAY", 7),
        (Part::Quarter, _) => ("MONTH", 3),
        (Part::Year, _) => ("YEAR", 1),
        _ => ("MONTH", 1),
    };
    match (&count.constant, scale) {
        (Some(Constant::Int(number)), _) if let Some(scaled) = number.checked_mul(scale) => {
            format!("INTERVAL {scaled} {unit}")
        }
        (_, 1) => format!("INTERVAL ({}) {unit}", count.sql),
        _ => format!("INTERVAL ({} * {scale}) {unit}", count.sql),
    }
}

/// `F(later, earlier, part)` for the `_DIFF` functions: TIMESTAMP_DIFF counts whole parts, the others the part boundaries crossed.
fn difference(
    target: Target<'_>,
    (later, earlier): (&Emitted, &Emitted),
    part: Part,
) -> Result<Emitted, Refusal> {
    let (name, kind) = (target.name, target.kind);
    let unsupported = || outside_function(name, format!("no rule converts {name} by {part:?}"));
    if [later, earlier].iter().any(|value| is_null(value)) {
        return Ok(null_of(BigqueryType::Int64));
    }
    if [later, earlier].iter().any(|value| value.data_type != kind) {
        return Err(unsupported());
    }
    let (a, b) = (&later.sql, &earlier.sql);
    let boundaries = |part_name: &str| format!("date_diff('{part_name}', {b}, {a})");
    let sql = match (kind, part, week_day(part), duckdb_part(part)) {
        (
            BigqueryType::Timestamp,
            Part::Microsecond
            | Part::Millisecond
            | Part::Second
            | Part::Minute
            | Part::Hour
            | Part::Day,
            _,
            Some(part_name),
        ) => {
            format!("date_sub('{part_name}', timezone('UTC', {b}), timezone('UTC', {a}))")
        }
        (BigqueryType::Timestamp, ..) => return Err(unsupported()),
        (
            BigqueryType::Time,
            Part::Microsecond | Part::Millisecond | Part::Second | Part::Minute | Part::Hour,
            _,
            Some(part_name),
        ) => boundaries(part_name),
        (BigqueryType::Time, ..) => return Err(unsupported()),
        (_, _, Some(day), _) => {
            let date = |value: &str| match kind {
                BigqueryType::Date => value.to_owned(),
                _ => format!("CAST({value} AS DATE)"),
            };
            format!(
                "(date_diff('day', {}, {}) // 7)",
                week_start(&date(b), day),
                week_start(&date(a), day)
            )
        }
        (_, Part::IsoYear, ..) => format!("(isoyear({a}) - isoyear({b}))"),
        (
            BigqueryType::Date,
            Part::Day | Part::Month | Part::Quarter | Part::Year,
            _,
            Some(part_name),
        ) => boundaries(part_name),
        (
            BigqueryType::Datetime,
            Part::Microsecond
            | Part::Millisecond
            | Part::Second
            | Part::Minute
            | Part::Hour
            | Part::Day
            | Part::Month
            | Part::Quarter
            | Part::Year,
            _,
            Some(part_name),
        ) => boundaries(part_name),
        _ => return Err(unsupported()),
    };
    Ok(typed(sql, BigqueryType::Int64))
}

/// `F(value, part [, zone])` for the `_TRUNC` functions; a TIMESTAMP truncates on its wall clock in `zone`, UTC when none is given.
fn truncated(
    target: Target<'_>,
    value: &Emitted,
    part: Part,
    zone_value: Option<&Emitted>,
) -> Result<Emitted, Refusal> {
    let name = target.name;
    let unsupported = || outside_function(name, format!("no rule converts {name} to {part:?}"));
    let widened;
    let (value, kind) = match (value.data_type, target.kind) {
        (
            BigqueryType::Datetime | BigqueryType::Timestamp,
            BigqueryType::Date | BigqueryType::Datetime | BigqueryType::Timestamp,
        ) => (value, value.data_type),
        (BigqueryType::Date, BigqueryType::Datetime | BigqueryType::Timestamp) => {
            widened = cast_value(
                value,
                BigqueryType::Datetime,
                false,
                (target.log, &format!("fn:{name}")),
            )?;
            (&widened, BigqueryType::Datetime)
        }
        _ => (value, target.kind),
    };
    if is_null(value) || zone_value.is_some_and(is_null) {
        return Ok(null_of(kind));
    }
    if value.data_type != kind || (zone_value.is_some() && kind != BigqueryType::Timestamp) {
        return Err(unsupported());
    }
    let zone = zone_value.map(|value| zone(value, (target.log, &format!("fn:{name}"))));
    let sql = match kind {
        BigqueryType::Date => match (part, week_day(part), duckdb_part(part)) {
            (Part::Day, ..) => value.sql.clone(),
            (_, Some(day), _) => return Ok(in_range(week_start(&value.sql, day), kind)),
            (Part::Month | Part::Quarter | Part::Year | Part::IsoYear, _, Some(part_name)) => {
                format!("CAST(date_trunc('{part_name}', {}) AS DATE)", value.sql)
            }
            _ => return Err(unsupported()),
        },
        BigqueryType::Time => match (part, duckdb_part(part)) {
            (Part::Microsecond, _) => value.sql.clone(),
            (Part::Millisecond | Part::Second | Part::Minute | Part::Hour, Some(part_name)) => {
                format!(
                    "CAST(date_trunc('{part_name}', DATE '1970-01-01' + {}) AS TIME)",
                    value.sql
                )
            }
            _ => return Err(unsupported()),
        },
        _ => {
            let wall = match kind {
                BigqueryType::Timestamp => local(&value.sql, zone.as_ref()),
                _ => value.sql.clone(),
            };
            let cut = match (part, week_day(part), duckdb_part(part)) {
                (Part::Microsecond, ..) => wall.clone(),
                (_, Some(day), _) => format!(
                    "CAST({} AS TIMESTAMP)",
                    week_start(&format!("CAST({wall} AS DATE)"), day)
                ),
                (_, _, Some(part_name)) => format!("date_trunc('{part_name}', {wall})"),
                _ => return Err(unsupported()),
            };
            let may_underflow = week_day(part).is_some() || zone.is_some();
            let within_hour = matches!(
                part,
                Part::Millisecond | Part::Second | Part::Minute | Part::Hour
            ) && matches!(zone, Some(Zone::Named(_) | Zone::Read(_)));
            return Ok(match (kind, within_hour) {
                (BigqueryType::Timestamp, true) => {
                    in_range(format!("({} - ({wall} - {cut}))", value.sql), kind)
                }
                (BigqueryType::Timestamp, false) if may_underflow => {
                    in_range(instant(&cut, zone.as_ref()), kind)
                }
                (BigqueryType::Timestamp, false) => typed(instant(&cut, zone.as_ref()), kind),
                _ if may_underflow => in_range(cut, kind),
                _ => typed(cut, kind),
            });
        }
    };
    Ok(typed(sql, kind))
}

/// `LAST_DAY`, the Unix conversions and the `DATE`, `DATETIME`, `TIME` and `TIMESTAMP` constructors.
fn other_function(name: &str, arguments: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let unsupported =
        || outside_function(name, format!("no rule converts {name} of these arguments"));
    let construct = format!("fn:{name}");
    let at = (site.log, construct.as_str());
    if name == LAST_DAY_NAME {
        let value = arguments
            .first()
            .map(|node| expression(node, site))
            .transpose()?;
        let part = match arguments.get(1) {
            Some(node) => part_argument(node).ok_or_else(unsupported)?,
            None => Part::Month,
        };
        return match (value, arguments.len()) {
            (Some(value), 1 | 2) => last_day(&value, part).ok_or_else(unsupported),
            _ => Err(unsupported()),
        };
    }
    let values: Vec<Emitted> = arguments
        .iter()
        .map(|node| expression(node, site))
        .collect::<Result<_, _>>()?;
    if let Some(kind) = name.strip_prefix("CURRENT_") {
        let target = result_type(kind);
        let instant = "get_current_timestamp()";
        let zone = match values.as_slice() {
            [] => None,
            [value]
                if target != BigqueryType::Timestamp
                    && matches!(value.data_type, BigqueryType::String | BigqueryType::Null) =>
            {
                if is_null(value) {
                    return Ok(null_of(target));
                }
                Some(zone(value, at))
            }
            _ => return Err(unsupported()),
        };
        site.log.divergence(CURRENT_TIME, &construct);
        let sql = match target {
            BigqueryType::Timestamp => instant.to_owned(),
            BigqueryType::Datetime => local(instant, zone.as_ref()),
            _ => format!(
                "CAST({} AS {})",
                local(instant, zone.as_ref()),
                target.duckdb_name()
            ),
        };
        return Ok(typed(sql, target));
    }
    if values.iter().any(is_null) {
        return Ok(null_of(result_type(name)));
    }
    let kinds: Vec<BigqueryType> = values.iter().map(|value| value.data_type).collect();
    let sql = |index: usize| values[index].sql.clone();
    use BigqueryType::{Date, Datetime, Int64, String, Time, Timestamp};
    let emitted = match (name, kinds.as_slice()) {
        ("UNIX_DATE", [Date]) => typed(
            format!(
                "CAST(date_diff('day', DATE '1970-01-01', {}) AS BIGINT)",
                sql(0)
            ),
            Int64,
        ),
        ("DATE_FROM_UNIX_DATE", [Int64]) => guarded(
            vec![(
                Some(vec![format!(
                    "NOT ({} BETWEEN {UNIX_DATE_MIN} AND {UNIX_DATE_MAX})",
                    sql(0)
                )]),
                DATE_RANGE_ERROR,
            )],
            format!(
                "CAST(DATE '1970-01-01' + to_days(CAST({} AS INTEGER)) AS DATE)",
                sql(0)
            ),
            Date,
            false,
        ),
        ("UNIX_SECONDS", [Timestamp]) => typed(
            format!(
                "date_diff('second', TIMESTAMP '1970-01-01 00:00:00', timezone('UTC', {}))",
                sql(0)
            ),
            Int64,
        ),
        ("UNIX_MILLIS", [Timestamp]) => typed(
            format!(
                "date_diff('millisecond', TIMESTAMP '1970-01-01 00:00:00', timezone('UTC', {}))",
                sql(0)
            ),
            Int64,
        ),
        ("UNIX_MICROS", [Timestamp]) => typed(format!("epoch_us({})", sql(0)), Int64),
        ("TIMESTAMP_SECONDS", [Int64]) => from_micros(&sql(0), MICROS_PER_SECOND_TEXT),
        ("TIMESTAMP_MILLIS", [Int64]) => from_micros(&sql(0), MICROS_PER_MILLI_TEXT),
        ("TIMESTAMP_MICROS", [Int64]) => from_micros(&sql(0), "1"),
        ("DATE", [Int64, Int64, Int64]) => {
            let [y, m, d] = [0, 1, 2].map(|index| wrapped(&values[index]));
            in_range(format!("make_date({}, {}, {})", y.0, m.0, d.0), Date)
        }
        ("DATE", [Timestamp, String]) => in_range(
            format!(
                "CAST({} AS DATE)",
                local(&sql(0), Some(&zone(&values[1], at)))
            ),
            Date,
        ),
        ("DATE", [Timestamp | Datetime | Date | String]) => {
            cast_value(&values[0], Date, false, at)?
        }
        ("DATETIME", [Int64, Int64, Int64, Int64, Int64, Int64]) => {
            let [y, mo, d, h, mi, sec] = [0, 1, 2, 3, 4, 5].map(|index| wrapped(&values[index]));
            let stamp = format!(
                "make_timestamp({}, {}, {}, {}, {}, {})",
                y.0, mo.0, d.0, h.0, mi.0, sec.0
            );
            clock_checked(in_range(stamp, Datetime), [&h, &mi, &sec])
        }
        ("DATETIME", [Date, Time]) => typed(format!("({} + {})", sql(0), sql(1)), Datetime),
        ("DATETIME", [Timestamp, String]) => {
            in_range(local(&sql(0), Some(&zone(&values[1], at))), Datetime)
        }
        ("DATETIME", [Timestamp | Date | Datetime | String]) => {
            cast_value(&values[0], Datetime, false, at)?
        }
        ("TIME", [Int64, Int64, Int64]) => {
            let [h, m, sec] = [0, 1, 2].map(|index| wrapped(&values[index]));
            let time = format!("CAST(make_time({}, {}, {}) AS TIME)", h.0, m.0, sec.0);
            clock_checked(typed(time, Time), [&h, &m, &sec])
        }
        ("TIME", [Timestamp, String]) => typed(
            format!(
                "CAST({} AS TIME)",
                local(&sql(0), Some(&zone(&values[1], at)))
            ),
            Time,
        ),
        ("TIME", [Timestamp | Datetime | Time | String]) => {
            cast_value(&values[0], Time, false, at)?
        }
        ("TIMESTAMP", [Date | Datetime | String, String]) => {
            let wall = match kinds[0] {
                Date => format!("CAST({} AS TIMESTAMP)", sql(0)),
                String if values[0].constant.is_some() => {
                    cast_value(&values[0], Datetime, false, at)?.sql
                }
                String => zoneless_timestamp_text(&values[0]).sql,
                _ => sql(0),
            };
            in_range(instant(&wall, Some(&zone(&values[1], at))), Timestamp)
        }
        ("TIMESTAMP", [Date | Datetime | Timestamp | String]) => {
            cast_value(&values[0], Timestamp, false, at)?
        }
        _ => return Err(unsupported()),
    };
    Ok(emitted)
}

/// The type a constructor or conversion returns, for its NULL result.
fn result_type(name: &str) -> BigqueryType {
    match name {
        "DATE" | "DATE_FROM_UNIX_DATE" => BigqueryType::Date,
        "DATETIME" => BigqueryType::Datetime,
        "TIME" => BigqueryType::Time,
        "UNIX_DATE" | "UNIX_SECONDS" | "UNIX_MILLIS" | "UNIX_MICROS" => BigqueryType::Int64,
        _ => BigqueryType::Timestamp,
    }
}

/// The TIMESTAMP `count` units of `scale` microseconds after the Unix epoch, raising past BigQuery's range.
fn from_micros(count: &str, scale: &str) -> Emitted {
    let micros = match scale {
        "1" => count.to_owned(),
        _ => format!("({count} * {scale}::HUGEINT)"),
    };
    guarded(
        vec![(
            Some(vec![format!(
                "NOT ({micros} BETWEEN {MIN_UNIX_MICROS} AND {MAX_UNIX_MICROS})"
            )]),
            DATE_RANGE_ERROR,
        )],
        format!("make_timestamptz(CAST({micros} AS BIGINT))"),
        BigqueryType::Timestamp,
        false,
    )
}

/// An INT64 constructor argument as BigQuery reads it, its low 32 bits as a signed number; folded when known.
fn wrapped(value: &Emitted) -> (String, Option<i64>) {
    match int_constant(value) {
        Some(number) => {
            let low = i64::from(number as i32);
            (low.to_string(), Some(low))
        }
        None => (
            format!(
                "(({0} & {LOW_32_BITS}) - (({0} & {SIGN_BIT_32}) << 1))",
                value.sql
            ),
            None,
        ),
    }
}

/// `result` behind BigQuery's check that an hour, a minute and a second are on the clock; known fields fold.
fn clock_checked(result: Emitted, [hour, minute, second]: [&(String, Option<i64>); 3]) -> Emitted {
    let fields = [
        (hour, LAST_HOUR),
        (minute, LAST_MINUTE),
        (second, LAST_MINUTE),
    ];
    let known_bad = fields
        .iter()
        .any(|((_, known), last)| known.is_some_and(|value| !(0..=*last).contains(&value)));
    let tests: Vec<String> = fields
        .iter()
        .filter(|((_, known), _)| known.is_none())
        .map(|((sql, _), last)| format!("{sql} BETWEEN 0 AND {last}"))
        .collect();
    let conditions = match (known_bad, tests.is_empty()) {
        (true, _) => Some(Vec::new()),
        (false, true) => None,
        (false, false) => Some(vec![format!("NOT ({})", tests.join(" AND "))]),
    };
    guarded(
        vec![(conditions, DATE_RANGE_ERROR)],
        result.sql,
        result.data_type,
        false,
    )
}

/// The last day of the month, quarter, year, ISO year or week holding a DATE or DATETIME's day.
fn last_day(value: &Emitted, part: Part) -> Option<Emitted> {
    if is_null(value) {
        return Some(null_of(BigqueryType::Date));
    }
    let date = match value.data_type {
        BigqueryType::Date => value.sql.clone(),
        BigqueryType::Datetime => format!("CAST({} AS DATE)", value.sql),
        _ => return None,
    };
    let sql = match (part, week_day(part), duckdb_part(part)) {
        (_, Some(day), _) => format!("({} + 6)", week_start(&date, day)),
        (Part::Month | Part::Quarter | Part::Year, _, Some(part_name)) => format!(
            "CAST(date_trunc('{part_name}', {date}) + INTERVAL 1 {part_name} - INTERVAL 1 DAY AS DATE)"
        ),
        (Part::IsoYear, ..) => format!(
            "(CAST(date_trunc('isoyear', {date}) AS DATE) + 7 * week(make_date(isoyear({date}), 12, 28)) - 1)"
        ),
        _ => return None,
    };
    Some(in_range(sql, BigqueryType::Date))
}

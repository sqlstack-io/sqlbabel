//! DATE_BUCKET, DATETIME_BUCKET and TIMESTAMP_BUCKET: the lower bound of the bucket of a given width, counted from an origin, that holds a value.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{expression, is_null};
use crate::bigquery::conversion::_helpers::expressions::intervals::{fields, known};
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::expressions::temporal::{decimal, temporal, utc_micros};
use crate::bigquery::conversion::_helpers::support::guards::guarded;
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::bigquery::conversion::constants::{
    DATE_RANGE_ERROR, MIN_DATE_SQL, MIN_DATETIME_SQL, MIN_TIMESTAMP_SQL, TEMPORAL_RULE,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// Each bucket function, the type it buckets, the origin it counts from when none is given, the first value of its type, and which of an INTERVAL's months, days and microseconds its width may hold.
const BUCKET_FUNCTIONS: [Bucketing<'static>; 3] = [
    Bucketing {
        name: "DATE_BUCKET",
        kind: BigqueryType::Date,
        origin: "1950-01-01",
        low: MIN_DATE_SQL,
        allowed: [true, true, false],
    },
    Bucketing {
        name: "DATETIME_BUCKET",
        kind: BigqueryType::Datetime,
        origin: "1950-01-01 00:00:00",
        low: MIN_DATETIME_SQL,
        allowed: [true, true, true],
    },
    Bucketing {
        name: "TIMESTAMP_BUCKET",
        kind: BigqueryType::Timestamp,
        origin: "1950-01-01 00:00:00+00:00",
        low: MIN_TIMESTAMP_SQL,
        allowed: [false, true, true],
    },
];
/// The message of a guard raising BigQuery's error for a width it does not bucket by.
const WIDTH_ERROR: &str = "argument rejected: Bucket width INTERVAL must have exactly one non-zero part, none negative, of the parts allowed";
/// What follows the year and month of a known origin that starts a month at midnight, from which DuckDB's month buckets count as BigQuery's do.
const MONTH_STARTS: [&str; 2] = ["-01", "-01 00:00:00"];
const YEAR_AND_MONTH: usize = 7;
const DATE_LENGTH: usize = 10;
/// What a DATE's or DATETIME's text needs after it to read as a UTC instant's.
const MIDNIGHT_UTC: &str = " 00:00:00+00:00";
const UTC_OFFSET: &str = "+00:00";
/// Microseconds since 1970 of BigQuery's first instant, 0001-01-01 00:00:00 UTC.
const FIRST_MICROS: i128 = -62_135_596_800_000_000;
/// Year times 12 plus the month from zero, of January in year 1.
const FIRST_MONTH: i128 = 12;
const LAST_YEAR: i128 = 9999;
const MONTHS_PER_YEAR: i128 = 12;
const MICROS_PER_DAY: i128 = 86_400_000_000;
const MICROS_PER_SECOND: i128 = 1_000_000;
const SECONDS_PER_MINUTE: i128 = 60;
/// The month counted from March from which a year counted from March reaches the next calendar year: January.
const MARCH_BASED_JANUARY: i128 = 10;
const FEBRUARY: i128 = 2;
/// The last day of the month ZetaSQL's month buckets and DuckDB's month arithmetic agree on for any origin.
const LAST_SHARED_DAY: i128 = 28;
const MONTH_RANGE: std::ops::Range<usize> = 5..7;
const DAY_RANGE: std::ops::Range<usize> = 8..10;
const YEAR_RANGE: std::ops::Range<usize> = 0..4;
pub(crate) const MONTH_ORIGIN_REASON: &str = "by months from an origin that is not a known day from the 1st to the 28th or a month's last day";
const MONTH_ORIGIN_ERROR: &str = "statement unsupported: month buckets from an origin after the 28th that is not its month's last day, where ZetaSQL compares the unclamped day";

/// `name(arguments)` for the bucket functions; `None` for any other function.
pub(crate) fn bucket_call(
    name: &str,
    arguments: &[Value],
    safe: bool,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let function = *BUCKET_FUNCTIONS
        .iter()
        .find(|function| function.name == name)?;
    let _rule = site.log.rule(TEMPORAL_RULE);
    if safe {
        return Some(Err(refused_function(
            name,
            "no rule converts a bucket function with the SAFE. prefix".to_owned(),
        )));
    }
    Some(bucketed(function, arguments, site))
}

/// A bucket function: its name, the type it buckets, its default origin's text, that type's first value, and the width parts it allows.
#[derive(Clone, Copy)]
struct Bucketing<'a> {
    name: &'a str,
    kind: BigqueryType,
    origin: &'a str,
    low: &'a str,
    allowed: [bool; 3],
}

fn bucketed(
    function: Bucketing<'_>,
    arguments: &[Value],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let name = function.name;
    let unsupported =
        |why: String| outside_function(name, format!("no rule converts {name} {why}"));
    let (value, width, origin) = match arguments {
        [value, width] => (
            expression(value, site)?,
            expression(width, site)?,
            default_origin(function.kind),
        ),
        [value, width, origin] => (
            expression(value, site)?,
            expression(width, site)?,
            expression(origin, site)?,
        ),
        _ => return Err(unsupported("without two or three arguments".to_owned())),
    };
    for (argument, expected) in [
        (&value, function.kind),
        (&width, BigqueryType::Interval),
        (&origin, function.kind),
    ] {
        if !matches!(argument.data_type, BigqueryType::Null) && argument.data_type != expected {
            return Err(unsupported(format!(
                "with a {} where it takes a {}",
                argument.data_type.name(),
                expected.name()
            )));
        }
    }
    if [&value, &width, &origin].into_iter().any(is_null) {
        return Ok(null_of(function.kind));
    }
    let known_width = known(&width);
    let month_check = month_origin_check(function.kind, &width, &origin);
    if month_check.as_ref().is_some_and(Vec::is_empty) {
        return Err(unsupported(MONTH_ORIGIN_REASON.to_owned()));
    }
    if known_width.is_some_and(|parts| !valid_width(parts, function.allowed)) {
        return Ok(guarded(
            vec![(Some(Vec::new()), WIDTH_ERROR)],
            String::new(),
            function.kind,
            false,
        ));
    }
    let result = bucket_start(function.kind, &value.sql, &width, &origin);
    let width_check = known_width
        .is_none()
        .then(|| vec![width_rejected(&width.sql, function.allowed)]);
    let boundary = match (&origin.constant, known_width) {
        (Some(Constant::Temporal(text)), Some(parts)) => first_start(function.kind, text, parts),
        _ => None,
    };
    let known_value = match &value.constant {
        Some(Constant::Temporal(text)) => micros_of(function.kind, text),
        _ => None,
    };
    let range_check = match (boundary, known_value) {
        (Some((start, _)), Some(micros)) => (micros < start).then(Vec::new),
        (Some((FIRST_MICROS, _)), None) => None,
        (Some((_, text)), None) => Some(vec![format!(
            "{} < {}",
            value.sql,
            temporal(function.kind, text).sql
        )]),
        (None, _) => Some(vec![format!("{result} < {}", function.low)]),
    };
    Ok(guarded(
        vec![
            (month_check, MONTH_ORIGIN_ERROR),
            (width_check, WIDTH_ERROR),
            (range_check, DATE_RANGE_ERROR),
        ],
        result,
        function.kind,
        false,
    ))
}

/// The bucket function's rules for values of `kind`.
fn rules(kind: BigqueryType) -> Bucketing<'static> {
    BUCKET_FUNCTIONS
        .into_iter()
        .find(|function| function.kind == kind)
        .unwrap_or(BUCKET_FUNCTIONS[0])
}

/// The origin BigQuery buckets values of `kind` from when none is given.
pub(crate) fn default_origin(kind: BigqueryType) -> Emitted {
    temporal(kind, rules(kind).origin.to_owned())
}

/// Whether a width that may count months starts from an origin where ZetaSQL, which compares against the origin's unclamped day, may pick another bucket than DuckDB's month arithmetic.
pub(crate) fn month_origin_unproven(
    kind: BigqueryType,
    width: Option<[i128; 3]>,
    origin: &Emitted,
) -> bool {
    if !rules(kind).allowed[0] || width.is_some_and(|[months, ..]| months == 0) {
        return false;
    }
    let Some(Constant::Temporal(text)) = &origin.constant else {
        return true;
    };
    let part = |range: std::ops::Range<usize>| text.get(range).and_then(decimal).map(i128::from);
    match (part(YEAR_RANGE), part(MONTH_RANGE), part(DAY_RANGE)) {
        (Some(year), Some(month), Some(day)) => {
            day > LAST_SHARED_DAY && day != last_day(year, month)
        }
        _ => true,
    }
}

/// When a bucket by `width` from `origin` may differ from ZetaSQL's: `None` when it cannot, the conditions that all hold when it does, or none at all when it always does.
fn month_origin_check(
    kind: BigqueryType,
    width: &Emitted,
    origin: &Emitted,
) -> Option<Vec<String>> {
    let known_width = known(width);
    if !month_origin_unproven(kind, known_width, origin) {
        return None;
    }
    let mut conditions: Vec<String> = Vec::new();
    if known_width.is_none() {
        let [months, ..] = fields(&width.sql);
        conditions.push(format!("{months} <> 0"));
    }
    if origin.constant.is_none() {
        let o = &origin.sql;
        conditions.push(format!("day({o}) > {LAST_SHARED_DAY}"));
        conditions.push(format!("day({o}) <> day(last_day({o}))"));
    }
    Some(conditions)
}

/// Whether BigQuery buckets values of `kind` by a width of these months, days and microseconds.
pub(crate) fn bucket_width_allowed(kind: BigqueryType, parts: [i128; 3]) -> bool {
    valid_width(parts, rules(kind).allowed)
}

/// The start of the bucket of `width` from `origin` that holds the value `value` of `kind`, which may start before BigQuery's range: DuckDB's `time_bucket` where its buckets are BigQuery's, month arithmetic from the origin where they are not.
pub(crate) fn bucket_start(
    kind: BigqueryType,
    value: &str,
    width: &Emitted,
    origin: &Emitted,
) -> String {
    let [months, ..] = fields(&width.sql);
    let in_buckets = format!("time_bucket({}, {value}, {})", width.sql, origin.sql);
    let month_start = matches!(&origin.constant, Some(Constant::Temporal(text))
        if text.get(YEAR_AND_MONTH..).is_some_and(|rest| MONTH_STARTS.contains(&rest)));
    match (rules(kind).allowed[0] && !month_start, known(width)) {
        (false, _) | (true, Some([0, ..])) => in_buckets,
        (true, Some([count, ..])) => in_months(
            [value, &origin.sql],
            (Some(count), &count.to_string()),
            kind,
        ),
        (true, None) => format!(
            "(CASE WHEN {months} = 0 THEN {in_buckets} ELSE {} END)",
            in_months([value, &origin.sql], (None, &months), kind)
        ),
    }
}

/// The number of whole buckets of a known valid `width` from `origin` to the start of the bucket holding `value`, counted down for values before the origin.
pub(crate) fn bucket_index(
    kind: BigqueryType,
    value: &str,
    [months, days, micros]: [i128; 3],
    origin: &Emitted,
) -> String {
    let start = match &origin.constant {
        Some(Constant::Temporal(text)) => micros_of(kind, text).map(|micros| micros.to_string()),
        _ => None,
    }
    .unwrap_or_else(|| format!("epoch_us({})", origin.sql));
    let origin = &origin.sql;
    if months != 0 {
        let elapsed = format!("date_diff('month', {origin}, {value})");
        return format!(
            "CAST(floor(({elapsed} - CAST({origin} + to_months({elapsed}) > {value} AS INTEGER)) / {months}) AS BIGINT)"
        );
    }
    let (elapsed, width) = match kind {
        BigqueryType::Date => (format!("date_diff('day', {origin}, {value})"), days),
        _ => (
            format!("(epoch_us({value}) - {start})"),
            days * MICROS_PER_DAY + micros,
        ),
    };
    format!("({elapsed} // {width} - CAST({elapsed} % {width} < 0 AS BIGINT))")
}

/// The start of the bucket `index` buckets of a known valid `width` after `origin`, a value of `kind`.
pub(crate) fn bucket_at(
    kind: BigqueryType,
    index: &str,
    [months, days, micros]: [i128; 3],
    origin: &str,
) -> String {
    match (months, kind) {
        (0, BigqueryType::Date) => format!("({origin} + CAST({index} * {days} AS INTEGER))"),
        (0, _) => format!(
            "({origin} + to_microseconds({index} * {}))",
            days * MICROS_PER_DAY + micros
        ),
        (_, BigqueryType::Date) => {
            format!("CAST({origin} + to_months(CAST({index} * {months} AS INTEGER)) AS DATE)")
        }
        _ => format!("({origin} + to_months(CAST({index} * {months} AS INTEGER)))"),
    }
}

/// Whether BigQuery buckets by a width of these months, days and microseconds: exactly one part non-zero, none negative, and only parts the function allows.
fn valid_width(parts: [i128; 3], allowed: [bool; 3]) -> bool {
    let nonzero = parts.iter().filter(|part| **part != 0).count();
    nonzero == 1
        && parts.iter().all(|part| *part >= 0)
        && parts
            .iter()
            .zip(allowed)
            .all(|(part, allowed)| allowed || *part == 0)
}

/// The condition under which BigQuery rejects the INTERVAL `width` as a bucket width.
fn width_rejected(width: &str, allowed: [bool; 3]) -> String {
    let parts = fields(width);
    let nonzero: Vec<String> = parts
        .iter()
        .map(|part| format!("CAST({part} <> 0 AS INTEGER)"))
        .collect();
    let disallowed: Vec<String> = parts
        .iter()
        .zip(allowed)
        .filter(|(_, allowed)| !allowed)
        .map(|(part, _)| format!(" OR {part} <> 0"))
        .collect();
    format!(
        "(least({}) < 0 OR {} <> 1{})",
        parts.join(", "),
        nonzero.join(" + "),
        disallowed.concat()
    )
}

/// The start of the bucket of `months` months from `origin` that holds `value`: the last origin plus a multiple of the width at or before the value, a month added to the 31st ending on the month's last day.
fn in_months(
    [value, origin]: [&str; 2],
    (known, months): (Option<i128>, &str),
    kind: BigqueryType,
) -> String {
    let elapsed = format!("date_diff('month', {origin}, {value})");
    let whole = format!("{elapsed} - CAST({origin} + to_months({elapsed}) > {value} AS INTEGER)");
    let multiple = match known {
        Some(1) => whole,
        _ => format!("CAST(floor(({whole}) / {months}) * {months} AS INTEGER)"),
    };
    let start = format!("{origin} + to_months({multiple})");
    match kind {
        BigqueryType::Date => format!("CAST({start} AS DATE)"),
        _ => format!("({start})"),
    }
}

/// Microseconds since 1970 in UTC of a known value of `kind` in its canonical text.
fn micros_of(kind: BigqueryType, text: &str) -> Option<i128> {
    match kind {
        BigqueryType::Date => utc_micros(&format!("{text}{MIDNIGHT_UTC}")),
        BigqueryType::Datetime => utc_micros(&format!("{text}{UTC_OFFSET}")),
        _ => utc_micros(text),
    }
}

/// The first bucket start at or after BigQuery's first value, from a known origin by a known valid width, in microseconds and as text of `kind`; `None` past year 9999.
fn first_start(
    kind: BigqueryType,
    origin: &str,
    [months, days, micros]: [i128; 3],
) -> Option<(i128, String)> {
    let from = micros_of(kind, origin)?;
    let text = match months {
        0 => {
            let width = days * MICROS_PER_DAY + micros;
            let steps = -(from - FIRST_MICROS).div_euclid(width);
            instant_text(kind, from + steps * width)?
        }
        _ => {
            let [year, month, day] = civil(from.div_euclid(MICROS_PER_DAY));
            let index = year * MONTHS_PER_YEAR + month - 1;
            let index = index - (index - FIRST_MONTH).div_euclid(months) * months;
            let (year, month) = (
                index.div_euclid(MONTHS_PER_YEAR),
                index.rem_euclid(MONTHS_PER_YEAR) + 1,
            );
            (year <= LAST_YEAR).then_some(())?;
            let day = day.min(last_day(year, month));
            format!(
                "{year:04}-{month:02}-{day:02}{}",
                origin.get(DATE_LENGTH..)?
            )
        }
    };
    Some((micros_of(kind, &text)?, text))
}

/// The text of `kind` of the instant `micros` microseconds after 1970 in UTC; `None` past year 9999.
fn instant_text(kind: BigqueryType, micros: i128) -> Option<String> {
    let [year, month, day] = civil(micros.div_euclid(MICROS_PER_DAY));
    (year <= LAST_YEAR).then_some(())?;
    let of_day = micros.rem_euclid(MICROS_PER_DAY);
    let date = format!("{year:04}-{month:02}-{day:02}");
    let seconds = of_day / MICROS_PER_SECOND;
    let clock = format!(
        "{:02}:{:02}:{:02}",
        seconds / (SECONDS_PER_MINUTE * SECONDS_PER_MINUTE),
        seconds / SECONDS_PER_MINUTE % SECONDS_PER_MINUTE,
        seconds % SECONDS_PER_MINUTE
    );
    let fraction = match of_day % MICROS_PER_SECOND {
        0 => String::new(),
        part => format!(".{part:06}"),
    };
    Some(match kind {
        BigqueryType::Date => date,
        BigqueryType::Datetime => format!("{date} {clock}{fraction}"),
        _ => format!("{date} {clock}{fraction}{UTC_OFFSET}"),
    })
}

/// The year, month and day of the day `days` days after 1970-01-01.
fn civil(days: i128) -> [i128; 3] {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * from_march + 2) / 5 + 1;
    let month = match from_march < MARCH_BASED_JANUARY {
        true => from_march + 3,
        false => from_march - 9,
    };
    [
        year_of_era + era * 400 + i128::from(month <= FEBRUARY),
        month,
        day,
    ]
}

/// The last day of `month` in `year`.
fn last_day(year: i128, month: i128) -> i128 {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

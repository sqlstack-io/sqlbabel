//! Timestamp literals and casts between DATE and timestamps.

use crate::snowflake::conversion::_helpers::support::steps::parsed_clock;
use crate::snowflake::conversion::constants::WEEKDAY_RULE;
use serde_json::Value;
use sqlbabel_blocks::blocks::constants::{NANOSECOND_DIGITS, SUBMICRO_MESSAGE};
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::blocks::main::string_literal::string_literal;
use sqlbabel_blocks::blocks::models::TextFailure;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::steps::constants::{AUTO_STAMP_ID, TRY_AUTO_STAMP_ID};
use sqlbabel_blocks::steps::main::marked::marked;
use sqlbabel_blocks::temporal::constants::{DUCKDB_CURRENT_DATE, DUCKDB_CURRENT_TIMESTAMP};
use sqlbabel_blocks::temporal::main::epoch_to_timestamp::epoch_to_timestamp;
use sqlbabel_blocks::temporal::main::submicro_check::submicro_check;
use sqlbabel_blocks::temporal::main::truncate_timestamp::truncate_timestamp;
use sqlbabel_blocks::temporal::main::truncate_timestamp_to_date::truncate_timestamp_to_date;
use sqlbabel_blocks::times::constants::{MICROSECOND_PRECISION, TIME_SUBMICRO};
use sqlbabel_blocks::times::main::epoch_clock::epoch_clock;
use sqlbabel_blocks::times::models::TimeFormat;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::diagnostics::constants::ZONED_LOCAL_TIME;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::{
    builtin, temporal_operand, to_time,
};
use crate::snowflake::conversion::_helpers::support::divergence::diverge;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Emitted, Literal};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::function_construct;

use crate::snowflake::conversion::constants::{
    CURRENT_TIME_RULE, HOURS_PER_DAY, MAX_FRACTION_DIGITS, MAX_OFFSET_HOURS, MICROSECOND_DIGITS,
    MINUTE_TEXT_LENGTH, MINUTES_PER_HOUR, NANOSECOND_FIRST_PARTIAL_DAY, NANOSECOND_RANGE_END,
    NANOSECOND_RANGE_START, OFFSET_WITH_COLON, OFFSET_WITHOUT_COLON, SYSDATE_NAME,
    TEXT_TO_TIME_RULE, ZERO_OFFSETS,
};
use sqlbabel_policy::policy::constants::{
    CURRENT_TIME, DATE_TEXT_SPELLING, SESSION_TIMEZONE_UTC, TIMESTAMP_RANGE, TIMESTAMP_TZ_SUBMICRO,
};

/// A timestamp literal in the recorded ISO form: `YYYY-MM-DD[ HH:MI:SS[.f]][ ±HH:MM]`.
struct TimestampText<'a> {
    /// Year, month and day.
    date: (u16, u16, u16),
    /// `YYYY-MM-DD HH:MI:SS`, or the date alone.
    whole: &'a str,
    /// The fractional-second digits.
    fraction: &'a str,
    /// The UTC offset as `±HH:MM`.
    offset: Option<&'a str>,
}

/// A text literal read as a TIMESTAMP_NTZ above microseconds on a day no DuckDB TIMESTAMP_NS reaches.
pub(crate) struct FarTimestamp {
    /// Whether the day lies after DuckDB's nanosecond range, rather than before it.
    pub(crate) future: bool,
    /// The instant as a microsecond TIMESTAMP, when the text has no sub-microsecond part.
    pub(crate) micros: Option<String>,
}

/// `text` as a TIMESTAMP_NTZ `to` above microseconds, on a day wholly outside DuckDB's nanosecond range.
pub(crate) fn far_timestamp(text: &str, to: SnowflakeType) -> Option<FarTimestamp> {
    let SnowflakeType::TimestampNtz { precision } = to else {
        return None;
    };
    let with_seconds = without_seconds(text).then(|| format!("{text}:00"));
    let parsed = parse_timestamp(with_seconds.as_deref().unwrap_or(text), false)?;
    fits(&parsed, precision)?;
    let future = parsed.date > NANOSECOND_RANGE_END;
    if precision <= MICROSECOND_DIGITS || !(future || parsed.date < NANOSECOND_FIRST_PARTIAL_DAY) {
        return None;
    }
    let (micros, submicros) = parsed
        .fraction
        .split_at(parsed.fraction.len().min(usize::from(MICROSECOND_DIGITS)));
    let whole = parsed.whole.replacen('T', " ", 1);
    let micros = submicros
        .bytes()
        .all(|digit| digit == b'0')
        .then(|| match micros {
            "" => whole,
            micros => format!("{whole}.{micros}"),
        });
    Some(FarTimestamp { future, micros })
}

/// A known UTC offset and the local spelling, when the clock fits a naive timestamp.
pub(crate) fn zoned_literal_clock(text: &str) -> Option<(bool, Option<&str>)> {
    let parsed = parse_timestamp(text, true)?;
    let in_range = in_nanosecond_range(parsed.date);
    let utc = parsed
        .offset
        .is_none_or(|offset| ZERO_OFFSETS.contains(&offset_with_colon(offset).as_str()));
    let clock = parsed
        .offset
        .filter(|_| in_range)
        .map(|offset| &text[..text.len() - offset.len() - 1]);
    Some((in_range && utc, clock))
}

/// The DuckDB SQL of a text literal cast to a timestamp type.
pub(crate) fn timestamp_literal(
    text: &str,
    to: SnowflakeType,
    (context, construct): (&Context<'_>, &Construct),
) -> Result<String, String> {
    let unproven = || format!("casting the text '{text}' to {to} has no proven conversion");
    let log = context.log;
    match to {
        SnowflakeType::TimestampNtz { precision } => {
            let with_seconds = without_seconds(text).then(|| format!("{text}:00"));
            let parsed = parse_timestamp(with_seconds.as_deref().unwrap_or(text), false)
                .ok_or_else(unproven)?;
            fits(&parsed, precision).ok_or_else(unproven)?;
            if precision > MICROSECOND_DIGITS && !in_nanosecond_range(parsed.date) {
                if context.fixture_body {
                    diverge(context, TIMESTAMP_RANGE, construct)
                        .map_err(|refusal| refusal.reason)?;
                } else {
                    return Err(format!(
                        "the text '{text}' cast to {to} lies outside DuckDB's nanosecond timestamp range, \
                     1677-09-22 to 2262-04-10, so the converted cast would always raise"
                    ));
                }
            }
            let spelled = match parsed.fraction.is_empty() {
                true => parsed.whole.replacen('T', " ", 1),
                false => format!("{}.{}", parsed.whole.replacen('T', " ", 1), parsed.fraction),
            };
            cast(&string_literal(&spelled, log), to, log)
        }
        SnowflakeType::TimestampTz { precision } | SnowflakeType::TimestampLtz { precision } => {
            let parsed = parse_timestamp(text, true).ok_or_else(unproven)?;
            fits(&parsed, precision).ok_or_else(unproven)?;
            if parsed.offset.is_none() {
                diverge(context, SESSION_TIMEZONE_UTC, construct)
                    .map_err(|refusal| refusal.reason)?;
            }
            let (micros, submicros) = parsed
                .fraction
                .split_at(parsed.fraction.len().min(usize::from(MICROSECOND_DIGITS)));
            if submicros.bytes().any(|digit| digit != b'0') {
                diverge(context, TIMESTAMP_TZ_SUBMICRO, construct)
                    .map_err(|refusal| refusal.reason)?;
                return cast(&raised(SUBMICRO_MESSAGE), to, log);
            }
            let fraction = match micros.is_empty() {
                true => String::new(),
                false => format!(".{micros}"),
            };
            let offset = parsed.offset.map(offset_with_colon).unwrap_or_default();
            let normalised = format!("{}{fraction}{offset}", parsed.whole);
            cast(&string_literal(&normalised, log), to, log)
        }
        _ => Err(unproven()),
    }
}

/// Why `operation` of a `zoned` TIMESTAMP_TZ value, which reads its offset's local time, is refused.
pub(crate) fn zoned_local(operation: &str, zoned: SnowflakeType) -> String {
    format!("{operation} of {zoned}, {ZONED_LOCAL_TIME}")
}

/// A value of `from` cast to the type a branch or column unifies to: naive to zoned as temporal_cast proves.
pub(crate) fn unified_cast(
    sql: &str,
    (from, to): (SnowflakeType, SnowflakeType),
    (context, construct): (&Context<'_>, &Construct),
) -> Result<String, String> {
    match (from, to) {
        (
            SnowflakeType::TimestampNtz { .. } | SnowflakeType::Date,
            SnowflakeType::TimestampLtz { .. } | SnowflakeType::TimestampTz { .. },
        ) => temporal_cast(sql, (from, to), (context, construct)),
        _ => cast(sql, to, context.log),
    }
}

/// The DuckDB SQL of a cast between DATE and timestamp types, or why it is unproven.
pub(crate) fn temporal_cast(
    sql: &str,
    (from, to): (SnowflakeType, SnowflakeType),
    (context, construct): (&Context<'_>, &Construct),
) -> Result<String, String> {
    let log = context.log;
    let range = || diverge(context, TIMESTAMP_RANGE, construct).map_err(|refusal| refusal.reason);
    match (from, to) {
        (
            SnowflakeType::TimestampNtz { precision: from },
            SnowflakeType::TimestampNtz { precision },
        ) if precision < from => Ok(truncate_timestamp(sql, (from, precision), log)),
        (
            SnowflakeType::TimestampNtz { precision: from },
            SnowflakeType::TimestampNtz { precision },
        ) => {
            if from <= MICROSECOND_DIGITS && precision > MICROSECOND_DIGITS {
                range()?;
            }
            cast(sql, to, log)
        }
        (SnowflakeType::TimestampNtz { precision }, SnowflakeType::Date) => {
            Ok(truncate_timestamp_to_date(sql, precision, log))
        }
        (SnowflakeType::Date, SnowflakeType::TimestampNtz { precision }) => {
            if precision > MICROSECOND_DIGITS {
                range()?;
            }
            cast(sql, to, log)
        }
        (
            SnowflakeType::TimestampNtz { precision: from },
            SnowflakeType::TimestampTz { precision } | SnowflakeType::TimestampLtz { precision },
        ) => {
            diverge(context, SESSION_TIMEZONE_UTC, construct).map_err(|refusal| refusal.reason)?;
            let kept = from.min(precision);
            let truncated = truncate_timestamp(sql, (from, kept), log);
            match kept > MICROSECOND_DIGITS {
                true => {
                    diverge(context, TIMESTAMP_TZ_SUBMICRO, construct)
                        .map_err(|refusal| refusal.reason)?;
                    cast(&submicro_check(&truncated, log), to, log)
                }
                false => cast(&truncated, to, log),
            }
        }
        (
            SnowflakeType::Date,
            SnowflakeType::TimestampTz { .. } | SnowflakeType::TimestampLtz { .. },
        ) => {
            diverge(context, SESSION_TIMEZONE_UTC, construct).map_err(|refusal| refusal.reason)?;
            cast(sql, to, log)
        }
        (
            SnowflakeType::TimestampTz { .. },
            SnowflakeType::Date | SnowflakeType::TimestampNtz { .. },
        ) => Err(zoned_local(&format!("casting to {to}"), from)),
        _ => Err(format!("casting {from} to {to} has no proven conversion")),
    }
}

/// Whether a type is DATE or a timestamp.
pub(crate) fn is_temporal(data_type: SnowflakeType) -> bool {
    matches!(
        data_type,
        SnowflakeType::Date
            | SnowflakeType::TimestampNtz { .. }
            | SnowflakeType::TimestampTz { .. }
            | SnowflakeType::TimestampLtz { .. }
    )
}

/// The ISO date a timestamp text literal without an offset spells, its clock dropped.
pub(crate) fn literal_date(text: &str) -> Option<&str> {
    parse_timestamp(text, false).map(|_| &text[..10])
}

fn fits(parsed: &TimestampText<'_>, precision: u8) -> Option<()> {
    (parsed.fraction.len() <= usize::from(precision)).then_some(())
}

fn in_nanosecond_range(date: (u16, u16, u16)) -> bool {
    (NANOSECOND_RANGE_START..NANOSECOND_RANGE_END).contains(&date)
}

/// Whether `text` is `YYYY-MM-DD HH:MI` or `YYYY-MM-DDTHH:MI`, which Snowflake reads with zero seconds.
fn without_seconds(text: &str) -> bool {
    text.len() == MINUTE_TEXT_LENGTH
        && text.as_bytes()[MINUTE_TEXT_LENGTH - 3] == b':'
        && parse_timestamp(text, false).is_none()
}

fn parse_timestamp(text: &str, zoned: bool) -> Option<TimestampText<'_>> {
    let date = text.get(..10)?;
    let parts: Vec<&str> = date.split('-').collect();
    let [year, month, day] = parts.as_slice() else {
        return None;
    };
    let year = digits(year, 4)?;
    let month = digits(month, 2)?;
    let day = digits(day, 2)?;
    valid_date(year, month, day)?;
    let rest = &text[10..];
    let (time, offset) = match zoned {
        true => split_offset(rest)?,
        false => (rest, None),
    };
    let (whole_length, fraction) = match time {
        "" if offset.is_some() => return None,
        "" => (10, ""),
        _ => {
            let clock = match zoned {
                true => time.strip_prefix(' ')?,
                false => time.strip_prefix(' ').or_else(|| time.strip_prefix('T'))?,
            };
            let (clock, fraction) = clock.split_once('.').unwrap_or((clock, ""));
            let fields: Vec<&str> = clock.split(':').collect();
            let [hour, minute, second] = fields.as_slice() else {
                return None;
            };
            let in_range = digits(hour, 2)? < HOURS_PER_DAY
                && digits(minute, 2)? < MINUTES_PER_HOUR
                && digits(second, 2)? < MINUTES_PER_HOUR;
            let fraction_ok = (!time.contains('.') || !fraction.is_empty())
                && fraction.len() <= MAX_FRACTION_DIGITS
                && fraction.bytes().all(|byte| byte.is_ascii_digit());
            (in_range && fraction_ok).then_some(())?;
            (19, fraction)
        }
    };
    Some(TimestampText {
        date: (year, month, day),
        whole: &text[..whole_length],
        fraction,
        offset,
    })
}

/// Splits a trailing ` ±HH:MM` or ` ±HHMM` offset from the time.
fn split_offset(rest: &str) -> Option<(&str, Option<&str>)> {
    for length in [OFFSET_WITH_COLON, OFFSET_WITHOUT_COLON] {
        let Some(start) = rest.len().checked_sub(length) else {
            continue;
        };
        let Some(candidate) = rest.get(start..) else {
            continue;
        };
        let sign = candidate.as_bytes().get(1).copied();
        if !candidate.starts_with(' ') || !matches!(sign, Some(b'+' | b'-')) {
            continue;
        }
        let body = &candidate[2..];
        let (hours, minutes) = body.split_once(':').or_else(|| body.split_at_checked(2))?;
        (digits(hours, 2)? <= MAX_OFFSET_HOURS && digits(minutes, 2)? < MINUTES_PER_HOUR)
            .then_some(())?;
        return Some((&rest[..start], Some(&candidate[1..])));
    }
    Some((rest, None))
}

/// An offset as `±HH:MM`, the spelling DuckDB reads.
fn offset_with_colon(offset: &str) -> String {
    match offset.contains(':') {
        true => offset.to_owned(),
        false => format!("{}:{}", &offset[..3], &offset[3..]),
    }
}

/// The value of exactly `length` decimal digits.
fn digits(text: &str, length: usize) -> Option<u16> {
    if text.len() != length {
        return None;
    }
    text.bytes().try_fold(0_u16, |value, byte| match byte {
        b'0'..=b'9' => value.checked_mul(10)?.checked_add(u16::from(byte - b'0')),
        _ => None,
    })
}

fn valid_date(year: u16, month: u16, day: u16) -> Option<()> {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    (year >= 1 && day >= 1 && day <= days).then_some(())
}

/// Whether `text` is a time in a spelling recordings show Snowflake reading without a format.
pub(crate) fn proven_time_text(text: &str) -> bool {
    let fields: Vec<&str> = text.trim_matches(' ').split(':').collect();
    let small = |field: &str, limit: u32| {
        (1..=2).contains(&field.len())
            && field.bytes().all(|byte| byte.is_ascii_digit())
            && field.parse::<u32>().is_ok_and(|value| value < limit)
    };
    match fields.as_slice() {
        [hour, minute] => small(hour, 24) && small(minute, 60),
        [hour, minute, second] => {
            let (whole, fraction) = second.split_once('.').unwrap_or((second, "1"));
            small(hour, 24)
                && small(minute, 60)
                && small(whole, 60)
                && (1..=9).contains(&fraction.len())
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
        _ => false,
    }
}

/// Whether a time text has a non-zero digit past the sixth fractional one.
pub(crate) fn submicro_time_text(text: &str) -> bool {
    text.trim_matches(' ')
        .split_once('.')
        .and_then(|(_, fraction)| fraction.get(6..))
        .is_some_and(|rest| rest.bytes().any(|byte| byte != b'0'))
}

/// Refuses a literal time with a sub-microsecond part, or allows `time_submicro` for text.
pub(crate) fn time_submicro(
    (literal, precision): (Option<&Literal>, u8),
    construct: &Construct,
    context: &Context<'_>,
) -> Result<(), Refusal> {
    if precision <= MICROSECOND_PRECISION {
        return Ok(());
    }
    match literal {
        Some(Literal::Text(text)) if submicro_time_text(text) => Err(outside_conditions(
            construct.clone(),
            "a TIME literal with a sub-microsecond part, which recordings cannot show".to_owned(),
        )),
        Some(_) => Ok(()),
        None => diverge(context, TIME_SUBMICRO, construct),
    }
}

/// An immediate FF9 display preserves the digits lost when transporting a raw TIME.
pub(super) fn formatted_clock(value: &Value, site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    let name = call_name(&value["function"]);
    if !matches!(name.as_str(), "TIME" | "TO_TIME" | "TRY_TO_TIME") {
        return Ok(None);
    }
    let Some(args) = builtin(value, &name, site) else {
        return Ok(None);
    };
    let construct = function_construct(&name);
    let [source] = args else {
        return to_time(&name, args, &construct, site).map(Some);
    };
    if source.get("column").is_none() {
        return Ok(None);
    }
    let input = convert_expression(source, site)?;
    if input.data_type != SnowflakeType::Varchar {
        return Ok(None);
    }
    let log = site.context.log;
    let _rule = log.rule(TEXT_TO_TIME_RULE);
    diverge(site.context, DATE_TEXT_SPELLING, &construct)?;
    let failure = if name.starts_with("TRY_") {
        TextFailure::Null
    } else {
        TextFailure::Text
    };
    let sql = epoch_clock(&input.sql, true, failure, log);
    Ok(Some(Emitted::new(
        sql,
        SnowflakeType::Time {
            precision: NANOSECOND_DIGITS,
        },
    )))
}

/// Both CAST and TO_DATE call the same registered parser after their own input handling.
pub(super) fn auto_date(
    input: &str,
    trying: bool,
    log: &sqlbabel_diagnostics::provenance::models::ProvenanceLog,
) -> Result<String, String> {
    use sqlbabel_blocks::steps::constants::{AUTO_DATE_ID, TRY_AUTO_DATE_ID};
    sqlbabel_blocks::steps::main::marked::marked(
        if trying {
            TRY_AUTO_DATE_ID
        } else {
            AUTO_DATE_ID
        },
        &[input],
        &[],
        log,
    )
}

/// AUTO date and timestamp input, including dotted dates with trailing text rejected by TRY_TO_DATE.
pub(super) fn auto_temporal(
    input: String,
    trying: bool,
    date_only: bool,
    site: Site<'_>,
) -> Result<Emitted, String> {
    let data_type = match date_only {
        true => SnowflakeType::Date,
        false => SnowflakeType::TimestampNtz {
            precision: NANOSECOND_DIGITS,
        },
    };
    let input = if date_only && trying {
        format!(r"regexp_replace({input}, '^\d{{4}}\.\d\d\.\d\d [a-zA-Z]$', '')")
    } else {
        input
    };
    let sql = if date_only {
        auto_date(&input, trying, site.context.log)?
    } else {
        marked(
            if trying {
                TRY_AUTO_STAMP_ID
            } else {
                AUTO_STAMP_ID
            },
            &[&input],
            &[],
            site.context.log,
        )?
    };
    Ok(Emitted::new(sql, data_type))
}

/// A NULL mask returns NULL rather than selecting AUTO.
pub(super) fn clock_format_column(
    (source, mask): (&Value, &Value),
    trying: bool,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let input = convert_expression(source, site)?;
    let mask = convert_expression(mask, site)?;
    if !matches!(
        input.data_type,
        SnowflakeType::Varchar | SnowflakeType::Null
    ) || mask.data_type != SnowflakeType::Varchar
    {
        return Err(outside_conditions(
            construct.clone(),
            "a clock or format column other than text".to_owned(),
        ));
    }
    diverge(site.context, DATE_TEXT_SPELLING, construct)?;
    let failure = if trying {
        TextFailure::Null
    } else {
        TextFailure::Text
    };
    let read = |format| {
        parsed_clock("clock_pair['v']", format, failure, site.context.log)
            .map_err(|reason| outside_conditions(construct.clone(), reason))
    };
    let sql = format!(
        "list_transform([struct_pack(v := {}, f := {})], lambda clock_pair: CASE \
        WHEN clock_pair['f'] IS NULL OR clock_pair['v'] IS NULL THEN NULL \
        WHEN clock_pair['f'] = 'HH24:MI' THEN {} WHEN clock_pair['f'] = 'HH24MI' THEN {} \
        WHEN clock_pair['f'] = 'HH12:MI AM' THEN {} ELSE {} END)[1]",
        input.sql,
        mask.sql,
        read(TimeFormat::HourMinute)?,
        read(TimeFormat::CompactHourMinute)?,
        read(TimeFormat::HourMinutePeriod)?,
        raised(&format!("{DATE_TEXT_SPELLING}: unsupported clock format"))
    );
    Ok(Emitted::new(
        sql,
        SnowflakeType::Time {
            precision: NANOSECOND_DIGITS,
        },
    ))
}
/// Statement clocks in the session's time zone except for UTC SYSDATE.
pub(crate) fn current_time(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(CURRENT_TIME_RULE);
    if let [arg] = arguments
        && matches!(name, "GETDATE" | "SYSDATE" | "SYSTIMESTAMP")
        && crate::snowflake::conversion::_helpers::support::tree::integer_literal(arg).is_some()
    {
        let error = raised(&tagged_message(
            sqlbabel_diagnostics::failures::constants::TOO_MANY_ARGUMENTS,
            "Too many arguments for statement clock",
        ));
        return Ok(if name == SYSDATE_NAME {
            Emitted::new(
                format!("CAST({error} AS TIMESTAMP_NS)"),
                SnowflakeType::TimestampNtz { precision: 9 },
            )
        } else {
            Emitted::new(
                format!("CAST({error} AS TIMESTAMPTZ)"),
                SnowflakeType::TimestampLtz { precision: 9 },
            )
        });
    }
    let precision = match arguments {
        [] => NANOSECOND_DIGITS,
        [arg]
            if matches!(
                name,
                "CURRENT_TIME" | "CURRENT_TIMESTAMP" | "LOCALTIMESTAMP"
            ) && let Some(digits) =
                crate::snowflake::conversion::_helpers::support::tree::integer_literal(arg) =>
        {
            if digits > u64::from(NANOSECOND_DIGITS) {
                let error = raised(&tagged_message(
                    sqlbabel_diagnostics::failures::constants::CLOCK_PRECISION,
                    "Clock precision exceeds nine digits",
                ));
                return Ok(
                    if name == crate::snowflake::conversion::constants::CURRENT_TIME_NAME {
                        Emitted::new(
                            format!("CAST({error} AS TIME_NS)"),
                            SnowflakeType::Time {
                                precision: NANOSECOND_DIGITS,
                            },
                        )
                    } else {
                        Emitted::new(
                            format!("CAST({error} AS TIMESTAMPTZ)"),
                            SnowflakeType::TimestampLtz {
                                precision: NANOSECOND_DIGITS,
                            },
                        )
                    },
                );
            }
            digits as u8
        }
        _ => {
            return Err(outside_conditions(
                construct.clone(),
                format!("{name} with this precision"),
            ));
        }
    };
    diverge(site.context, CURRENT_TIME, construct)?;
    if name == SYSDATE_NAME {
        return Ok(Emitted::new(
            format!("({DUCKDB_CURRENT_TIMESTAMP} AT TIME ZONE 'UTC')"),
            SnowflakeType::TimestampNtz { precision: 9 },
        ));
    }
    diverge(site.context, SESSION_TIMEZONE_UTC, construct)?;
    Ok(match name {
        "CURRENT_DATE" => Emitted::new(DUCKDB_CURRENT_DATE.to_owned(), SnowflakeType::Date),
        "CURRENT_TIME" | "LOCALTIME" => Emitted::new(
            format!(
                "CAST(CAST({DUCKDB_CURRENT_TIMESTAMP} AT TIME ZONE 'UTC' AS TIMESTAMP_NS) AS TIME_NS)"
            ),
            SnowflakeType::Time { precision },
        ),
        _ => Emitted::new(
            DUCKDB_CURRENT_TIMESTAMP.to_owned(),
            SnowflakeType::TimestampLtz { precision },
        ),
    })
}

/// Explicit FF9 reads the statement's milliseconds even at precision zero. Bare FF uses the width.
pub(super) fn clock_fraction(
    value: &Value,
    written: &str,
    operand: &Emitted,
    site: Site<'_>,
) -> Option<Emitted> {
    use crate::snowflake::text_formats::constants::{BARE_FRACTION, CLOCK_FRACTION};
    if !["CURRENT_TIME", "CURRENT_TIMESTAMP", "LOCALTIMESTAMP"]
        .iter()
        .any(|name| builtin(value, name, site).is_some())
    {
        return None;
    }
    let precision = match operand.data_type {
        SnowflakeType::Time { precision } | SnowflakeType::TimestampLtz { precision } => precision,
        _ => return None,
    };
    let fraction = format!(
        "strftime(make_timestamp_ns(epoch_ns({})), '%n')",
        operand.sql
    );
    let sql = match written {
        CLOCK_FRACTION => fraction,
        BARE_FRACTION => format!("left({fraction}, {precision})"),
        _ => return None,
    };
    Some(Emitted::new(sql, SnowflakeType::Varchar))
}
/// A missing IANA area or a case mismatch is distinct from an unrecorded city.
pub(super) fn invalid_region(zone: &str) -> bool {
    use sqlbabel_blocks::zones::constants::RECORDED_TIME_ZONES;
    let Some((area, _)) = zone.split_once('/') else {
        return false;
    };
    !RECORDED_TIME_ZONES.contains(&zone)
        && (RECORDED_TIME_ZONES
            .iter()
            .any(|name| name.eq_ignore_ascii_case(zone))
            || !RECORDED_TIME_ZONES.iter().any(|name| {
                name.split_once('/')
                    .is_some_and(|(region, _)| region == area)
            }))
}

/// Retain NULL propagation when an invalid source zone would otherwise raise.
pub(super) fn unknown_zone(value: &Emitted) -> Emitted {
    let error = raised(&tagged_message(
        sqlbabel_diagnostics::failures::constants::UNKNOWN_TIME_ZONE,
        "Unknown timezone",
    ));
    Emitted::new(
        format!(
            "CASE WHEN {} IS NULL THEN {} ELSE {error} END",
            value.sql, value.sql
        ),
        value.data_type,
    )
}

/// The value of up to two decimal digits.
pub(super) fn small_integer(digits: &str) -> Option<u8> {
    if digits.is_empty() || digits.len() > crate::snowflake::conversion::constants::SCALE_DIGITS {
        return None;
    }
    digits.bytes().try_fold(0_u8, |value, byte| match byte {
        b'0'..=b'9' => value.checked_mul(10)?.checked_add(byte - b'0'),
        _ => None,
    })
}

/// Format epoch counts through microseconds separately: year 2969 is outside DuckDB's nanosecond range.
pub(super) fn formatted_epoch(
    value: &Value,
    written: &str,
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    use crate::snowflake::conversion::constants::TEXT_TO_TIMESTAMP_RULE;
    use crate::snowflake::text_formats::main::_strftime_pattern::strftime_pattern;
    use sqlbabel_blocks::blocks::constants::{
        CONVERSION_WHITESPACE, EPOCH_SCALE_LIMITS, EPOCH_TEXT_PATTERN,
    };

    let name = "TRY_TO_TIMESTAMP";
    let Some([input]) = builtin(value, name, site) else {
        return Ok(None);
    };
    let Ok(pattern) = strftime_pattern(written, Some(NANOSECOND_DIGITS)) else {
        return Ok(None);
    };
    let log = site.context.log;
    let _rule = log.rule(TEXT_TO_TIMESTAMP_RULE);
    let text = convert_expression(input, site)?;
    if text.data_type != SnowflakeType::Varchar {
        return Ok(None);
    }
    let construct = function_construct(name);
    diverge(site.context, DATE_TEXT_SPELLING, &construct)?;
    diverge(site.context, TIMESTAMP_RANGE, &construct)?;
    let [seconds, millis, micros] = EPOCH_SCALE_LIMITS;
    let mask = string_literal(&pattern, log);
    let ordinary = marked(TRY_AUTO_STAMP_ID, &["stamp"], &[], log)
        .map_err(|reason| outside_conditions(construct, reason))?;
    Ok(Some(Emitted::new(
        format!(
            "list_transform([trim({}, {CONVERSION_WHITESPACE})], lambda stamp: \
             CASE WHEN regexp_full_match(stamp, '{EPOCH_TEXT_PATTERN}') AND TRY_CAST(stamp AS BIGINT) < {micros} \
             THEN strftime(make_timestamp(CAST(stamp AS BIGINT) * CASE \
             WHEN CAST(stamp AS BIGINT) < {seconds} THEN 1000000 \
             WHEN CAST(stamp AS BIGINT) < {millis} THEN 1000 ELSE 1 END), {mask}) \
             ELSE strftime({ordinary}, {mask}) END)[1]",
            text.sql
        ),
        SnowflakeType::Varchar,
    )))
}

/// Render the local clock before the instant conversion discards its offset.
pub(super) fn written_offset(
    value: &Value,
    operand: &Emitted,
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let (input, failure) = if let Some([input]) = builtin(value, "TRY_TO_TIMESTAMP_TZ", site) {
        (input, TextFailure::Null)
    } else if operand.local_literal().is_some()
        && let Some(input) = value.pointer("/cast/this")
        && input.get("column").is_some()
    {
        (input, TextFailure::Text)
    } else {
        return Ok(None);
    };
    let text = convert_expression(input, site)?;
    let wall = marked(
        if matches!(failure, TextFailure::Null) {
            TRY_AUTO_STAMP_ID
        } else {
            AUTO_STAMP_ID
        },
        &["stamp"],
        &[],
        site.context.log,
    )
    .map_err(|reason| outside_conditions(function_construct("TO_CHAR"), reason))?;
    let formatted = super::casts::written_clock(&wall, "stamp", Some(site.context.log));
    let unsupported = raised("Expected a timestamp with an explicit numeric offset");
    Ok(Some(Emitted::new(
        format!(
            "list_transform([CAST({} AS VARCHAR)], lambda stamp: CASE \
                     WHEN stamp IS NULL THEN NULL \
                     WHEN regexp_full_match(stamp, '[0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}} [0-9]{{2}}:[0-9]{{2}}:[0-9]{{2}}([.][0-9]{{1,9}})? [+-]([01][0-9]|2[0-5]):?[0-5][0-9]') \
                     THEN {} ELSE {unsupported} END)[1]",
            text.sql, formatted.sql
        ),
        SnowflakeType::Varchar,
    )))
}

/// NEXT_DAY and PREVIOUS_DAY always move at least one day, even on the requested weekday.
pub(crate) fn weekday(
    (value, day): (&Value, &Value),
    step: &str,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(WEEKDAY_RULE);
    let (operand, _) = temporal_operand(value, construct, site)?;
    let day = convert_expression(day, site)?;
    if !matches!(day.data_type, SnowflakeType::Varchar | SnowflakeType::Null) {
        return Err(outside_conditions(
            construct.clone(),
            "a non-text weekday".to_owned(),
        ));
    }
    let date = match operand.data_type {
        SnowflakeType::TimestampNtz { precision } => {
            truncate_timestamp_to_date(&operand.sql, precision, site.context.log)
        }
        _ => operand.sql,
    };
    Ok(Emitted::new(
        marked(step, &[&date, &day.sql], &[], site.context.log)
            .map_err(|reason| missing(construct.clone(), reason))?,
        SnowflakeType::Date,
    ))
}

/// Mark only the exact operand type and integral scales covered by warehouse proofs.
pub(super) fn integer_epoch(
    operand: &Emitted,
    scale: u8,
    log: &ProvenanceLog,
) -> Result<String, String> {
    if matches!(
        operand.data_type,
        SnowflakeType::Number {
            precision: 38,
            scale: 0
        }
    ) && let Some((_, id)) = sqlbabel_blocks::steps::constants::EPOCH_STEPS
        .iter()
        .find(|(s, _)| *s == scale)
    {
        return marked(id, &[&operand.sql], &[], log);
    }
    Ok(epoch_to_timestamp(&operand.sql, scale, log))
}

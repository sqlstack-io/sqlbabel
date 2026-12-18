//! DATE_PART, EXTRACT, DATE_TRUNC, DATEADD, DATEDIFF, CONVERT_TIMEZONE and TO_TIMESTAMP.

use serde_json::Value;
use sqlbabel_blocks::blocks::constants::{NANOSECOND_DIGITS, SUBMICRO_MESSAGE};
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::blocks::main::exact_decimal_divide::exact_decimal_divide;
use sqlbabel_blocks::blocks::main::string_literal::string_literal;
use sqlbabel_blocks::blocks::models::Divisor;
use sqlbabel_blocks::blocks::models::TextFailure;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::temporal::constants::DATE_FORMATS;
use sqlbabel_blocks::temporal::main::date_add_amount::date_add_amount;
use sqlbabel_blocks::temporal::main::date_add_value::date_add_value;
use sqlbabel_blocks::temporal::main::date_diff_value::date_diff_value;
use sqlbabel_blocks::temporal::main::date_from_parts::date_from_parts;
use sqlbabel_blocks::temporal::main::date_part_value::date_part_value;
use sqlbabel_blocks::temporal::main::date_trunc_value::date_trunc_value;
use sqlbabel_blocks::temporal::main::epoch_to_timestamp::epoch_to_timestamp;
use sqlbabel_blocks::temporal::main::formatted_text_to_date::formatted_text_to_date;
use sqlbabel_blocks::temporal::main::formatted_text_to_timestamp::formatted_text_to_timestamp;
use sqlbabel_blocks::temporal::main::submicro_check::submicro_check;
use sqlbabel_blocks::temporal::main::text_to_timestamp::text_to_timestamp;
use sqlbabel_blocks::temporal::main::timestamp_format::timestamp_format;
use sqlbabel_blocks::temporal::main::timestamp_from_parts::timestamp_from_parts;
use sqlbabel_blocks::temporal::main::truncate_timestamp_to_date::truncate_timestamp_to_date;
use sqlbabel_blocks::temporal::main::utc_to_zone::utc_to_zone;
use sqlbabel_blocks::temporal::main::utc_wall_time::utc_wall_time;
use sqlbabel_blocks::temporal::main::zone_checked::zone_checked;
use sqlbabel_blocks::temporal::main::zone_to_zone::zone_to_zone;
use sqlbabel_blocks::temporal::models::TimestampField;
use sqlbabel_blocks::times::constants::{NANOS_PER_DAY, NANOS_PER_SECOND};
use sqlbabel_blocks::times::main::epoch_clock::epoch_clock;
use sqlbabel_blocks::times::main::text_to_time::text_to_time;
use sqlbabel_blocks::times::main::time_add_value::time_add_value;
use sqlbabel_blocks::times::main::time_diff_value::time_diff_value;
use sqlbabel_blocks::times::main::timestamp_time::timestamp_time;
use sqlbabel_blocks::times::models::TimeFormat;
use sqlbabel_blocks::zones::main::text_to_zoned::text_to_zoned;
use sqlbabel_blocks::zones::main::utc_zoned::utc_zoned;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::INVALID_WEEKDAY;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::constants::{
    DATEDIFF_PRECISIONS, MAX_PRECISION, TIME_DIFF_MICROSECONDS_TYPE, TIME_DIFF_TYPE, UNIT_ALIASES,
};
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::{cast_to, literal_cast};
use crate::snowflake::conversion::_helpers::expressions::operators::is_iso_date;
use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::expressions::temporal::temporal_cast;
use crate::snowflake::conversion::_helpers::expressions::temporal::{
    far_timestamp, proven_time_text, time_submicro, zoned_local,
};
use crate::snowflake::conversion::_helpers::support::declared::rely_on_declared;
use crate::snowflake::conversion::_helpers::support::divergence::diverge;
use crate::snowflake::conversion::_helpers::support::failure::text_failure;
use crate::snowflake::conversion::_helpers::support::scope::Context;
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Literal};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    field, function_construct, keyword, list, node_construct, payload_object, require_understood,
    unexpected_fields,
};
use crate::snowflake::conversion::constants::{
    ADD_MONTHS_RULE, CLOCK_NANOS_FORMAT, CLOCK_OFFSET_FORMAT, COALESCE, CURRENT_TIME_RULE,
    DATE_ARITHMETIC, DATE_FORMAT_RULE, DATE_NAME, DATE_PART_RULE, DATE_PARTS, DAY_NAME_RULE,
    DAY_UNIT, DECIMAL_EPOCH_RULE, FRACTIONAL_DATE_AMOUNT, FROM_PARTS, LAST_DAY_RULE,
    LEAST_GREATEST, MAX_FRACTION_DIGITS_U8, MICROSECOND_DIGITS, MONTH_UNIT,
    MONTHS_BETWEEN_MONTH_NANOSECONDS, MONTHS_BETWEEN_RULE, MONTHS_BETWEEN_TYPE, NULL_BRANCHES,
    OFFSET_FREE_UNITS, OFFSET_ZERO_ZONES, SCALE_DIGITS, SYSDATE_NAME, TEMPORAL_TEXT_FORMAT,
    TEXT_TO_TIME_RULE, TEXT_TO_TIMESTAMP_RULE, TIME_ARITHMETIC, TIME_ZONE_CONVERSION,
    TIMESTAMP_FORMAT_RULE, TIMESTAMP_NTZ_NAME, TIMESTAMP_TIME_RULE, TO_DATE_TEMPORAL,
    TO_TIMESTAMP_TEMPORAL, UTC_OFFSET_ARITHMETIC, UTC_ZONE, WEEKDAY_RULE, ZONE_COLUMNS,
    ZONED_PARTS,
};
use crate::snowflake::text_formats::main::_clock_format::clock_format;
use crate::snowflake::text_formats::main::_strftime_pattern::strftime_pattern;
use sqlbabel_blocks::temporal::constants::{DUCKDB_CURRENT_DATE, DUCKDB_CURRENT_TIMESTAMP};
use sqlbabel_blocks::zones::constants::RECORDED_TIME_ZONES;
use sqlbabel_blocks::zones::main::recorded_zone::recorded_zone;
use sqlbabel_policy::policy::constants::{
    CURRENT_TIME, DATE_TEXT_SPELLING, SESSION_TIMEZONE_UTC, TIME_ZONE_SPELLING, TIMESTAMP_RANGE,
    TIMESTAMP_TZ_SUBMICRO, ZONE_RULES,
};

/// The canonical Snowflake name of a unit written as a keyword, string or parsed field name.
pub(crate) fn unit_name(node: &Value) -> Option<String> {
    let text = match node {
        Value::String(text) => text.clone(),
        Value::Object(object) => match (
            object.get("var"),
            object.get("literal"),
            object.get("Custom"),
        ) {
            (Some(var), _, _) => var.get("this")?.as_str()?.to_owned(),
            (_, Some(literal), _) => literal.get("value")?.as_str()?.to_owned(),
            (_, _, Some(custom)) => custom.as_str()?.to_owned(),
            _ => return None,
        },
        _ => return None,
    };
    let upper = text.to_ascii_uppercase();
    Some(
        UNIT_ALIASES
            .iter()
            .find(|(alias, _)| *alias == upper)
            .map_or(upper, |(_, name)| (*name).to_owned()),
    )
}

/// A DATE or naive timestamp operand, or a UTC-offset one as its UTC wall time and zoned type.
fn temporal_operand(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<(Emitted, Option<SnowflakeType>), Refusal> {
    let emitted = convert_expression(node, site)?;
    temporal_or_refused(emitted, construct, site.context)
}

fn temporal_or_refused(
    emitted: Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<(Emitted, Option<SnowflakeType>), Refusal> {
    let log = context.log;
    match emitted.data_type {
        SnowflakeType::Date | SnowflakeType::TimestampNtz { .. } => Ok((emitted, None)),
        zoned @ SnowflakeType::TimestampTz { precision } if emitted.utc_offset => {
            let _zoned = log.rule(UTC_OFFSET_ARITHMETIC);
            rely_on_declared(&emitted.declared, construct, context)?;
            Ok((
                Emitted {
                    declared: emitted.declared.clone(),
                    ..Emitted::new(
                        utc_wall_time(&emitted.sql, log),
                        SnowflakeType::TimestampNtz {
                            precision: precision.min(MICROSECOND_DIGITS),
                        },
                    )
                },
                Some(zoned),
            ))
        }
        zoned @ SnowflakeType::TimestampTz { .. } => Err(outside_conditions(
            construct.clone(),
            zoned_local(&construct.name, zoned),
        )),
        other => Err(outside_conditions(
            construct.clone(),
            format!("a {other} operand; only DATE and TIMESTAMP_NTZ are covered"),
        )),
    }
}

/// A result computed on a UTC wall time read back as the zoned value at +00:00, or as computed.
fn rezoned(result: Emitted, zoned: Option<SnowflakeType>, log: &ProvenanceLog) -> Emitted {
    match zoned {
        Some(zoned) => Emitted {
            utc_offset: true,
            declared: result.declared,
            ..Emitted::new(utc_zoned(&result.sql, log), zoned)
        },
        None => result,
    }
}

/// A DATE_PART operand: an instant's epoch part, or a value whose clock fields are read.
enum ZonedPart {
    Epoch(String),
    Clock(Box<Emitted>),
}

/// A zoned operand's epoch part, or its UTC wall time where its offset is UTC; others as given.
fn zoned_part_operand(
    operand: Emitted,
    unit: &str,
    (construct, site): (&Construct, Site<'_>),
) -> Result<ZonedPart, String> {
    let log = site.context.log;
    let (precision, utc) = match operand.data_type {
        SnowflakeType::TimestampLtz { precision } => (precision, true),
        SnowflakeType::TimestampTz { precision } => (precision, operand.utc_offset),
        _ => return Ok(ZonedPart::Clock(Box::new(operand))),
    };
    if (!utc || operand.clock_text.is_none())
        && !unit.starts_with("EPOCH_")
        && let Some(local) = operand.local_literal()
    {
        return Ok(ZonedPart::Clock(Box::new(local)));
    }
    if utc && !matches!(unit, "EPOCH_SECOND" | "EPOCH_MILLISECOND") {
        rely_on_declared(&operand.declared, construct, site.context)
            .map_err(|refusal| refusal.reason)?;
    }
    let _zoned = log.rule(ZONED_PARTS);
    match unit {
        "EPOCH_SECOND" | "EPOCH_MILLISECOND" => Ok(ZonedPart::Epoch(date_part_value(
            &operand.sql,
            unit,
            operand.data_type,
            log,
        )?)),
        _ if utc => {
            if let SnowflakeType::TimestampLtz { .. } = operand.data_type {
                diverge(site.context, SESSION_TIMEZONE_UTC, construct)
                    .map_err(|refusal| refusal.reason)?;
            }
            Ok(ZonedPart::Clock(Box::new(Emitted::new(
                utc_wall_time(&operand.sql, log),
                SnowflakeType::TimestampNtz {
                    precision: precision.min(MICROSECOND_DIGITS),
                },
            ))))
        }
        _ => Err(zoned_local(&format!("DATE_PART {unit}"), operand.data_type)),
    }
}

/// DATE_PART(unit, value), EXTRACT(unit FROM value) and YEAR(value)-style calls.
pub(crate) fn date_part(
    unit: &Value,
    value: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(DATE_PART_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let unit = unit_name(unit).ok_or_else(|| refuse("an unreadable date part".to_owned()))?;
    if let Some(part) = super::intervals::span_part(value, &unit, site)? {
        return Ok(part);
    }
    let source = value;
    let value = match unit.as_str() {
        "HOUR" | "MINUTE" | "SECOND" | "NANOSECOND" => {
            super::casts::clock_part_operand(value, site)?
        }
        _ => convert_expression(value, site)?,
    };
    if value.data_type == SnowflakeType::Null {
        let _null = site.context.log.rule(NULL_BRANCHES);
        let null = cast("NULL", SnowflakeType::Varchar, site.context.log).map_err(refuse)?;
        return Ok(Emitted::new(null, SnowflakeType::Null));
    }
    if let Some(local) = value.local_literal()
        && matches!(
            unit.as_str(),
            "TIMEZONE_HOUR" | "TIMEZONEHOUR" | "TIMEZONE_MINUTE" | "TIMEZONEMINUTE"
        )
    {
        let log = site.context.log;
        let _zoned = log.rule(ZONED_PARTS);
        let utc = utc_wall_time(&value.sql, log);
        let offset = format!("date_diff('minute', {utc}, {})", local.sql);
        let part = if unit.ends_with("HOUR") {
            format!("({offset} // 60)")
        } else {
            let guard = raised("Unproven minute sign for negative fractional offsets");
            format!("list_transform([{offset} % 60], lambda m: IF(m < 0, {guard}, m))[1]")
        };
        let ty = SnowflakeType::Number {
            precision: 9,
            scale: 0,
        };
        return Ok(Emitted::new(cast(&part, ty, log).map_err(refuse)?, ty));
    }
    let operand = zoned_part_operand(value, &unit, (construct, site)).map_err(refuse)?;
    let operand = match operand {
        ZonedPart::Epoch(sql) => {
            let data_type = SnowflakeType::Number {
                precision: DATE_PARTS
                    .iter()
                    .find(|(name, _)| *name == unit)
                    .map_or(MAX_PRECISION, |(_, precision)| *precision),
                scale: 0,
            };
            return Ok(Emitted::new(
                cast(&sql, data_type, site.context.log).map_err(refuse)?,
                data_type,
            ));
        }
        ZonedPart::Clock(emitted) => match emitted.data_type {
            SnowflakeType::Time { .. } => *emitted,
            _ => temporal_or_refused(*emitted, construct, site.context)?.0,
        },
    };
    let precision = DATE_PARTS
        .iter()
        .find(|(name, _)| *name == unit)
        .map(|(_, precision)| *precision)
        .ok_or_else(|| refuse(format!("DATE_PART {unit} has no proven conversion")))?;
    let log = site.context.log;
    let value = match (operand.data_type, unit.as_str()) {
        (SnowflakeType::Time { .. }, "HOUR" | "MINUTE" | "SECOND") => {
            let _time = log.rule(TIME_ARITHMETIC);
            format!("{}({})", unit.to_ascii_lowercase(), operand.sql)
        }
        (SnowflakeType::Time { .. }, "NANOSECOND") => {
            let _time = log.rule(TIME_ARITHMETIC);
            format!("epoch_ns({}) % {NANOS_PER_SECOND}", operand.sql)
        }
        (SnowflakeType::Time { .. }, _) => {
            return Err(refuse(format!(
                "DATE_PART {unit} of a TIME has no recording"
            )));
        }
        (SnowflakeType::TimestampNtz { precision: 9 }, "EPOCH_MICROSECOND") => {
            let ordinary =
                date_part_value(&operand.sql, &unit, operand.data_type, log).map_err(refuse)?;
            epoch_micros(source, ordinary, site)?
        }
        _ => date_part_value(&operand.sql, &unit, operand.data_type, log).map_err(refuse)?,
    };
    let data_type = SnowflakeType::Number {
        precision,
        scale: 0,
    };
    Ok(Emitted::new(
        cast(&value, data_type, log).map_err(refuse)?,
        data_type,
    ))
}

/// Read canonical ISO text directly at the requested resolution, even on days outside TIMESTAMP_NS.
fn epoch_micros(source: &Value, ordinary: String, site: Site<'_>) -> Result<String, Refusal> {
    if let Some(text) = source.pointer("/cast/this")
        && text.get("column").is_some()
        && let column = convert_expression(text, site)?
        && column.data_type == SnowflakeType::Varchar
    {
        let sql = column.sql;
        return Ok(format!(
            "CASE WHEN regexp_full_match({sql}, '[0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}}( ([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]([.][0-9]{{1,9}})?)?') \
             AND NOT starts_with({sql}, '0000-') AND TRY_CAST({sql} AS TIMESTAMP) IS NOT NULL THEN epoch_us(CAST({sql} AS TIMESTAMP)) ELSE {ordinary} END"
        ));
    }
    Ok(ordinary)
}

/// EXTRACT and the single-part functions such as YEAR(value).
pub(crate) fn extract(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct(kind);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this", "field"], &construct)?;
    let value = field(payload, "this", &construct)?;
    let unit = match payload.get("field") {
        Some(unit) => unit.clone(),
        None => Value::String(kind.to_owned()),
    };
    date_part(&unit, value, &construct, site)
}

fn invalid_time_day(data_type: SnowflakeType) -> Emitted {
    let error = raised(&tagged_message(
        sqlbabel_diagnostics::failures::constants::INVALID_TIME_COMPONENT,
        "DAY is not a valid date/time component for TIME",
    ));
    Emitted::new(format!("CAST({error} AS TIME_NS)"), data_type)
}

/// DATE_TRUNC(unit, value), keeping the value's type.
pub(crate) fn date_trunc(
    unit: &Value,
    value: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(DATE_ARITHMETIC);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let unit = unit_name(unit).ok_or_else(|| refuse("an unreadable unit".to_owned()))?;
    let operand = convert_expression(value, site)?;
    if matches!(operand.data_type, SnowflakeType::Time { .. }) && matches!(unit.as_str(), "DAY") {
        return Ok(invalid_time_day(operand.data_type));
    }
    if matches!(operand.data_type, SnowflakeType::Time { .. })
        && matches!(unit.as_str(), "HOUR" | "MINUTE")
    {
        let sql = format!(
            "CAST(CAST(date_trunc('{unit}', make_timestamp_ns(epoch_ns({}))) AS TIMESTAMP_NS) AS TIME_NS)",
            operand.sql
        );
        return Ok(Emitted::new(
            cast(&sql, operand.data_type, site.context.log).map_err(refuse)?,
            operand.data_type,
        ));
    }
    if !operand.utc_offset
        && let (Some(local), Some(text)) = (operand.local_literal(), &operand.clock_text)
    {
        let log = site.context.log;
        let wall = date_trunc_value(&local.sql, &unit, local.data_type, log).map_err(refuse)?;
        let truncated = format!(
            "strftime({wall}, '%Y-%m-%d %H:%M:%S.%g') || regexp_extract({text}, ' [+-][0-9:]+$')"
        );
        let instant = text_to_zoned(&truncated, TextFailure::Text, log);
        return Ok(Emitted {
            literal_clock: Some(wall),
            clock_text: Some(truncated),
            ..Emitted::new(utc_zoned(&instant, log), operand.data_type)
        });
    }
    let (operand, zoned) = temporal_or_refused(operand, construct, site.context)?;
    let sql = date_trunc_value(&operand.sql, &unit, operand.data_type, site.context.log)
        .map_err(refuse)?;
    Ok(rezoned(
        Emitted {
            declared: operand.declared,
            ..Emitted::new(sql, operand.data_type)
        },
        zoned,
        site.context.log,
    ))
}

/// TIME_SLICE buckets start at the epoch, or the Monday of its week. END is exclusive.
pub(crate) fn time_slice(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(DATE_ARITHMETIC);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let (value, length, unit, end) = match arguments {
        [value, length, unit] => (value, length, unit, false),
        [value, length, unit, side] => {
            let end = match unit_name(side).as_deref() {
                Some("START") => false,
                Some("END") => true,
                _ => return Err(refuse("TIME_SLICE needs START or END".to_owned())),
            };
            (value, length, unit, end)
        }
        _ => {
            return Err(refuse(
                "TIME_SLICE needs three or four arguments".to_owned(),
            ));
        }
    };
    let value = convert_expression(value, site)?;
    let length = convert_expression(length, site)?;
    let zero = match &length.literal {
        Some(Literal::Number(text)) => match text.parse::<i32>() {
            Ok(n) if n >= 0 => n == 0,
            _ => return Err(refuse("TIME_SLICE needs a positive length".to_owned())),
        },
        _ => false,
    };
    if !matches!(length.data_type, SnowflakeType::Number { scale: 0, .. }) {
        return Err(refuse("TIME_SLICE needs a whole slice length".to_owned()));
    }
    let clock = matches!(value.data_type, SnowflakeType::TimestampNtz { .. });
    let base = match value.data_type {
        SnowflakeType::Date => value.sql,
        SnowflakeType::TimestampNtz { .. } => {
            date_trunc_value(&value.sql, "SECOND", value.data_type, log).map_err(refuse)?
        }
        _ => {
            return Err(refuse(
                "TIME_SLICE needs a DATE or TIMESTAMP_NTZ".to_owned(),
            ));
        }
    };
    let unit = unit_name(unit).ok_or_else(|| refuse("an unreadable TIME_SLICE unit".to_owned()))?;
    let origin = match unit.as_str() {
        "WEEK" => "1969-12-29",
        "YEAR" | "QUARTER" | "MONTH" | "DAY" => "1970-01-01",
        "HOUR" | "MINUTE" | "SECOND" if clock => "1970-01-01",
        _ => {
            return Err(refuse(format!(
                "TIME_SLICE of {} by {unit}",
                value.data_type
            )));
        }
    };
    let interval = format!("INTERVAL (CAST({} AS INTEGER)) {unit}", length.sql);
    let start = format!("time_bucket({interval}, {base}, DATE '{origin}')");
    let sql = if zero {
        raised(&tagged_message(
            sqlbabel_diagnostics::failures::constants::INVALID_SLICE_LENGTH,
            "Invalid slice length",
        ))
    } else if end {
        format!("{start} + {interval}")
    } else {
        start
    };
    Ok(Emitted::new(
        cast(&sql, value.data_type, log).map_err(refuse)?,
        value.data_type,
    ))
}

/// DAYNAME or MONTHNAME as a three-letter English name.
pub(crate) fn calendar_name(
    value: &Value,
    pattern: &str,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(DAY_NAME_RULE);
    let emitted = convert_expression(value, site)?;
    let operand = match emitted.local_literal() {
        Some(local) => local,
        None => temporal_or_refused(emitted, construct, site.context)?.0,
    };
    Ok(Emitted::new(
        format!("strftime({}, '{pattern}')", operand.sql),
        SnowflakeType::Varchar,
    ))
}

/// NEXT_DAY and PREVIOUS_DAY always move at least one day, even on the requested weekday.
pub(crate) fn weekday(
    (value, day): (&Value, &Value),
    direction: &str,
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
    let invalid = raised(&tagged_message(
        INVALID_WEEKDAY,
        "Weekday is not recognized",
    ));
    let sql = format!(
        "list_transform([struct_pack(d := {date}, w := lower(left(ltrim({}), 2)))], lambda a: \
        CASE WHEN a['d'] IS NULL OR a['w'] IS NULL THEN NULL ELSE a['d'] {direction} CAST(1 + \
        ((6 {direction} (coalesce(list_position(['mo','tu','we','th','fr','sa','su'], a['w']), {invalid}) - isodow(a['d']))) % 7) AS INTEGER) END)[1]",
        day.sql
    );
    Ok(Emitted::new(sql, SnowflakeType::Date))
}

/// LAST_DAY of a DATE or TIMESTAMP_NTZ in a calendar period.
pub(crate) fn last_day(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(LAST_DAY_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let (value, unit) = match arguments {
        [value] => (value, MONTH_UNIT.to_owned()),
        [value, unit] if keyword(unit).as_deref() == Some(MONTH_UNIT) => {
            (value, MONTH_UNIT.to_owned())
        }
        [value, unit] => (
            value,
            unit_name(unit).ok_or_else(|| refuse("an unreadable LAST_DAY unit".to_owned()))?,
        ),
        _ => return Err(refuse("LAST_DAY needs a date and optional unit".to_owned())),
    };
    let operand = convert_expression(value, site)?;
    let operand = match operand.local_literal() {
        Some(local) if !operand.utc_offset => local,
        _ => temporal_or_refused(operand, construct, site.context)?.0,
    };
    let date = match operand.data_type {
        SnowflakeType::TimestampNtz { precision } => {
            truncate_timestamp_to_date(&operand.sql, precision, site.context.log)
        }
        _ => operand.sql.clone(),
    };
    let sql = match unit.as_str() {
        "MONTH" => format!("last_day({date})"),
        "YEAR" | "QUARTER" | "WEEK" => {
            format!("CAST(date_trunc('{unit}', {date}) + INTERVAL 1 {unit} AS DATE) - 1")
        }
        _ => return Err(refuse(format!("LAST_DAY of {unit}"))),
    };
    Ok(Emitted {
        declared: operand.declared,
        ..Emitted::new(sql, SnowflakeType::Date)
    })
}

/// DATEADD(unit, amount, value) with a NUMBER(p,0) amount; a TIMESTAMP_NTZ widens to nanoseconds.
pub(crate) fn date_add(
    (unit, amount, value): (&Value, &Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(DATE_ARITHMETIC);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let unit = unit_name(unit).ok_or_else(|| refuse("an unreadable unit".to_owned()))?;
    let amount = convert_expression(amount, site)?;
    let operand = convert_expression(value, site)?;
    shift((&unit, amount), operand, false, (construct, site))
}

/// ADD_MONTHS(value, months): DATEADD of the rounded months, a month's last day kept the last day.
pub(crate) fn add_months(
    parts: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(ADD_MONTHS_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [value, amount] = parts else {
        return Err(refuse(format!("ADD_MONTHS of {} arguments", parts.len())));
    };
    let operand = convert_expression(value, site)?;
    let amount = convert_expression(amount, site)?;
    match (operand.data_type, amount.data_type) {
        (
            SnowflakeType::Date
            | SnowflakeType::TimestampNtz { .. }
            | SnowflakeType::TimestampTz { .. },
            SnowflakeType::Number { .. } | SnowflakeType::Null,
        ) => shift((MONTH_UNIT, amount), operand, true, (construct, site)),
        (operand, amount) => Err(refuse(format!(
            "ADD_MONTHS of {operand} and {amount}, which no recording shows"
        ))),
    }
}

/// MONTHS_BETWEEN(a, b) of DATEs and naive timestamps, whole or over a 31-day month, as recorded.
pub(crate) fn months_between(
    parts: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(MONTHS_BETWEEN_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [later, earlier] = parts else {
        return Err(refuse(format!(
            "MONTHS_BETWEEN of {} arguments",
            parts.len()
        )));
    };
    let (later, earlier) = (
        convert_expression(later, site)?,
        convert_expression(earlier, site)?,
    );
    let read = |value: &Emitted| match value.data_type {
        SnowflakeType::Date => Ok((value.sql.clone(), "0".to_owned())),
        SnowflakeType::TimestampNtz { precision } => {
            let day = truncate_timestamp_to_date(&value.sql, precision, log);
            let clock = format!(
                "(epoch_ns({}) - epoch_ns(CAST({day} AS TIMESTAMP)))",
                value.sql
            );
            Ok((day, clock))
        }
        other => Err(refuse(format!(
            "MONTHS_BETWEEN of a {other}, which no recording shows"
        ))),
    };
    let ((a, a_clock), (b, b_clock)) = (read(&later)?, read(&earlier)?);
    let whole = format!("((year({a}) - year({b})) * 12 + month({a}) - month({b}))");
    let whole_only =
        format!("(day({a}) = day({b}) OR (last_day({a}) = {a} AND last_day({b}) = {b}))");
    let month = MONTHS_BETWEEN_MONTH_NANOSECONDS;
    let numerator = format!(
        "(CAST({whole} AS HUGEINT) * {month} + CAST(day({a}) - day({b}) AS HUGEINT) * {} \
         + CAST({a_clock} AS HUGEINT) - CAST({b_clock} AS HUGEINT))",
        month / 31
    );
    let (divided, _) = exact_decimal_divide(
        (&numerator, MAX_PRECISION, 0),
        (&month.to_string(), MAX_PRECISION, 0),
        (
            MONTHS_BETWEEN_TYPE,
            false,
            Divisor::Literal(&month.to_string()),
        ),
        log,
    )
    .map_err(refuse)?;
    let whole = cast(whole.as_str(), MONTHS_BETWEEN_TYPE, log).map_err(refuse)?;
    Ok(Emitted::new(
        format!("(CASE WHEN {whole_only} THEN {whole} ELSE {divided} END)"),
        MONTHS_BETWEEN_TYPE,
    ))
}

/// `operand` moved by `amount` of `unit`; with `month_end`, a month's last day stays a last day.
fn shift(
    (unit, mut amount): (&str, Emitted),
    operand: Emitted,
    month_end: bool,
    (construct, site): (&Construct, Site<'_>),
) -> Result<Emitted, Refusal> {
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    match amount.data_type {
        SnowflakeType::Number { scale: 0, .. } => {}
        SnowflakeType::Number { .. } | SnowflakeType::Float => {
            let _rule = site.context.log.rule(FRACTIONAL_DATE_AMOUNT);
            amount = Emitted::new(
                format!("round({})", amount.sql),
                SnowflakeType::Number {
                    precision: 38,
                    scale: 0,
                },
            );
        }
        SnowflakeType::Null if month_end => {}
        other => return Err(refuse(format!("a {other} amount"))),
    }
    if matches!(unit, "HOUR")
        && !operand.utc_offset
        && let Some(zone) = &operand.zone
    {
        let log = site.context.log;
        let _zoned = log.rule(UTC_OFFSET_ARITHMETIC);
        let ty = SnowflakeType::TimestampNtz {
            precision: MICROSECOND_DIGITS,
        };
        let utc = utc_wall_time(&operand.sql, log);
        let wall = utc_to_zone(&utc, zone, ty, log);
        let advance = |sql, amount| {
            shift(
                (unit, amount),
                Emitted::new(sql, ty),
                false,
                (construct, site),
            )
        };
        let instant = advance(utc, amount.clone())?;
        let local = advance(wall, amount)?;
        return Ok(Emitted {
            literal_clock: Some(local.sql),
            ..Emitted::new(utc_zoned(&instant.sql, log), operand.data_type)
        });
    }
    let operand = match operand.data_type {
        SnowflakeType::Date if matches!(unit, "HOUR") => {
            let midnight = SnowflakeType::TimestampNtz { precision: 0 };
            Emitted::new(
                cast(&operand.sql, midnight, site.context.log).map_err(refuse)?,
                midnight,
            )
        }
        SnowflakeType::Time { .. } if matches!(unit, "DAY") => {
            return Ok(invalid_time_day(operand.data_type));
        }
        SnowflakeType::Varchar => {
            let ntz = SnowflakeType::TimestampNtz { precision: 9 };
            let sql = cast_to(&operand, &ntz.to_string(), false, (site.context, construct))
                .map_err(refuse)?;
            Emitted::new(sql, ntz)
        }
        _ => operand,
    };
    if !operand.utc_offset
        && let (Some(local), Some(text)) = (operand.local_literal(), &operand.clock_text)
    {
        let wall = shift((unit, amount), local, month_end, (construct, site))?;
        let log = site.context.log;
        let shifted = format!(
            "strftime({}, '%Y-%m-%d %H:%M:%S.%n') || regexp_extract({text}, ' [+-][0-9:]+$')",
            wall.sql
        );
        let instant = text_to_zoned(&shifted, TextFailure::Text, log);
        let sql = utc_zoned(&submicro_check(&instant, log), log);
        return Ok(Emitted {
            literal_clock: Some(wall.sql),
            clock_text: Some(shifted),
            ..Emitted::new(sql, operand.data_type)
        });
    }
    let (operand, zoned) = match operand.data_type {
        SnowflakeType::Time { .. } => (operand, None),
        local @ SnowflakeType::TimestampLtz { precision } => {
            let _zoned = site.context.log.rule(UTC_OFFSET_ARITHMETIC);
            diverge(site.context, SESSION_TIMEZONE_UTC, construct)?;
            let wall = SnowflakeType::TimestampNtz {
                precision: precision.min(MICROSECOND_DIGITS),
            };
            let sql = utc_wall_time(&operand.sql, site.context.log);
            (Emitted::new(sql, wall), Some(local))
        }
        _ => temporal_or_refused(operand, construct, site.context)?,
    };
    let amount = Emitted::new(
        date_add_amount(&amount.sql, site.context.log),
        amount.data_type,
    );
    if let SnowflakeType::Time { .. } = operand.data_type {
        let _time = site.context.log.rule(TIME_ARITHMETIC);
        let sql =
            time_add_value(&operand.sql, (unit, &amount.sql), site.context.log).map_err(refuse)?;
        return Ok(Emitted::new(sql, operand.data_type));
    }
    if let SnowflakeType::TimestampNtz { precision } = operand.data_type
        && precision > MICROSECOND_DIGITS
    {
        diverge(site.context, TIMESTAMP_RANGE, construct)?;
    }
    let sql = date_add_value(
        &operand.sql,
        (unit, &format!("CAST({} AS BIGINT)", amount.sql)),
        operand.data_type,
        site.context.log,
    )
    .map_err(refuse)?;
    let sql = match month_end {
        true => kept_month_end((&operand.sql, sql), operand.data_type, site.context.log)
            .map_err(refuse)?,
        false => sql,
    };
    let (sql, data_type) = match operand.data_type {
        SnowflakeType::TimestampNtz { precision } if precision < MAX_FRACTION_DIGITS_U8 => {
            let nanoseconds = SnowflakeType::TimestampNtz {
                precision: MAX_FRACTION_DIGITS_U8,
            };
            let widened = temporal_cast(
                &sql,
                (operand.data_type, nanoseconds),
                (site.context, construct),
            )
            .map_err(refuse)?;
            (widened, nanoseconds)
        }
        other => (sql, other),
    };
    Ok(rezoned(
        Emitted {
            declared: operand.declared,
            ..Emitted::new(sql, data_type)
        },
        zoned,
        site.context.log,
    ))
}

/// `shifted` moved on to its month's last day where `original`, of `data_type`, is a month's last day.
fn kept_month_end(
    (original, shifted): (&str, String),
    data_type: SnowflakeType,
    log: &ProvenanceLog,
) -> Result<String, String> {
    let day = |sql: &str| match data_type {
        SnowflakeType::TimestampNtz { precision } => {
            truncate_timestamp_to_date(sql, precision, log)
        }
        _ => sql.to_owned(),
    };
    let (before, after) = (day(original), day(&shifted));
    let days = format!(
        "CASE WHEN last_day({before}) = {before} \
         THEN datediff('day', {after}, last_day({after})) ELSE 0 END"
    );
    date_add_value(&shifted, (DAY_UNIT, &days), data_type, log)
}

/// DATEDIFF(unit, start, end) with a keyword unit.
pub(crate) fn date_diff(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("date_diff");
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this", "expression", "unit"], &construct)?;
    let unit = payload.get("unit").unwrap_or(&Value::Null);
    let end = field(payload, "this", &construct)?;
    let start = field(payload, "expression", &construct)?;
    date_diff_of((unit, start, end), &construct, site)
}

/// DATEDIFF('unit', start, end), a call with the unit as text.
pub(crate) fn date_diff_call(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [unit, start, end] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "DATEDIFF takes three arguments".to_owned(),
        ));
    };
    date_diff_of((unit, start, end), construct, site)
}

/// Unit boundaries crossed between DATEs, naive timestamps, TIMEs or ISO date literals.
fn date_diff_of(
    (unit, start, end): (&Value, &Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(DATE_ARITHMETIC);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let unit = unit_name(unit).ok_or_else(|| refuse("an unreadable unit".to_owned()))?;
    let start = date_diff_operand(start, construct, site)?;
    let end = date_diff_operand(end, construct, site)?;
    let log = site.context.log;
    let zoned = |emitted: &Emitted| matches!(emitted.data_type, SnowflakeType::TimestampTz { .. });
    if matches!(unit.as_str(), "MINUTE" | "NANOSECOND" | "HOUR")
        && let (Some(a), Some(b)) = (&start.clock_text, &end.clock_text)
    {
        let instant = |text| text_to_zoned(text, TextFailure::Text, log);
        let (a, b) = (instant(a), instant(b));
        let ns = SnowflakeType::TimestampNtz {
            precision: NANOSECOND_DIGITS,
        };
        let sql = match unit.as_str() {
            "NANOSECOND" => {
                format!("(CAST(epoch_ns({b}) AS HUGEINT) - CAST(epoch_ns({a}) AS HUGEINT))")
            }
            "HOUR" if !start.utc_offset => {
                let local = start
                    .literal_clock
                    .as_ref()
                    .ok_or_else(|| refuse(zoned_local("DATEDIFF in HOUR", start.data_type)))?;
                let minutes = date_diff_value((&a, &b), "MINUTE", (ns, ns), log).map_err(refuse)?;
                format!("floor(({minutes} + minute({local})) / 60)")
            }
            _ => date_diff_value((&a, &b), &unit, (ns, ns), log).map_err(refuse)?,
        };
        let precision = DATEDIFF_PRECISIONS
            .iter()
            .find(|(name, _)| *name == unit)
            .map_or(MAX_PRECISION, |(_, p)| *p);
        let target = SnowflakeType::Number {
            precision,
            scale: 0,
        };
        return Ok(Emitted::new(
            cast(&sql, target, log).map_err(refuse)?,
            target,
        ));
    }
    let (start, end) = match (start.utc_offset, end.utc_offset) {
        _ if matches!(unit.as_str(), "DAY" | "MONTH" | "YEAR")
            && let (Some(a), Some(b)) = (start.local_literal(), end.local_literal()) =>
        {
            (a, b)
        }
        _ if zoned(&start) && zoned(&end) && OFFSET_FREE_UNITS.contains(&unit.as_str()) => {
            (utc_wall(start, log), utc_wall(end, log))
        }
        (false, false) if zoned(&start) || zoned(&end) => {
            let zoned = match zoned(&start) {
                true => start.data_type,
                false => end.data_type,
            };
            return Err(refuse(zoned_local(&format!("DATEDIFF in {unit}"), zoned)));
        }
        (false, false) => (start, end),
        (true, true) => {
            let _zoned = log.rule(UTC_OFFSET_ARITHMETIC);
            rely_on_declared(&start.declared, construct, site.context)?;
            rely_on_declared(&end.declared, construct, site.context)?;
            (utc_wall(start, log), utc_wall(end, log))
        }
        (true, false) if zoned(&end) => {
            return Err(refuse(zoned_local(
                &format!("DATEDIFF in {unit}"),
                end.data_type,
            )));
        }
        (false, true) if zoned(&start) => {
            return Err(refuse(zoned_local(
                &format!("DATEDIFF in {unit}"),
                start.data_type,
            )));
        }
        _ => {
            return Err(refuse(
                "a UTC-offset TIMESTAMP_TZ against a value of another kind".to_owned(),
            ));
        }
    };
    if let (SnowflakeType::Time { .. }, SnowflakeType::Time { .. }) =
        (start.data_type, end.data_type)
    {
        let _time = log.rule(TIME_ARITHMETIC);
        let value = time_diff_value((&start.sql, &end.sql), &unit, log).map_err(refuse)?;
        let data_type = match unit.as_str() {
            "MICROSECOND" => TIME_DIFF_MICROSECONDS_TYPE,
            _ => TIME_DIFF_TYPE,
        };
        return Ok(Emitted::new(
            cast(&value, data_type, log).map_err(refuse)?,
            data_type,
        ));
    }
    let precision = DATEDIFF_PRECISIONS
        .iter()
        .find(|(name, _)| *name == unit)
        .map(|(_, precision)| *precision)
        .ok_or_else(|| refuse(format!("DATEDIFF in {unit} has no recorded type")))?;
    let data_type = SnowflakeType::Number {
        precision,
        scale: 0,
    };
    let value = date_diff_value(
        (&start.sql, &end.sql),
        &unit,
        (start.data_type, end.data_type),
        log,
    )
    .map_err(refuse)?;
    Ok(Emitted::new(
        cast(&value, data_type, log).map_err(refuse)?,
        data_type,
    ))
}

/// A DATEDIFF operand: a DATE, naive timestamp or local one at its UTC wall time, or an ISO date.
fn date_diff_operand(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let emitted = convert_expression(node, site)?;
    match (&emitted.data_type, &emitted.literal) {
        (
            SnowflakeType::Date | SnowflakeType::TimestampNtz { .. } | SnowflakeType::Time { .. },
            _,
        ) => Ok(emitted),
        (SnowflakeType::TimestampTz { .. }, _) => Ok(emitted),
        (SnowflakeType::TimestampLtz { precision }, _) => {
            let _zoned = site.context.log.rule(UTC_OFFSET_ARITHMETIC);
            diverge(site.context, SESSION_TIMEZONE_UTC, construct)?;
            Ok(Emitted::new(
                utc_wall_time(&emitted.sql, site.context.log),
                SnowflakeType::TimestampNtz {
                    precision: (*precision).min(MICROSECOND_DIGITS),
                },
            ))
        }
        (SnowflakeType::Varchar, Some(Literal::Text(text))) if is_iso_date(text) => {
            Ok(Emitted::new(
                cast(&emitted.sql, SnowflakeType::Date, site.context.log)
                    .map_err(|reason| outside_conditions(construct.clone(), reason))?,
                SnowflakeType::Date,
            ))
        }
        (other, _) => Err(outside_conditions(
            construct.clone(),
            format!(
                "a {other} operand; only DATE, TIMESTAMP_NTZ, TIMESTAMP_LTZ and ISO date literals are covered"
            ),
        )),
    }
}

/// CONVERT_TIMEZONE: three arguments from 'UTC' on a naive timestamp, or two on any timestamp.
pub(crate) fn convert_timezone(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TIME_ZONE_CONVERSION);
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let log = site.context.log;
    match arguments {
        [source, target, value] => {
            let source = zone_operand(source, construct, site)?;
            let target = zone_operand(target, construct, site)?;
            let operand = convert_expression(value, site)?;
            if matches!(operand.data_type, SnowflakeType::TimestampTz { .. }) {
                return Err(refuse(
                    "three-argument CONVERT_TIMEZONE requires TIMESTAMP_NTZ, not TIMESTAMP_TZ (Snowflake error 1044)",
                ));
            }
            let SnowflakeType::TimestampNtz { precision } = operand.data_type else {
                return Err(refuse(
                    "a three-argument conversion of a value other than TIMESTAMP_NTZ",
                ));
            };
            if precision > MICROSECOND_DIGITS {
                diverge(site.context, TIMESTAMP_RANGE, construct)?;
            }
            let sql = match source.literal.as_deref() {
                Some(zone) if zone == UTC_ZONE => {
                    utc_to_zone(&operand.sql, &target.sql, operand.data_type, log)
                }
                _ => zone_to_zone(
                    &operand.sql,
                    [&source.sql, &target.sql],
                    operand.data_type,
                    log,
                ),
            };
            Ok(Emitted::new(sql, operand.data_type))
        }
        [target, value] => {
            let target = zone_operand(target, construct, site)?;
            let operand = convert_expression(value, site)?;
            let zoned = match operand.data_type {
                SnowflakeType::TimestampTz { precision }
                | SnowflakeType::TimestampLtz { precision } => {
                    if let SnowflakeType::TimestampLtz { .. } = operand.data_type {
                        diverge(site.context, SESSION_TIMEZONE_UTC, construct)?;
                    }
                    let to = SnowflakeType::TimestampTz { precision };
                    (
                        cast(&operand.sql, to, log).map_err(|reason| refuse(&reason))?,
                        to,
                    )
                }
                SnowflakeType::TimestampNtz { precision } => {
                    let to = SnowflakeType::TimestampTz { precision };
                    let sql = temporal_cast(
                        &operand.sql,
                        (operand.data_type, to),
                        (site.context, construct),
                    )
                    .map_err(|reason| refuse(&reason))?;
                    (sql, to)
                }
                _ => return Err(refuse("CONVERT_TIMEZONE of a value other than a timestamp")),
            };
            Ok(Emitted {
                utc_offset: target
                    .literal
                    .as_deref()
                    .is_some_and(|zone| zone == UTC_ZONE),
                zone: Some(target.sql.clone()),
                ..Emitted::new(
                    match target.literal {
                        Some(_) => zoned.0,
                        None => zone_checked(&zoned.0, &target.sql, log),
                    },
                    zoned.1,
                )
            })
        }
        _ => Err(refuse("CONVERT_TIMEZONE with these arguments")),
    }
}

/// TO_TIMESTAMP, TO_TIMESTAMP_NTZ and TO_DATE of text, and TO_TIMESTAMP of an integer NUMBER.
pub(crate) fn to_timestamp(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if let ("TRY_TO_DATE" | "TO_DATE", [value, format]) = (name, arguments) {
        return formatted_date((value, format), name.starts_with("TRY_"), construct, site);
    }
    let _rule = site.context.log.rule(TEXT_TO_TIMESTAMP_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let log = site.context.log;
    let trying = name.starts_with("TRY_");
    let date_only = name.ends_with("_DATE");
    if let ([value, format], false) = (arguments, date_only)
        && (trying
            || matches!(
                convert_expression(format, site)?.literal,
                Some(Literal::Text(_))
            ))
    {
        return formatted_timestamp((value, format), trying, construct, site);
    }
    let [value, rest @ ..] = arguments else {
        return Err(refuse(format!("{name} without an argument")));
    };
    let operand = convert_expression(value, site)?;
    let scale = match rest {
        [] => None,
        [scale] => match convert_expression(scale, site)?.literal {
            Some(Literal::Number(digits)) => {
                small_integer(&digits).filter(|scale| *scale <= MAX_FRACTION_DIGITS_U8)
            }
            _ => None,
        }
        .map(Some)
        .ok_or_else(|| refuse(format!("{name} with a format or a non-literal scale")))?,
        _ => return Err(refuse(format!("{name} with these arguments"))),
    };
    match (operand.data_type, scale, date_only) {
        (SnowflakeType::Varchar | SnowflakeType::Null, None, _) => {
            diverge(site.context, DATE_TEXT_SPELLING, construct)?;
            if !date_only {
                diverge(site.context, TIMESTAMP_RANGE, construct)?;
            }
            let data_type = match date_only {
                true => SnowflakeType::Date,
                false => SnowflakeType::TimestampNtz { precision: 9 },
            };
            Ok(Emitted::new(
                text_to_timestamp(&operand.sql, (text_failure(trying), date_only), log),
                data_type,
            ))
        }
        (SnowflakeType::Number { scale: 0, .. }, scale, false) if !trying => {
            let scale = scale.unwrap_or(0);
            diverge(site.context, TIMESTAMP_RANGE, construct)?;
            Ok(Emitted::new(
                epoch_to_timestamp(&operand.sql, scale, log),
                SnowflakeType::TimestampNtz { precision: scale },
            ))
        }
        (SnowflakeType::Number { scale, .. }, None, false)
            if !trying && scale <= MAX_FRACTION_DIGITS_U8 =>
        {
            let _decimal = log.rule(DECIMAL_EPOCH_RULE);
            diverge(site.context, TIMESTAMP_RANGE, construct)?;
            let units = format!(
                "(CAST({} AS DECIMAL(38,{scale})) * {})",
                operand.sql,
                10_u64.pow(u32::from(scale))
            );
            Ok(Emitted::new(
                epoch_to_timestamp(&units, scale, log),
                SnowflakeType::TimestampNtz { precision: scale },
            ))
        }
        (
            SnowflakeType::Date
            | SnowflakeType::TimestampNtz { .. }
            | SnowflakeType::TimestampLtz { .. }
            | SnowflakeType::TimestampTz { .. },
            None,
            true,
        ) => {
            let _temporal = log.rule(TO_DATE_TEMPORAL);
            let sql =
                cast_to(&operand, DATE_NAME, false, (site.context, construct)).map_err(refuse)?;
            Ok(Emitted::new(sql, SnowflakeType::Date))
        }
        (SnowflakeType::TimestampNtz { precision: 9 }, None, false) if !trying => {
            let _temporal = log.rule(TO_TIMESTAMP_TEMPORAL);
            Ok(operand)
        }
        (
            SnowflakeType::Date
            | SnowflakeType::TimestampNtz { .. }
            | SnowflakeType::TimestampTz { .. },
            None,
            false,
        ) if !trying
            && (!matches!(operand.data_type, SnowflakeType::TimestampTz { .. })
                || ((operand.utc_offset || operand.literal_clock.is_some())
                    && name.ends_with("_NTZ"))) =>
        {
            let _temporal = log.rule(TO_TIMESTAMP_TEMPORAL);
            let sql = cast_to(
                &operand,
                TIMESTAMP_NTZ_NAME,
                false,
                (site.context, construct),
            )
            .map_err(refuse)?;
            Ok(Emitted::new(
                sql,
                SnowflakeType::TimestampNtz { precision: 9 },
            ))
        }
        (other, _, _) => Err(refuse(format!("{name} of {other} with these arguments"))),
    }
}

/// TO_TIMESTAMP_NTZ, TO_TIMESTAMP or their TRY_ forms of text in a literal format of recorded elements.
fn formatted_timestamp(
    (value, format): (&Value, &Value),
    trying: bool,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TIMESTAMP_FORMAT_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let Some(Literal::Text(written)) = convert_expression(format, site)?.literal else {
        return Err(refuse(
            "a timestamp format that is not literal text".to_owned(),
        ));
    };
    let known = timestamp_format(&written).map_err(refuse)?;
    if !trying
        && known
            .fields
            .iter()
            .any(|field| matches!(field, TimestampField::ShortYear | TimestampField::MonthName))
    {
        return Err(refuse(format!(
            "the format '{written}', recorded only under the TRY_ forms"
        )));
    }
    let operand = convert_expression(value, site)?;
    if !matches!(
        operand.data_type,
        SnowflakeType::Varchar | SnowflakeType::Null
    ) {
        return Err(refuse(format!(
            "a formatted timestamp of {}",
            operand.data_type
        )));
    }
    diverge(site.context, DATE_TEXT_SPELLING, construct)?;
    diverge(site.context, TIMESTAMP_RANGE, construct)?;
    Ok(Emitted::new(
        formatted_text_to_timestamp(&operand.sql, (&known, trying), site.context.log),
        SnowflakeType::TimestampNtz { precision: 9 },
    ))
}

/// TRY_TO_TIMESTAMP_TZ of text without a format: the instant it names, at the session's UTC.
pub(crate) fn to_timestamp_tz(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_TO_TIMESTAMP_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [value] = arguments else {
        return Err(refuse(
            "TRY_TO_TIMESTAMP_TZ with a format or a scale".to_owned(),
        ));
    };
    let operand = convert_expression(value, site)?;
    if !matches!(
        operand.data_type,
        SnowflakeType::Varchar | SnowflakeType::Null
    ) {
        return Err(refuse(format!(
            "TRY_TO_TIMESTAMP_TZ of {}",
            operand.data_type
        )));
    }
    diverge(site.context, DATE_TEXT_SPELLING, construct)?;
    diverge(site.context, TIMESTAMP_RANGE, construct)?;
    let wall = text_to_zoned(&operand.sql, TextFailure::Null, site.context.log);
    let sql = temporal_cast(
        &wall,
        (
            SnowflakeType::TimestampNtz { precision: 9 },
            SnowflakeType::TimestampTz { precision: 9 },
        ),
        (site.context, construct),
    )
    .map_err(refuse)?;
    Ok(Emitted::new(
        sql,
        SnowflakeType::TimestampTz { precision: 9 },
    ))
}

/// TO_DATE or TRY_TO_DATE of text in a literal format SQLBabel reads exactly.
fn formatted_date(
    (value, format): (&Value, &Value),
    trying: bool,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(DATE_FORMAT_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let mask = convert_expression(format, site)?;
    let (written, dynamic) = match mask.literal {
        Some(Literal::Text(text)) => (text, false),
        None if !trying
            && format.get("column").is_some()
            && mask.data_type == SnowflakeType::Varchar =>
        {
            ("YYYY-MM-DD".to_owned(), true)
        }
        _ => {
            return Err(refuse(
                "TO_DATE with a format that is not literal text".to_owned(),
            ));
        }
    };
    let Some(known) = DATE_FORMATS.iter().find(|known| match known.named_month {
        true => known.snowflake == written,
        false => known.snowflake.eq_ignore_ascii_case(&written),
    }) else {
        return Err(refuse(format!(
            "TO_DATE with format '{written}', which no recording shows"
        )));
    };
    let operand = convert_expression(value, site)?;
    if !matches!(
        operand.data_type,
        SnowflakeType::Varchar | SnowflakeType::Null
    ) {
        return Err(refuse(format!(
            "TO_DATE of {} with a format",
            operand.data_type
        )));
    }
    if known.named_month && !trying {
        return Err(refuse(format!(
            "TO_DATE with format '{written}', recorded only under TRY_TO_DATE"
        )));
    }
    diverge(site.context, DATE_TEXT_SPELLING, construct)?;
    let date = formatted_text_to_date(&operand.sql, (known, trying), site.context.log);
    let sql = if dynamic {
        let guard = raised("Expected YYYY-MM-DD as the date format");
        format!(
            "CASE WHEN {0} IS NULL THEN NULL WHEN {0} = 'YYYY-MM-DD' THEN {date} ELSE {guard} END",
            mask.sql
        )
    } else {
        date
    };
    Ok(Emitted::new(sql, SnowflakeType::Date))
}

/// A common future fallback can win only if both timestamps are NULL. Format it separately so the finite winner keeps its nanoseconds.
fn least_fallback(
    value: &Value,
    written: &str,
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let nanos = SnowflakeType::TimestampNtz {
        precision: NANOSECOND_DIGITS,
    };
    if let Some([left, right]) = builtin(value, "LEAST", site)
        && let Some([x, a]) = builtin(left, "COALESCE", site)
        && let Some([y, b]) = builtin(right, "COALESCE", site)
        && let Some((text, target)) = literal_cast(a)
        && target == nanos
        && let Some(sentinel) = far_timestamp(&text, target)
        && sentinel.future
        && literal_cast(b) == Some((text, target))
        && let Some(fallback) = sentinel.micros
        && let Ok(pattern) = strftime_pattern(written, Some(NANOSECOND_DIGITS))
    {
        let log = site.context.log;
        let _least = log.rule(LEAST_GREATEST);
        let _coalesce = log.rule(COALESCE);
        let x = convert_expression(x, site)?;
        let y = convert_expression(y, site)?;
        if x.data_type != nanos || y.data_type != nanos {
            return Err(outside_conditions(
                function_construct("LEAST"),
                "a future fallback beside values other than TIMESTAMP_NTZ(9)".to_owned(),
            ));
        }
        let pattern = string_literal(&pattern, log);
        return Ok(Some(Emitted::new(
            format!(
                "coalesce(strftime(least({}, {}), {pattern}), strftime(TIMESTAMP {}, {pattern}))",
                x.sql,
                y.sql,
                string_literal(&fallback, log)
            ),
            SnowflakeType::Varchar,
        )));
    }
    Ok(None)
}

/// TO_VARCHAR or TO_CHAR of a DATE or TIMESTAMP_NTZ with a literal format of numeric fields.
pub(crate) fn temporal_text(
    (value, format): (&Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEMPORAL_TEXT_FORMAT);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let Some(Literal::Text(written)) = convert_expression(format, site)?.literal else {
        return Err(refuse("a format that is not literal text".to_owned()));
    };
    if let Some(result) = least_fallback(value, &written, site)? {
        return Ok(result);
    }
    if written == CLOCK_OFFSET_FORMAT {
        let (source, truncation) = match builtin(value, "DATE_TRUNC", site) {
            Some([unit, source]) => (
                source,
                Some(unit_name(unit).ok_or_else(|| refuse("an unreadable unit".to_owned()))?),
            ),
            _ => (value, None),
        };
        let operand = convert_expression(source, site)?;
        if let (Some(local), Some(text)) = (operand.local_literal(), &operand.clock_text) {
            let sql = match truncation {
                Some(unit) => {
                    let _rule = site.context.log.rule(DATE_ARITHMETIC);
                    date_trunc_value(&local.sql, &unit, local.data_type, site.context.log)
                        .map_err(refuse)?
                }
                None => local.sql,
            };
            return Ok(super::casts::written_clock(&sql, text, true));
        }
        if truncation.is_none()
            && (builtin(source, "AS_TIMESTAMP_LTZ", site).is_some()
                || (operand.utc_offset && builtin(source, "AS_TIMESTAMP_TZ", site).is_some()))
        {
            if matches!(operand.data_type, SnowflakeType::TimestampLtz { .. }) {
                diverge(site.context, SESSION_TIMEZONE_UTC, construct)?;
            }
            rely_on_declared(&operand.declared, construct, site.context)?;
            let wall = utc_wall_time(&operand.sql, site.context.log);
            return Ok(Emitted::new(
                format!("strftime({wall}, '%Y-%m-%d %H:%M:%S.%n') || ' Z'"),
                SnowflakeType::Varchar,
            ));
        }
        return Err(refuse(zoned_local(
            &format!("the format '{written}'"),
            operand.data_type,
        )));
    }
    let formatted = if written == CLOCK_NANOS_FORMAT {
        super::temporal::formatted_clock(value, site)?
    } else {
        None
    };
    let from_text = formatted.is_some();
    let operand = match formatted {
        Some(clock) => clock,
        None => convert_expression(value, site)?,
    };
    if let SnowflakeType::Time { precision } = operand.data_type {
        let from_parts = builtin(value, "TIME_FROM_PARTS", site).is_some();
        let clock = match builtin(value, "TO_TIME", site) {
            Some([source]) => Some(source),
            _ => value.pointer("/cast/this"),
        };
        let from_clock = written == CLOCK_NANOS_FORMAT
            && clock.is_some_and(|source| {
                projected_clock(source, site)
                    || (precision == NANOSECOND_DIGITS
                        && super::variants::wrapped_column(source, site).is_some())
            });
        if !clock_format(
            &written,
            from_text || from_parts || from_clock || builtin(value, "AS_TIME", site).is_some(),
        ) {
            return Err(refuse(format!(
                "the TIME format '{written}', which no recording shows"
            )));
        }
        let pattern = strftime_pattern(&written, Some(precision)).map_err(refuse)?;
        return Ok(Emitted::new(
            format!(
                "strftime(make_timestamp_ns(epoch_ns({})), {})",
                operand.sql,
                string_literal(&pattern, site.context.log)
            ),
            SnowflakeType::Varchar,
        ));
    }
    let precision = match operand.data_type {
        SnowflakeType::Binary if matches!(written.as_str(), "BASE64" | "HEX") => {
            let encode = if matches!(written.as_str(), "BASE64") {
                "to_base64"
            } else {
                "hex"
            };
            return Ok(Emitted::new(
                format!("{encode}({})", operand.sql),
                SnowflakeType::Varchar,
            ));
        }
        SnowflakeType::Date => None,
        SnowflakeType::TimestampNtz { precision } => Some(precision),
        SnowflakeType::Null => Some(NANOSECOND_DIGITS),
        SnowflakeType::Number { .. } | SnowflakeType::Float => {
            return super::numeric_functions::number_text(&operand, &written, construct, site);
        }
        zoned @ SnowflakeType::TimestampTz { .. } => {
            return Err(refuse(zoned_local(
                &format!("the format '{written}'"),
                zoned,
            )));
        }
        other => return Err(refuse(format!("a format for {other}"))),
    };
    let pattern = strftime_pattern(&written, precision).map_err(refuse)?;
    Ok(Emitted::new(
        format!(
            "strftime({}, {})",
            operand.sql,
            string_literal(&pattern, site.context.log)
        ),
        SnowflakeType::Varchar,
    ))
}

/// An ordinary built-in call, excluding user functions and replacements.
pub(crate) fn builtin<'a>(node: &'a Value, name: &str, site: Site<'_>) -> Option<&'a [Value]> {
    let call = node.get("function")?;
    let fields = call.as_object()?;
    (call_name(call) == name
        && !site.context.schema.functions.contains_key(name)
        && !site.context.options.overrides.contains_key(name)
        && unexpected_fields(fields, &["name", "args"]).is_empty())
    .then(|| list(fields, "args"))
}

/// Only cancel TO_VARIANT at a direct typed read. No JSON value crosses a projection.
pub(crate) fn variant_clock<'a>(value: &'a Value, site: Site<'_>) -> Option<&'a Value> {
    let [clock] = builtin(value, "TO_VARIANT", site)? else {
        return None;
    };
    projected_clock(clock, site).then_some(clock)
}

fn projected_clock(clock: &Value, site: Site<'_>) -> bool {
    clock
        .pointer("/column/name")
        .and_then(crate::snowflake::conversion::_helpers::support::tree::identifier_name)
        .is_some_and(|name| {
            site.context
                .clock_columns
                .iter()
                .any(|(column, _)| *column == name)
        })
}
/// The value of up to two decimal digits.
fn small_integer(digits: &str) -> Option<u8> {
    if digits.is_empty() || digits.len() > SCALE_DIGITS {
        return None;
    }
    digits.bytes().try_fold(0_u8, |value, byte| match byte {
        b'0'..=b'9' => value.checked_mul(10)?.checked_add(byte - b'0'),
        _ => None,
    })
}

/// A time zone argument: its SQL, and its name when a literal.
struct Zone {
    sql: String,
    literal: Option<String>,
}

/// A literal zone name, or a VARCHAR expression naming one per row; a region name relies on DuckDB's zone rules.
fn zone_operand(node: &Value, construct: &Construct, site: Site<'_>) -> Result<Zone, Refusal> {
    if let Some(zone) = zone_literal(node, site) {
        if !RECORDED_TIME_ZONES.contains(&zone.as_str()) {
            return Err(outside_conditions(
                construct.clone(),
                format!(
                    "the time zone '{zone}', whose spelling no recording shows Snowflake accepting"
                ),
            ));
        }
        if !OFFSET_ZERO_ZONES.contains(&zone.as_str()) {
            diverge(site.context, ZONE_RULES, construct)?;
        }
        return Ok(Zone {
            sql: string_literal(&zone, site.context.log),
            literal: Some(zone),
        });
    }
    let emitted = convert_expression(node, site)?;
    match emitted.data_type {
        SnowflakeType::Varchar | SnowflakeType::Null => {
            let log = site.context.log;
            let _column = log.rule(ZONE_COLUMNS);
            diverge(site.context, TIME_ZONE_SPELLING, construct)?;
            diverge(site.context, ZONE_RULES, construct)?;
            Ok(Zone {
                sql: recorded_zone(&emitted.sql),
                literal: None,
            })
        }
        other => Err(outside_conditions(
            construct.clone(),
            format!("a time zone of type {other}"),
        )),
    }
}

/// A zone name given as a string literal in IANA form.
fn zone_literal(node: &Value, site: Site<'_>) -> Option<String> {
    let literal = match convert_expression(node, site) {
        Ok(emitted) => emitted.literal,
        Err(_) => None,
    };
    match literal {
        Some(Literal::Text(zone))
            if !zone.is_empty()
                && zone.chars().all(|character| {
                    character.is_ascii_alphanumeric() || "/_+-".contains(character)
                }) =>
        {
            Some(zone)
        }
        _ => None,
    }
}

/// Statement clocks without a precision, in the session's time zone except for UTC SYSDATE.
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
    if !arguments.is_empty() {
        return Err(outside_conditions(
            construct.clone(),
            format!("{name} with a precision"),
        ));
    }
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
            SnowflakeType::Time { precision: 9 },
        ),
        _ => Emitted::new(
            DUCKDB_CURRENT_TIMESTAMP.to_owned(),
            SnowflakeType::TimestampLtz { precision: 9 },
        ),
    })
}

/// TO_TIME and TRY_TO_TIME of text in the recorded clock formats.
pub(crate) fn to_time(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_TO_TIME_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let (text, format) = match arguments {
        [text] => (text, TimeFormat::Auto),
        [text, mask] if mask.get("column").is_some() => {
            return super::temporal::clock_format_column(
                (text, mask),
                name.starts_with("TRY_"),
                construct,
                site,
            );
        }
        [text, format] => match convert_expression(format, site)?.literal {
            Some(Literal::Text(format)) => match format.as_str() {
                "HH24:MI" => (text, TimeFormat::HourMinute),
                "HH24MI" => (text, TimeFormat::CompactHourMinute),
                "HH12:MI AM" => (text, TimeFormat::HourMinutePeriod),
                other => return Err(refuse(format!("{name} with the format '{other}'"))),
            },
            _ => return Err(refuse(format!("{name} with a format other than a literal"))),
        },
        _ => return Err(refuse(format!("{name} with these arguments"))),
    };
    let mut operand = convert_expression(text, site)?;
    if let Some(local) = operand.local_literal() {
        operand = local;
    }
    if let (SnowflakeType::TimestampTz { precision }, true) =
        (operand.data_type, operand.utc_offset)
    {
        let _zoned = site.context.log.rule(UTC_OFFSET_ARITHMETIC);
        rely_on_declared(&operand.declared, construct, site.context)?;
        operand = Emitted::new(
            utc_wall_time(&operand.sql, site.context.log),
            SnowflakeType::TimestampNtz { precision },
        );
    }
    if let (SnowflakeType::TimestampNtz { precision }, TimeFormat::Auto, false) =
        (operand.data_type, format, name.starts_with("TRY_"))
    {
        let _time = site.context.log.rule(TIMESTAMP_TIME_RULE);
        return Ok(Emitted::new(
            timestamp_time(
                &operand.sql,
                precision > MICROSECOND_DIGITS,
                site.context.log,
            ),
            SnowflakeType::Time {
                precision: NANOSECOND_DIGITS,
            },
        ));
    }
    if !matches!(
        operand.data_type,
        SnowflakeType::Varchar | SnowflakeType::Null
    ) {
        return Err(refuse(format!("{name} of {}", operand.data_type)));
    }
    if format == TimeFormat::Auto {
        time_submicro(
            (operand.literal.as_ref(), NANOSECOND_DIGITS),
            construct,
            site.context,
        )?;
    }
    let proven = format == TimeFormat::Auto
        && matches!(&operand.literal, Some(Literal::Text(text)) if proven_time_text(text));
    if !proven {
        diverge(site.context, DATE_TEXT_SPELLING, construct)?;
    }
    let failure = match name.starts_with("TRY_") {
        true => TextFailure::Null,
        false => TextFailure::Text,
    };
    let data_type = SnowflakeType::Time {
        precision: NANOSECOND_DIGITS,
    };
    let sql = if format == TimeFormat::Auto && text.get("column").is_some() {
        epoch_clock(&operand.sql, false, failure, site.context.log)
    } else {
        text_to_time(
            &operand.sql,
            (format, NANOSECOND_DIGITS),
            failure,
            site.context.log,
        )
    };
    Ok(Emitted::new(sql, data_type))
}

/// DATE_FROM_PARTS(year, month, day) of rounded numbers, with overflowing parts carried.
pub(crate) fn date_from_parts_call(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(FROM_PARTS);
    let [year, month, day] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "DATE_FROM_PARTS with these arguments".to_owned(),
        ));
    };
    let year = whole_part(year, construct, site)?;
    let month = whole_part(month, construct, site)?;
    let day = whole_part(day, construct, site)?;
    Ok(Emitted::new(
        date_from_parts((&year, &month, &day), site.context.log),
        SnowflakeType::Date,
    ))
}

/// TIME_FROM_PARTS carries signed parts through midnight without losing fractional seconds.
pub(crate) fn time_from_parts(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(FROM_PARTS);
    let total = clock_nanos(arguments, construct, site)?;
    let nanos = format!("((({total}) % {NANOS_PER_DAY} + {NANOS_PER_DAY}) % {NANOS_PER_DAY})");
    Ok(Emitted::new(
        format!("CAST(make_timestamp_ns(CAST({nanos} AS BIGINT)) AS TIME_NS)"),
        SnowflakeType::Time {
            precision: NANOSECOND_DIGITS,
        },
    ))
}

/// Signed clock offset before TIME wraps or a timestamp carries into the next date.
fn clock_nanos(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let (hour, minute, second, fraction) = match arguments {
        [h, m, s] => (h, m, s, String::new()),
        [h, m, s, n] => (h, m, s, format!(" + {}", whole_part(n, construct, site)?)),
        _ => {
            return Err(outside_conditions(
                construct.clone(),
                "a clock needs three or four parts".to_owned(),
            ));
        }
    };
    Ok(format!(
        "(({} * 60::HUGEINT + {}) * 60 + {}) * {NANOS_PER_SECOND}{fraction}",
        whole_part(hour, construct, site)?,
        whole_part(minute, construct, site)?,
        whole_part(second, construct, site)?
    ))
}

/// Carry overflowing numeric parts before applying the UTC session zone to LTZ and TZ calls.
pub(crate) fn timestamp_from_parts_call(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(FROM_PARTS);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let log = site.context.log;
    let precision = NANOSECOND_DIGITS;
    let data_type = match name {
        "TIMESTAMP_LTZ_FROM_PARTS" => SnowflakeType::TimestampLtz { precision },
        "TIMESTAMP_TZ_FROM_PARTS" => SnowflakeType::TimestampTz { precision },
        _ => SnowflakeType::TimestampNtz { precision },
    };
    let zoned = !matches!(data_type, SnowflakeType::TimestampNtz { .. });
    if zoned && !matches!(arguments.len(), 6 | 7) {
        return Err(refuse(format!(
            "{name} requires six or seven numeric parts for UTC conversion"
        )));
    }
    let sql = match arguments {
        [date, time] => {
            diverge(site.context, TIMESTAMP_RANGE, construct)?;
            let date = convert_expression(date, site)?;
            let time = convert_expression(time, site)?;
            if !matches!(date.data_type, SnowflakeType::Date | SnowflakeType::Null)
                || !matches!(
                    time.data_type,
                    SnowflakeType::Time { .. } | SnowflakeType::Null
                )
            {
                return Err(refuse(format!(
                    "{name} of {} and {}",
                    date.data_type, time.data_type
                )));
            }
            timestamp_from_parts(&date.sql, &format!("epoch_ns({})", time.sql), log)
        }
        [year, month, day, clock @ ..] => {
            let date = date_from_parts(
                (
                    &whole_part(year, construct, site)?,
                    &whole_part(month, construct, site)?,
                    &whole_part(day, construct, site)?,
                ),
                log,
            );
            let nanos = clock_nanos(clock, construct, site)?;
            if zoned {
                let micros = format!("(({nanos}) // 1000)::BIGINT");
                let micros = if matches!(clock, [_, _, _, _]) {
                    diverge(site.context, TIMESTAMP_TZ_SUBMICRO, construct)?;
                    let error = raised(SUBMICRO_MESSAGE);
                    format!(
                        "CASE WHEN {date} IS NOT NULL AND ({nanos}) % 1000 <> 0 THEN {error} ELSE {micros} END"
                    )
                } else {
                    micros
                };
                format!("({date} + to_microseconds({micros}))")
            } else {
                diverge(site.context, TIMESTAMP_RANGE, construct)?;
                timestamp_from_parts(&date, &format!("({nanos})::BIGINT"), log)
            }
        }
        _ => {
            return Err(refuse(format!("{name} with these arguments")));
        }
    };
    if zoned {
        diverge(site.context, SESSION_TIMEZONE_UTC, construct)?;
        return Ok(Emitted {
            utc_offset: true,
            ..Emitted::new(utc_zoned(&sql, log), data_type)
        });
    }
    Ok(Emitted::new(sql, data_type))
}

/// A NUMBER or FLOAT part as a BIGINT, rounded half away from zero.
fn whole_part(node: &Value, construct: &Construct, site: Site<'_>) -> Result<String, Refusal> {
    let part = convert_expression(node, site)?;
    match part.data_type {
        SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Null => {
            Ok(format!("({})::BIGINT", part.sql))
        }
        SnowflakeType::Number { .. } | SnowflakeType::Float => {
            Ok(format!("round({})::BIGINT", part.sql))
        }
        other => Err(outside_conditions(
            construct.clone(),
            format!("a {other} date or time part"),
        )),
    }
}

/// A UTC-offset TIMESTAMP_TZ as its UTC wall time, a naive timestamp of at most microseconds.
fn utc_wall(emitted: Emitted, log: &ProvenanceLog) -> Emitted {
    let precision = match emitted.data_type {
        SnowflakeType::TimestampTz { precision } => precision.min(MICROSECOND_DIGITS),
        _ => MICROSECOND_DIGITS,
    };
    Emitted::new(
        utc_wall_time(&emitted.sql, log),
        SnowflakeType::TimestampNtz { precision },
    )
}

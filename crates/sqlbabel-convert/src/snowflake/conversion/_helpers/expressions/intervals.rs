//! Interval arithmetic and text projections of qualified intervals.

use crate::snowflake::conversion::_helpers::support::steps::shifted_date;
use serde_json::Value;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::support::divergence::diverge;
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Literal};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    field, is_inert, node_construct, node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::{
    HOURS_PER_DAY, INTERVAL_ARITHMETIC, INTERVAL_DATE_UNITS, INTERVAL_FIELDS, INTERVAL_KIND,
    INTERVAL_MAX_DIGITS, INTERVAL_REFUSAL, INTERVAL_SIMPLE_UNIT, INTERVAL_SPAN,
    INTERVAL_TIMESTAMP_PRECISION, INTERVAL_UNITS, MICROSECOND_DIGITS, MINUTES_PER_HOUR,
    MONTHS_PER_YEAR,
};
use sqlbabel_policy::policy::constants::TIMESTAMP_RANGE;
/// Calendar months keep the DATE type even with a trailing unit.
const INTERVAL_MONTH: &str = "MONTH";

/// Format the signed fields directly: DuckDB's INTERVAL has neither leading precision nor a display scale.
pub(super) fn qualified_text(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    let Some((input, target)) = super::structured::plain_cast(node) else {
        return Ok(None);
    };
    if target["data_type"] != INTERVAL_KIND {
        return Ok(None);
    }
    let _rule = site.context.log.rule(INTERVAL_ARITHMETIC);
    match (target["unit"].as_str(), target["to"].as_str()) {
        (Some("YEAR(2)"), Some("MONTH")) => {
            let value = convert_expression(input, site)?;
            if value.data_type != SnowflakeType::Varchar {
                return Ok(None);
            }
            let invalid = raised("Expected a two-digit year field and a month from 0 to 11");
            Ok(Some(format!(
                "list_transform([trim({})], lambda s: CASE WHEN s IS NULL THEN NULL \
                 WHEN regexp_full_match(s, '[+-]?[0-9]{{1,2}}-(0?[0-9]|1[01])') THEN \
                 if(starts_with(s, '-') AND NOT regexp_full_match(s, '-0+-0+'), '-', '+') || \
                 printf('%d-%02d', regexp_extract(s, '[0-9]+')::INT, regexp_extract(s, '[0-9]+$')::INT) \
                 ELSE {invalid} END)[1]",
                value.sql
            )))
        }
        (Some("DAY(2)"), Some("SECOND(2)")) => difference_text(input, site),
        _ => Ok(None),
    }
}

/// Truncate after subtracting, so a negative sub-centisecond difference prints positive zero.
fn difference_text(input: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    let difference = input.get("paren").map_or(input, |paren| &paren["this"]);
    let Some(sub) = difference.get("sub") else {
        return Ok(None);
    };
    let construct = node_construct("sub");
    let payload = payload_object(sub, &construct)?;
    require_understood(payload, &["left", "right"], &construct)?;
    let left = convert_expression(field(payload, "left", &construct)?, site)?;
    let right = convert_expression(field(payload, "right", &construct)?, site)?;
    if ![left.data_type, right.data_type]
        .iter()
        .all(|ty| matches!(ty, SnowflakeType::TimestampNtz { .. }))
    {
        return Ok(None);
    }
    diverge(site.context, TIMESTAMP_RANGE, &construct)?;
    let overflow = raised("Interval exceeds two day digits");
    Ok(Some(format!(
        "list_transform([(epoch_ns({})::HUGEINT - epoch_ns({})::HUGEINT) // 10000000], lambda n: \
         CASE WHEN abs(n) >= 864000000 THEN {overflow} ELSE \
         if(n < 0, '-', '+') || printf('%d %02d:%02d:%02d.%02d', abs(n) // 8640000, \
         abs(n) // 360000 % 24, abs(n) // 6000 % 60, abs(n) // 100 % 60, abs(n) % 100) END)[1]",
        left.sql, right.sql
    )))
}

/// Extract a whole field before DuckDB can round fractional seconds to microseconds.
pub(super) fn span_part(
    node: &Value,
    unit: &str,
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let Some(interval) = node.get(INTERVAL_KIND) else {
        return Ok(None);
    };
    let spec = &interval["unit"];
    if spec["type"] != INTERVAL_SPAN || interval["this"].get("literal").is_none() {
        return Ok(None);
    }
    let Some(Literal::Text(text)) = convert_expression(&interval["this"], site)?.literal else {
        return Ok(None);
    };
    let Some(part) = span_field(
        &text,
        spec["this"].as_str(),
        spec["expression"].as_str(),
        unit,
    ) else {
        return Ok(None);
    };
    let data_type = SnowflakeType::Number {
        precision: 9,
        scale: 0,
    };
    let sql = cast(&part.to_string(), data_type, site.context.log)
        .map_err(|reason| outside_conditions(node_construct(INTERVAL_KIND), reason))?;
    Ok(Some(Emitted::new(sql, data_type)))
}

fn span_field(text: &str, start: Option<&str>, end: Option<&str>, unit: &str) -> Option<u32> {
    let number = |digits: &str, width: usize| {
        if digits.is_empty() || digits.len() > width {
            return None;
        }
        digits.bytes().try_fold(0_u32, |n, b| match b {
            b'0'..=b'9' => Some(n * 10 + u32::from(b - b'0')),
            _ => None,
        })
    };
    match (start?, end?) {
        ("Year", "Month") => {
            let (years, months) = text.split_once('-')?;
            let years = number(years, INTERVAL_MAX_DIGITS)?;
            let months = number(months, 2).filter(|m| *m < MONTHS_PER_YEAR)?;
            match unit {
                "YEAR" => Some(years),
                "MONTH" => Some(months),
                _ => None,
            }
        }
        ("Day", "Second") => {
            let (days, clock) = text.split_once(' ')?;
            let days = number(days, INTERVAL_MAX_DIGITS)?;
            let (hours, rest) = clock.split_once(':')?;
            let (minutes, seconds) = rest.split_once(':')?;
            let hours = number(hours, 2).filter(|h| *h < u32::from(HOURS_PER_DAY))?;
            let minutes = number(minutes, 2).filter(|m| *m < u32::from(MINUTES_PER_HOUR))?;
            let whole = match seconds.split_once('.') {
                Some((whole, fraction)) => {
                    number(fraction, 9)?;
                    whole
                }
                None => seconds,
            };
            let seconds = number(whole, 2).filter(|s| *s < u32::from(MINUTES_PER_HOUR))?;
            match unit {
                "DAY" => Some(days),
                "HOUR" => Some(hours),
                "MINUTE" => Some(minutes),
                "SECOND" => Some(seconds),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Apply the sign once and move by the entire span, so month-end clamping happens once.
fn span_amount(text: &str, spec: &Value) -> Option<(i64, &'static str)> {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1_i64, rest),
        None => (1, text),
    };
    let start = spec["this"].as_str();
    let end = spec["expression"].as_str();
    let part = |unit| span_field(digits, start, end, unit).map(i64::from);
    match (start?, end?) {
        ("Year", "Month") => {
            let months = part("YEAR")? * i64::from(MONTHS_PER_YEAR) + part("MONTH")?;
            Some((sign * months, INTERVAL_MONTH))
        }
        ("Day", "Second") => {
            let hours = part("DAY")? * i64::from(HOURS_PER_DAY) + part("HOUR")?;
            let minutes = hours * i64::from(MINUTES_PER_HOUR) + part("MINUTE")?;
            let seconds = minutes * 60 + part("SECOND")?;
            let fraction = match digits.split_once('.') {
                Some((_, tail)) if tail.len() <= usize::from(MICROSECOND_DIGITS) => {
                    let width = usize::from(MICROSECOND_DIGITS);
                    let Ok(value) = format!("{tail:0<width$}").parse::<i64>() else {
                        return None;
                    };
                    value
                }
                Some(_) => return None,
                None => 0,
            };
            let micros = seconds.checked_mul(1_000_000)?.checked_add(fraction)?;
            Some((sign * micros, "MICROSECOND"))
        }
        _ => None,
    }
}

/// Whether `payload`, a `+` or `-`, adds an interval to its left operand.
pub(crate) fn adds_interval(payload: &Value) -> bool {
    payload
        .get("right")
        .and_then(node_kind)
        .is_some_and(|(kind, _)| kind == INTERVAL_KIND)
}

/// `value + INTERVAL 'n unit'` or `value - INTERVAL 'n unit'`, as DATEADD of n or -n units.
pub(crate) fn interval_arithmetic(
    (kind, node): (&str, &Value),
    payload: &Value,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let construct = node_construct(kind);
    let log = site.context.log;
    let _rule = log.rule(INTERVAL_ARITHMETIC);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let payload = payload_object(payload, &construct)?;
    let value = convert_expression(field(payload, "left", &construct)?, site)?;
    let interval = field(payload, "right", &construct)?;
    let quoted_value = site
        .context
        .locator
        .source_text(node)
        .is_some_and(|written| {
            let lower = written.to_ascii_lowercase();
            lower.rfind(INTERVAL_KIND).is_some_and(|start| {
                lower[start + INTERVAL_KIND.len()..]
                    .trim_start()
                    .starts_with('\'')
            })
        });
    if !quoted_value {
        return Err(refuse(
            "an INTERVAL whose value is not a quoted string, which no recording shows".to_owned(),
        ));
    }
    let (amount, unit) =
        interval_literal(interval, site)?.ok_or_else(|| refuse(INTERVAL_REFUSAL.to_owned()))?;
    let accepted = match value.data_type {
        SnowflakeType::Date => INTERVAL_DATE_UNITS.contains(&unit),
        SnowflakeType::TimestampNtz { .. } => true,
        _ => false,
    };
    if !accepted {
        return Err(refuse(format!(
            "an INTERVAL in {unit} added to {}",
            value.data_type
        )));
    }
    let unit_outside_quotes = node_kind(interval)
        .and_then(|(_, payload)| payload.get("unit"))
        .is_some_and(|unit| !is_inert(unit));
    let result_type = match value.data_type {
        SnowflakeType::Date if unit == INTERVAL_MONTH || !unit_outside_quotes => {
            SnowflakeType::Date
        }
        SnowflakeType::Date | SnowflakeType::TimestampNtz { .. } => {
            diverge(site.context, TIMESTAMP_RANGE, &construct)?;
            SnowflakeType::TimestampNtz {
                precision: INTERVAL_TIMESTAMP_PRECISION,
            }
        }
        other => other,
    };
    let signed = match kind {
        "sub" => -amount,
        _ => amount,
    };
    let sql = shifted_date(
        &value.sql,
        (unit, &format!("CAST({signed} AS BIGINT)")),
        value.data_type,
        log,
    )
    .map_err(refuse)?;
    let sql = match result_type == value.data_type {
        true => sql,
        false => cast(&sql, result_type, log).map_err(refuse)?,
    };
    Ok(Emitted::new(sql, result_type))
}

/// The amount and canonical unit of `INTERVAL '<n> <unit>'` or `INTERVAL '<n>' <unit>`.
pub(crate) fn interval_literal(
    node: &Value,
    site: Site<'_>,
) -> Result<Option<(i64, &'static str)>, Refusal> {
    let Some(payload) = node_kind(node).and_then(|(_, payload)| payload.as_object()) else {
        return Ok(None);
    };
    let (Some(this), true) = (
        payload.get("this"),
        payload
            .keys()
            .all(|key| INTERVAL_FIELDS.contains(&key.as_str())),
    ) else {
        return Ok(None);
    };
    let Some(Literal::Text(text)) = convert_expression(this, site)?.literal else {
        return Ok(None);
    };
    let written = match payload.get("unit").filter(|unit| !is_inert(unit)) {
        None => {
            let mut words = text.split(' ');
            match (words.next(), words.next(), words.next()) {
                (Some(digits), Some(unit), None) => Some((digits.to_owned(), unit.to_owned())),
                _ => None,
            }
        }
        Some(spec) if spec["type"] == INTERVAL_SPAN => return Ok(span_amount(&text, spec)),
        Some(spec) => spec
            .get("unit")
            .and_then(Value::as_str)
            .filter(|_| spec.get("type").and_then(Value::as_str) == Some(INTERVAL_SIMPLE_UNIT))
            .map(|unit| (text.clone(), unit.to_owned())),
    };
    let Some((digits, written_unit)) = written else {
        return Ok(None);
    };
    let written_unit = written_unit.to_ascii_uppercase();
    if digits.is_empty()
        || digits.len() > INTERVAL_MAX_DIGITS
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Ok(None);
    }
    let amount = digits
        .bytes()
        .fold(0_i64, |amount, digit| amount * 10 + i64::from(digit - b'0'));
    Ok(INTERVAL_UNITS
        .iter()
        .find(|(spellings, _)| spellings.contains(&written_unit.as_str()))
        .map(|(_, unit)| (amount, *unit)))
}

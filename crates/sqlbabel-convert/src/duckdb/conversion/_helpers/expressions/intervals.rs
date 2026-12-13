//! Intervals: DuckDB's interval text and `INTERVAL` literals read when converting, the `to_*` functions building an interval, and interval sums.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::operators::{computed, infix};
use crate::duckdb::conversion::_helpers::expressions::temporal::digit_value;
use crate::duckdb::conversion::_helpers::expressions::text::arity;
use crate::duckdb::conversion::_helpers::support::guards::{doubled, known_double};
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, node_kind, outside_function, refused, refused_function, understood,
};
use crate::duckdb::conversion::constants::{
    AGO_WORD, CLOCK_FIELD_DIGITS, DAYS_PER_MONTH, INTERVAL_DAYS_LIMIT, INTERVAL_MICROS_LIMIT,
    INTERVAL_MONTHS_LIMIT, LITERAL_KIND, MAX_FRACTION_DIGITS, MICROS_PER_DAY, MICROS_PER_HOUR,
    MICROS_PER_MILLISECOND, MICROS_PER_MINUTE, MICROS_PER_SECOND, MINUTES_PER_HOUR,
    NON_FINITE_INTERVAL_DIVERGENCE, SECONDS_PER_MINUTE, TEMPORAL_RANGE_DIVERGENCE,
    TEMPORAL_RANGE_ERROR, TEMPORAL_RULE,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted, Span};

/// An interval's months, days and microseconds before any range is checked.
type Parts = (i128, i128, i128);

/// The months, days and microseconds one of a unit word holds; `None` for a word no rule reads.
fn unit(word: &str) -> Option<Parts> {
    let micros = |size: i64| Some((0, 0, i128::from(size)));
    match word {
        "year" | "years" => Some((12, 0, 0)),
        "quarter" | "quarters" => Some((3, 0, 0)),
        "month" | "months" => Some((1, 0, 0)),
        "decade" | "decades" => Some((120, 0, 0)),
        "century" | "centuries" => Some((1200, 0, 0)),
        "millennium" | "millennia" => Some((12_000, 0, 0)),
        "week" | "weeks" => Some((0, 7, 0)),
        "day" | "days" => Some((0, 1, 0)),
        "hour" | "hours" => micros(MICROS_PER_HOUR),
        "minute" | "minutes" => micros(MICROS_PER_MINUTE),
        "second" | "seconds" => micros(MICROS_PER_SECOND),
        "millisecond" | "milliseconds" => micros(1_000),
        "microsecond" | "microseconds" => micros(1),
        _ => None,
    }
}

/// The BigQuery unit and multiplier writing `INTERVAL n unit` for one of DuckDB's units.
fn bigquery_unit(word: &str) -> Option<(&'static str, i64)> {
    match word.trim_end_matches('s') {
        "year" => Some(("YEAR", 1)),
        "quarter" => Some(("QUARTER", 1)),
        "month" => Some(("MONTH", 1)),
        "decade" => Some(("YEAR", 10)),
        "century" | "centurie" => Some(("YEAR", 100)),
        "millennium" | "millennia" => Some(("YEAR", 1000)),
        "week" => Some(("WEEK", 1)),
        "day" => Some(("DAY", 1)),
        "hour" => Some(("HOUR", 1)),
        "minute" => Some(("MINUTE", 1)),
        "second" => Some(("SECOND", 1)),
        "millisecond" => Some(("MILLISECOND", 1)),
        "microsecond" => Some(("MICROSECOND", 1)),
        _ => None,
    }
}

/// The interval DuckDB reads from `text`: amounts with units and an `[-]H:MM[:SS[.f]]` clock, each signed apart, a final `ago` negating all; `None` for text no rule reads or DuckDB cannot hold.
pub(crate) fn interval_text(text: &str) -> Option<Span> {
    let lowered = text.to_ascii_lowercase();
    let mut words: Vec<&str> = lowered.split_whitespace().collect();
    let ago = words.last().is_some_and(|word| *word == AGO_WORD);
    if ago {
        words.pop();
    }
    if words.is_empty() {
        return None;
    }
    let mut total: Parts = (0, 0, 0);
    let mut index = 0;
    while index < words.len() {
        let (months, days, micros) = match words[index].contains(':') {
            true => {
                index += 1;
                (0, 0, clock_micros(words[index - 1])?)
            }
            false => {
                index += 2;
                amount(words[index - 2], words.get(index - 1)?)?
            }
        };
        total = (total.0 + months, total.1 + days, total.2 + micros);
    }
    let sign = if ago { -1 } else { 1 };
    let narrow = |value: i128, bound: i128| match i64::try_from(value) {
        Ok(narrow) if value.abs() <= bound => Some(narrow),
        _ => None,
    };
    let int32 = i128::from(i32::MAX);
    Some(Span {
        months: narrow(sign * total.0, int32)?,
        days: narrow(sign * total.1, int32)?,
        micros: narrow(sign * total.2, i128::from(i64::MAX))?,
    })
}

/// `number unit` as parts; a fraction only for seconds and milliseconds, and only to whole microseconds.
fn amount(number: &str, word: &str) -> Option<Parts> {
    let (months, days, micros) = unit(word)?;
    let (negative, digits) = match number.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, number.strip_prefix('+').unwrap_or(number)),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let fractional =
        micros == i128::from(MICROS_PER_SECOND) || micros == i128::from(MICROS_PER_MILLISECOND);
    if whole.is_empty()
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte.is_ascii_digit())
        || (!fraction.is_empty() && !fractional)
        || fraction.len() > MAX_FRACTION_DIGITS
    {
        return None;
    }
    let scale = fraction.bytes().fold(1i128, |scale, _| scale * 10);
    let scaled: i128 = digit_value(&format!("{whole}{fraction}"))?;
    let sign = if negative { -1 } else { 1 };
    let micros_total = scaled.checked_mul(micros)?;
    (micros_total % scale == 0).then_some((
        sign * scaled.checked_mul(months)? / scale,
        sign * scaled.checked_mul(days)? / scale,
        sign * micros_total / scale,
    ))
}

/// The microseconds of a `[-]H:MM[:SS[.f]]` clock, its sign applying to all of it.
fn clock_micros(word: &str) -> Option<i128> {
    let (negative, clock) = match word.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, word.strip_prefix('+').unwrap_or(word)),
    };
    let mut parts = clock.split(':');
    let (hours, minutes, seconds) = (parts.next()?, parts.next()?, parts.next().unwrap_or("0"));
    let (seconds, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    if parts.next().is_some()
        || !(digits(hours)
            && minutes.len() == CLOCK_FIELD_DIGITS
            && digits(minutes)
            && digits(seconds))
        || fraction.len() > MAX_FRACTION_DIGITS
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let (minutes, seconds): (i128, i128) = (digit_value(minutes)?, digit_value(seconds)?);
    if minutes >= i128::from(MINUTES_PER_HOUR) || seconds >= i128::from(SECONDS_PER_MINUTE) {
        return None;
    }
    let fraction: i128 = digit_value(&format!("{fraction:0<6}"))?;
    let hours: i128 = digit_value(hours)?;
    let micros = hours * i128::from(MICROS_PER_HOUR)
        + minutes * i128::from(MICROS_PER_MINUTE)
        + seconds * i128::from(MICROS_PER_SECOND)
        + fraction;
    Some(if negative { -micros } else { micros })
}

/// Whether BigQuery holds `span`: at most 10,000 years of months, 3,660,000 days and 87,840,000 hours.
fn bigquery_holds(span: Span) -> bool {
    span.months.abs() <= INTERVAL_MONTHS_LIMIT
        && span.days.abs() <= INTERVAL_DAYS_LIMIT
        && span.micros.abs() <= INTERVAL_MICROS_LIMIT
}

/// `span` as a constant interval, or the range guard's raise where BigQuery holds no such interval.
pub(crate) fn interval_constant(span: Span, construct: &str, site: Site<'_>) -> Emitted {
    if bigquery_holds(span) {
        return constant(Constant::Interval(span), DuckdbType::Interval);
    }
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, construct);
    computed(
        format!(
            "CAST(ERROR({}) AS INTERVAL)",
            string_literal(TEMPORAL_RANGE_ERROR)
        ),
        DuckdbType::Interval,
        true,
    )
}

/// `INTERVAL 'text'`, `INTERVAL n unit` and `INTERVAL (expression) unit`.
pub(crate) fn interval_node(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "interval", &["this", "unit"])?;
    let _rule = site.log.rule(TEMPORAL_RULE);
    let word = match field(node, "unit") {
        Value::Null => None,
        unit => Some(unit_word(unit)?),
    };
    let value = field(node, "this");
    if let Some((LITERAL_KIND, literal)) = node_kind(value) {
        let text = literal
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let written = match &word {
            Some(word) => format!("{text} {word}"),
            None => text.to_owned(),
        };
        return interval_text(&written)
            .map(|span| interval_constant(span, "interval", site))
            .ok_or_else(|| {
                refused(
                    "interval",
                    format!("no rule reads `{written}` as an interval as DuckDB does"),
                )
            });
    }
    let Some(word) = word else {
        return Err(refused(
            "interval",
            "no rule reads an interval from text known only when the query runs".to_owned(),
        ));
    };
    let amount = expression(value, site)?;
    built("interval", &amount, &word, site)
}

/// The lower-case unit word of an `INTERVAL` literal's unit.
fn unit_word(written: &Value) -> Result<String, Refusal> {
    let word = written
        .get("unit")
        .or_else(|| written.get("var").and_then(|var| var.get("this")))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    match unit(&word) {
        Some(_) => Ok(word),
        None => Err(refused(
            "interval",
            format!("no rule converts an interval of the unit `{word}`"),
        )),
    }
}

/// `INTERVAL amount unit` for an integer `amount`, as DuckDB's `to_<unit>` builds it; BigQuery raises past its smaller range.
fn built(
    construct: &str,
    amount: &Emitted,
    word: &str,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if !amount.data_type.is_integer() {
        return Err(outside_function(
            construct,
            format!(
                "no rule builds an interval from a {}",
                amount.data_type.name()
            ),
        ));
    }
    match &amount.constant {
        Some(Constant::Null) => return Ok(constant(Constant::Null, DuckdbType::Interval)),
        Some(Constant::Int(value)) => {
            return interval_text(&format!("{value} {word}"))
                .map(|span| interval_constant(span, construct, site))
                .ok_or_else(|| {
                    refused_function(
                        construct,
                        format!("DuckDB raises building an interval of {value} {word}"),
                    )
                });
        }
        _ => {}
    }
    let Some((bigquery, multiplier)) = bigquery_unit(word) else {
        return Err(refused_function(
            construct,
            format!("no rule converts an interval of the unit `{word}`"),
        ));
    };
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, construct);
    let amount = match multiplier {
        1 => amount.operand(),
        multiplier => format!("({} * {multiplier})", amount.operand()),
    };
    Ok(computed(
        format!("INTERVAL {amount} {bigquery}"),
        DuckdbType::Interval,
        true,
    ))
}

/// DuckDB's `to_*` functions building an interval; `None` for any other name.
pub(crate) fn interval_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let word = match name {
        "to_years" => "years",
        "to_quarters" => "quarters",
        "to_months" => "months",
        "to_decades" => "decades",
        "to_centuries" => "centuries",
        "to_millennia" => "millennia",
        "to_weeks" => "weeks",
        "to_days" => "days",
        "to_hours" => "hours",
        "to_minutes" => "minutes",
        "to_microseconds" => "microseconds",
        "to_seconds" => return Some(fractional(name, args, MICROS_PER_SECOND, site)),
        "to_milliseconds" => return Some(fractional(name, args, 1_000, site)),
        "normalized_interval" => return Some(normalized(name, args, site)),
        _ => return None,
    };
    let _rule = site.log.rule(TEMPORAL_RULE);
    Some(match args {
        [amount] => built(name, amount, word, site),
        _ => Err(arity(name, args.len())),
    })
}

/// `to_seconds` and `to_milliseconds`: a DOUBLE times `per` rounded half to even to whole microseconds.
fn fractional(name: &str, args: &[Emitted], per: i64, site: Site<'_>) -> Result<Emitted, Refusal> {
    let [amount] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEMPORAL_RULE);
    let amount = doubled(name, amount)?;
    if let Some(Constant::Null) = amount.constant {
        return Ok(constant(Constant::Null, DuckdbType::Interval));
    }
    if let Some(value) = known_double(&amount) {
        let micros = (value * per as f64).round_ties_even();
        return match micros.is_finite() && micros.abs() < i64::MAX as f64 {
            true => Ok(interval_constant(
                Span {
                    months: 0,
                    days: 0,
                    micros: micros as i64,
                },
                name,
                site,
            )),
            false => Err(refused_function(
                name,
                format!("DuckDB raises building an interval of {value} by {name}"),
            )),
        };
    }
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, name);
    site.log.divergence(NON_FINITE_INTERVAL_DIVERGENCE, name);
    Ok(computed(
        format!(
            "INTERVAL CAST(ROUND(CAST({} * {per} AS BIGNUMERIC), 0, 'ROUND_HALF_EVEN') AS INT64) MICROSECOND",
            amount.operand()
        ),
        DuckdbType::Interval,
        true,
    ))
}

/// `normalized_interval`: microseconds past a day carried into days and days past 30 into months, each rounding down, so days and microseconds end non-negative as DuckDB leaves them.
fn normalized(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [interval] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEMPORAL_RULE);
    match (&interval.constant, interval.data_type) {
        (Some(Constant::Null), _) => return Ok(constant(Constant::Null, DuckdbType::Interval)),
        (Some(Constant::Interval(span)), _) => {
            let days = span.days + span.micros.div_euclid(MICROS_PER_DAY);
            let span = Span {
                months: span.months + days.div_euclid(DAYS_PER_MONTH),
                days: days.rem_euclid(DAYS_PER_MONTH),
                micros: span.micros.rem_euclid(MICROS_PER_DAY),
            };
            return Ok(interval_constant(span, name, site));
        }
        (_, DuckdbType::Interval) => {}
        (_, other) => {
            return Err(outside_function(
                name,
                format!("no rule normalizes a {}", other.name()),
            ));
        }
    }
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, name);
    let micros = "(EXTRACT(HOUR FROM i) * 3600 + EXTRACT(MINUTE FROM i) * 60 + EXTRACT(SECOND FROM i)) * 1000000 + EXTRACT(MICROSECOND FROM i)";
    Ok(computed(
        format!(
            "WITH(i AS {}, u AS {micros}, r AS MOD(MOD(u, {MICROS_PER_DAY}) + {MICROS_PER_DAY}, {MICROS_PER_DAY}), \
             d AS EXTRACT(DAY FROM i) + DIV(u - r, {MICROS_PER_DAY}), e AS MOD(MOD(d, 30) + 30, 30), \
             MAKE_INTERVAL(EXTRACT(YEAR FROM i), EXTRACT(MONTH FROM i) + DIV(d - e, 30), e) + INTERVAL r MICROSECOND)",
            interval.sql
        ),
        DuckdbType::Interval,
        true,
    ))
}

/// `left ± right` over two intervals, part by part as both engines add them; BigQuery raises past its smaller range.
pub(crate) fn interval_sum(
    construct: &str,
    (left, right): (&Emitted, &Emitted),
    add: bool,
    site: Site<'_>,
) -> Emitted {
    if let (Some(Constant::Interval(a)), Some(Constant::Interval(b))) =
        (&left.constant, &right.constant)
    {
        let sign = if add { 1 } else { -1 };
        let sum = (
            a.months.checked_add(sign * b.months),
            a.days.checked_add(sign * b.days),
            a.micros.checked_add(sign * b.micros),
        );
        if let (Some(months), Some(days), Some(micros)) = sum {
            return interval_constant(
                Span {
                    months,
                    days,
                    micros,
                },
                construct,
                site,
            );
        }
    }
    site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, construct);
    infix(
        left,
        if add { "+" } else { "-" },
        right,
        DuckdbType::Interval,
    )
}

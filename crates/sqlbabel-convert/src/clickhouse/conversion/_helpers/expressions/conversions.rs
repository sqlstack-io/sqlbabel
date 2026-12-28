//! Conversions: `CAST`, the `toT` functions and their `OrNull`, `OrZero` and `OrDefault` forms, and `accurateCast`.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::expressions::literals::{
    float_constant, quoted_text, raise, typed_integer,
};
use crate::clickhouse::conversion::_helpers::support::integers::{
    integer_literal, narrowed, range_of, wrapped_constant,
};
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{
    field, node_kind, outside, outside_function, refused, understood,
};
use crate::clickhouse::conversion::_helpers::support::typing::{coerced, holds, parsed_type};
use crate::clickhouse::conversion::constants::{
    ARGUMENT_ERROR, CLOCK_FIELD_LIMITS, CONVERSION_RULE, DATE_RANGE, DATE_TEXT_ERROR,
    DATE_TEXT_LENGTH, DATE_TIME_TEXT, DATE_TIME64_TEXT, DATE32_RANGE, DATETIME_RANGE,
    DATETIME64_RANGE, DECIMAL_UNREAD_TEXT, DEFAULT_DATETIME64_PRECISION, DOUBLE_EXACT_DIGITS,
    EPOCH, FLOAT_UNREAD_TEXT, FLOAT_WRITE_ERROR, FLOAT32_TEXT, FLOAT64_TEXT, LOW_CARDINALITY,
    MAX_DATETIME64_PRECISION, MAX_EXPONENT_DIGITS, MAX_FLOAT_TEXT_DIGITS, MAX_INTEGER_BITS,
    NUMBER_LITERAL, NUMBER_TEXT_ERROR, OVERFLOW_ERROR, PLAIN_FLOAT_TEXT, PLAIN_FLOAT_WHOLE,
    SESSION_ZONE, SIGNED_TEXT, TIMESTAMP_TEXT_ERROR, UNREAD_TEXT_ERROR, UNSIGNED_TEXT,
    WHOLE_FLOAT_LIMIT, WRAPPED_TEXT_DIGITS, ZONED_DATETIME_WALLS, ZONED_DATETIME64_WALLS, ZONES,
};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// The largest integer every double holds exactly, 2^53.
const EXACT_DOUBLE: i128 = 1 << 53;
/// The largest integer every float holds exactly, 2^24.
const EXACT_FLOAT: i128 = 1 << 24;

/// What a conversion gives for a value its target cannot take.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// `toT` and `CAST`: integers wrap, text no number reads raises.
    Plain,
    /// `toTOrNull` of text: NULL.
    Null,
    /// `toTOrZero` of text: the type's zero.
    Zero,
    /// `toTOrDefault`: the default, zero unless given; never NULL.
    Default,
    /// `accurateCast`: raises for a value the target holds only inexactly.
    Accurate,
    /// `accurateCastOrNull`: NULL for it.
    AccurateNull,
    /// `accurateCastOrDefault`: the default for it.
    AccurateDefault,
}

impl Mode {
    /// Whether the mode reads a value the target holds only inexactly as out of range.
    fn accurate(self) -> bool {
        matches!(
            self,
            Self::Accurate | Self::AccurateNull | Self::AccurateDefault
        )
    }
}

/// String targets keep their text. Structured targets must account for every argument.
fn cast_target(to: &Value) -> Option<(ClickHouseType, bool)> {
    match to.get("data_type")?.as_str()? {
        "custom" => return parsed_type(to.get("name")?.as_str()?),
        "nullable" => {
            let (inner, nullable) = cast_target(to.get("inner")?)?;
            return (!nullable).then_some((inner, true));
        }
        "clickhouse" => {}
        _ => return None,
    }
    let written = to.get("clickhouse_type")?;
    if written.get("display_width").is_some() {
        return None;
    }
    let mut name = written.get("name")?.as_str()?.to_owned();
    if let Some(words) = written.get("words") {
        for word in words.as_array()? {
            name.push(' ');
            name.push_str(word.as_str()?);
        }
    }
    let Some(arguments) = written.get("arguments") else {
        return parsed_type(&name);
    };
    let arguments = arguments.as_array()?;
    if name == LOW_CARDINALITY
        && let [inner] = arguments.as_slice()
    {
        return cast_target(inner.get("data_type")?).filter(|(ty, _)| ty.is_text());
    }
    let mut numbers: Vec<&str> = Vec::new();
    for argument in arguments {
        let literal = argument.get("value")?.get("literal")?;
        if literal.get("literal_type")?.as_str()? != NUMBER_LITERAL {
            return None;
        }
        numbers.push(literal.get("value")?.as_str()?);
    }
    parsed_type(&format!("{name}({})", numbers.join(",")))
}

/// `CAST(x AS T)`, `CAST(x, 'T')` or `x::T`: the plain conversion, `Nullable(T)` passing NULL.
pub(crate) fn cast(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let cast = understood(payload, "cast", &["this", "to"])?;
    let to = field(cast, "to");
    let Some((target, nullable)) = cast_target(to) else {
        let written = to
            .get("clickhouse_type")
            .unwrap_or(to)
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("this type");
        return Err(refused("cast", format!("no rule converts to {written}")));
    };
    let this = field(cast, "this");
    if payload.get("double_colon_syntax").and_then(Value::as_bool) == Some(true)
        && let Some(("literal", literal)) = node_kind(this)
        && literal.get("literal_type").and_then(Value::as_str) == Some("number")
        && !literal
            .get("value")
            .and_then(Value::as_str)
            .is_some_and(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(refused(
            "cast",
            "`::` reads a number literal's text, which no rule reads as ClickHouse does".to_owned(),
        ));
    }
    let value = expression(this, site)?;
    if value.nullable && !nullable {
        return Err(outside(
            "cast",
            format!(
                "ClickHouse raises for a NULL cast to {}, which no rule shows",
                target.written()
            ),
        ));
    }
    let converted = converted(&value, target, (Mode::Plain, None), ("cast", site))?;
    Ok(Emitted {
        nullable: converted.nullable || nullable,
        ..converted
    })
}

/// `value` converted to `target` as `mode` converts, `default` giving the `OrDefault` value. ClickHouse rejects a default of another type, `Nullable` included, before it reads a row; and `OrDefault` converts a number accurately, so one the target holds only inexactly, such as 2.5 as an `Int32`, gives the default.
pub(crate) fn converted(
    value: &Emitted,
    target: ClickHouseType,
    (mode, default): (Mode, Option<&Emitted>),
    (name, site): (&str, Site<'_>),
) -> Result<Emitted, Refusal> {
    let refuse = |reason: String| match name {
        "cast" => outside("cast", reason),
        _ => outside_function(name, reason),
    };
    if value.data_type == ClickHouseType::Nothing {
        return Err(refuse("no rule converts a bare NULL".to_owned()));
    }
    if target == ClickHouseType::Uuid
        && (value.data_type != ClickHouseType::String || mode.accurate())
    {
        return Err(refuse(
            "only ordinary UUID conversions from String are supported".to_owned(),
        ));
    }
    let zero = zero_sql(&target)
        .ok_or_else(|| refuse(format!("no rule gives the zero of {}", target.written())))?;
    let fallback = match (mode, default) {
        (Mode::Default | Mode::AccurateDefault, Some(default)) => {
            if default.data_type.naive() != target.naive() || default.nullable {
                let _rule = site.log.rule(CONVERSION_RULE);
                site.scope.reject(ARGUMENT_ERROR);
                return Ok(Emitted::typed(
                    raise(ARGUMENT_ERROR, &target),
                    target,
                    false,
                ));
            }
            match default.data_type.is_zoned() == target.is_zoned() {
                true => default.sql.clone(),
                false => format!("timezone('UTC', {})", default.sql),
            }
        }
        _ => zero.clone(),
    };
    let _rule = site.log.rule(CONVERSION_RULE);
    if let ClickHouseType::FixedString { length } = value.data_type {
        return from_fixed_string((value, length), target, (mode, &fallback), refuse);
    }
    if value.data_type.is_text() {
        return from_text(value, target, (mode, &fallback), refuse);
    }
    if matches!(mode, Mode::Null | Mode::Zero) {
        return Err(refuse(
            "ClickHouse takes only text in OrNull and OrZero conversions".to_owned(),
        ));
    }
    let mode = match mode {
        Mode::Default => Mode::AccurateDefault,
        mode => mode,
    };
    let nullable = match mode {
        Mode::Default | Mode::AccurateDefault => false,
        Mode::AccurateNull => true,
        _ => value.nullable,
    };
    if let Some(folded) = folded(value, &target, mode) {
        return Ok(Emitted { nullable, ..folded });
    }
    let (sql, test) = number_conversion(value, &target, mode).ok_or_else(|| {
        refuse(format!(
            "no rule converts {} to {} as ClickHouse does",
            value.data_type.written(),
            target.written()
        ))
    })?;
    let sql = match (test, mode) {
        (None, Mode::Default | Mode::AccurateDefault) if value.nullable => {
            format!("coalesce({sql}, {fallback})")
        }
        (None, _) => sql,
        (Some(test), Mode::Accurate) => format!(
            "CASE WHEN NOT ({test}) THEN {} ELSE {sql} END",
            raise(OVERFLOW_ERROR, &target)
        ),
        (Some(test), Mode::AccurateNull) => format!("CASE WHEN {test} THEN {sql} END"),
        (Some(test), _) => format!("coalesce(CASE WHEN {test} THEN {sql} END, {fallback})"),
    };
    Ok(Emitted {
        bounds: match target.range() {
            Some((low, high)) => value
                .bounds
                .filter(|(least, most)| low <= *least && *most <= high && !mode.accurate()),
            None => None,
        },
        ..Emitted::typed(sql, target, nullable)
    })
}

/// The DuckDB zero of `target`, `None` for a type with none a rule writes.
fn zero_sql(target: &ClickHouseType) -> Option<String> {
    match target {
        ClickHouseType::Uuid => Some("UUID '00000000-0000-0000-0000-000000000000'".to_owned()),
        ClickHouseType::String => Some("''".to_owned()),
        ClickHouseType::FixedString { length } => Some(zero_padded("''", *length as usize)),
        ClickHouseType::Date => Some(format!("DATE '{}'", DATE_RANGE.0)),
        ClickHouseType::Date32 => Some(format!("DATE '{}'", DATE32_RANGE.0)),
        ClickHouseType::DateTime => Some(format!("TIMESTAMP '{}'", DATETIME_RANGE.0)),
        ClickHouseType::DateTime64 { .. } => Some(format!("TIMESTAMP '{EPOCH}'")),
        ClickHouseType::ZonedDateTime { .. } | ClickHouseType::ZonedDateTime64 { .. } => {
            Some(format!("TIMESTAMPTZ '{EPOCH}+00'"))
        }
        ClickHouseType::Bool => Some("false".to_owned()),
        data_type if data_type.is_number() => {
            Some(format!("CAST(0 AS {})", data_type.duckdb_name()))
        }
        _ => None,
    }
}

/// A constant converted at convert time: an integer into an integer type, wrapping, or a float, truncating where the target holds it.
fn folded(value: &Emitted, target: &ClickHouseType, mode: Mode) -> Option<Emitted> {
    let (low, high) = target.range().filter(|_| *target != ClickHouseType::Bool)?;
    let number = match value.literal {
        Some(Literal::Integer(number)) => number,
        Some(Literal::Float(bits)) => {
            let float = f64::from_bits(bits);
            let truncated = float.trunc();
            let exact = truncated == float || !mode.accurate();
            (truncated.is_finite() && truncated.abs() < WHOLE_FLOAT_LIMIT && exact)
                .then_some(truncated as i128)
                .filter(|number| (low..=high).contains(number))?
        }
        _ => return None,
    };
    match (low..=high).contains(&number) {
        true => Some(typed_integer(number, target.clone())),
        false if mode == Mode::Plain && value.data_type.bits().is_some() => Some(typed_integer(
            wrapped_constant(number, target)?,
            target.clone(),
        )),
        false => None,
    }
}

/// A number, boolean or date converted: the DuckDB SQL, and for an accurate conversion the test its value must pass; `None` where no rule converts it.
fn number_conversion(
    value: &Emitted,
    target: &ClickHouseType,
    mode: Mode,
) -> Option<(String, Option<String>)> {
    let source = &value.data_type;
    let sql = &value.sql;
    let duckdb = target.duckdb_name();
    let bounds = range_of(value);
    let exact = |sql: String| Some((sql, None));
    if source == target {
        return exact(sql.clone());
    }
    match (source, target) {
        (_, ClickHouseType::String) => match source {
            ClickHouseType::Integer { bits, .. } if *bits <= MAX_INTEGER_BITS => {
                exact(format!("CAST({sql} AS VARCHAR)"))
            }
            ClickHouseType::Float64 => exact(float_text(value)),
            ClickHouseType::Bool
            | ClickHouseType::Date
            | ClickHouseType::Date32
            | ClickHouseType::DateTime => exact(format!("CAST({sql} AS VARCHAR)")),
            _ => None,
        },
        (_, ClickHouseType::Bool)
            if source.is_number()
                && !matches!(source, ClickHouseType::Decimal { .. })
                && !mode.accurate() =>
        {
            exact(format!("({sql} <> 0)"))
        }
        (ClickHouseType::Bool, ClickHouseType::Integer { .. }) => exact(coerced(value, target)),
        (ClickHouseType::Integer { .. }, ClickHouseType::Integer { .. }) => {
            let range = bounds?;
            let (low, high) = target.range()?;
            if holds(target, source) || (low <= range.0 && range.1 <= high) {
                return exact(coerced(value, target));
            }
            match mode {
                Mode::Plain => Some((narrowed((sql, &source.duckdb_name()), range, target)?, None)),
                _ => Some((
                    format!("CAST({sql} AS {duckdb})"),
                    Some(format!("{sql} BETWEEN {low} AND {high}")),
                )),
            }
        }
        (
            ClickHouseType::Integer { bits, .. },
            ClickHouseType::Float64 | ClickHouseType::Float32,
        ) => {
            let limit = match target {
                ClickHouseType::Float64 => EXACT_DOUBLE,
                _ => EXACT_FLOAT,
            };
            let within = bounds.is_some_and(|(low, high)| -limit <= low && high <= limit);
            (*bits <= MAX_INTEGER_BITS && (within || !mode.accurate()))
                .then(|| (format!("CAST({sql} AS {duckdb})"), None))
        }
        (ClickHouseType::Float32, ClickHouseType::Float64) => {
            exact(format!("CAST({sql} AS DOUBLE)"))
        }
        (ClickHouseType::Float64, ClickHouseType::Float32) if !mode.accurate() => {
            let (low, high) = value.bounds?;
            (low > -1.0e38 as i128 && high < 1.0e38 as i128)
                .then(|| (format!("CAST({sql} AS FLOAT)"), None))
        }
        (float, ClickHouseType::Integer { .. }) if float.is_float() => {
            let (low, high) = target.range()?;
            match mode.accurate() {
                true => Some((
                    format!("CAST({sql} AS {duckdb})"),
                    Some(format!(
                        "{sql} = trunc({sql}) AND {sql} BETWEEN {low} AND {high}"
                    )),
                )),
                false => {
                    let (least, most) = value.bounds?;
                    (low <= least && most <= high)
                        .then(|| (format!("CAST(trunc({sql}) AS {duckdb})"), None))
                }
            }
        }
        (float, ClickHouseType::Decimal { precision, scale })
            if float.is_float() && !mode.accurate() =>
        {
            let (least, most) = value.bounds?;
            let limit = 10i128.checked_pow(u32::from(precision - scale))?;
            let scaled = 10i128
                .checked_pow(u32::from(*scale))?
                .checked_mul(least.abs().max(most.abs()) + 1)?;
            (least.abs().max(most.abs()) < limit && scaled < EXACT_DOUBLE / 2).then(|| {
                let sql = match scale {
                    0 => format!("CAST(trunc({sql}) AS {duckdb})"),
                    _ => {
                        let factor = 10i128.pow(u32::from(*scale));
                        format!("CAST(trunc({sql} * {factor}) / {factor} AS {duckdb})")
                    }
                };
                (sql, None)
            })
        }
        (ClickHouseType::Integer { .. }, ClickHouseType::Decimal { precision, scale }) => {
            let (least, most) = bounds?;
            let limit = 10i128.checked_pow(u32::from(precision - scale))?;
            (least.abs().max(most.abs()) < limit)
                .then(|| (format!("CAST({sql} AS {duckdb})"), None))
        }
        (ClickHouseType::Decimal { precision, scale }, ClickHouseType::Float64)
            if !mode.accurate() =>
        {
            (usize::from(*precision) <= DOUBLE_EXACT_DIGITS && scale <= precision)
                .then(|| (format!("CAST({sql} AS DOUBLE)"), None))
        }
        (
            ClickHouseType::Decimal { precision, scale },
            ClickHouseType::Decimal {
                precision: to_precision,
                scale: to_scale,
            },
        ) => (to_scale >= scale && to_precision - to_scale >= precision - scale)
            .then(|| (format!("CAST({sql} AS {duckdb})"), None)),
        (ClickHouseType::Decimal { precision, scale }, ClickHouseType::Integer { .. })
            if !mode.accurate() =>
        {
            let limit = 10i128.checked_pow(u32::from(precision - scale))?;
            let (low, high) = target.range()?;
            (low <= -(limit - 1) && limit - 1 <= high)
                .then(|| (format!("CAST(trunc({sql}) AS {duckdb})"), None))
        }
        _ => None,
    }
}

/// A `Float64` as ClickHouse writes it: the shortest digits that read back, without DuckDB's `.0` on a whole number; a magnitude where the two write it otherwise, below 0.0001 or from 10^15, raises.
pub(crate) fn float_text(value: &Emitted) -> String {
    let x = &value.sql;
    let written = format!("regexp_replace(CAST({x} AS VARCHAR), '\\.0$', '')");
    let (least, most) = PLAIN_FLOAT_TEXT;
    let whole = value.bounds.is_some_and(|(low, high)| {
        (low >= 1 || high <= -1) && low.abs().max(high.abs()) < PLAIN_FLOAT_WHOLE
    });
    match whole {
        true => written,
        false => format!(
            "CASE WHEN abs({x}) >= {least} AND abs({x}) < {most} OR {x} = 0 OR NOT isfinite({x}) THEN {written} ELSE {} END",
            raise(FLOAT_WRITE_ERROR, &ClickHouseType::String)
        ),
    }
}

/// A `FixedString(length)` read as `target`: ClickHouse reads it as the text without its trailing zero bytes when converting to `String`, an integer or a `Float64`, the conversions recordings show; others refused, as it reads it otherwise as a `Decimal` or a date.
fn from_fixed_string(
    (value, length): (&Emitted, u32),
    target: ClickHouseType,
    (mode, fallback): (Mode, &str),
    refuse: impl Fn(String) -> Refusal,
) -> Result<Emitted, Refusal> {
    let read = match target {
        ClickHouseType::Integer { bits, .. } => bits <= MAX_INTEGER_BITS,
        ClickHouseType::String | ClickHouseType::Float64 => true,
        _ => false,
    };
    if !read {
        return Err(refuse(format!(
            "no rule reads a FixedString({length}) as {} as ClickHouse does",
            target.written()
        )));
    }
    let text = Emitted::typed(
        format!("rtrim({}, chr(0))", value.sql),
        ClickHouseType::String,
        value.nullable,
    );
    from_text(&text, target, (mode, fallback), refuse)
}

/// Text padded with zero bytes to `length` bytes, as a `FixedString(length)` holds it; `None` for a constant longer than that, which ClickHouse rejects, and a longer value raises.
fn padded(value: &Emitted, length: u32) -> Option<Emitted> {
    let sql = match &value.literal {
        Some(Literal::Text(text)) => zero_padded(
            &quoted_text(text),
            (length as usize).checked_sub(text.len())?,
        ),
        _ => {
            let x = &value.sql;
            format!(
                "CASE WHEN strlen({x}) > {length} THEN {} ELSE {x} || repeat(chr(0), {length} - strlen({x})) END",
                raise(ARGUMENT_ERROR, &ClickHouseType::String)
            )
        }
    };
    Some(Emitted::typed(
        sql,
        ClickHouseType::FixedString { length },
        value.nullable,
    ))
}

/// The DuckDB SQL `sql` followed by `zeros` zero bytes.
pub(crate) fn zero_padded(sql: &str, zeros: usize) -> String {
    match (sql, zeros) {
        (_, 0) => sql.to_owned(),
        ("''", _) => format!("repeat(chr(0), {zeros})"),
        _ => format!("{sql} || repeat(chr(0), {zeros})"),
    }
}

/// Text read as `target`: digits as ClickHouse reads them, anything else raising, NULL, zero or the default as `mode` says.
fn from_text(
    value: &Emitted,
    target: ClickHouseType,
    (mode, fallback): (Mode, &str),
    refuse: impl Fn(String) -> Refusal,
) -> Result<Emitted, Refusal> {
    if target.is_text() {
        return match target {
            ClickHouseType::String => Ok(Emitted {
                nullable: value.nullable && !matches!(mode, Mode::Default | Mode::AccurateDefault),
                sql: match (value.nullable, mode) {
                    (true, Mode::Default | Mode::AccurateDefault) => {
                        format!("coalesce({}, {fallback})", value.sql)
                    }
                    _ => value.sql.clone(),
                },
                ..value.clone()
            }),
            ClickHouseType::FixedString { length } if mode == Mode::Plain => padded(value, length)
                .ok_or_else(|| {
                    refuse(format!(
                        "no rule shows ClickHouse raising for this text, too long for {}",
                        target.written()
                    ))
                }),
            _ => Err(refuse(format!(
                "no rule converts text to {} this way",
                target.written()
            ))),
        };
    }
    if target == ClickHouseType::Uuid {
        let x = &value.sql;
        if mode == Mode::Plain {
            let canonical = matches!(&value.literal, Some(Literal::Text(text)) if text.len() == 36 && text.bytes().enumerate().all(|(i, b)| match i {
                8 | 13 | 18 | 23 => b == b'-',
                _ => b.is_ascii_hexdigit(),
            }));
            if !canonical {
                return Err(refuse(
                    "plain UUID conversion requires a canonical literal".to_owned(),
                ));
            }
            return Ok(Emitted::typed(format!("CAST({x} AS UUID)"), target, false));
        }
        let hex = "[0-9a-fA-F]";
        let pattern = format!("{hex}{{32}}|{hex}{{8}}-({hex}{{4}}-){{3}}{hex}{{12}}");
        let invalid = raise(UNREAD_TEXT_ERROR, &target);
        let missing = if mode == Mode::Default {
            fallback
        } else {
            "NULL"
        };
        let unread = if mode == Mode::Null { "NULL" } else { fallback };
        let sql = format!(
            "CASE WHEN {x} IS NULL THEN {missing} WHEN regexp_full_match({x}, '{pattern}') THEN CAST({x} AS UUID) WHEN octet_length(encode({x})) IN (32, 36) THEN {invalid} ELSE {unread} END"
        );
        return Ok(Emitted::typed(
            sql,
            target,
            mode == Mode::Null || (value.nullable && mode != Mode::Default),
        ));
    }
    if let ClickHouseType::DateTime64 { precision } = target {
        return Ok(datetime64_from_text(value, precision, (mode, fallback)));
    }
    if let ClickHouseType::ZonedDateTime { zone } | ClickHouseType::ZonedDateTime64 { zone, .. } =
        target
    {
        return Ok(zoned_from_text(value, (target, zone), (mode, fallback)));
    }
    if matches!(
        target,
        ClickHouseType::Date | ClickHouseType::Date32 | ClickHouseType::DateTime
    ) {
        return Ok(date_from_text(value, target, (mode, fallback)));
    }
    let duckdb = target.duckdb_name();
    let x = &value.sql;
    let (pattern, unread) = match target {
        ClickHouseType::Integer { signed, bits } if bits <= MAX_INTEGER_BITS => {
            match (mode, signed) {
                (Mode::Plain, true) => (format!("[+-]?[0-9]{{1,{WRAPPED_TEXT_DIGITS}}}"), None),
                (Mode::Plain, false) => (format!("[+]?[0-9]{{1,{WRAPPED_TEXT_DIGITS}}}"), None),
                (_, true) => (SIGNED_TEXT.to_owned(), None),
                (_, false) => (UNSIGNED_TEXT.to_owned(), None),
            }
        }
        ClickHouseType::Float64 => (FLOAT64_TEXT.to_owned(), Some(FLOAT_UNREAD_TEXT)),
        ClickHouseType::Float32 => (FLOAT32_TEXT.to_owned(), Some(FLOAT_UNREAD_TEXT)),
        ClickHouseType::Decimal { precision, scale } => (
            match scale {
                0 => format!("[+-]?[0-9]{{1,{precision}}}"),
                _ => format!(
                    "[+-]?[0-9]{{1,{}}}([.][0-9]{{0,{scale}}})?",
                    precision - scale
                ),
            },
            Some(DECIMAL_UNREAD_TEXT),
        ),
        _ => {
            return Err(refuse(format!(
                "no rule reads text as {} as ClickHouse does",
                target.written()
            )));
        }
    };
    if mode == Mode::Accurate {
        return Err(refuse(
            "no rule shows how accurateCast reads text out of range".to_owned(),
        ));
    }
    if let Some(Literal::Text(text)) = &value.literal {
        let folded =
            folded_text(text, &target, (mode, fallback), (&pattern, unread)).ok_or_else(|| {
                refuse(format!(
                    "no rule reads '{text}' as {} as ClickHouse does",
                    target.written()
                ))
            })?;
        return Ok(Emitted {
            nullable: matches!(mode, Mode::Null | Mode::AccurateNull)
                || (value.nullable && matches!(mode, Mode::Plain | Mode::Zero)),
            ..folded
        });
    }
    let matched = format!("regexp_full_match({x}, {})", quoted_text(&pattern));
    let unread_when = match unread {
        Some(unread) => format!(
            " WHEN regexp_matches({x}, {}) THEN {}",
            quoted_text(unread),
            raise(UNREAD_TEXT_ERROR, &target)
        ),
        None => String::new(),
    };
    let (sql, nullable) = match mode {
        Mode::Plain => {
            let read = match target {
                ClickHouseType::Integer { .. } => {
                    let range = (
                        -(10i128.pow(WRAPPED_TEXT_DIGITS)) + 1,
                        10i128.pow(WRAPPED_TEXT_DIGITS) - 1,
                    );
                    narrowed((&format!("CAST({x} AS BIGINT)"), "BIGINT"), range, &target)
                        .ok_or_else(|| refuse("no rule wraps this text's value".to_owned()))?
                }
                _ => format!("CAST({x} AS {duckdb})"),
            };
            (
                format!(
                    "CASE WHEN NOT {matched} THEN {} ELSE {read} END",
                    raise(NUMBER_TEXT_ERROR, &target)
                ),
                value.nullable,
            )
        }
        _ => {
            let read = match target {
                ClickHouseType::Integer { .. } => format!("TRY_CAST({x} AS {duckdb})"),
                _ => format!("CAST({x} AS {duckdb})"),
            };
            let or_null = format!("CASE WHEN {matched} THEN {read}{unread_when} END");
            match (mode, value.nullable) {
                (Mode::Null | Mode::AccurateNull, _) => (or_null, true),
                (Mode::Zero, true) => (
                    format!("CASE WHEN {x} IS NOT NULL THEN coalesce({or_null}, {fallback}) END"),
                    true,
                ),
                _ => (format!("coalesce({or_null}, {fallback})"), false),
            }
        }
    };
    Ok(Emitted::typed(sql, target, nullable))
}

/// Text read as a `Date`, `Date32` or `DateTime`: `YYYY-MM-DD[ hh:mm:ss]` of a real day and time, clamped into the type's range as ClickHouse clamps it; text without a digit, which ClickHouse reads as no date, fails as `mode` says; other text, which ClickHouse may read otherwise, raises.
fn date_from_text(
    value: &Emitted,
    target: ClickHouseType,
    (mode, fallback): (Mode, &str),
) -> Emitted {
    let x = &value.sql;
    let duckdb = target.duckdb_name();
    let ((low, high), error) = match target {
        ClickHouseType::Date => (DATE_RANGE, DATE_TEXT_ERROR),
        ClickHouseType::Date32 => (DATE32_RANGE, DATE_TEXT_ERROR),
        _ => (DATETIME_RANGE, TIMESTAMP_TEXT_ERROR),
    };
    let mut whens: Vec<String> = Vec::new();
    if value.nullable && matches!(mode, Mode::Plain | Mode::Zero) {
        whens.push(format!("WHEN {x} IS NULL THEN NULL"));
    }
    whens.push(format!(
        "WHEN regexp_full_match({x}, {}) AND TRY_CAST({x} AS {duckdb}) IS NOT NULL THEN least(greatest(CAST({x} AS {duckdb}), {duckdb} '{low}'), {duckdb} '{high}')",
        quoted_text(DATE_TIME_TEXT)
    ));
    whens.push(format!(
        "WHEN regexp_matches({x}, '[0-9]') THEN {}",
        raise(UNREAD_TEXT_ERROR, &target)
    ));
    let (otherwise, nullable) = match mode {
        Mode::Plain => (format!(" ELSE {}", raise(error, &target)), value.nullable),
        Mode::Null | Mode::AccurateNull => (String::new(), true),
        Mode::Zero => (format!(" ELSE {fallback}"), value.nullable),
        _ => (format!(" ELSE {fallback}"), false),
    };
    Emitted::typed(
        format!("CASE {}{otherwise} END", whens.join(" ")),
        target,
        nullable,
    )
}

/// Text read as a `DateTime64(precision)`: a date between 1900 and 2299, with an optional time and at most six digits after the second, which ClickHouse truncates to `precision`; empty text the epoch in every mode, other text without digits as `mode` says, and text with digits no rule reads raising.
fn datetime64_from_text(value: &Emitted, precision: u8, (mode, fallback): (Mode, &str)) -> Emitted {
    let target = ClickHouseType::DateTime64 { precision };
    if let Some(Literal::Text(text)) = &value.literal
        && let Some(read) = datetime64_constant(text, precision)
    {
        return Emitted::typed(format!("TIMESTAMP '{read}'"), target, false);
    }
    let x = &value.sql;
    let (low, high) = (
        &DATETIME64_RANGE.0[..DATE_TEXT_LENGTH],
        &DATETIME64_RANGE.1[..DATE_TEXT_LENGTH],
    );
    let cut = match precision {
        0 => format!("regexp_replace({x}, '[.][0-9]+$', '')"),
        6 => x.clone(),
        _ => format!("regexp_replace({x}, '([.][0-9]{{{precision}}})[0-9]+$', '\\1')"),
    };
    let mut whens: Vec<String> = Vec::new();
    if value.nullable && matches!(mode, Mode::Plain | Mode::Zero) {
        whens.push(format!("WHEN {x} IS NULL THEN NULL"));
    }
    whens.push(format!("WHEN {x} = '' THEN TIMESTAMP '{EPOCH}'"));
    whens.push(format!(
        "WHEN regexp_full_match({x}, {}) AND left({x}, {DATE_TEXT_LENGTH}) BETWEEN '{low}' AND '{high}' AND TRY_CAST({x} AS TIMESTAMP) IS NOT NULL THEN CAST({cut} AS TIMESTAMP)",
        quoted_text(DATE_TIME64_TEXT)
    ));
    whens.push(format!(
        "WHEN regexp_matches({x}, '[0-9]') THEN {}",
        raise(UNREAD_TEXT_ERROR, &target)
    ));
    let (otherwise, nullable) = match mode {
        Mode::Plain => (
            format!(" ELSE {}", raise(TIMESTAMP_TEXT_ERROR, &target)),
            value.nullable,
        ),
        Mode::Null | Mode::AccurateNull => (String::new(), true),
        Mode::Zero => (format!(" ELSE {fallback}"), value.nullable),
        _ => (format!(" ELSE {fallback}"), false),
    };
    Emitted::typed(
        format!("CASE {}{otherwise} END", whens.join(" ")),
        target,
        nullable,
    )
}

/// Text read as a zoned `DateTime` or `DateTime64`: the wall time it writes in `zone`, as `toDateTime` and `toDateTime64` read it, kept as its instant. Read only within the wall times where the zone places it as ClickHouse does and ClickHouse never clamps it; other text with digits raises, and a `DateTime64` reads empty text as the epoch.
fn zoned_from_text(
    value: &Emitted,
    (target, zone): (ClickHouseType, &'static str),
    (mode, fallback): (Mode, &str),
) -> Emitted {
    let (pattern, (low, high), precision) = match target {
        ClickHouseType::ZonedDateTime64 { precision, .. } => {
            (DATE_TIME64_TEXT, ZONED_DATETIME64_WALLS, Some(precision))
        }
        _ => (DATE_TIME_TEXT, ZONED_DATETIME_WALLS, None),
    };
    let first = ZONES
        .iter()
        .find(|(known, _)| *known == zone)
        .map_or(high, |(_, first)| first);
    let low = low.max(first);
    let instant = |wall: &str| format!("timezone({}, {wall})", quoted_text(zone));
    if let Some(Literal::Text(text)) = &value.literal
        && let Some(read) = datetime64_constant(text, precision.unwrap_or(0))
        && (low..=high).contains(&read.as_str())
        && (precision.is_some() || !text.contains('.'))
    {
        return Emitted::typed(instant(&format!("TIMESTAMP '{read}'")), target, false);
    }
    let x = &value.sql;
    let cut = match precision {
        None | Some(6) => x.clone(),
        Some(0) => format!("regexp_replace({x}, '[.][0-9]+$', '')"),
        Some(digits) => format!("regexp_replace({x}, '([.][0-9]{{{digits}}})[0-9]+$', '\\1')"),
    };
    let mut whens: Vec<String> = Vec::new();
    if value.nullable && matches!(mode, Mode::Plain | Mode::Zero) {
        whens.push(format!("WHEN {x} IS NULL THEN NULL"));
    }
    if precision.is_some() {
        whens.push(format!("WHEN {x} = '' THEN TIMESTAMPTZ '{EPOCH}+00'"));
    }
    whens.push(format!(
        "WHEN regexp_full_match({x}, {}) AND TRY_CAST({x} AS TIMESTAMP) BETWEEN TIMESTAMP '{low}' AND TIMESTAMP '{high}' THEN {}",
        quoted_text(pattern),
        instant(&format!("CAST({cut} AS TIMESTAMP)"))
    ));
    whens.push(format!(
        "WHEN regexp_matches({x}, '[0-9]') THEN {}",
        raise(UNREAD_TEXT_ERROR, &target)
    ));
    let (otherwise, nullable) = match mode {
        Mode::Plain => (
            format!(" ELSE {}", raise(TIMESTAMP_TEXT_ERROR, &target)),
            value.nullable,
        ),
        Mode::Null | Mode::AccurateNull => (String::new(), true),
        Mode::Zero => (format!(" ELSE {fallback}"), value.nullable),
        _ => (format!(" ELSE {fallback}"), false),
    };
    Emitted::typed(
        format!("CASE {}{otherwise} END", whens.join(" ")),
        target,
        nullable,
    )
}

/// A `DateTime64(precision)` constant's text as DuckDB reads it, its digits after the second cut to `precision`; `None` unless it is a real date between 1900 and 2299 with an optional plain time of at most six digits after the second.
fn datetime64_constant(text: &str, precision: u8) -> Option<String> {
    let (day, clock) = match text.split_once(' ') {
        Some((day, clock)) => (day, clock),
        None => (text, "00:00:00"),
    };
    let numbers = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let [year, month, day_of_month] = day.splitn(3, '-').collect::<Vec<_>>()[..] else {
        return None;
    };
    let [hour, minute, second] = clock.splitn(3, ':').collect::<Vec<_>>()[..] else {
        return None;
    };
    let (second, digits) = second.split_once('.').unwrap_or((second, "0"));
    let widths = [
        (year, 4),
        (month, 2),
        (day_of_month, 2),
        (hour, 2),
        (minute, 2),
        (second, 2),
    ];
    if !widths
        .iter()
        .all(|(field, width)| field.len() == *width && numbers(field))
        || !numbers(digits)
        || digits.len() > MAX_DATETIME64_PRECISION as usize
    {
        return None;
    }
    let value = |field: &str| {
        field
            .bytes()
            .fold(0u32, |number, byte| number * 10 + u32::from(byte - b'0'))
    };
    let leap = value(year) % 4 == 0 && (value(year) % 100 != 0 || value(year) % 400 == 0);
    let days = match value(month) {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    let (low, high) = (
        &DATETIME64_RANGE.0[..DATE_TEXT_LENGTH],
        &DATETIME64_RANGE.1[..DATE_TEXT_LENGTH],
    );
    let (hours, minutes, seconds) = CLOCK_FIELD_LIMITS;
    let real = (1..=days).contains(&value(day_of_month))
        && (low..=high).contains(&day)
        && value(hour) < hours
        && value(minute) < minutes
        && value(second) < seconds;
    let kept = digits[..digits.len().min(usize::from(precision))].trim_end_matches('0');
    real.then(|| match kept {
        "" => format!("{day} {hour}:{minute}:{second}"),
        _ => format!("{day} {hour}:{minute}:{second}.{kept}"),
    })
}

/// Whether ClickHouse may read `text`, which the target's pattern does not read whole, as a number of `target`: what [`FLOAT_UNREAD_TEXT`] or [`DECIMAL_UNREAD_TEXT`] match.
fn may_read(text: &str, target: &ClickHouseType) -> bool {
    match target {
        ClickHouseType::Float32 | ClickHouseType::Float64 => {
            let body = text.trim_start_matches(['+', '-']);
            ["inf", "nan"].iter().any(|word| {
                body.get(..word.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(word))
            }) || text
                .bytes()
                .any(|byte| byte.is_ascii_digit() || byte == b'.')
        }
        _ => text
            .bytes()
            .any(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'+' | b'-')),
    }
}

/// A text constant read at convert time: its value when the pattern reads it whole, the fallback when ClickHouse reads it as no number, `None` when it may read it as one no rule shows.
fn folded_text(
    text: &str,
    target: &ClickHouseType,
    (mode, fallback): (Mode, &str),
    (pattern, unread): (&str, Option<&str>),
) -> Option<Emitted> {
    let whole = whole_match(text, target, pattern)?;
    let fail = || match mode {
        Mode::Plain => None,
        Mode::Null | Mode::AccurateNull => Some(Emitted::typed(
            format!("CAST(NULL AS {})", target.duckdb_name()),
            target.clone(),
            true,
        )),
        _ => Some(Emitted::typed(fallback.to_owned(), target.clone(), false)),
    };
    if !whole {
        return match unread.is_some() && may_read(text, target) {
            true => None,
            false => fail(),
        };
    }
    match target {
        ClickHouseType::Integer { .. } => {
            let Ok(number) = text.trim_start_matches('+').parse::<i128>() else {
                return None;
            };
            let (low, high) = target.range()?;
            match ((low..=high).contains(&number), mode) {
                (true, _) => Some(typed_integer(number, target.clone())),
                (false, Mode::Plain) => Some(typed_integer(
                    wrapped_constant(number, target)?,
                    target.clone(),
                )),
                (false, _) => fail(),
            }
        }
        ClickHouseType::Float64 => match text.parse() {
            Ok(value) => Some(float_constant(value)),
            Err(_) => None,
        },
        _ => Some(Emitted::typed(
            format!("CAST({} AS {})", quoted_text(text), target.duckdb_name()),
            target.clone(),
            false,
        )),
    }
}

/// Whether `text` matches the conversion's pattern whole, checked by hand for the patterns a constant may meet; `None` where conversion cannot tell.
fn whole_match(text: &str, target: &ClickHouseType, pattern: &str) -> Option<bool> {
    let digits = |body: &str| !body.is_empty() && body.bytes().all(|byte| byte.is_ascii_digit());
    match target {
        ClickHouseType::Integer { signed, .. } => {
            let body = match (text.strip_prefix('-'), text.strip_prefix('+')) {
                (Some(body), _) if *signed => body,
                (Some(_), _) => return Some(false),
                (None, Some(body)) => body,
                (None, None) => text,
            };
            let limit = match pattern.contains('{') {
                true => WRAPPED_TEXT_DIGITS as usize,
                false => usize::MAX,
            };
            Some(digits(body) && body.len() <= limit)
        }
        ClickHouseType::Float64 => {
            let body = text.trim_start_matches(['+', '-']);
            if text.len() - body.len() <= 1
                && ["inf", "infinity", "nan"]
                    .iter()
                    .any(|word| body.eq_ignore_ascii_case(word))
            {
                return Some(true);
            }
            let (mantissa, exponent) = match body.split_once(['e', 'E']) {
                Some((mantissa, exponent)) => {
                    (mantissa, Some(exponent.trim_start_matches(['+', '-'])))
                }
                None => (body, None),
            };
            let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
            let sign_once = text.len() - body.len() <= 1;
            Some(
                sign_once
                    && (whole.len() + fraction.len()) >= 1
                    && whole.len() <= MAX_FLOAT_TEXT_DIGITS
                    && fraction.len() <= MAX_FLOAT_TEXT_DIGITS
                    && whole
                        .bytes()
                        .chain(fraction.bytes())
                        .all(|byte| byte.is_ascii_digit())
                    && exponent.is_none_or(|exponent| {
                        digits(exponent) && exponent.len() <= MAX_EXPONENT_DIGITS
                    }),
            )
        }
        _ => None,
    }
}

/// Split the conversion suffix from its case-sensitive function name.
fn conversion_mode(name: &str) -> (&str, Mode) {
    for (suffix, mode) in [
        ("OrNull", Mode::Null),
        ("OrZero", Mode::Zero),
        ("OrDefault", Mode::Default),
    ] {
        if let Some(base) = name.strip_suffix(suffix) {
            return (base, mode);
        }
    }
    (name, Mode::Plain)
}

/// Parse a whole-second timestamp or four-digit year, guarding inputs ClickHouse may read differently even for `OrNull` and `OrZero`.
pub(crate) fn parse_datetime(
    name: &str,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (base, mode) = conversion_mode(name);
    let [value, rest @ ..] = arguments else {
        return Err(refused_arguments(name));
    };
    if mode == Mode::Default
        || value.data_type != ClickHouseType::String
        || rest.iter().any(|arg| arg.nullable)
    {
        return Err(refused_arguments(name));
    }
    if mode == Mode::Plain && value.nullable {
        return Err(outside_function(
            name,
            "parsing NULL depends on the input block".to_owned(),
        ));
    }
    let (precision, format, rest) = match base {
        "parseDateTimeBestEffort" | "parseDateTimeBestEffortUS" | "parseDateTime32BestEffort" => {
            (None, None, rest)
        }
        "parseDateTime64BestEffort" | "parseDateTime64BestEffortUS" => {
            let (precision, rest) = match rest {
                [] => (DEFAULT_DATETIME64_PRECISION, rest),
                [digits, ..] if digits.data_type != ClickHouseType::integer(false, 8) => {
                    return Err(refused_arguments(name));
                }
                [digits, rest @ ..] => (
                    integer_literal(digits)
                        .filter(|p| (0..=i128::from(MAX_DATETIME64_PRECISION)).contains(p))
                        .ok_or_else(|| refused_arguments(name))? as u8,
                    rest,
                ),
            };
            ((precision != 0).then_some(precision), None, rest)
        }
        "TO_UNIXTIME"
        | "parseDateTime"
        | "parseDateTime64"
        | "parseDateTimeInJodaSyntax"
        | "parseDateTime64InJodaSyntax" => {
            let [pattern, rest @ ..] = rest else {
                return Err(refused_arguments(name));
            };
            let Some(Literal::Text(pattern)) = &pattern.literal else {
                return Err(refused_arguments(name));
            };
            let joda = base.ends_with("InJodaSyntax");
            match (joda, pattern.as_str()) {
                (true, "yyyy" | "yyyy-MM-dd HH:mm:ss")
                | (false, "%Y" | "%Y-%m-%d %H:%i:%S" | "%Y-%m-%d %H:%M:%S") => (),
                _ => return Err(refused_arguments(name)),
            }
            (
                base.starts_with("parseDateTime64")
                    .then_some(if joda { 0 } else { 6 }),
                Some(pattern.as_str()),
                rest,
            )
        }
        _ => return Err(refused_arguments(name)),
    };
    let (zone, rest) = time_zone(name, rest)?;
    if !rest.is_empty() {
        return Err(refused_arguments(name));
    }
    let _rule = site.log.rule(CONVERSION_RULE);
    let (target, (low, high)) = match (precision, zone) {
        (None, None) => (ClickHouseType::DateTime, DATETIME_RANGE),
        (Some(precision), None) => (ClickHouseType::DateTime64 { precision }, DATETIME64_RANGE),
        (None, Some(zone)) => (ClickHouseType::ZonedDateTime { zone }, ZONED_DATETIME_WALLS),
        (Some(precision), Some(zone)) => (
            ClickHouseType::ZonedDateTime64 { precision, zone },
            ZONED_DATETIME64_WALLS,
        ),
    };
    let low = ZONES
        .iter()
        .find(|(known, _)| Some(*known) == zone)
        .map_or(low, |(_, first)| low.max(first));
    let x = &value.sql;
    let full = format!(
        "length({x}) = 19 AND regexp_full_match({x}, {})",
        quoted_text(DATE_TIME_TEXT)
    );
    let invalid = match mode {
        Mode::Null => "NULL".to_owned(),
        Mode::Zero => zero_sql(&target).ok_or_else(|| refused_arguments(name))?,
        _ => raise(TIMESTAMP_TEXT_ERROR, &target),
    };
    let mut sql = format!("CASE WHEN {x} IS NULL THEN NULL ");
    let unread = if format.is_none() {
        "(?i)[0-9]|jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec"
    } else {
        "[0-9]"
    };
    sql.push_str(&format!(
        "WHEN NOT regexp_matches({x}, '{unread}') THEN {invalid} "
    ));
    let (shape, wall) = match format {
        Some("yyyy" | "%Y") => {
            sql.push_str(&format!("WHEN {full} THEN {invalid} "));
            (
                format!("regexp_full_match({x}, '[0-9]{{4}}')"),
                format!("TRY_CAST(concat({x}, '-01-01') AS TIMESTAMP)"),
            )
        }
        Some("%Y-%m-%d %H:%M:%S") => {
            sql.push_str(&format!("WHEN {full} OR length({x}) < 4 THEN {invalid} "));
            (
                format!(
                    "regexp_full_match({x}, '[0-9]{{4}}-(0[1-9]|1[0-2])-[0-9]{{2}} ([01][0-9]|2[0-3]):[A-Za-z]+:[0-5][0-9]')"
                ),
                format!("try_strptime(concat(left({x}, 5), substr({x}, 9)), '%Y-%d %H:%B:%S')"),
            )
        }
        _ => (full, format!("TRY_CAST({x} AS TIMESTAMP)")),
    };
    let instant = match zone {
        Some(zone) => format!("timezone({}, {wall})", quoted_text(zone)),
        None => wall.clone(),
    };
    sql.push_str(&format!("WHEN {shape} AND {wall} BETWEEN TIMESTAMP '{low}' AND TIMESTAMP '{high}' THEN {instant} ELSE {} END", raise(UNREAD_TEXT_ERROR, &target)));
    Ok(Emitted::typed(
        sql,
        target,
        value.nullable || mode == Mode::Null,
    ))
}

/// The conversion a function name makes: its target, mode, and whether it takes a scale; `None` for a name no rule converts with.
pub(crate) fn conversion_function(name: &str) -> Option<(ClickHouseType, Mode, bool)> {
    let (base, mode) = conversion_mode(name);
    let integer =
        |signed: bool, bits: u8| Some((ClickHouseType::integer(signed, bits), mode, false));
    let decimal = |precision: u8| {
        Some((
            ClickHouseType::Decimal {
                precision,
                scale: 0,
            },
            mode,
            true,
        ))
    };
    match base {
        "toInt8" => integer(true, 8),
        "toInt16" => integer(true, 16),
        "toInt32" => integer(true, 32),
        "toInt64" => integer(true, 64),
        "toUInt8" => integer(false, 8),
        "toUInt16" => integer(false, 16),
        "toUInt32" => integer(false, 32),
        "toUInt64" => integer(false, 64),
        "toFloat32" => Some((ClickHouseType::Float32, mode, false)),
        "toFloat64" => Some((ClickHouseType::Float64, mode, false)),
        "toDecimal32" => decimal(9),
        "toDecimal64" => decimal(18),
        "toDecimal128" => decimal(38),
        "toUUID" => Some((ClickHouseType::Uuid, mode, false)),
        "toDate" => Some((ClickHouseType::Date, mode, false)),
        "toDate32" => Some((ClickHouseType::Date32, mode, false)),
        "toDateTime" | "toDateTime32" => Some((ClickHouseType::DateTime, mode, false)),
        "toDateTime64" => Some((
            ClickHouseType::DateTime64 {
                precision: DEFAULT_DATETIME64_PRECISION,
            },
            mode,
            true,
        )),
        "toString" if mode == Mode::Plain => Some((ClickHouseType::String, mode, false)),
        "toBool" if mode == Mode::Plain => Some((ClickHouseType::Bool, mode, false)),
        _ => None,
    }
}

/// A conversion call's value, `toT(x)`, `toTOrDefault(x[, default])`, `toDecimalN(x, scale[, default])` or `toDateTime(x[, zone][, default])`, converted; a zone other than the session's UTC is refused.
pub(crate) fn conversion_call(
    name: &str,
    (target, mode, scaled): (ClickHouseType, Mode, bool),
    arguments: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (value, rest) = arguments
        .split_first()
        .ok_or_else(|| refused_arguments(name))?;
    let (target, rest) = match (target, scaled) {
        (ClickHouseType::Decimal { precision, .. }, true) => {
            let (scale, rest) = rest.split_first().ok_or_else(|| refused_arguments(name))?;
            let scale = integer_literal(scale)
                .filter(|scale| (0..=i128::from(precision)).contains(scale))
                .ok_or_else(|| {
                    outside_function(name, "the scale is no constant ClickHouse takes".to_owned())
                })?;
            (
                ClickHouseType::Decimal {
                    precision,
                    scale: scale as u8,
                },
                rest,
            )
        }
        (ClickHouseType::DateTime, _) => match time_zone(name, rest)? {
            (None, rest) => (ClickHouseType::DateTime, rest),
            (Some(zone), rest) => (ClickHouseType::ZonedDateTime { zone }, rest),
        },
        (ClickHouseType::DateTime64 { .. }, _) => {
            let (precision, rest) = match (rest.split_first(), mode) {
                (Some((precision, rest)), _) => (
                    integer_literal(precision)
                        .filter(|precision| {
                            (0..=i128::from(MAX_DATETIME64_PRECISION)).contains(precision)
                        })
                        .ok_or_else(|| {
                            outside_function(
                                name,
                                "the precision is no constant of at most microseconds".to_owned(),
                            )
                        })?,
                    rest,
                ),
                (None, Mode::Plain) => return Err(refused_arguments(name)),
                (None, _) => (i128::from(DEFAULT_DATETIME64_PRECISION), rest),
            };
            let precision = precision as u8;
            match time_zone(name, rest)? {
                (None, rest) => (ClickHouseType::DateTime64 { precision }, rest),
                (Some(zone), rest) => (ClickHouseType::ZonedDateTime64 { precision, zone }, rest),
            }
        }
        (target, _) => (target, rest),
    };
    let default = match (rest, mode) {
        ([], _) => None,
        ([default], Mode::Default) => Some(default),
        _ => return Err(refused_arguments(name)),
    };
    converted(value, target, (mode, default), (name, site))
}

/// An optional constant time zone and the arguments after it: `None` for none or the session's UTC, else a zone of [`ZONES`]; a zone that varies by row, or one no rule takes, is refused.
pub(crate) fn time_zone<'a>(
    name: &str,
    rest: &'a [Emitted],
) -> Result<(Option<&'static str>, &'a [Emitted]), Refusal> {
    match rest.split_first() {
        Some((zone, rest)) if zone.data_type == ClickHouseType::String => match &zone.literal {
            Some(Literal::Text(zone)) if zone == SESSION_ZONE => Ok((None, rest)),
            Some(Literal::Text(zone)) => match ZONES.iter().find(|(known, _)| known == zone) {
                Some((known, _)) => Ok((Some(known), rest)),
                None => Err(outside_function(
                    name,
                    format!("no rule reads the time zone {zone}"),
                )),
            },
            _ => Err(outside_function(
                name,
                "no rule reads a time zone that varies by row".to_owned(),
            )),
        },
        _ => Ok((None, rest)),
    }
}

/// `accurateCast(x, 'T')`, `accurateCastOrNull(x, 'T')` or `accurateCastOrDefault(x, 'T'[, default])`; `accurateCast` raises for each NULL that reaches it, its type not `Nullable`.
pub(crate) fn accurate_call(
    name: &str,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let mode = match name {
        "accurateCast" => Mode::Accurate,
        "accurateCastOrNull" => Mode::AccurateNull,
        _ => Mode::AccurateDefault,
    };
    let (value, written, default) = match arguments {
        [value, written] => (value, written, None),
        [value, written, default] if mode == Mode::AccurateDefault => {
            (value, written, Some(default))
        }
        _ => return Err(refused_arguments(name)),
    };
    let Some(Literal::Text(written)) = &written.literal else {
        return Err(outside_function(name, "the type is no constant".to_owned()));
    };
    let Some((target, false)) = parsed_type(written) else {
        return Err(outside_function(
            name,
            format!("no rule converts to {written}"),
        ));
    };
    let converted = converted(value, target, (mode, default), (name, site))?;
    Ok(match mode == Mode::Accurate && value.nullable {
        true => Emitted {
            sql: format!(
                "CASE WHEN {} IS NULL THEN {} ELSE {} END",
                value.sql,
                raise(ARGUMENT_ERROR, &converted.data_type),
                converted.sql
            ),
            nullable: false,
            bounds: None,
            ..converted
        },
        false => converted,
    })
}

/// `toLowCardinality(x)`, `toNullable(x)` and `CAST(x AS String)` of text: the value as it is.
pub(crate) fn same_value(value: Emitted, nullable: bool) -> Emitted {
    Emitted {
        nullable: value.nullable || nullable,
        ..value
    }
}

/// A refusal of the call's arguments.
fn refused_arguments(name: &str) -> Refusal {
    outside_function(name, "no rule takes these arguments".to_owned())
}

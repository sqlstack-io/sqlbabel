//! Literals and casts: the values both engines read the same way from the same text.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::clocks::constants::MICROS_PER_SECOND;
use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::texts::{
    as_number, read_text, text_column, try_read_text,
};
use crate::databricks::conversion::_helpers::functions::arrays::captured;
use crate::databricks::conversion::_helpers::functions::dates::{
    from_epoch, nanos_count, nanos_text,
};
use crate::databricks::conversion::_helpers::functions::intervals::interval_cast;
use crate::databricks::conversion::_helpers::functions::rewrites::small_integer;
use crate::databricks::conversion::_helpers::functions::variants::{
    variant_cast, variant_object, variant_path_text, variant_read,
};
use crate::databricks::conversion::_helpers::support::guards::log_added_guards;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    digits_value, field, flag, node_kind, outside, refused, refused_syntax, understood,
};
use crate::databricks::conversion::_helpers::support::typing::{
    cast_key, coarse_time_digits, databricks_type, rejected_cast, same_cast,
};
use crate::databricks::conversion::constants::{
    BIGINT_WHOLE_DIGITS, BINARY_STRING_TYPE, BOUND_COLUMN, CAST_RULE, CLOCK_TEXT_LENGTH,
    DATE_TEXT_LENGTH, DECIMAL_PLAIN_SCALE, DOUBLE_EXACT_DIGITS, DOUBLE_MANTISSA_BITS, EPOCH_DATE,
    FLOAT_MANTISSA_BITS, FLOAT_MAX, FLOAT_OVERFLOW, FLOAT_RANGE_ERROR, HOURS_MINUTES_LENGTH,
    JSON_EXTRACT_KIND, LAMBDA_ELEMENT, LITERAL_RULE, MAX_DECIMAL_PRECISION, MAX_FRACTION_DIGITS,
    SPECIAL_DOUBLE_TEXTS, TIME_LITERAL_SPELLING, TIME_PRECISION, UNFORMATTED_YEAR_ERROR,
};
use crate::databricks::conversion::models::{
    DatabricksType, Element, Emitted, Literal, StructField,
};

/// A literal number, string, date or timestamp.
pub(crate) fn literal(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let literal = understood(payload, "literal", &["literal_type", "value"])?;
    let value = field(literal, "value").as_str().unwrap_or_default();
    let _rule = site.log.rule(LITERAL_RULE);
    let unread = |kind: &str| {
        refused(
            "literal",
            format!("no rule reads the {kind} literal `{value}`"),
        )
    };
    match field(literal, "literal_type").as_str() {
        Some("number") => number(value),
        Some("string" | "raw_string") => Ok(text(value)),
        Some("joined_string") => match field(literal, "value").get(0).and_then(Value::as_str) {
            Some(joined) => Ok(text(joined)),
            None => Err(unread("joined_string")),
        },
        Some("hex_string")
            if value.len().is_multiple_of(2)
                && value.bytes().all(|byte| byte.is_ascii_hexdigit()) =>
        {
            Ok(typed(
                format!("from_hex({})", quoted_text(value)),
                DatabricksType::Binary,
            ))
        }
        Some("date") => padded_date(value)
            .map(|date| typed(format!("DATE {}", quoted_text(&date)), DatabricksType::Date))
            .ok_or_else(|| unread("date")),
        Some("timestamp") if is_timestamp(value) => Ok(typed(
            format!("CAST({} AS TIMESTAMPTZ)", quoted_text(value)),
            DatabricksType::Timestamp,
        )),
        Some("time") if is_time(value) => Ok(typed(
            format!("TIME {}", quoted_text(value)),
            DatabricksType::Time,
        )),
        Some("time") if value.len() == HOURS_MINUTES_LENGTH && is_time(&format!("{value}:00")) => {
            Ok(typed(
                format!("TIME {}", quoted_text(&format!("{value}:00"))),
                DatabricksType::Time,
            ))
        }
        Some("time") => Err(refused_syntax(
            TIME_LITERAL_SPELLING,
            format!("no rule reads the time literal `{value}`"),
        )),
        Some(kind) => Err(unread(kind)),
        None => Err(refused("literal", "the literal has no type".to_owned())),
    }
}

/// `TRUE` or `FALSE`.
pub(crate) fn boolean(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let boolean = understood(payload, "boolean", &["value"])?;
    let _rule = site.log.rule(LITERAL_RULE);
    let sql = match field(boolean, "value").as_bool() {
        Some(true) => "TRUE",
        _ => "FALSE",
    };
    Ok(typed(sql.to_owned(), DatabricksType::Boolean))
}

/// A bare `NULL`.
pub(crate) fn null(site: Site<'_>) -> Emitted {
    let _rule = site.log.rule(LITERAL_RULE);
    typed("NULL".to_owned(), DatabricksType::Null)
}

/// `CAST(x AS T)`, when DuckDB converts the value as Databricks does; a `TIME(p)` below microseconds is the TIME with the digits past `p` dropped, as Databricks truncates them. A cast to `STRING COLLATE UTF8_BINARY` is the cast to STRING typed with that collation, as `x COLLATE UTF8_BINARY` is.
pub(crate) fn cast(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let cast = understood(payload, "cast", &["this", "to", BOUND_COLUMN])?;
    let to = field(cast, "to");
    let digits = coarse_time_digits(to)?;
    let binary = to.get("name").and_then(Value::as_str) == Some(BINARY_STRING_TYPE);
    let target = match (digits, binary) {
        (Some(_), _) => DatabricksType::Time,
        (None, true) => DatabricksType::String,
        (None, false) => databricks_type(to)?,
    };
    if (digits, binary, target) == (None, false, DatabricksType::String) {
        if !flag(cast, BOUND_COLUMN)
            && let Some(count) = nanos_count(field(cast, "this"), site)?
        {
            let _rule = site.log.rule(CAST_RULE);
            return Ok(typed(nanos_text(&count, site), target));
        }
        if let Some((text, _)) = variant_object(field(cast, "this"), site)? {
            let _rule = site.log.rule(CAST_RULE);
            return Ok(typed(text, DatabricksType::String));
        }
        if let Some(text) = variant_path_text(field(cast, "this"), site)? {
            let _rule = site.log.rule(CAST_RULE);
            return Ok(text);
        }
    }
    let source = expression(field(cast, "this"), site)?;
    if flag(cast, BOUND_COLUMN) && source.data_type != target {
        return Err(refused(
            "function",
            format!(
                "no rule passes a SQL function's {} parameter a column of type {}",
                target.name(),
                source.data_type.name()
            ),
        ));
    }
    let _rule = site.log.rule(CAST_RULE);
    if rejected_cast(source.data_type, target) {
        return Err(outside(
            "cast",
            format!(
                "Databricks rejects a cast of {} to {}",
                source.data_type.name(),
                target.name()
            ),
        ));
    }
    let path = node_kind(field(cast, "this")).is_some_and(|(kind, _)| kind == JSON_EXTRACT_KIND);
    let value = match source.data_type {
        DatabricksType::Variant if path => variant_read(&source, target, site.log),
        _ => cast_value(&source, target),
    };
    let value = value.ok_or_else(|| {
        refused(
            "cast",
            format!(
                "no rule shows DuckDB casts {} to {} as Databricks does",
                source.sql,
                target.duckdb_name()
            ),
        )
    })?;
    log_added_guards(&value.sql, &[&source.sql], (&cast_key(to), site.log));
    Ok(match digits {
        Some(digits) => truncated_time(&value, digits),
        None if binary => Emitted {
            literal: None,
            data_type: DatabricksType::BinaryString,
            ..value
        },
        None => value,
    })
}

/// The TIME `value` with its microseconds past `digits` fraction digits dropped.
fn truncated_time(value: &Emitted, digits: u64) -> Emitted {
    let below = 10_u64.pow(u32::try_from(TIME_PRECISION - digits).unwrap_or_default());
    let time = &value.sql;
    typed(
        format!("CAST({time} - to_microseconds(microsecond({time}) % {below}) AS TIME)"),
        DatabricksType::CoarseTime(u8::try_from(digits).unwrap_or_default()),
    )
}

/// `TRY_CAST(x AS T)` or `x ?:: T`: a value of `T` itself, or a STRING column read as an integer type with NULL where the cast fails.
pub(crate) fn try_cast(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let cast = understood(payload, "try_cast", &["this", "to"])?;
    let target = databricks_type(field(cast, "to"))?;
    let source = expression(field(cast, "this"), site)?;
    let _rule = site.log.rule(CAST_RULE);
    if source.data_type == target {
        return Ok(source);
    }
    let read = match text_column(&source) {
        true => try_read_text(&source, target),
        false => None,
    };
    read.ok_or_else(|| {
        refused(
            "try_cast",
            format!(
                "no rule shows DuckDB try-casts {} to {} as Databricks does",
                source.data_type.name(),
                target.name()
            ),
        )
    })
}

/// `source` cast to `target`, `None` unless DuckDB converts it as Databricks does; a number literal reaches DOUBLE through its text, correctly rounded as Java rounds it, STRING becomes BINARY as its UTF-8 bytes, a DECIMAL whose whole part BIGINT holds becomes BIGINT truncated toward zero, and a DECIMAL(p,p) becomes STRING with its leading zero.
pub(crate) fn cast_value(source: &Emitted, target: DatabricksType) -> Option<Emitted> {
    if target == DatabricksType::Variant {
        return variant_cast(source);
    }
    if source.data_type == DatabricksType::Variant {
        return None;
    }
    if source.data_type.is_ansi_interval() {
        return interval_cast(source, target);
    }
    if target == DatabricksType::Timestamp && small_integer(source.data_type) {
        return from_epoch(std::slice::from_ref(source), MICROS_PER_SECOND);
    }
    let text_column = source.literal.is_none() && source.data_type == DatabricksType::String;
    if let Some(read) = read_text(source, target).filter(|_| text_column) {
        return Some(read);
    }
    if source.literal.is_none()
        && (source.data_type, target) == (DatabricksType::Double, DatabricksType::Float)
    {
        return Some(typed(
            format!(
                "(CASE WHEN isfinite({x}) AND abs({x}) >= {FLOAT_OVERFLOW} \
                 THEN CAST(CASE WHEN {x} > 0 THEN 'Infinity' ELSE '-Infinity' END AS FLOAT) \
                 WHEN isfinite({x}) AND abs({x}) > {FLOAT_MAX} \
                 THEN CAST(error({}) AS FLOAT) ELSE CAST({x} AS FLOAT) END)",
                quoted_text(FLOAT_RANGE_ERROR),
                x = source.sql
            ),
            target,
        ));
    }
    if let (DatabricksType::Decimal { precision, scale }, DatabricksType::BigInt) =
        (source.data_type, target)
        && precision - scale <= BIGINT_WHOLE_DIGITS
    {
        return Some(typed(
            format!("CAST(trunc({}) AS BIGINT)", source.sql),
            target,
        ));
    }
    if let (DatabricksType::Decimal { precision, scale }, DatabricksType::String) =
        (source.data_type, target)
        && precision == scale
    {
        return (scale <= DECIMAL_PLAIN_SCALE).then(|| {
            typed(
                format!(
                    "CAST(CAST({} AS DECIMAL({},{scale})) AS VARCHAR)",
                    source.sql,
                    precision + 1
                ),
                target,
            )
        });
    }
    if (source.data_type, target) == (DatabricksType::Date, DatabricksType::String) {
        let x = &source.sql;
        return Some(typed(
            format!(
                "(CASE WHEN {x} IS NULL THEN NULL WHEN year({x}) BETWEEN 1 AND 9999 THEN CAST({x} AS VARCHAR) \
                 ELSE CAST(error('{UNFORMATTED_YEAR_ERROR}') AS VARCHAR) END)"
            ),
            DatabricksType::String,
        ));
    }
    if (source.data_type, target) == (DatabricksType::String, DatabricksType::Binary) {
        return Some(typed(format!("encode({})", source.sql), target));
    }
    if let (DatabricksType::Struct(from), DatabricksType::Struct(to)) = (source.data_type, target) {
        return struct_cast(source, (from, to));
    }
    if let (DatabricksType::StructArray(from), DatabricksType::StructArray(to)) =
        (source.data_type, target)
        && from != to
    {
        let element = typed(LAMBDA_ELEMENT.to_owned(), DatabricksType::Struct(from));
        let cast = struct_cast(&element, (from, to))?;
        return (!captured(&source.sql)).then(|| {
            typed(
                format!(
                    "list_transform({}, lambda {LAMBDA_ELEMENT}: {})",
                    source.sql, cast.sql
                ),
                target,
            )
        });
    }
    if let (DatabricksType::Array(element), DatabricksType::String) = (source.data_type, target) {
        let written =
            !matches!(element, Element::Null | Element::Decimal { .. }) && !element.is_float();
        return written.then(|| array_text(source));
    }
    if let (Some(Literal::Number(number)), DatabricksType::Double) = (&source.literal, target)
        && !number_fits(number, target)
        && !number.contains(['e', 'E'])
    {
        return Some(typed(
            format!("CAST({} AS DOUBLE)", quoted_text(number)),
            target,
        ));
    }
    if let (Some(Literal::Number(number)), DatabricksType::Float) = (&source.literal, target)
        && !number_fits(number, target)
    {
        return nearest_float(number, source.data_type);
    }
    let exact = match (&source.literal, source.data_type) {
        (Some(Literal::Number(number)), _) => number_fits(number, target),
        (Some(Literal::Text(value)), _) => text_fits(value, target),
        (None, from) => same_cast(from, target),
    };
    exact.then(|| {
        typed(
            format!("CAST({} AS {})", source.sql, target.duckdb_name()),
            target,
        )
    })
}

/// A number literal cast to FLOAT as Databricks rounds it, spelled as the shortest text DuckDB reads as that FLOAT: a DECIMAL rounded once to the nearest FLOAT, as Java's `BigDecimal.floatValue` rounds it, a DOUBLE first read as a DOUBLE; `None` beyond FLOAT's range.
fn nearest_float(number: &str, data_type: DatabricksType) -> Option<Emitted> {
    let value = match data_type {
        DatabricksType::Decimal { .. } => number.parse::<f32>(),
        DatabricksType::Double => number.parse::<f64>().map(|double| double as f32),
        _ => return None,
    };
    let Ok(value) = value else {
        return None;
    };
    value
        .is_finite()
        .then(|| typed(format!("CAST('{value}' AS FLOAT)"), DatabricksType::Float))
}

/// A struct cast to another of as many fields, field by field in order as Databricks casts it, `None` unless DuckDB casts every field the same way.
fn struct_cast(
    source: &Emitted,
    (from, to): (&[StructField], &'static [StructField]),
) -> Option<Emitted> {
    if from.len() != to.len() {
        return None;
    }
    let mut items: Vec<String> = Vec::new();
    for (from, to) in from.iter().zip(to) {
        let member = typed(
            format!("struct_extract({}, {})", source.sql, quoted_text(from.name)),
            from.data_type,
        );
        let cast = cast_value(&member, to.data_type)?;
        items.push(format!("{}: {}", quoted_text(to.name), cast.sql));
    }
    let target = DatabricksType::Struct(to);
    Some(typed(
        format!(
            "(CASE WHEN {} IS NULL THEN NULL ELSE CAST({{{}}} AS {}) END)",
            source.sql,
            items.join(", "),
            target.duckdb_name()
        ),
        target,
    ))
}

/// An array of scalars cast to STRING as Spark writes it: `[1, null, 3]`, its elements as their own casts to STRING write them and a NULL element as `null`.
fn array_text(source: &Emitted) -> Emitted {
    let e = LAMBDA_ELEMENT;
    typed(
        format!(
            "('[' || array_to_string(list_transform({}, lambda {e}: coalesce(CAST({e} AS VARCHAR), 'null')), ', ') || ']')",
            source.sql
        ),
        DatabricksType::String,
    )
}

/// A unary minus; on a literal number it folds into the literal, typed as the signed literal Spark's grammar reads where the minus is `signed`, written on the literal, and as the operand otherwise, `-(2147483648)` a BIGINT; any other number or interval is its [`negation`]; a STRING column is read as DOUBLE first.
pub(crate) fn negated(operand: Emitted, signed: bool) -> Result<Emitted, Refusal> {
    let operand = as_number(operand, DatabricksType::Double);
    match (&operand.literal, operand.data_type) {
        (Some(Literal::Number(digits)), data_type) if !digits.starts_with('-') => {
            let folded = number(&format!("-{digits}"))?;
            Ok(match signed || folded.data_type == data_type {
                true => folded,
                false => Emitted {
                    sql: format!("CAST(-{digits} AS {})", data_type.duckdb_name()),
                    data_type,
                    ..folded
                },
            })
        }
        (_, data_type) if data_type.is_numeric() || data_type.is_ansi_interval() => {
            Ok(negation(&operand))
        }
        _ => Err(refused(
            "neg",
            format!(
                "no rule negates {}, which is neither a number nor an interval",
                operand.sql
            ),
        )),
    }
}

/// The minus of the number or interval `operand` in its type; an integer is subtracted from 0, which DuckDB keeps in the type and raises on overflow as Databricks does, where it would fold `-` of a constant such as `CAST(-128 AS TINYINT)` into a wider type.
pub(crate) fn negation(operand: &Emitted) -> Emitted {
    match operand.data_type.is_integral() {
        true => typed(format!("(0 - {})", operand.sql), operand.data_type),
        false => typed(format!("(- {})", operand.sql), operand.data_type),
    }
}

/// A number typed as Databricks types it, the sign part of the literal as in Spark's grammar (`MINUS? INTEGER_VALUE`), so `-2147483648` is an INT, `-9223372036854775808` a BIGINT and a whole number past BIGINT a DECIMAL of scale 0: INT, BIGINT, DECIMAL or DOUBLE.
fn number(value: &str) -> Result<Emitted, Refusal> {
    let digits = value.strip_prefix('-').unwrap_or(value);
    let (mantissa, exponent) = match digits.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (digits, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let plain = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    let exponent_plain = exponent.is_none_or(|exponent| {
        let unsigned = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        !unsigned.is_empty() && plain(unsigned)
    });
    if whole.is_empty() || !plain(whole) || !plain(fraction) || !exponent_plain {
        return Err(refused(
            "literal",
            format!("no rule reads the number `{value}`"),
        ));
    }
    let literal = Some(Literal::Number(value.to_owned()));
    if exponent.is_some() {
        if !value
            .parse::<f64>()
            .is_ok_and(|parsed| parsed.abs() < f64::MAX)
        {
            return Err(out_of_range(value));
        }
        return Ok(Emitted {
            sql: value.to_owned(),
            data_type: DatabricksType::Double,
            literal,
            srid: None,
        });
    }
    if !mantissa.contains('.') {
        let magnitude = |max: u64| max + u64::from(value.starts_with('-'));
        let data_type = match whole.parse::<u64>() {
            Ok(number) if number <= magnitude(i32::MAX as u64) => Some(DatabricksType::Int),
            Ok(number) if number <= magnitude(i64::MAX as u64) => Some(DatabricksType::BigInt),
            _ => None,
        };
        if let Some(data_type) = data_type {
            // DuckDB types the literal -2147483648 as BIGINT, so the cast keeps INT arithmetic raising on overflow.
            let int_minimum = value.starts_with('-')
                && whole.parse::<u64>() == Ok(u64::from(i32::MIN.unsigned_abs()));
            let sql = match data_type {
                DatabricksType::BigInt => format!("CAST({value} AS BIGINT)"),
                DatabricksType::Int if int_minimum => format!("CAST({value} AS INTEGER)"),
                _ => value.to_owned(),
            };
            return Ok(Emitted {
                sql,
                data_type,
                literal,
                srid: None,
            });
        }
    }
    let scale = fraction.len();
    let precision = (whole.trim_start_matches('0').len() + scale).max(1);
    match (u8::try_from(precision), u8::try_from(scale)) {
        (Ok(precision), Ok(scale)) if precision <= MAX_DECIMAL_PRECISION => {
            let data_type = DatabricksType::Decimal { precision, scale };
            Ok(Emitted {
                sql: format!("CAST({value} AS {})", data_type.duckdb_name()),
                data_type,
                literal,
                srid: None,
            })
        }
        _ => Err(out_of_range(value)),
    }
}

fn out_of_range(value: &str) -> Refusal {
    refused(
        "literal",
        format!(
            "the number `{value}` is outside the integers and decimals both engines type alike"
        ),
    )
}

/// A string literal.
fn text(value: &str) -> Emitted {
    Emitted {
        sql: quoted_text(value),
        data_type: DatabricksType::String,
        literal: Some(Literal::Text(value.to_owned())),
        srid: None,
    }
}

/// `value` as a DuckDB string literal.
pub(crate) fn quoted_text(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// `body` over `value` evaluated once, bound as the lambda parameter `name`.
pub(crate) fn bound(value: &str, name: &str, body: &str) -> String {
    format!("list_transform([{value}], lambda {name}: {body})[1]")
}

/// An expression of a known type that is no literal.
pub(crate) fn typed(sql: String, data_type: DatabricksType) -> Emitted {
    Emitted {
        sql,
        data_type,
        literal: None,
        srid: None,
    }
}

/// Whether casting the number `number` to `target` gives the same value, or raises, in both engines.
fn number_fits(number: &str, target: DatabricksType) -> bool {
    let unsigned = number.trim_start_matches('-');
    let exponent = unsigned.contains(['e', 'E']);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    match target {
        target if target.is_integral() => !exponent && fraction.is_empty(),
        DatabricksType::Double => {
            exponent
                || whole.len() + fraction.len() <= DOUBLE_EXACT_DIGITS
                || exactly_binary(whole, fraction, DOUBLE_MANTISSA_BITS)
        }
        DatabricksType::Float => !exponent && exactly_binary(whole, fraction, FLOAT_MANTISSA_BITS),
        DatabricksType::Decimal { scale, .. } => {
            !exponent && fraction.len() <= usize::from(scale) && !whole.is_empty()
        }
        DatabricksType::String => !exponent,
        _ => false,
    }
}

/// Whether `whole.fraction` is a binary fraction of at most `bits` significant bits, so no cast rounds it.
fn exactly_binary(whole: &str, fraction: &str, bits: u32) -> bool {
    let Some(digits) = digits_u128(&format!("{whole}{fraction}")) else {
        return false;
    };
    let Ok(scale) = u32::try_from(fraction.len()) else {
        return false;
    };
    let Some(fives) = 5u128.checked_pow(scale) else {
        return false;
    };
    match digits % fives {
        0 => {
            let mantissa = digits / fives;
            mantissa == 0
                || u128::BITS - mantissa.leading_zeros() - mantissa.trailing_zeros() <= bits
        }
        _ => false,
    }
}

/// The value of a string of ASCII digits that fits 128 bits.
fn digits_u128(text: &str) -> Option<u128> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.bytes().try_fold(0u128, |value, byte| {
        value.checked_mul(10)?.checked_add(u128::from(byte - b'0'))
    })
}

/// Whether casting the string `value` to `target` gives the same value, or raises, in both engines.
fn text_fits(value: &str, target: DatabricksType) -> bool {
    match target {
        DatabricksType::String => true,
        DatabricksType::Double | DatabricksType::Float => {
            SPECIAL_DOUBLE_TEXTS.contains(&value)
                || plain_decimal(value)
                || (target == DatabricksType::Double && normal_exponent(value))
        }
        DatabricksType::Date => is_date(value),
        DatabricksType::Timestamp | DatabricksType::TimestampNtz => {
            is_date(value) || is_timestamp(value)
        }
        DatabricksType::Boolean => matches!(value.to_ascii_lowercase().as_str(), "true" | "false"),
        target if target.is_integral() => {
            let digits = value.strip_prefix('-').unwrap_or(value);
            let integer = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
            integer || !value.bytes().any(|byte| byte.is_ascii_digit())
        }
        _ => false,
    }
}

/// An optionally negative decimal such as `-2.50`, which both engines parse correctly rounded.
fn plain_decimal(value: &str) -> bool {
    let digits = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let plain = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    !whole.is_empty()
        && plain(whole)
        && plain(fraction)
        && (fraction.is_empty() || digits.ends_with(|c: char| c.is_ascii_digit()))
}

/// A plain decimal with an exponent, such as `-2.5e-7`, of a zero or a normal finite DOUBLE, which both engines parse correctly rounded.
fn normal_exponent(value: &str) -> bool {
    let Some((mantissa, exponent)) = value.split_once(['e', 'E']) else {
        return false;
    };
    let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
    plain_decimal(mantissa)
        && !exponent.is_empty()
        && exponent.bytes().all(|byte| byte.is_ascii_digit())
        && value
            .parse::<f64>()
            .is_ok_and(|double| double.is_finite() && !double.is_subnormal())
}

/// `YYYY-[M]M-[D]D`, the forms Databricks documents for a DATE literal, written `YYYY-MM-DD`.
fn padded_date(value: &str) -> Option<String> {
    let mut parts = value.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    let short = |part: &str| (1..=2).contains(&part.len());
    let date = format!("{year}-{month:0>2}-{day:0>2}");
    (parts.next().is_none() && short(month) && short(day) && is_date(&date)).then_some(date)
}

/// `YYYY-MM-DD`; both engines raise alike on an impossible date.
fn is_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == DATE_TEXT_LENGTH
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        })
}

/// `YYYY-MM-DD HH:MM:SS` with up to six fraction digits.
fn is_timestamp(value: &str) -> bool {
    let Some((date, time)) = value.split_once(' ') else {
        return false;
    };
    let (clock, fraction) = time.split_once('.').unwrap_or((time, ""));
    let clock = clock.as_bytes();
    is_date(date)
        && clock.len() == CLOCK_TEXT_LENGTH
        && clock.iter().enumerate().all(|(index, byte)| match index {
            2 | 5 => *byte == b':',
            _ => byte.is_ascii_digit(),
        })
        && fraction.len() <= MAX_FRACTION_DIGITS
        && (fraction.is_empty() == !time.contains('.'))
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
}

/// `HH:MM:SS` before 24:00 with up to six fraction digits; DuckDB alone reads `24:00:00`.
fn is_time(value: &str) -> bool {
    let field = |at: usize| value.get(at..at + 2).and_then(digits_value);
    let bounded = [(0_usize, 23_u64), (3, 59), (6, 59)]
        .iter()
        .all(|(at, most)| field(*at).is_some_and(|number| number <= *most));
    bounded && is_timestamp(&format!("{EPOCH_DATE} {value}"))
}

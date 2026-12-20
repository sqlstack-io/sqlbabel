//! Literals and casts: values typed as PostgreSQL types them, and casts folded or performed alike.

use serde_json::Value;

use crate::postgres::conversion::_helpers::effects::enums::{enum_cast, enum_label};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::arrays::labels_text;
use crate::postgres::conversion::_helpers::expressions::bitstrings::{
    bit_literal, cast_bits, may_be_empty_bits,
};
use crate::postgres::conversion::_helpers::expressions::datetimes::{
    epoch_side, rounded_timestamp,
};
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::json::cast_from_json;
use crate::postgres::conversion::_helpers::expressions::jsonpath::jsonpath_text;
use crate::postgres::conversion::_helpers::expressions::qualifiers::qualified_interval;
use crate::postgres::conversion::_helpers::expressions::ranges::range_text;
use crate::postgres::conversion::_helpers::expressions::snapshots::oid_cast;
use crate::postgres::conversion::_helpers::expressions::snapshots::snapshot_text;
use crate::postgres::conversion::_helpers::expressions::texts::{read_text, text_value};
use crate::postgres::conversion::_helpers::expressions::tsearch::tsearch_text;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, node_kind, outside, refused, understood,
};
use crate::postgres::conversion::_helpers::support::typing::{
    CastTarget, as_numeric, cast_target, refused_cast, same_cast, timestamp_precision,
};
use crate::postgres::conversion::constants::{
    CAST_RULE, CHARACTER_TYPE, DOUBLE_EXACT_DIGITS, DOUBLE_ZERO, EMPTY_BITS_CONSTRUCT,
    EMPTY_BITS_DIVERGENCE, LITERAL_RULE, MAX_DECIMAL_PRECISION, MAX_LITERAL_DIGITS, NUMBER_LITERAL,
    REAL_ZERO, STRING_LITERAL, ZERO_DIGITS,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};
use crate::postgres::text_formats::constants::{NUMERIC_TEXT_CONSTRUCT, NUMERIC_TEXT_DIVERGENCE};

/// An exact decimal number: its sign, its digits without leading zeros, and how many follow the point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Decimal {
    /// Whether it is below zero; zero never is.
    pub(crate) negative: bool,
    /// The digits of the unscaled value, `0` for zero.
    pub(crate) digits: String,
    /// The digits after the point.
    pub(crate) scale: usize,
}

impl Decimal {
    /// `-12.50` or `7`: an optional minus, digits, and an optional point and fraction.
    pub(crate) fn plain(text: &str) -> Option<Self> {
        let (negative, body) = match text.strip_prefix('-') {
            Some(body) => (true, body),
            None => (false, text),
        };
        let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
        match whole.is_empty() && fraction.is_empty() {
            true => None,
            false => Self::from_parts(negative, whole, fraction, 0),
        }
    }

    /// A number with an optional sign, point and exponent, such as `-1.5e-3`.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (negative, body) = match text.strip_prefix('-') {
            Some(body) => (true, body),
            None => (false, text.strip_prefix('+').unwrap_or(text)),
        };
        let (mantissa, exponent) = match body.split_once(['e', 'E']) {
            Some((mantissa, exponent)) => {
                let Ok(exponent) = exponent.parse::<i64>() else {
                    return None;
                };
                (mantissa, exponent)
            }
            None => (body, 0),
        };
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        match whole.is_empty() && fraction.is_empty() {
            true => None,
            false => Self::from_parts(negative, whole, fraction, exponent),
        }
    }

    /// `whole.fraction × 10^exponent`, `None` when a part holds a non-digit or the number is beyond reason.
    pub(crate) fn from_parts(
        negative: bool,
        whole: &str,
        fraction: &str,
        exponent: i64,
    ) -> Option<Self> {
        let digit = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
        let Ok(limit) = i64::try_from(MAX_LITERAL_DIGITS) else {
            return None;
        };
        if !digit(whole)
            || !digit(fraction)
            || whole.len() + fraction.len() > MAX_LITERAL_DIGITS
            || exponent.abs() > limit
        {
            return None;
        }
        let mut digits = format!("{whole}{fraction}");
        let Ok(fraction_digits) = i64::try_from(fraction.len()) else {
            return None;
        };
        let scale = fraction_digits - exponent;
        let scale = match usize::try_from(scale) {
            Ok(scale) => scale,
            Err(_) => {
                let Ok(zeros) = usize::try_from(-scale) else {
                    return None;
                };
                digits.push_str(&"0".repeat(zeros));
                0
            }
        };
        let trimmed = digits.trim_start_matches('0');
        let digits = match trimmed.is_empty() {
            true => "0".to_owned(),
            false => trimmed.to_owned(),
        };
        Some(Self {
            negative: negative && digits != ZERO_DIGITS,
            digits,
            scale,
        })
    }

    /// The number as plain text with all its scale's digits, such as `-0.050`.
    pub(crate) fn text(&self) -> String {
        let padded = format!("{:0>width$}", self.digits, width = self.scale + 1);
        let (whole, fraction) = padded.split_at(padded.len() - self.scale);
        let sign = if self.negative { "-" } else { "" };
        match fraction.is_empty() {
            true => format!("{sign}{whole}"),
            false => format!("{sign}{whole}.{fraction}"),
        }
    }

    /// The digits before the point, none for a number below one.
    pub(crate) fn whole_digits(&self) -> usize {
        match self.digits == ZERO_DIGITS {
            true => 0,
            false => self.digits.len().saturating_sub(self.scale),
        }
    }

    /// The digits a DECIMAL holding exactly this number needs, at least one.
    pub(crate) fn precision(&self) -> usize {
        (self.whole_digits() + self.scale).max(1)
    }

    /// The number rounded half away from zero to `scale` digits after the point, as PostgreSQL rounds a numeric.
    pub(crate) fn rounded(&self, scale: usize) -> Self {
        if scale >= self.scale {
            return Self {
                digits: match self.digits.as_str() {
                    "0" => "0".to_owned(),
                    digits => format!("{digits}{}", "0".repeat(scale - self.scale)),
                },
                scale,
                ..self.clone()
            };
        }
        let dropped = self.scale - scale;
        let padded = format!("{:0>width$}", self.digits, width = dropped + 1);
        let (kept, rest) = padded.split_at(padded.len() - dropped);
        let mut digits: Vec<u8> = kept.bytes().collect();
        if rest.as_bytes()[0] >= b'5' {
            let mut index = digits.len();
            loop {
                if index == 0 {
                    digits.insert(0, b'1');
                    break;
                }
                index -= 1;
                match digits[index] {
                    b'9' => digits[index] = b'0',
                    digit => {
                        digits[index] = digit + 1;
                        break;
                    }
                }
            }
        }
        let text = String::from_utf8(digits).unwrap_or_default();
        Self::from_parts(self.negative, &text, "", 0)
            .map(|whole| Self { scale, ..whole })
            .unwrap_or_else(|| self.clone())
    }

    /// The value of a number without a fraction, `None` beyond 38 digits.
    pub(crate) fn integer(&self) -> Option<i128> {
        if self.scale != 0 || self.digits.len() > usize::from(MAX_DECIMAL_PRECISION) {
            return None;
        }
        let Ok(value) = self.digits.parse::<i128>() else {
            return None;
        };
        Some(if self.negative { -value } else { value })
    }
}

/// A literal number or string; a string's type stays unknown until its context resolves it.
pub(crate) fn literal(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let literal = understood(payload, "literal", &["literal_type", "value"])?;
    let value = field(literal, "value").as_str().unwrap_or_default();
    let _rule = site.log.rule(LITERAL_RULE);
    match field(literal, "literal_type").as_str() {
        Some("number") => source_number(value),
        Some("string") => Ok(Emitted {
            sql: quoted_text(value),
            data_type: PostgresType::Text,
            literal: Some(Literal::Text(value.to_owned())),
        }),
        Some(kind @ ("bit_string" | "hex_string")) => bit_literal(kind, value),
        Some(kind) => Err(refused(
            "literal",
            format!("no rule reads the {kind} literal `{value}`"),
        )),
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
    Ok(typed(sql.to_owned(), PostgresType::Boolean))
}

/// A bare `NULL`.
pub(crate) fn null(site: Site<'_>) -> Emitted {
    let _rule = site.log.rule(LITERAL_RULE);
    typed("NULL".to_owned(), PostgresType::Null)
}

/// `CAST(x AS T)` and `x::T`: folded for a literal, performed when DuckDB converts the value alike.
pub(crate) fn cast(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let cast = understood(payload, "cast", &["this", "to"])?;
    if let Some(converted) = qualified_interval(cast, site) {
        return converted;
    }
    if let Some(converted) = enum_cast(cast, site) {
        return converted;
    }
    if let Some((data_type, digits)) = timestamp_precision(field(cast, "to")) {
        let source = expression(field(cast, "this"), site)?;
        let _rule = site.log.rule(CAST_RULE);
        let target = CastTarget::Exact(data_type);
        let whole = cast_value(&source, target).ok_or_else(|| {
            refused_cast(
                target,
                format!(
                    "no rule shows DuckDB casts {} to {} as PostgreSQL does",
                    source.data_type.name(),
                    target.name()
                ),
            )
        })?;
        let side = epoch_side(source.literal.as_ref(), &whole.sql);
        return Ok(typed(
            rounded_timestamp(&whole.sql, (data_type, digits), side),
            data_type,
        ));
    }
    let unpadded = unpadded_length(field(cast, "to"), field(cast, "this"));
    let target = match unpadded {
        Some(length) => CastTarget::Exact(PostgresType::Bpchar {
            length,
            declared: false,
        }),
        None => cast_target(field(cast, "to"))?,
    };
    if let Some(text) = written_number(field(cast, "this")) {
        let _literal = site.log.rule(LITERAL_RULE);
        let _rule = site.log.rule(CAST_RULE);
        let integral = !text.contains(['.', 'e', 'E']);
        let from = match (integral, text.parse::<i32>()) {
            (true, Ok(_)) => PostgresType::Integer,
            (true, Err(_)) | (false, _) => PostgresType::Null,
        };
        return folded_number(&text, from, target).ok_or_else(|| {
            refused_cast(
                target,
                format!(
                    "no rule shows PostgreSQL casts the number {text} to {} without raising",
                    target.name()
                ),
            )
        });
    }
    let source = expression(field(cast, "this"), site)?;
    let _rule = site.log.rule(CAST_RULE);
    if let CastTarget::Exact(data_type) = target
        && let Some(label) = enum_label(&source, data_type)
    {
        return Ok(label);
    }
    if let CastTarget::Bits { length, varying } = target
        && may_be_empty_bits(&source, length, varying)
    {
        site.log
            .divergence(EMPTY_BITS_DIVERGENCE, EMPTY_BITS_CONSTRUCT);
    }
    let converted = cast_value(&source, target).ok_or_else(|| {
        refused_cast(
            target,
            format!(
                "no rule shows DuckDB casts {} to {} as PostgreSQL does",
                source.data_type.name(),
                target.name()
            ),
        )
    })?;
    if source.data_type == PostgresType::Text
        && source.literal.is_none()
        && matches!(
            target,
            CastTarget::Numeric | CastTarget::Exact(PostgresType::Numeric { .. })
        )
    {
        site.log
            .divergence(NUMERIC_TEXT_DIVERGENCE, NUMERIC_TEXT_CONSTRUCT);
    }
    Ok(match (unpadded, source.literal) {
        (Some(_), Some(Literal::Text(value))) => Emitted {
            literal: Some(Literal::Unpadded(value)),
            ..converted
        },
        _ => converted,
    })
}

/// The length of a string literal typed `character` without a length, as `N'...'` and `char '...'` write it: PostgreSQL keeps it unpadded, as `character(n)` of the literal's own length holds it.
fn unpadded_length(to: &Value, this: &Value) -> Option<u32> {
    let unlimited = to.get("data_type")?.as_str()? == CHARACTER_TYPE
        && to.get("length").is_none_or(Value::is_null);
    match node_kind(this)? {
        ("literal", literal)
            if unlimited && literal.get("literal_type")?.as_str()? == STRING_LITERAL =>
        {
            let Ok(length) = u32::try_from(literal.get("value")?.as_str()?.chars().count()) else {
                return None;
            };
            Some(length)
        }
        _ => None,
    }
}

/// The text of a decimal number literal as written, with the sign a unary minus gives it.
fn written_number(node: &Value) -> Option<String> {
    let (kind, payload) = node_kind(node)?;
    match kind {
        "neg" => written_number(payload.get("this")?).map(|text| match text.strip_prefix('-') {
            Some(positive) => positive.to_owned(),
            None => format!("-{text}"),
        }),
        "literal" if payload.get("literal_type")?.as_str()? == NUMBER_LITERAL => {
            let text = payload.get("value")?.as_str()?.replace('_', "");
            let plain = text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || b".eE+-".contains(&byte));
            plain.then_some(text)
        }
        _ => None,
    }
}

/// `source` cast to `target`, `None` unless DuckDB converts it as PostgreSQL does.
pub(crate) fn cast_value(source: &Emitted, target: CastTarget) -> Option<Emitted> {
    if let CastTarget::Bits { length, varying } = target {
        return cast_bits(source, length, varying);
    }
    if let Some(cast) = oid_cast(source, target) {
        return cast;
    }
    match (&source.literal, source.data_type) {
        (Some(Literal::Bits(_)), _) => None,
        (Some(Literal::Labels(labels)), _) => match target {
            CastTarget::Exact(PostgresType::Text) => {
                Some(typed(quoted_text(&labels_text(labels)), PostgresType::Text))
            }
            CastTarget::Exact(PostgresType::TextArray) => Some(Emitted {
                data_type: PostgresType::TextArray,
                ..source.clone()
            }),
            _ => None,
        },
        (Some(Literal::Number(text)), from) => folded_number(text, from, target),
        (Some(Literal::Text(value)), _) => text_value(value, target),
        (_, PostgresType::Null) => Some(match target {
            CastTarget::Exact(data_type) => typed(
                format!("CAST(NULL AS {})", data_type.duckdb_name()),
                data_type,
            ),
            CastTarget::Numeric => {
                let data_type = PostgresType::Numeric {
                    precision: 1,
                    scale: 0,
                    declared: false,
                    uniform: true,
                };
                typed(
                    format!("CAST(NULL AS {})", data_type.duckdb_name()),
                    data_type,
                )
            }
            CastTarget::Bits { .. } => return None,
        }),
        (_, PostgresType::Text) => read_text(source, target),
        (_, PostgresType::Json | PostgresType::Jsonb | PostgresType::JsonText) => match target {
            CastTarget::Exact(to) => cast_from_json(source, to),
            _ => None,
        },
        (_, PostgresType::Range(_) | PostgresType::Multirange(_))
            if target == CastTarget::Exact(PostgresType::Text) =>
        {
            Some(typed(range_text(source), PostgresType::Text))
        }
        (_, PostgresType::JsonPath) if target == CastTarget::Exact(PostgresType::Text) => {
            Some(typed(jsonpath_text(&source.sql), PostgresType::Text))
        }
        (_, PostgresType::Lsn | PostgresType::Xid8 | PostgresType::Snapshot { .. })
            if target == CastTarget::Exact(PostgresType::Text) =>
        {
            Some(typed(snapshot_text(source)?, PostgresType::Text))
        }
        (_, PostgresType::TsVector | PostgresType::TsQuery)
            if target == CastTarget::Exact(PostgresType::Text) =>
        {
            Some(typed(tsearch_text(source)?, PostgresType::Text))
        }
        (_, PostgresType::Xml) => match target {
            CastTarget::Exact(to @ (PostgresType::Text | PostgresType::Varchar)) => {
                Some(typed(source.sql.clone(), to))
            }
            CastTarget::Exact(PostgresType::Xml) => Some(source.clone()),
            _ => None,
        },
        (_, from) => match target {
            CastTarget::Exact(to) if from == to => Some(Emitted {
                literal: None,
                ..source.clone()
            }),
            CastTarget::Exact(PostgresType::Text) if same_cast(from, PostgresType::Text) => {
                Some(typed(varchar_sql(&source.sql, from)?, PostgresType::Text))
            }
            CastTarget::Exact(to) if same_cast(from, to) => Some(typed(
                format!("CAST({} AS {})", source.sql, to.duckdb_name()),
                to,
            )),
            CastTarget::Numeric if from.is_numeric() => Some(typed(
                source.sql.clone(),
                PostgresType::Numeric {
                    precision: as_numeric(from)?.0,
                    scale: as_numeric(from)?.1,
                    declared: false,
                    uniform: from.value_scale().is_some(),
                },
            )),
            CastTarget::Numeric if from.is_integral() => {
                let (precision, scale) = as_numeric(from)?;
                let data_type = PostgresType::Numeric {
                    precision,
                    scale,
                    declared: false,
                    uniform: true,
                };
                Some(typed(
                    format!("CAST({} AS {})", source.sql, data_type.duckdb_name()),
                    data_type,
                ))
            }
            _ => None,
        },
    }
}

/// A unary minus; on a literal number it folds into the literal, which PostgreSQL then types by its value.
pub(crate) fn negated(operand: Emitted) -> Result<Emitted, Refusal> {
    if let Some(Literal::Number(text)) = &operand.literal
        && let Some(decimal) = Decimal::plain(text)
    {
        let flipped = Decimal {
            negative: !decimal.negative && decimal.digits != ZERO_DIGITS,
            ..decimal
        };
        return typed_number(flipped, operand.data_type.is_integral());
    }
    match operand.data_type {
        data_type
            if data_type.is_exact()
                || data_type.is_float()
                || data_type == PostgresType::Interval =>
        {
            Ok(typed(format!("(- {})", operand.sql), data_type))
        }
        _ if operand.data_type == PostgresType::Null
            || matches!(operand.literal, Some(Literal::Text(_))) =>
        {
            Err(outside(
                "neg",
                "PostgreSQL cannot choose a unary - for an untyped string or NULL".to_owned(),
            ))
        }
        other => Err(outside(
            "neg",
            format!("PostgreSQL has no unary - of {}", other.name()),
        )),
    }
}

/// A number as written: digits, a fraction, an exponent, or a `0x`, `0o` or `0b` integer.
fn source_number(value: &str) -> Result<Emitted, Refusal> {
    let unread = || refused("literal", format!("no rule reads the number `{value}`"));
    let body = value.replace('_', "");
    let radix = [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ]
    .iter()
    .find_map(|(prefix, radix)| Some((body.strip_prefix(prefix)?, *radix)));
    if let Some((digits, radix)) = radix {
        let value = u128::from_str_radix(digits, radix).map_err(|_| unread())?;
        let decimal = Decimal::plain(&value.to_string()).ok_or_else(unread)?;
        return typed_number(decimal, true);
    }
    let (mantissa, exponent) = match body.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (body.as_str(), None),
    };
    let exponent_value = match exponent {
        Some(exponent) => exponent.parse::<i64>().map_err(|_| unread())?,
        None => 0,
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.is_empty() && fraction.is_empty() {
        return Err(unread());
    }
    let decimal = Decimal::from_parts(false, whole, fraction, exponent_value).ok_or_else(unread)?;
    typed_number(decimal, !mantissa.contains('.') && exponent.is_none())
}

/// A number typed as PostgreSQL types a constant: an integer as INT4, INT8 or NUMERIC by its value, else NUMERIC.
pub(crate) fn typed_number(decimal: Decimal, integral: bool) -> Result<Emitted, Refusal> {
    let text = decimal.text();
    let literal = Some(Literal::Number(text.clone()));
    if integral && let Some(value) = decimal.integer() {
        let (sql, data_type) = match value {
            // DuckDB types the literal -2147483648 as BIGINT, so the cast keeps INT4 arithmetic raising on overflow.
            value if value == i128::from(i32::MIN) => {
                (format!("CAST({text} AS INTEGER)"), PostgresType::Integer)
            }
            value if (i128::from(i32::MIN)..=i128::from(i32::MAX)).contains(&value) => {
                (text.clone(), PostgresType::Integer)
            }
            value if (i128::from(i64::MIN)..=i128::from(i64::MAX)).contains(&value) => {
                (format!("CAST({text} AS BIGINT)"), PostgresType::BigInt)
            }
            _ => numeric_sql(&decimal),
        };
        return Ok(Emitted {
            sql,
            data_type,
            literal,
        });
    }
    if decimal.precision() > usize::from(MAX_DECIMAL_PRECISION) {
        return Err(refused(
            "literal",
            format!("the number `{text}` needs more digits than a DuckDB DECIMAL holds"),
        ));
    }
    let (sql, data_type) = numeric_sql(&decimal);
    Ok(Emitted {
        sql,
        data_type,
        literal,
    })
}

/// A plain `numeric` constant as a DuckDB DECIMAL holding exactly its digits.
fn numeric_sql(decimal: &Decimal) -> (String, PostgresType) {
    let data_type = PostgresType::Numeric {
        precision: u8::try_from(decimal.precision()).unwrap_or(MAX_DECIMAL_PRECISION),
        scale: u8::try_from(decimal.scale).unwrap_or(MAX_DECIMAL_PRECISION),
        declared: false,
        uniform: true,
    };
    (
        format!("CAST({} AS {})", decimal.text(), data_type.duckdb_name()),
        data_type,
    )
}

/// The literal number `text` of type `from` cast to `target`, folded at convert time.
pub(crate) fn folded_number(text: &str, from: PostgresType, target: CastTarget) -> Option<Emitted> {
    let decimal = Decimal::parse(text)?;
    match target {
        CastTarget::Numeric => {
            let Ok(number) = typed_number(decimal, false) else {
                return None;
            };
            Some(number)
        }
        CastTarget::Exact(to) if to.is_integral() => integer(decimal.rounded(0).integer()?, to),
        CastTarget::Exact(PostgresType::Double) => {
            let Ok(value) = text.parse::<f64>() else {
                return None;
            };
            float(value, text)
        }
        CastTarget::Exact(PostgresType::Real) => {
            let Ok(value) = text.parse::<f32>() else {
                return None;
            };
            real(value, &decimal)
        }
        CastTarget::Exact(
            to @ PostgresType::Numeric {
                precision, scale, ..
            },
        ) => {
            let rounded = decimal.rounded(usize::from(scale));
            (rounded.precision() <= usize::from(precision)).then(|| {
                typed(
                    format!("CAST({} AS {})", rounded.text(), to.duckdb_name()),
                    to,
                )
            })
        }
        CastTarget::Exact(PostgresType::Text) => (decimal.precision()
            <= usize::from(MAX_DECIMAL_PRECISION))
        .then(|| typed(quoted_text(&decimal.text()), PostgresType::Text)),
        CastTarget::Exact(PostgresType::Boolean) if from == PostgresType::Integer => {
            let sql = match decimal.digits.as_str() {
                "0" => "FALSE",
                _ => "TRUE",
            };
            Some(typed(sql.to_owned(), PostgresType::Boolean))
        }
        CastTarget::Exact(_) | CastTarget::Bits { .. } => None,
    }
}

/// `value` as a constant of the integer type `to`, `None` when it does not fit.
pub(crate) fn integer(value: i128, to: PostgresType) -> Option<Emitted> {
    let fits = match to {
        PostgresType::SmallInt => (i128::from(i16::MIN)..=i128::from(i16::MAX)).contains(&value),
        PostgresType::Integer => (i128::from(i32::MIN)..=i128::from(i32::MAX)).contains(&value),
        PostgresType::BigInt => (i128::from(i64::MIN)..=i128::from(i64::MAX)).contains(&value),
        _ => false,
    };
    fits.then(|| {
        let sql = match to {
            // DuckDB types the literal -2147483648 as BIGINT, so it is cast as typed_number casts it.
            PostgresType::Integer if value != i128::from(i32::MIN) => value.to_string(),
            other => format!("CAST({value} AS {})", other.duckdb_name()),
        };
        typed(sql, to)
    })
}

/// A DOUBLE constant parsed from `text`, `None` when PostgreSQL raises: it overflows, or a nonzero number underflows to zero.
pub(crate) fn float(value: f64, text: &str) -> Option<Emitted> {
    let nonzero = text
        .split(['e', 'E'])
        .next()
        .is_some_and(|mantissa| mantissa.bytes().any(|byte| (b'1'..=b'9').contains(&byte)));
    if value.is_infinite() || (value == DOUBLE_ZERO && nonzero) {
        return None;
    }
    Some(double_constant(value))
}

/// The DOUBLE `value` as DuckDB SQL: a short decimal cast, an exponent literal, or text.
pub(crate) fn double_constant(value: f64) -> Emitted {
    let shown = format!("{value:?}");
    let digits = shown.bytes().filter(u8::is_ascii_digit).count();
    let sql = match value {
        value if value.is_nan() => "CAST('NaN' AS DOUBLE)".to_owned(),
        value if value.is_infinite() && value > DOUBLE_ZERO => {
            "CAST('Infinity' AS DOUBLE)".to_owned()
        }
        value if value.is_infinite() => "CAST('-Infinity' AS DOUBLE)".to_owned(),
        value if value == DOUBLE_ZERO && value.is_sign_negative() => {
            "CAST('-0' AS DOUBLE)".to_owned()
        }
        _ if shown.contains('e') => shown.clone(),
        _ if digits <= DOUBLE_EXACT_DIGITS => format!("CAST({shown} AS DOUBLE)"),
        _ => format!("CAST('{shown}' AS DOUBLE)"),
    };
    Emitted {
        sql,
        data_type: PostgresType::Double,
        literal: Some(Literal::Float(value.to_bits())),
    }
}

/// A REAL constant, `None` when PostgreSQL raises: it overflows, or a nonzero number underflows to zero.
fn real(value: f32, decimal: &Decimal) -> Option<Emitted> {
    if value.is_infinite() || (value == REAL_ZERO && decimal.digits != ZERO_DIGITS) {
        return None;
    }
    Some(real_constant(value))
}

/// The REAL `value` as DuckDB SQL, cast from its shortest text so no double rounding occurs.
pub(crate) fn real_constant(value: f32) -> Emitted {
    let shown = match value {
        value if value.is_nan() => "NaN".to_owned(),
        value if value.is_infinite() && value > REAL_ZERO => "Infinity".to_owned(),
        value if value.is_infinite() => "-Infinity".to_owned(),
        value => format!("{value:?}"),
    };
    Emitted {
        sql: format!("CAST('{shown}' AS FLOAT)"),
        data_type: PostgresType::Real,
        literal: Some(Literal::Float(f64::from(value).to_bits())),
    }
}

/// `sql` of type `from` cast to VARCHAR as PostgreSQL writes it as text. DuckDB writes a decimal whose digits all follow the point without the leading zero, `.50` where PostgreSQL writes `0.50`, so such a decimal widens by one digit first; at 38 digits it cannot, and `None` refuses it.
pub(crate) fn varchar_sql(sql: &str, from: PostgresType) -> Option<String> {
    match from {
        PostgresType::Numeric {
            precision, scale, ..
        } if precision == scale => (precision < MAX_DECIMAL_PRECISION).then(|| {
            format!(
                "CAST(CAST({sql} AS DECIMAL({}, {scale})) AS VARCHAR)",
                precision + 1
            )
        }),
        _ => Some(format!("CAST({sql} AS VARCHAR)")),
    }
}

/// `value` as a DuckDB string literal.
pub(crate) fn quoted_text(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// An expression of a known type that is no literal.
pub(crate) fn typed(sql: String, data_type: PostgresType) -> Emitted {
    Emitted {
        sql,
        data_type,
        literal: None,
    }
}

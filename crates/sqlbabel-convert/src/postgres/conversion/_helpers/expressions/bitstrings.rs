//! Bit strings as DuckDB `BIT`, which cannot hold zero bits, so empty literals are refused and text is read only with a digit.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::strings::{at_least, literal_integer};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    outside, outside_function, refused, refused_function,
};
use crate::postgres::conversion::constants::{
    BIT_INDEX_ERROR, BIT_STRING_RULE, EMPTY_BITS_DIVERGENCE, EMPTY_BITS_ERROR,
    EMPTY_BITS_SUBSTRING_CONSTRUCT, EMPTY_SUBSTRING_BITS_ERROR, INTEGER_OVERFLOW_ERROR,
    NEGATIVE_SUBSTRING_ERROR, NEW_BIT_ERROR, UNREAD_BITS_ERROR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

const BIT: PostgresType = PostgresType::Bit {
    varying: false,
    length: None,
};
const VARBIT: PostgresType = PostgresType::Bit {
    varying: true,
    length: None,
};
/// The text a cast to `bit(n)` reads: it pads, so empty text becomes n zeros.
const PADDED_BITS_TEXT: &str = "[01]*";
/// The text a cast without padding reads: empty text is zero bits, which DuckDB's BIT cannot hold, so it needs a digit.
const UNPADDED_BITS_TEXT: &str = "[01]+";

/// A bit string as DuckDB SQL of its digits, `None` for zero bits.
fn bits_constant(digits: &str, data_type: PostgresType) -> Option<Emitted> {
    (!digits.is_empty()).then(|| Emitted {
        sql: format!("CAST('{digits}' AS BIT)"),
        data_type,
        literal: Some(Literal::Bits(digits.to_owned())),
    })
}

/// `B'101'` or `X'1F'`, the bit string literals.
pub(crate) fn bit_literal(kind: &str, value: &str) -> Result<Emitted, Refusal> {
    let digits = match kind {
        "bit_string" => value
            .bytes()
            .all(|byte| matches!(byte, b'0' | b'1'))
            .then(|| value.to_owned()),
        _ => hex_bits(value),
    };
    digits
        .as_deref()
        .and_then(|digits| bits_constant(digits, BIT))
        .ok_or_else(|| {
            refused(
                "literal",
                format!("no rule converts the bit string literal `{value}`, which DuckDB's BIT cannot hold"),
            )
        })
}

/// Hex digits as the bits they stand for, four per digit, `None` for any other character.
fn hex_bits(hex: &str) -> Option<String> {
    hex.chars().map(hex_digit_bits).collect()
}

/// One hex digit as its four bits, `None` for any other character.
fn hex_digit_bits(digit: char) -> Option<String> {
    digit.to_digit(16).map(|value| format!("{value:04b}"))
}

/// Text as PostgreSQL's bit input reads it: binary digits, after an optional `B`, or hex digits after `X`; `None` where it raises.
pub(crate) fn bit_input(text: &str) -> Option<String> {
    match text.as_bytes().first() {
        Some(b'x' | b'X') => hex_bits(&text[1..]),
        first => {
            let digits = match first {
                Some(b'b' | b'B') => &text[1..],
                _ => text,
            };
            digits
                .bytes()
                .all(|byte| matches!(byte, b'0' | b'1'))
                .then(|| digits.to_owned())
        }
    }
}

/// Digits cut or padded as an explicit cast to `bit(n)` or `bit varying(n)` does: cut to `n`, and for `bit(n)` padded with zeros.
fn coerced_digits(digits: &str, length: Option<u32>, varying: bool) -> String {
    let Some(length) = length else {
        return digits.to_owned();
    };
    let length = match usize::try_from(length) {
        Ok(length) => length,
        Err(_) => return digits.to_owned(),
    };
    let mut cut: String = digits.chars().take(length).collect();
    if !varying {
        while cut.len() < length {
            cut.push('0');
        }
    }
    cut
}

/// A bit string literal cast to `bit(n)` or `bit varying[(n)]`, folded; `None` for zero bits.
pub(crate) fn cast_bits_literal(
    digits: &str,
    length: Option<u32>,
    varying: bool,
) -> Option<Emitted> {
    bits_constant(
        &coerced_digits(digits, length, varying),
        PostgresType::Bit { varying, length },
    )
}

/// `source`, a bit string or text, cast to `bit(n)` or `bit varying[(n)]`; `None` for any other source.
pub(crate) fn cast_bits(source: &Emitted, length: Option<u32>, varying: bool) -> Option<Emitted> {
    let data_type = PostgresType::Bit { varying, length };
    match (&source.literal, source.data_type) {
        (Some(Literal::Bits(digits)), _) => cast_bits_literal(digits, length, varying),
        (Some(Literal::Text(text)), _) => cast_bits_literal(&bit_input(text)?, length, varying),
        (_, PostgresType::Bit { .. }) => Some(match length {
            None => typed(source.sql.clone(), data_type),
            Some(length) => typed(
                format!(
                    "CAST({} AS BIT)",
                    cut(&format!("CAST({} AS VARCHAR)", source.sql), length, varying)
                ),
                data_type,
            ),
        }),
        (_, PostgresType::Text) => {
            let pattern = match (length, varying) {
                (Some(_), false) => PADDED_BITS_TEXT,
                _ => UNPADDED_BITS_TEXT,
            };
            let x = &source.sql;
            let digits = match length {
                Some(length) => cut(x, length, varying),
                None => x.clone(),
            };
            let empty = match pattern {
                UNPADDED_BITS_TEXT => format!(
                    "WHEN {x} = '' THEN CAST(error({}) AS BIT) ",
                    quoted_text(&format!("{EMPTY_BITS_DIVERGENCE}: {EMPTY_BITS_ERROR}"))
                ),
                _ => String::new(),
            };
            Some(typed(
                format!(
                    "(CASE WHEN regexp_full_match({x}, '{pattern}') THEN CAST({digits} AS BIT) \
                     {empty}WHEN {x} IS NOT NULL THEN CAST(error('{UNREAD_BITS_ERROR}') AS BIT) END)"
                ),
                data_type,
            ))
        }
        (_, PostgresType::Null) => Some(typed("CAST(NULL AS BIT)".to_owned(), data_type)),
        _ => None,
    }
}

/// Whether a cast of `source` to a bit string may meet empty text, which reads as zero bits unless `bit(n)` pads it.
pub(crate) fn may_be_empty_bits(source: &Emitted, length: Option<u32>, varying: bool) -> bool {
    source.data_type == PostgresType::Text
        && source.literal.is_none()
        && (varying || length.is_none())
}

/// Text SQL cut to `length` characters, and for `bit(n)` padded with zeros to it.
fn cut(text: &str, length: u32, varying: bool) -> String {
    match varying {
        true => format!("left({text}, {length})"),
        false => format!("rpad(left({text}, {length}), {length}, '0')"),
    }
}

/// `x & y`, `x | y` and `x # y` on bit strings, which both engines reject for different lengths.
pub(crate) fn bit_binary(
    name: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let kind = format!("operator {name}");
    let _rule = site.log.rule(BIT_STRING_RULE);
    let (a, b) = both_bits(&kind, left, right)?;
    let sql = match name {
        "#" => format!("xor({a}, {b})"),
        symbol => format!("({a} {symbol} {b})"),
    };
    Ok(typed(sql, BIT))
}

/// `x || y` on bit strings, a `bit varying` of both's digits; with text on one side, text joined to the bit string's digits.
pub(crate) fn bit_concat(
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(BIT_STRING_RULE);
    let (left, right) = (&concat_operand(left, right)?, &concat_operand(right, left)?);
    let digits = |value: &Emitted| format!("CAST({} AS VARCHAR)", value.sql);
    match (left.data_type, right.data_type) {
        (PostgresType::Text, PostgresType::Bit { .. }) => {
            return Ok(typed(
                format!("({} || {})", left.sql, digits(right)),
                PostgresType::Text,
            ));
        }
        (PostgresType::Bit { .. }, PostgresType::Text) => {
            return Ok(typed(
                format!("({} || {})", digits(left), right.sql),
                PostgresType::Text,
            ));
        }
        _ => {}
    }
    let (a, b) = both_bits("concat", left, right)?;
    if let (Some(Literal::Bits(x)), Some(Literal::Bits(y))) = (&left.literal, &right.literal) {
        return bits_constant(&format!("{x}{y}"), VARBIT)
            .ok_or_else(|| refused("concat", "zero bits".to_owned()));
    }
    Ok(typed(
        format!("CAST(CAST({a} AS VARCHAR) || CAST({b} AS VARCHAR) AS BIT)"),
        VARBIT,
    ))
}

/// A `||` operand, a string literal beside a bit string read as `bit varying`, the preferred type of its category.
fn concat_operand(value: &Emitted, other: &Emitted) -> Result<Emitted, Refusal> {
    match (&value.literal, other.data_type) {
        (Some(Literal::Text(_)), PostgresType::Bit { .. }) => cast_bits(value, None, true)
            .ok_or_else(|| {
                refused(
                    "concat",
                    "no rule reads the string as a bit varying as PostgreSQL does".to_owned(),
                )
            }),
        _ => Ok(value.clone()),
    }
}

/// `~x` on a bit string.
pub(crate) fn bit_not(operand: &Emitted, site: Site<'_>) -> Emitted {
    let _rule = site.log.rule(BIT_STRING_RULE);
    typed(format!("(~ {})", operand.sql), BIT)
}

/// `x << n` and `x >> n` on a bit string, keeping its length; PostgreSQL shifts the other way for a negative count, which DuckDB rejects.
pub(crate) fn bit_shift(
    name: &str,
    value: &Emitted,
    count: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let kind = format!("operator {name}");
    let _rule = site.log.rule(BIT_STRING_RULE);
    if count.data_type != PostgresType::Integer {
        return Err(outside(
            &kind,
            format!(
                "PostgreSQL has no {name} of a bit string by {}",
                count.data_type.name()
            ),
        ));
    }
    let other = match name {
        "<<" => ">>",
        _ => "<<",
    };
    let x = &value.sql;
    let sql = match &count.literal {
        Some(Literal::Number(text)) => match text.parse::<i64>() {
            Ok(by) if by >= 0 => format!("({x} {name} {by})"),
            Ok(by) => format!(
                "({x} {other} {})",
                by.unsigned_abs().min(u64::from(i32::MAX.unsigned_abs()))
            ),
            Err(_) => return Err(refused(&kind, "the shift count is no integer".to_owned())),
        },
        _ => format!(
            "(CASE WHEN {n} >= 0 THEN {x} {name} {n} WHEN {n} < 0 THEN {x} {other} CAST(least(- CAST({n} AS BIGINT), {max}) AS INTEGER) END)",
            n = count.sql,
            max = i32::MAX,
        ),
    };
    Ok(typed(sql, BIT))
}

/// Both operands as bit strings, or the refusal PostgreSQL's missing operator calls for.
fn both_bits(kind: &str, left: &Emitted, right: &Emitted) -> Result<(String, String), Refusal> {
    let bits = |value: &Emitted| {
        matches!(
            value.data_type,
            PostgresType::Bit { .. } | PostgresType::Null
        )
    };
    match bits(left) && bits(right) {
        true => Ok((null_bits(left), null_bits(right))),
        false => Err(outside(
            kind,
            format!(
                "PostgreSQL has no {kind} of {} and {}",
                left.data_type.name(),
                right.data_type.name()
            ),
        )),
    }
}

/// A bit string operand's SQL, a bare NULL typed as one.
fn null_bits(value: &Emitted) -> String {
    match value.data_type {
        PostgresType::Null => "CAST(NULL AS BIT)".to_owned(),
        _ => value.sql.clone(),
    }
}

/// The bit string functions, and the byte-counting `bit_length` and `octet_length` of text, as DuckDB's strlen; `None` when no rule handles `name`.
pub(crate) fn bit_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let is_bits = |value: &Emitted| matches!(value.data_type, PostgresType::Bit { .. });
    let is_integer =
        |value: &Emitted| matches!(value.data_type, PostgresType::Integer | PostgresType::Null);
    let wrong = || {
        Err(outside_function(
            name,
            format!(
                "PostgreSQL has no {name} of {}",
                args.iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ))
    };
    let first = args.first()?;
    if let ("bit_length" | "octet_length", [text]) = (name, args)
        && text.data_type == PostgresType::Text
    {
        let _rule = site.log.rule(BIT_STRING_RULE);
        let factor = match name {
            "bit_length" => "8 * ",
            _ => "",
        };
        return Some(Ok(typed(
            format!("CAST({factor}strlen({}) AS INTEGER)", text.sql),
            PostgresType::Integer,
        )));
    }
    if !is_bits(first) {
        return None;
    }
    let _rule = site.log.rule(BIT_STRING_RULE);
    let x = &first.sql;
    Some(match (name, args) {
        ("bit_count", [_]) => Ok(typed(format!("bit_count({x})"), PostgresType::BigInt)),
        ("bit_length" | "length" | "octet_length", [_]) => Ok(typed(
            format!("CAST({name}({x}) AS INTEGER)"),
            PostgresType::Integer,
        )),
        ("get_bit", [_, index]) if is_integer(index) => Ok(typed(
            format!(
                "(CASE WHEN {} THEN CAST(error({}) AS INTEGER) ELSE get_bit({x}, {i}) END)",
                index_outside(first, index, true),
                rejected(BIT_INDEX_ERROR),
                i = index.sql
            ),
            PostgresType::Integer,
        )),
        ("set_bit", [_, index, bit]) if is_integer(index) && is_integer(bit) => {
            let mut checks = vec![(index_outside(first, index, false), BIT_INDEX_ERROR)];
            if !matches!(&bit.literal, Some(Literal::Number(text)) if text == "0" || text == "1") {
                checks.push((format!("{} NOT IN (0, 1)", bit.sql), NEW_BIT_ERROR));
            }
            Ok(typed(
                strict_guard(
                    args,
                    &checks,
                    &format!("set_bit({x}, {}, {})", index.sql, bit.sql),
                    "BIT",
                ),
                BIT,
            ))
        }
        ("overlay", [_, placing, from, rest @ ..])
            if is_bits(placing)
                && is_integer(from)
                && rest.iter().all(is_integer)
                && rest.len() <= 1 =>
        {
            Ok(typed(
                overlay(
                    args,
                    &Overlay {
                        value: first,
                        placing,
                        from,
                        count: rest.first(),
                    },
                ),
                BIT,
            ))
        }
        ("position", [_, needle]) if is_bits(needle) => Ok(typed(
            format!("bit_position({}, {x})", needle.sql),
            PostgresType::Integer,
        )),
        (
            "bit_count" | "bit_length" | "length" | "octet_length" | "get_bit" | "set_bit"
            | "position" | "overlay",
            _,
        ) => wrong(),
        ("substring", [_, start, count @ ..])
            if is_integer(start) && count.len() <= 1 && count.iter().all(is_integer) =>
        {
            let operands = Substring {
                value: first,
                start,
                count: count.first(),
            };
            Ok(typed(substring(args, &operands, site), BIT))
        }
        ("substring", _) => wrong(),
        _ => Err(refused_function(
            name,
            format!("no rule converts {name} of a bit string"),
        )),
    })
}

/// The operands of `overlay(x placing y from f [for n])` on a bit string.
struct Overlay<'a> {
    value: &'a Emitted,
    placing: &'a Emitted,
    from: &'a Emitted,
    count: Option<&'a Emitted>,
}

/// `overlay` on bits, `n` the length of `y` unless given, raising as PostgreSQL does for `f` below 1 and `f + n` beyond `integer`.
fn overlay(args: &[Emitted], operands: &Overlay<'_>) -> String {
    let Overlay {
        value,
        placing,
        from,
        count,
    } = *operands;
    let (x, y, f) = (
        format!("CAST({} AS VARCHAR)", value.sql),
        &placing.sql,
        &from.sql,
    );
    let n = count.map_or_else(|| format!("bit_length({y})"), |count| count.sql.clone());
    let mut checks: Vec<(String, &str)> = Vec::new();
    if !matches!(&from.literal, Some(Literal::Number(text)) if text.parse::<i64>().is_ok_and(|start| start >= 1))
    {
        checks.push((format!("{f} < 1"), NEGATIVE_SUBSTRING_ERROR));
    }
    let overflow = format!("CAST({f} AS BIGINT) + {n} > {}", i32::MAX);
    let checks: Vec<(String, String)> = checks
        .into_iter()
        .map(|(check, message)| (check, rejected(message)))
        .chain([(overflow, quoted_text(INTEGER_OVERFLOW_ERROR))])
        .collect();
    let body = format!(
        "CAST(left({x}, {f} - 1) || CAST({y} AS VARCHAR) || substr({x}, greatest({f} + {n}, 1)) AS BIT)"
    );
    guarded(args, &checks, &body, "BIT")
}

/// The operands of `substring(x from s [for n])` on a bit string.
struct Substring<'a> {
    value: &'a Emitted,
    start: &'a Emitted,
    count: Option<&'a Emitted>,
}

/// `substring(x from s [for n])` on bits: PostgreSQL's text rule over the digits, raising for a negative `n`, and loudly for zero bits, which DuckDB's BIT cannot hold unless a literal `s` and `n` show some of `x`'s known length is kept.
fn substring(args: &[Emitted], operands: &Substring<'_>, site: Site<'_>) -> String {
    let Substring {
        value,
        start,
        count,
    } = *operands;
    if count
        .and_then(literal_integer)
        .is_some_and(|length| length < 0)
    {
        let raise = format!("CAST(error({}) AS BIT)", rejected(NEGATIVE_SUBSTRING_ERROR));
        return guarded(args, &[], &raise, "BIT");
    }
    let digits = format!("CAST({} AS VARCHAR)", value.sql);
    let s = &start.sql;
    let literal_start = literal_integer(start);
    let first = literal_start.map_or_else(|| at_least(s, 1), |start| start.max(1).to_string());
    let mut checks: Vec<(String, String)> = Vec::new();
    let text = match count {
        None => format!("substr({digits}, {first})"),
        Some(count) => {
            let n = &count.sql;
            let length = match (literal_start, literal_integer(count)) {
                (Some(start), Some(length)) => (start.saturating_add(length) - start.max(1))
                    .max(0)
                    .to_string(),
                (Some(start), None) if start >= 1 => n.clone(),
                _ => at_least(&format!("CAST({s} AS BIGINT) + {n} - {first}"), 0),
            };
            if !literal_integer(count).is_some_and(|length| length >= 0) {
                checks.push((format!("{n} < 0"), rejected(NEGATIVE_SUBSTRING_ERROR)));
            }
            format!("substr({digits}, {first}, {length})")
        }
    };
    let bits = match (&value.literal, value.data_type) {
        (Some(Literal::Bits(digits)), _) => Some(digits.len() as i64),
        (
            _,
            PostgresType::Bit {
                varying: false,
                length: Some(length),
            },
        ) => Some(i64::from(length)),
        _ => None,
    };
    let kept = match (bits, literal_start) {
        (Some(length), Some(start)) => {
            let end = length + 1;
            let end = match count.map(literal_integer) {
                None => Some(end),
                Some(count) => count.map(|count| start.saturating_add(count).min(end)),
            };
            end.is_some_and(|end| end > start.max(1))
        }
        _ => false,
    };
    if !kept {
        site.log
            .divergence(EMPTY_BITS_DIVERGENCE, EMPTY_BITS_SUBSTRING_CONSTRUCT);
        checks.push((
            format!("{text} = ''"),
            quoted_text(&format!(
                "{EMPTY_BITS_DIVERGENCE}: {EMPTY_SUBSTRING_BITS_ERROR}"
            )),
        ));
    }
    let body = format!("CAST({text} AS BIT)");
    match checks.is_empty() {
        true => body,
        false => guarded(args, &checks, &body, "BIT"),
    }
}

/// `body` behind `checks` raising rejected-argument messages, after NULL for any NULL argument, as strict functions return first.
pub(crate) fn strict_guard(
    args: &[Emitted],
    checks: &[(String, &str)],
    body: &str,
    duckdb_type: &str,
) -> String {
    let checks: Vec<(String, String)> = checks
        .iter()
        .map(|(check, message)| (check.clone(), rejected(message)))
        .collect();
    guarded(args, &checks, body, duckdb_type)
}

/// `body` behind `checks`, each raising its quoted message, after NULL for any argument that is no literal and is NULL; `body` itself when nothing guards it.
pub(crate) fn guarded(
    args: &[Emitted],
    checks: &[(String, String)],
    body: &str,
    duckdb_type: &str,
) -> String {
    let mut nulls: Vec<String> = Vec::new();
    for value in args.iter().filter(|value| value.literal.is_none()) {
        let null = format!("{} IS NULL", value.sql);
        if !nulls.contains(&null) {
            nulls.push(null);
        }
    }
    if nulls.is_empty() && checks.is_empty() {
        return body.to_owned();
    }
    let mut sql = String::from("(CASE ");
    if !nulls.is_empty() {
        sql.push_str(&format!("WHEN {} THEN NULL ", nulls.join(" OR ")));
    }
    for (check, message) in checks {
        sql.push_str(&format!(
            "WHEN {check} THEN CAST(error({message}) AS {duckdb_type}) "
        ));
    }
    sql.push_str(&format!("ELSE {body} END)"));
    sql
}

/// SQL true when `index` falls outside `value`'s bits, with `nullable` false for a NULL bit string; folded for a literal index.
fn index_outside(value: &Emitted, index: &Emitted, nullable: bool) -> String {
    let x = &value.sql;
    let present = match nullable && value.literal.is_none() {
        true => format!("{x} IS NOT NULL AND "),
        false => String::new(),
    };
    match &index.literal {
        Some(Literal::Number(text)) if text.parse::<i64>().is_ok_and(|value| value < 0) => {
            match present.is_empty() {
                true => "TRUE".to_owned(),
                false => format!("{x} IS NOT NULL"),
            }
        }
        Some(Literal::Number(_)) => format!("{} >= bit_length({x})", index.sql),
        _ => format!(
            "{present}({i} < 0 OR {i} >= bit_length({x}))",
            i = index.sql
        ),
    }
}

/// The quoted message of an argument PostgreSQL rejects, which both engines' kinds read alike.
pub(crate) fn rejected(message: &str) -> String {
    quoted_text(&format!("{ARGUMENT_REJECTED}: {message}"))
}

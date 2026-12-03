//! `money`, held as whole cents in a BIGINT and read and written as PostgreSQL does under lc_monetary C, and `"char"`, held as the text PostgreSQL writes for its one byte.

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::constants::INPUT_SPACE;
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// The places of a cent in money text, and the digits of each group a comma separates.
const CENT_PLACES: usize = 2;
const THOUSANDS_DIGITS: usize = 3;
/// The error money text raises past the range of money, as PostgreSQL's message reads it.
const MONEY_RANGE_ERROR: &str = "value out of range for type money";
/// The error money text raises when no rule shows how PostgreSQL reads it.
const UNREAD_MONEY_ERROR: &str = "no rule reads this text as PostgreSQL reads money";
/// The cents one more than the largest money value: 2^63.
const MONEY_LIMIT: &str = "9223372036854775808";

/// `cash_in` under lc_monetary C: the string literal `value` as money, `None` where PostgreSQL raises.
pub(crate) fn money_literal(value: &str) -> Option<Emitted> {
    let text = value.as_bytes();
    let mut at = 0;
    let space =
        |byte: Option<&u8>| matches!(byte, Some(b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C));
    let skip = |at: &mut usize| {
        while space(text.get(*at)) {
            *at += 1;
        }
    };
    let symbol = |at: &mut usize| {
        if text.get(*at) == Some(&b'$') {
            *at += 1;
        }
    };
    skip(&mut at);
    symbol(&mut at);
    skip(&mut at);
    let mut negative = false;
    match text.get(at) {
        Some(b'-' | b'(') => {
            negative = true;
            at += 1;
        }
        Some(b'+') => at += 1,
        _ => {}
    }
    skip(&mut at);
    symbol(&mut at);
    skip(&mut at);
    let (mut value, mut decimals, mut dot) = (0_i64, 0, false);
    while let Some(&byte) = text.get(at) {
        match byte {
            b'0'..=b'9' if !dot || decimals < CENT_PLACES => {
                value = value.checked_mul(10)?.checked_sub(i64::from(byte - b'0'))?;
                if dot {
                    decimals += 1;
                }
            }
            b'.' if !dot => dot = true,
            b',' => {}
            _ => break,
        }
        at += 1;
    }
    if text
        .get(at)
        .is_some_and(|byte| (b'5'..=b'9').contains(byte))
    {
        value = value.checked_sub(1)?;
    }
    for _ in decimals..2 {
        value = value.checked_mul(10)?;
    }
    while text.get(at).is_some_and(u8::is_ascii_digit) {
        at += 1;
    }
    while let Some(&byte) = text.get(at) {
        match byte {
            b'-' => negative = true,
            b')' | b'+' | b'$' => {}
            _ if space(Some(&byte)) => {}
            _ => return None,
        }
        at += 1;
    }
    let cents = match negative {
        true => value,
        false => value.checked_neg()?,
    };
    Some(Emitted {
        sql: format!("CAST({cents} AS BIGINT)"),
        data_type: PostgresType::Money,
        literal: Some(Literal::Money(cents)),
    })
}

/// The text column `x` read as money where it is a sign, `$`, digits grouped by commas, a point and digits, and trailing signs, parentheses or `$`, as `cash_in` reads them; text with a character `cash_in` never takes raises as PostgreSQL rejects it, any other text raises that no rule reads it.
pub(crate) fn read_money(x: &str) -> Emitted {
    let space = INPUT_SPACE;
    let grammar = format!(
        r"{space}\$?{space}([-(+]?){space}\$?{space}([0-9,]*)(?:\.([0-9]*))?([ \t\n\x0B\f\r)+$-]*)"
    );
    let invalid = rejected("invalid input syntax for type money");
    typed(
        format!(
            "list_transform([{x}], lambda money_text: CASE WHEN regexp_full_match(money_text, {grammar}) THEN \
             list_transform([regexp_extract(money_text, {grammar}, ['sign', 'whole', 'part', 'tail'])], lambda money_parts: \
             list_transform([money_parts['sign'] IN ('-', '(') OR contains(money_parts['tail'], '-')], lambda money_negative: \
             list_transform([CASE WHEN length(ltrim(replace(money_parts['whole'], ',', ''), '0')) > 17 THEN NULL \
             ELSE CAST(ltrim(replace(money_parts['whole'], ',', ''), '0') || rpad(left(money_parts['part'], 2), 2, '0') AS HUGEINT) \
             + CAST(substr(money_parts['part'], 3, 1) >= '5' AS INTEGER) END], lambda money_cents: \
             CASE WHEN money_cents IS NULL OR money_cents > {MONEY_LIMIT} OR money_cents = {MONEY_LIMIT} AND NOT money_negative \
             THEN CAST(error('{MONEY_RANGE_ERROR}') AS BIGINT) \
             ELSE CAST(if(money_negative, -money_cents, money_cents) AS BIGINT) END)[1])[1])[1] \
             WHEN regexp_matches(money_text, '[^0-9,.$()+ \\t\\n\\x0B\\f\\r-]') \
             AND length(regexp_replace(money_text, '[^0-9]', '', 'g')) < 17 THEN CAST(error({invalid}) AS BIGINT) \
             WHEN money_text IS NOT NULL THEN CAST(error('{UNREAD_MONEY_ERROR}') AS BIGINT) END)[1]",
            grammar = quoted_text(&format!("^{grammar}$")),
        ),
        PostgresType::Money,
    )
}

/// `value` as `cash_out` writes it under lc_monetary C: `$`, the whole dollars grouped by commas, two decimals, `-` before a negative amount.
pub(crate) fn money_text(value: &Emitted) -> String {
    if let Some(Literal::Money(cents)) = value.literal {
        let magnitude = i128::from(cents).unsigned_abs();
        let mut dollars = (magnitude / 100).to_string();
        let mut grouped = String::new();
        while dollars.len() > THOUSANDS_DIGITS {
            let tail = dollars.split_off(dollars.len() - THOUSANDS_DIGITS);
            grouped = format!(",{tail}{grouped}");
        }
        let sign = if cents < 0 { "-" } else { "" };
        return quoted_text(&format!("{sign}${dollars}{grouped}.{:02}", magnitude % 100));
    }
    format!(
        "list_transform([CAST({} AS HUGEINT)], lambda money_value: if(money_value < 0, '-$', '$') || format('{{:,}}', abs(money_value) // 100) \
         || '.' || lpad(CAST(abs(money_value) % 100 AS VARCHAR), 2, '0'))[1]",
        value.sql
    )
}

/// The string literal `value` as `"char"`, as `charin` reads it: a backslash and three octal digits as that byte, else its first byte; written as `charout` writes it, the zero byte as empty text and a byte past ASCII as its octal escape.
pub(crate) fn char_literal(value: &str) -> Emitted {
    let bytes = value.as_bytes();
    let byte = match bytes {
        [
            b'\\',
            high @ b'0'..=b'7',
            middle @ b'0'..=b'7',
            low @ b'0'..=b'7',
        ] => Some(
            [high, middle, low]
                .iter()
                .fold(0u32, |byte, digit| byte * 8 + u32::from(*digit - b'0')) as u8,
        ),
        _ => bytes.first().copied(),
    };
    let text = match byte {
        None | Some(0) => String::new(),
        Some(byte) if byte.is_ascii() => char::from(byte).to_string(),
        Some(byte) => format!("\\{byte:03o}"),
    };
    typed(quoted_text(&text), PostgresType::Char)
}

/// The text column `x` as `"char"`, as `charin` reads it: a backslash and three octal digits as that byte, else its first byte; written as `charout` writes it, where past ASCII the first byte leads the first character's UTF-8 encoding.
pub(crate) fn read_char(x: &str) -> Emitted {
    typed(
        format!(
            "list_transform([{x}], lambda char_text: CASE \
             WHEN regexp_full_match(char_text, '\\\\[0-7]{{3}}') THEN list_transform([(CAST(char_text[2] AS INTEGER) * 64 \
             + CAST(char_text[3] AS INTEGER) * 8 + CAST(char_text[4] AS INTEGER)) % 256], lambda char_byte: CASE WHEN char_byte = 0 THEN '' \
             WHEN char_byte < 128 THEN chr(char_byte) ELSE '\\' || printf('%03o', char_byte) END)[1] \
             WHEN unicode(char_text) < 128 THEN left(char_text, 1) \
             ELSE '\\' || printf('%03o', CASE WHEN unicode(char_text) < 2048 THEN 192 + (unicode(char_text) >> 6) \
             WHEN unicode(char_text) < 65536 THEN 224 + (unicode(char_text) >> 12) ELSE 240 + (unicode(char_text) >> 18) END) END)[1]"
        ),
        PostgresType::Char,
    )
}

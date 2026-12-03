//! `to_number` of text by a literal template, read as PostgreSQL's `NUM_processor` reads it for the patterns `9`, `0`, `.`, `D`, `S`, `,`, `G` and `FM`: each digit place skips one blank, reads a sign before any digit is read, then a digit, or the decimal point once where the template has one, then, under `S`, a sign right after what it read; a digit past the template's scale is dropped; a comma place takes a comma only, and none under `FM`; any other template character takes one character of the text. PostgreSQL steps a byte at a time, so column text is read with each non-ASCII character followed by fillers to its byte length. The digits read are cast to a decimal of the template's places, raising where they need more integer places; PostgreSQL keeps each value's own scale, which DuckDB writes padded to the template's. A literal text folds at convert time; any other pattern is refused by name.

use sqlbabel_diagnostics::failures::constants::TEXT_NOT_A_NUMBER;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::support::tree::refused_function;
use crate::postgres::conversion::constants::{MAX_DECIMAL_PRECISION, NUMERIC_OVERFLOW_ERROR};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};
use crate::postgres::text_formats::constants::NUMBER_PATTERNS;

/// One node of a number template that reads the text.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Node {
    /// `9` or `0`, which may read a sign before the first digit.
    Digit,
    /// `.` or `D`, which reads a digit or the decimal point but never a leading sign.
    Point,
    /// Any other character, which takes one character of the text.
    Char,
    /// `,` or `G` outside FM mode, which takes a comma only.
    Comma,
}

/// A number template: its reading nodes, the digit places before and after its decimal point, whether it has one, and whether `S` reads a sign right after the number.
struct Template {
    nodes: Vec<Node>,
    pre: usize,
    post: usize,
    decimal: bool,
    sign: bool,
}

/// `to_number` of `value`, a text, by the literal `template`.
pub(crate) fn to_number(value: &Emitted, template: &str) -> Result<Emitted, Refusal> {
    if template.is_empty() {
        return Ok(typed(
            "CAST(NULL AS DECIMAL(1, 0))".to_owned(),
            numeric(1, 0),
        ));
    }
    let parsed = parse(template)?;
    let result = numeric(parsed.pre + parsed.post, parsed.post);
    let name = result.duckdb_name();
    if value.data_type == PostgresType::Null {
        return Ok(typed(format!("CAST(NULL AS {name})"), result));
    }
    if let Some(Literal::Text(text)) = &value.literal {
        let (sign, digits) = read(&parsed, text.as_bytes());
        let sql = match written(&parsed, sign, &digits) {
            Ok(number) => format!("CAST({number} AS {name})"),
            Err(message) => format!("CAST(error({}) AS {name})", quoted_text(message)),
        };
        return Ok(typed(sql, result));
    }
    Ok(typed(column_number(&parsed, &value.sql, &name), result))
}

/// The type of `to_number`'s values: within the template's places, each value keeping the digits read after its point, as PostgreSQL's `numeric_in` keeps them.
fn numeric(precision: usize, scale: usize) -> PostgresType {
    PostgresType::Numeric {
        precision: u8::try_from(precision).unwrap_or(MAX_DECIMAL_PRECISION),
        scale: u8::try_from(scale).unwrap_or(MAX_DECIMAL_PRECISION),
        declared: false,
        uniform: false,
    }
}

/// The refusal of a number template no rule converts, naming why.
fn unsupported(reason: String) -> Refusal {
    refused_function("to_number", reason)
}

/// The template's nodes as PostgreSQL's format parser makes them, the first pattern of its number keyword table at each place, each quoted character a character node; a backslash, a pattern outside the subset, a template PostgreSQL rejects, one with no digit place and one with more than a DuckDB decimal holds are refused.
fn parse(template: &str) -> Result<Template, Refusal> {
    if template.contains('\\') {
        return Err(unsupported(
            "no rule converts the to_number template pattern `\\`".to_owned(),
        ));
    }
    let mut read: Vec<Node> = Vec::new();
    let (mut pre, mut post, mut decimal, mut sign, mut fill) = (0, 0, false, false, false);
    let mut rest = template;
    while let Some(first) = rest.chars().next() {
        if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted.find('"').unwrap_or(quoted.len());
            read.extend(quoted[..end].chars().map(|_| Node::Char));
            rest = quoted.get(end + 1..).unwrap_or_default();
            continue;
        }
        let Some(pattern) = NUMBER_PATTERNS
            .iter()
            .copied()
            .find(|pattern| rest.starts_with(pattern))
        else {
            read.push(Node::Char);
            rest = &rest[first.len_utf8()..];
            continue;
        };
        rest = &rest[pattern.len()..];
        match pattern.to_ascii_uppercase().as_str() {
            "9" | "0" => {
                read.push(Node::Digit);
                match decimal {
                    true => post += 1,
                    false => pre += 1,
                }
            }
            "." | "D" if decimal => {
                return Err(unsupported(
                    "PostgreSQL rejects a to_number template with two decimal points".to_owned(),
                ));
            }
            "." | "D" => {
                read.push(Node::Point);
                decimal = true;
            }
            "S" if sign => {
                return Err(unsupported(
                    "PostgreSQL rejects a to_number template with two `S` patterns".to_owned(),
                ));
            }
            "S" => sign = true,
            "," | "G" => read.push(Node::Comma),
            "FM" => fill = true,
            _ => {
                return Err(unsupported(format!(
                    "no rule converts the to_number template pattern `{pattern}`"
                )));
            }
        }
    }
    if pre + post == 0 || pre + post > usize::from(MAX_DECIMAL_PRECISION) {
        return Err(unsupported(format!(
            "no rule converts a to_number template of {} digit places, which DuckDB's decimal holds from 1 to {MAX_DECIMAL_PRECISION}",
            pre + post
        )));
    }
    Ok(Template {
        nodes: read
            .into_iter()
            .filter(|node| !(fill && *node == Node::Comma))
            .collect(),
        pre,
        post,
        decimal,
        sign,
    })
}

/// The bytes of the character PostgreSQL's `pg_mblen` reads at a UTF-8 byte: a continuation byte read as one.
fn character_length(byte: u8) -> usize {
    match byte {
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => 1,
    }
}

/// The sign and the digits PostgreSQL reads from `text` by `template`, a byte at a time.
fn read(template: &Template, text: &[u8]) -> (Option<u8>, String) {
    let end = text.len();
    let (mut at, mut sign, mut digits) = (0, None, String::new());
    let (mut count, mut after, mut point) = (0, 0, false);
    for node in &template.nodes {
        if at >= end {
            break;
        }
        match node {
            Node::Char => at = (at + character_length(text[at])).min(end),
            Node::Comma => at += usize::from(text[at] == b','),
            Node::Digit | Node::Point => {
                at += usize::from(text[at] == b' ');
                if at < end
                    && sign.is_none()
                    && *node == Node::Digit
                    && count == 0
                    && matches!(text[at], b'-' | b'+')
                {
                    sign = Some(text[at]);
                    at += 1;
                }
                if at >= end {
                    continue;
                }
                let byte = text[at];
                let taken = byte.is_ascii_digit() && !(point && after == template.post);
                let decimal = template.decimal && !point && byte == b'.';
                if taken || decimal {
                    digits.push(char::from(byte));
                    count += usize::from(taken);
                    after += usize::from(taken && point);
                    point |= decimal;
                    let next = text.get(at + 1).copied();
                    if template.sign
                        && sign.is_none()
                        && count > 0
                        && let Some(next @ (b'-' | b'+')) = next
                    {
                        sign = Some(next);
                        at += 1;
                    }
                }
                at += 1;
            }
        }
    }
    (sign, digits)
}

/// The number PostgreSQL makes of the sign and digits read, written with the digits read after its point, or the error it raises: text with no digit is no number, more integer digits than places an overflow.
fn written(template: &Template, sign: Option<u8>, digits: &str) -> Result<String, &'static str> {
    let digits = digits.strip_suffix('.').unwrap_or(digits);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && fraction.is_empty() {
        return Err(TEXT_NOT_A_NUMBER);
    }
    let whole = whole.trim_start_matches('0');
    if whole.len() > template.pre {
        return Err(NUMERIC_OVERFLOW_ERROR);
    }
    let zero = whole.is_empty() && fraction.bytes().all(|byte| byte == b'0');
    let minus = ["", "-"][usize::from(sign == Some(b'-') && !zero)];
    let whole = [whole, "0"][usize::from(whole.is_empty())];
    Ok(match fraction.is_empty() {
        true => format!("{minus}{whole}"),
        false => format!("{minus}{whole}.{fraction}"),
    })
}

/// The reading of the column text `text`: its non-ASCII characters followed by fillers to their byte length, then one `list_reduce` over the template's nodes carrying the place read next, the sign, the digits, how many digits and how many after the point, and whether the point is read; the digits cast at the template's scale, raising where they need more integer places.
fn column_number(template: &Template, text: &str, name: &str) -> String {
    let bytes = format!(
        "regexp_replace(regexp_replace(regexp_replace({text}, '([\\x{{10000}}-\\x{{10FFFF}}])', '\\1___', 'g'), \
         '([\\x{{800}}-\\x{{FFFF}}])', '\\1__', 'g'), '([\\x{{80}}-\\x{{7FF}}])', '\\1_', 'g')"
    );
    let nodes = template
        .nodes
        .iter()
        .map(|node| match node {
            Node::Digit => "0",
            Node::Point => "1",
            Node::Char => "2",
            Node::Comma => "3",
        })
        .collect::<Vec<_>>()
        .join(", ");
    let post = template.post;
    let point = match template.decimal {
        true => "number_sign['c'] = '.' AND NOT number_state['d']",
        false => "false",
    };
    let trailing = match template.sign {
        true => {
            "number_look['s'] = '' AND number_state['r'] + CAST(number_look['t'] AS INTEGER) > 0 AND (number_look['t'] OR number_look['o']) AND number_look['next'] IN ('-', '+')"
        }
        false => "false",
    };
    let step = format!(
        "list_transform([regexp_extract(substr(number_text, number_state['p'], 4), '(?s)^( ?)(.?)(.?)(.?)', ['b', 'x', 'y', 'z'])], lambda number_peek: \
         list_transform([CASE WHEN number_node = 0 AND number_state['s'] = '' AND number_state['r'] = 0 AND number_peek['x'] IN ('-', '+') \
         THEN {{'s': number_peek['x'], 'c': number_peek['y'], 'next': number_peek['z'], 'w': length(number_peek['b']) + 1}} \
         ELSE {{'s': number_state['s'], 'c': number_peek['x'], 'next': number_peek['y'], 'w': length(number_peek['b'])}} END], lambda number_sign: \
         list_transform([{{'s': number_sign['s'], 'c': number_sign['c'], 'next': number_sign['next'], 'w': number_sign['w'], \
         't': number_sign['c'] BETWEEN '0' AND '9' AND NOT (number_state['d'] AND number_state['q'] = {post}), \
         'o': {point}}}], lambda number_look: \
         CASE number_node WHEN 2 THEN {{'p': number_state['p'] + strlen(substr(number_text, number_state['p'], 1)), 's': number_state['s'], \
         'n': number_state['n'], 'r': number_state['r'], 'q': number_state['q'], 'd': number_state['d']}} \
         WHEN 3 THEN {{'p': number_state['p'] + CAST(substr(number_text, number_state['p'], 1) = ',' AS INTEGER), 's': number_state['s'], \
         'n': number_state['n'], 'r': number_state['r'], 'q': number_state['q'], 'd': number_state['d']}} \
         ELSE {{'p': number_state['p'] + number_look['w'] + 1 + CAST({trailing} AS INTEGER), \
         's': CASE WHEN {trailing} THEN number_look['next'] ELSE number_look['s'] END, \
         'n': number_state['n'] || CASE WHEN number_look['t'] OR number_look['o'] THEN number_look['c'] ELSE '' END, \
         'r': number_state['r'] + CAST(number_look['t'] AS INTEGER), \
         'q': number_state['q'] + CAST(number_look['t'] AND number_state['d'] AS INTEGER), \
         'd': number_state['d'] OR number_look['o']}} END)[1])[1])[1]"
    );
    format!(
        "(CASE WHEN {text} IS NOT NULL THEN list_transform([{bytes}], lambda number_text: \
         list_transform([list_reduce([{nodes}], lambda number_state, number_node: {step}, \
         {{'p': CAST(1 AS BIGINT), 's': '', 'n': '', 'r': CAST(0 AS BIGINT), 'q': CAST(0 AS BIGINT), 'd': false}})], lambda number_read: \
         CASE WHEN length(ltrim(split_part(number_read['n'], '.', 1), '0')) > {pre} \
         THEN CAST(error('{NUMERIC_OVERFLOW_ERROR}') AS {name}) \
         ELSE CAST(number_read['s'] || regexp_replace(number_read['n'], '\\.$', '') AS {name}) END)[1])[1] END)",
        pre = template.pre,
    )
}

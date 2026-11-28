//! PostgreSQL: the spelling keys of a statement's tokens, read with its own scanner, telling apart forms the shared tree reads as one.

use std::collections::BTreeSet;

use sqlbabel_parse::postgres::scan::main::scan::scan;
use sqlbabel_parse::postgres::scan::models::{Token, TokenKind};

use crate::statements::constants::SPELLING;

/// The operators PostgreSQL names itself, as written, and their spelling keys.
const OPERATORS: &[(&str, &str)] = &[
    ("&", "op_amp"),
    ("|", "op_bar"),
    ("#", "op_hash"),
    ("~", "op_tilde"),
    ("~*", "op_tilde_star"),
    ("!~", "op_bang_tilde"),
    ("!~*", "op_bang_tilde_star"),
    ("^@", "op_caret_at"),
    ("<<", "op_lt_lt"),
    (">>", "op_gt_gt"),
    ("^", "op_caret"),
    ("@", "op_at"),
    ("|/", "op_bar_slash"),
    ("||/", "op_bar_bar_slash"),
    ("||", "op_bar_bar"),
];

/// Words a type name starts with, as the scanner folds them; a string after one is a typed literal.
const TYPE_WORDS: &[&str] = &[
    "bigint",
    "bit",
    "bool",
    "boolean",
    "bytea",
    "char",
    "character",
    "date",
    "dec",
    "decimal",
    "double",
    "float",
    "float4",
    "float8",
    "inet",
    "int",
    "int2",
    "int4",
    "int8",
    "integer",
    "interval",
    "json",
    "jsonb",
    "money",
    "numeric",
    "real",
    "smallint",
    "text",
    "time",
    "timestamp",
    "timestamptz",
    "uuid",
    "varbit",
    "varchar",
    "zone",
];

/// The calls PostgreSQL writes with keywords between their arguments, and those keywords.
const KEYWORD_CALLS: &[(&str, &[(&str, &str)])] = &[
    ("overlay", &[("placing", "overlay_placing")]),
    ("position", &[("in", "position_in")]),
    ("trim", &[("from", "trim_from")]),
    (
        "substring",
        &[
            ("from", "substring_from"),
            ("for", "substring_for"),
            ("similar", "substring_similar"),
        ],
    ),
];

/// The prefix of a Unicode-escaped string or identifier, `U&`, read in any case.
const UNICODE_PREFIX: &str = "u&";

/// The `<>` spelling of not-equals, beside `!=`.
const ANGLE_NOT_EQUALS: &str = "<>";

/// The words besides type words a type name before a typed string may hold, as `double precision` or `time with time zone`.
const TYPE_PHRASE_WORDS: &[&str] = &["precision", "with"];

/// The spelling keys of PostgreSQL `sql`: how its literals, numbers, comments, operators, keywords and cast targets are written.
pub(crate) fn postgres_token_spellings(sql: &str) -> BTreeSet<String> {
    let tokens: Vec<Token> = scan(sql)
        .into_iter()
        .filter(|token| !matches!(token.kind, TokenKind::Fault(_)))
        .collect();
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    let mut previous_end = 0;
    for (position, token) in tokens.iter().enumerate() {
        let gap = sql.get(previous_end..token.start).unwrap_or_default();
        keys.extend(comments(gap));
        previous_end = token.end;
        let text = sql.get(token.start..token.end).unwrap_or_default();
        let next = tokens.get(position + 1);
        let before = position.checked_sub(1).and_then(|index| tokens.get(index));
        if let Some(key) = token_key(token, text) {
            keys.insert(key);
        }
        if let Some(key) = keyword_key(&tokens, position) {
            keys.insert(key);
        }
        if is_string(token) {
            if continued(text) {
                keys.insert("string_continuation");
            }
            if before
                .is_some_and(|before| word(before).is_some_and(|word| TYPE_WORDS.contains(&word)))
            {
                keys.insert("type_string");
            }
            if next.is_some_and(|next| next.kind == TokenKind::Typecast) {
                keys.insert("string_cast");
            }
            let opened_by = |offset: usize| {
                position
                    .checked_sub(offset)
                    .and_then(|index| tokens.get(index))
            };
            if opened_by(1).is_some_and(|open| open.kind == TokenKind::Char('('))
                && let Some(call) = opened_by(2).and_then(word)
            {
                match call {
                    "cast" => {
                        keys.insert("cast_string");
                    }
                    name if TYPE_WORDS.contains(&name)
                        && next.is_some_and(|next| next.kind == TokenKind::Char(')')) =>
                    {
                        keys.insert("function_style_string");
                    }
                    _ => {}
                }
            }
        }
    }
    keys.extend(comments(sql.get(previous_end..).unwrap_or_default()));
    keys.extend(call_keywords(&tokens));
    for start in type_starts(&tokens) {
        if let Some(key) = type_key(&tokens, start) {
            keys.insert(key);
        }
    }
    keys.into_iter()
        .map(|key| format!("{SPELLING}{key}"))
        .collect()
}

/// The keys of the comments between two tokens: the scanner skips them, so their text is read from the gap.
fn comments(gap: &str) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    if gap.contains("/*") {
        keys.push("block_comment");
    }
    if gap.contains("--") {
        keys.push("line_comment");
    }
    keys
}

/// The key of a literal, number, identifier or operator token as written.
fn token_key(token: &Token, text: &str) -> Option<&'static str> {
    let unicode = text.len() > UNICODE_PREFIX.len()
        && text[..UNICODE_PREFIX.len()].eq_ignore_ascii_case(UNICODE_PREFIX);
    Some(match token.kind {
        TokenKind::String if unicode => "unicode_string",
        TokenKind::String => "quoted_string",
        TokenKind::EscapeString => "escape_string",
        TokenKind::DollarString => "dollar_string",
        TokenKind::BitString => "bit_string",
        TokenKind::HexString => "hex_string",
        TokenKind::QuotedIdent if unicode => "unicode_identifier",
        TokenKind::QuotedIdent => "quoted_identifier",
        TokenKind::Ident => "identifier",
        TokenKind::Integer | TokenKind::Numeric => number_key(text),
        TokenKind::NotEquals if text == ANGLE_NOT_EQUALS => "neq_angle",
        TokenKind::NotEquals => "neq_bang",
        TokenKind::Op | TokenKind::Char(_) => OPERATORS
            .iter()
            .find(|(spelled, _)| *spelled == text)
            .map(|(_, key)| *key)?,
        _ => return None,
    })
}

/// The key of a number as written: a radix prefix, digit separators, a point or an exponent.
fn number_key(text: &str) -> &'static str {
    let lower = text.to_ascii_lowercase();
    match lower.get(..2) {
        Some("0x") => return "hex_integer",
        Some("0o") => return "octal_integer",
        Some("0b") => return "binary_integer",
        _ => {}
    }
    match (
        lower.contains('_'),
        lower.contains('.'),
        lower.contains('e'),
    ) {
        (true, _, _) => "digit_separators",
        (false, true, _) if lower.starts_with('.') => "decimal_leading_point",
        (false, true, _) => "decimal",
        (false, false, true) => "exponent",
        (false, false, false) => "integer",
    }
}

/// The key of a keyword phrase starting at `position`, such as `IS NOT NULL` or `BETWEEN SYMMETRIC`.
fn keyword_key(tokens: &[Token], position: usize) -> Option<&'static str> {
    let at = |offset: usize| tokens.get(position + offset).and_then(word);
    let before = position
        .checked_sub(1)
        .and_then(|index| tokens.get(index))
        .and_then(word);
    Some(match at(0)? {
        "isnull" => "isnull",
        "notnull" => "notnull",
        "cast"
            if tokens
                .get(position + 1)
                .is_some_and(|next| next.kind == TokenKind::Char('(')) =>
        {
            "cast_keyword"
        }
        "is" => match (at(1)?, at(2)) {
            ("null", _) => "is_null",
            ("true", _) => "is_true",
            ("false", _) => "is_false",
            ("unknown", _) => "is_unknown",
            ("not", Some("null")) => "is_not_null",
            ("not", Some("true")) => "is_not_true",
            ("not", Some("false")) => "is_not_false",
            ("not", Some("unknown")) => "is_not_unknown",
            _ => return None,
        },
        "between" => match (before, at(1)) {
            (Some("not"), Some("symmetric")) => "not_between_symmetric",
            (Some("not"), _) => "not_between",
            (_, Some("symmetric")) => "between_symmetric",
            _ => "between",
        },
        "in" if tokens
            .get(position + 1)
            .is_some_and(|next| next.kind == TokenKind::Char('(')) =>
        {
            match before {
                Some("not") => "not_in",
                _ => "in",
            }
        }
        "like" | "ilike" => match (at(0)?, before) {
            ("like", Some("not")) => "not_like",
            ("like", _) => "like",
            (_, Some("not")) => "not_ilike",
            _ => "ilike",
        },
        "similar" if at(1) == Some("to") => match before {
            Some("not") => "not_similar_to",
            _ => "similar_to",
        },
        "some" => "some",
        "trim"
            if tokens
                .get(position + 1)
                .is_some_and(|next| next.kind == TokenKind::Char('(')) =>
        {
            "trim_call"
        }
        _ => return None,
    })
}

/// The keys of keywords written between a call's arguments, such as the `PLACING` of `overlay`, tracking the word opening each parenthesis.
fn call_keywords(tokens: &[Token]) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    let mut openers: Vec<Option<&str>> = Vec::new();
    for (position, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::Char('(') => openers.push(
                position
                    .checked_sub(1)
                    .and_then(|index| tokens.get(index))
                    .and_then(word),
            ),
            TokenKind::Char(')') => {
                openers.pop();
            }
            _ => {
                let call = openers.last().copied().flatten();
                let spelled = KEYWORD_CALLS
                    .iter()
                    .find(|(name, _)| Some(*name) == call)
                    .and_then(|(_, words)| {
                        words
                            .iter()
                            .find(|(spelled, _)| Some(*spelled) == word(token))
                    });
                if let Some((_, key)) = spelled {
                    keys.push(key);
                }
            }
        }
    }
    keys
}

/// The folded word of a keyword or unquoted identifier token.
fn word(token: &Token) -> Option<&str> {
    match token.kind {
        TokenKind::Ident | TokenKind::Keyword(_) => Some(token.value.as_str()),
        _ => None,
    }
}

/// Whether a string token's text is quoted parts joined across a line break, as `'a'` then `'b'` on the next line.
fn continued(text: &str) -> bool {
    text.match_indices('\'').any(|(index, _)| {
        let rest = &text[index + 1..];
        let blank = rest.len() - rest.trim_start().len();
        rest[..blank].contains('\n') && rest[blank..].starts_with('\'')
    })
}

/// Whether the token is a string literal of any quoting.
fn is_string(token: &Token) -> bool {
    matches!(
        token.kind,
        TokenKind::String | TokenKind::EscapeString | TokenKind::DollarString
    )
}

/// Where cast target types start: after `::`, after the `AS` of `CAST ( ... AS`, and at the first of the type words before a typed string.
fn type_starts(tokens: &[Token]) -> Vec<usize> {
    let mut starts: Vec<usize> = Vec::new();
    let mut casts: Vec<usize> = Vec::new();
    let mut depth: usize = 0;
    for (position, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::Typecast => starts.push(position + 1),
            TokenKind::Char('(') => {
                depth += 1;
                if position
                    .checked_sub(1)
                    .and_then(|index| tokens.get(index))
                    .and_then(word)
                    == Some("cast")
                {
                    casts.push(depth);
                }
            }
            TokenKind::Char(')') => {
                if casts.last() == Some(&depth) {
                    casts.pop();
                }
                depth = depth.saturating_sub(1);
            }
            _ if word(token) == Some("as") && casts.last() == Some(&depth) => {
                starts.push(position + 1);
            }
            _ => {}
        }
    }
    let typed_strings = tokens
        .windows(2)
        .enumerate()
        .filter_map(|(position, pair)| {
            (word(&pair[0]).is_some_and(|word| TYPE_WORDS.contains(&word)) && is_string(&pair[1]))
                .then_some(position)
        });
    for end in typed_strings {
        let mut start = end;
        while start > 0
            && tokens
                .get(start - 1)
                .and_then(word)
                .is_some_and(|word| TYPE_WORDS.contains(&word) || TYPE_PHRASE_WORDS.contains(&word))
        {
            start -= 1;
        }
        starts.push(start);
    }
    starts
}

/// The key of the type named at `start`, by the PostgreSQL type it is, not how classify folds it.
fn type_key(tokens: &[Token], start: usize) -> Option<&'static str> {
    let at = |offset: usize| tokens.get(start + offset).and_then(word);
    let opens = tokens
        .get(start + 1)
        .is_some_and(|next| next.kind == TokenKind::Char('('));
    Some(match at(0)? {
        "boolean" | "bool" => "type_boolean",
        "smallint" | "int2" => "type_smallint",
        "integer" | "int" | "int4" => "type_integer",
        "bigint" | "int8" => "type_bigint",
        "real" | "float4" => "type_real",
        "float" if opens => "type_float_precision",
        "double" | "float8" | "float" => "type_double_precision",
        "numeric" | "decimal" | "dec" => "type_numeric",
        "text" => "type_text",
        "varchar" => "type_character_varying",
        "character" | "char" => match at(1) {
            Some("varying") => "type_character_varying",
            _ => "type_character",
        },
        "bit" => match at(1) {
            Some("varying") => "type_bit_varying",
            _ => "type_bit",
        },
        "varbit" => "type_bit_varying",
        "uuid" => "type_uuid",
        "date" => "type_date",
        "bytea" => "type_bytea",
        "name" => "type_name",
        _ => return None,
    })
}

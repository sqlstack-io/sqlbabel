//! Parsing type patterns such as `NUMBER(p,s)`, `ARRAY<INT>`, `MAP<STRING, INT>` and `STRUCT<a: INT>`, whose field names may be lower-case, also in a struct inside another type such as `ARRAY<STRUCT<a: INT>>`, and `DATETIME64(p,'ASIA/KOLKATA')`, whose quoted argument, such as a time zone, matches only the same quoted text.

use std::collections::BTreeMap;

use crate::policy::models::{PatternArgument, TypePattern};

pub(crate) fn parse_type_pattern(text: &str) -> Result<TypePattern, String> {
    let text = text.trim();
    let (base, rest) = match text.split_once('(') {
        Some((base, rest)) => (base.trim(), Some(rest)),
        None => (text, None),
    };
    let fields = base.contains("STRUCT<");
    let word = |word: &str| {
        !word.is_empty()
            && word.chars().all(|character| {
                character.is_ascii_uppercase()
                    || character.is_ascii_digit()
                    || matches!(character, '_' | '<' | '>' | ',')
                    || (fields && (character.is_ascii_lowercase() || character == ':'))
            })
    };
    if !base.split(' ').all(word) {
        return Err(format!(
            "type pattern `{text}` needs an upper-case type name, its words split by single spaces"
        ));
    }
    let arguments = match rest {
        None => Vec::new(),
        Some(rest) => {
            let inner = rest
                .strip_suffix(')')
                .ok_or_else(|| format!("type pattern `{text}` has an unclosed parenthesis"))?;
            inner
                .split(',')
                .map(|argument| parse_argument(argument.trim(), text))
                .collect::<Result<Vec<_>, String>>()?
        }
    };
    Ok(TypePattern {
        base: base.to_owned(),
        arguments,
    })
}

fn parse_argument(argument: &str, text: &str) -> Result<PatternArgument, String> {
    if let Ok(number) = argument.parse::<i64>() {
        return Ok(PatternArgument::Literal(number));
    }
    if !argument.is_empty()
        && argument
            .chars()
            .all(|character| character.is_ascii_lowercase() || character == '_')
    {
        return Ok(PatternArgument::Variable(argument.to_owned()));
    }
    if !argument.is_empty()
        && argument
            .chars()
            .all(|character| character.is_ascii_uppercase())
    {
        return Ok(PatternArgument::Keyword(argument.to_owned()));
    }
    if let Some(quoted) = argument
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        && !quoted.is_empty()
        && quoted.chars().all(|character| {
            character.is_ascii_uppercase()
                || character.is_ascii_digit()
                || matches!(character, '/' | '_' | '+' | '-')
        })
    {
        return Ok(PatternArgument::Keyword(argument.to_owned()));
    }
    Err(format!(
        "type pattern `{text}` has an invalid parameter `{argument}`"
    ))
}

/// The parameters a `free` key names: one, such as `s`, or the two of a difference, such as `p - s`.
pub(crate) fn free_names(key: &str) -> Vec<&str> {
    key.split(" - ").map(str::trim).collect()
}

/// The value of a `free` key under `bindings`, `None` when it names an unbound parameter or more than a difference.
pub(crate) fn free_value(key: &str, bindings: &BTreeMap<String, i64>) -> Option<i64> {
    match free_names(key).as_slice() {
        [name] => bindings.get(*name).copied(),
        [left, right] => bindings.get(*left)?.checked_sub(*bindings.get(*right)?),
        _ => None,
    }
}

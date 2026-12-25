//! DuckDB's pattern matching written as BigQuery matches alike: LIKE, ILIKE, GLOB, SIMILAR TO and the regular-expression functions, all RE2 on both engines.

use std::iter::Peekable;
use std::num::IntErrorKind;
use std::str::Chars;

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::lists::unless_null;
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::structs::built;
use crate::duckdb::conversion::_helpers::expressions::text::{arity, case_mapped, text};
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, refused_function, understood,
};
use crate::duckdb::conversion::constants::{
    ILIKE_KIND, PATTERN_QUOTE_DIVERGENCE, RE2_REPEAT_LIMIT, TEXT_RULE,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// The highest group number DuckDB's regexp_extract takes.
const DUCKDB_MAX_GROUP: u8 = 9;
/// Why a full match raises on a pattern that quotes or escapes past its end, which no wrapping keeps whole.
const UNWRAPPED_PATTERN_ERROR: &str = "DuckDB matches this whole pattern, which quotes or escapes past its end, so the converted SQL cannot anchor it";
/// The most capture groups a pattern may hold for its first match to be rewritten: the rewrite adds two, and RE2 rewrites name groups by one digit.
const FIRST_MATCH_GROUPS: usize = 7;

/// The pattern-matching function `name` of converted arguments; `None` when `name` is none of these.
pub(crate) fn pattern_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let converted = match name {
        "regexp_matches" => matched(name, args, false, site),
        "regexp_full_match" => matched(name, args, true, site),
        "regexp_replace" => replaced(name, args, site),
        "regexp_extract" => extracted(name, args, site),
        "like_escape" | "not_like_escape" | "ilike_escape" | "not_ilike_escape" => {
            let [x, pattern, escape] = args else {
                return Some(Err(arity(name, args.len())));
            };
            let negated = name.starts_with("not_");
            let insensitive = name.contains("ilike");
            liked(
                name,
                (x.clone(), pattern.clone(), Some(escape.clone())),
                (insensitive, negated),
                site,
            )
        }
        _ => return None,
    };
    Some(converted)
}

/// A `like` or `i_like` node: `x [NOT] LIKE pattern [ESCAPE e]`.
pub(crate) fn like_node(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, kind, &["left", "right", "escape", "negated"])?;
    let x = expression(field(node, "left"), site)?;
    let pattern = expression(field(node, "right"), site)?;
    let escape = match field(node, "escape") {
        Value::Null => None,
        escape => Some(expression(escape, site)?),
    };
    liked(
        kind,
        (x, pattern, escape),
        (kind == ILIKE_KIND, flag(node, "negated")),
        site,
    )
}

/// A `similar_to` node: a full match of DuckDB's RE2 pattern, as `regexp_full_match`.
pub(crate) fn similar_node(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "similar_to", &["this", "pattern", "not"])?;
    let args = [
        expression(field(node, "this"), site)?,
        expression(field(node, "pattern"), site)?,
    ];
    let matched = matched("similar_to", &args, true, site)?;
    Ok(negated_when(matched, flag(node, "not")))
}

/// A `glob` node: DuckDB matches `*` and `?` byte by byte, so BigQuery matches the text's bytes.
pub(crate) fn glob_node(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "glob", &["left", "right"])?;
    let _rule = site.log.rule(TEXT_RULE);
    let x = text("glob", &expression(field(node, "left"), site)?, site)?;
    let pattern = text("glob", &expression(field(node, "right"), site)?, site)?;
    if is_null(&x) || is_null(&pattern) {
        return Ok(constant(Constant::Null, DuckdbType::Boolean));
    }
    let Some(Constant::Text(pattern)) = &pattern.constant else {
        return Err(refused_function(
            "glob",
            "no rule converts a GLOB pattern known only when it runs".to_owned(),
        ));
    };
    let regex = glob_regex(pattern).ok_or_else(|| {
        refused_function(
            "glob",
            "no rule converts this GLOB pattern: a class holding a non-ASCII character or a \
             backslash, an unclosed class or a trailing backslash"
                .to_owned(),
        )
    })?;
    Ok(computed(
        format!(
            "REGEXP_CONTAINS(CAST({} AS BYTES), rb'\\A{regex}\\z')",
            x.sql
        ),
        DuckdbType::Boolean,
        true,
    ))
}

/// `~*`: a partial match ignoring case.
pub(crate) fn insensitive_match(
    x: Emitted,
    pattern: Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let options = constant(Constant::Text("i".to_owned()), DuckdbType::Varchar);
    matched("~*", &[x, pattern, options], false, site)
}

/// `[NOT] LIKE` and `[NOT] ILIKE`: DuckDB's pattern has no escape unless one is given, where BigQuery's LIKE escapes with a backslash.
fn liked(
    name: &str,
    (x, pattern, escape): (Emitted, Emitted, Option<Emitted>),
    (insensitive, negated): (bool, bool),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, &x, site)?;
    let pattern = text(name, &pattern, site)?;
    let escape = escape.map(|escape| text(name, &escape, site)).transpose()?;
    if is_null(&x) || is_null(&pattern) || escape.as_ref().is_some_and(is_null) {
        return Ok(constant(Constant::Null, DuckdbType::Boolean));
    }
    let escape = match &escape {
        None => None,
        Some(Emitted {
            constant: Some(Constant::Text(known)),
            ..
        }) if known.chars().count() == 1 => known.chars().next(),
        Some(_) => {
            return Err(refused_function(
                name,
                "no rule converts an ESCAPE other than one known character".to_owned(),
            ));
        }
    };
    let pattern = match (&pattern.constant, escape) {
        (Some(Constant::Text(known)), escape) => {
            let written = like_pattern(known, escape).ok_or_else(|| {
                refused_function(
                    name,
                    "no rule converts a pattern ending in its escape character".to_owned(),
                )
            })?;
            constant(Constant::Text(written), DuckdbType::Varchar)
        }
        (_, None) => computed(
            format!(r"REPLACE({}, '\\', '\\\\')", pattern.sql),
            DuckdbType::Varchar,
            true,
        ),
        (_, Some(_)) => {
            return Err(refused_function(
                name,
                "no rule converts ESCAPE with a pattern known only when it runs".to_owned(),
            ));
        }
    };
    let (x, pattern) = match insensitive {
        true => (
            case_mapped("lower", &[x], false, site)?,
            case_mapped("lower", &[pattern], false, site)?,
        ),
        false => (x, pattern),
    };
    let not = if negated { "NOT " } else { "" };
    Ok(computed(
        format!("{} {not}LIKE {}", x.operand(), pattern.operand()),
        DuckdbType::Boolean,
        false,
    ))
}

/// A DuckDB LIKE pattern with backslash escapes; `None` when it ends in its escape.
pub(crate) fn like_pattern(pattern: &str, escape: Option<char>) -> Option<String> {
    let mut written = String::with_capacity(pattern.len());
    let mut characters = pattern.chars();
    while let Some(character) = characters.next() {
        match character {
            character if Some(character) == escape => {
                let next = characters.next()?;
                if matches!(next, '%' | '_' | '\\') {
                    written.push('\\');
                }
                written.push(next);
            }
            '\\' => written.push_str(r"\\"),
            character => written.push(character),
        }
    }
    Some(written)
}

/// `regexp_matches` (a partial match) and `regexp_full_match`, with options `c` and `i`.
fn matched(name: &str, args: &[Emitted], full: bool, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (x, pattern, options) = match args {
        [x, pattern] => (x, pattern, None),
        [x, pattern, options] => (x, pattern, Some(options)),
        _ => return Err(arity(name, args.len())),
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, x, site)?;
    let pattern = text(name, pattern, site)?;
    let insensitive = options_of(name, options, site, false)?;
    if is_null(&x) || is_null(&pattern) {
        return Ok(constant(Constant::Null, DuckdbType::Boolean));
    }
    let regex = match &pattern.constant {
        Some(Constant::Text(known)) => {
            if full && regex_groups(known).is_none() {
                return Err(unshaped(name));
            }
            let body = match full {
                true => format!(r"\A(?:{known})\z"),
                false => known.clone(),
            };
            regex_literal(&flagged(&body, insensitive))
        }
        _ if full => {
            let flags = match insensitive {
                true => "(?i)",
                false => "",
            };
            site.log.divergence(PATTERN_QUOTE_DIVERGENCE, name);
            return Ok(computed(
                format!(
                    r"CASE WHEN {0} IS NULL OR {1} IS NULL THEN NULL WHEN REGEXP_CONTAINS('', {0} || '|') THEN REGEXP_CONTAINS({1}, CONCAT(r'{flags}\A(?:', {0}, r')\z')) ELSE ERROR({2}) END",
                    pattern.operand(),
                    x.sql,
                    string_literal(UNWRAPPED_PATTERN_ERROR)
                ),
                DuckdbType::Boolean,
                true,
            ));
        }
        _ if insensitive => format!("CONCAT('(?i)', {})", pattern.sql),
        _ => pattern.sql.clone(),
    };
    Ok(computed(
        format!("REGEXP_CONTAINS({}, {regex})", x.sql),
        DuckdbType::Boolean,
        true,
    ))
}

/// `regexp_replace`: every match with option `g`, else the first, which BigQuery reaches by matching from the start.
fn replaced(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (x, pattern, replacement, options) = match args {
        [x, pattern, replacement] => (x, pattern, replacement, None),
        [x, pattern, replacement, options] => (x, pattern, replacement, Some(options)),
        _ => return Err(arity(name, args.len())),
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, x, site)?;
    let pattern = text(name, pattern, site)?;
    let replacement = text(name, replacement, site)?;
    let global = options
        .and_then(|options| known_text(options))
        .is_some_and(|options| options.contains('g'));
    let insensitive = options_of(name, options, site, true)?;
    if [&x, &pattern, &replacement].into_iter().any(is_null) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let (Some(pattern), Some(replacement)) = (known_text(&pattern), known_text(&replacement))
    else {
        return Err(refused_function(
            name,
            "no rule converts regexp_replace of a pattern or replacement known only when it runs"
                .to_owned(),
        ));
    };
    let groups = regex_groups(pattern).ok_or_else(|| unshaped(name))?;
    let shift = if global { 0 } else { 2 };
    if !global && groups > FIRST_MATCH_GROUPS {
        return Err(refused_function(
            name,
            format!(
                "no rule converts a first-match replace of more than {FIRST_MATCH_GROUPS} capture groups"
            ),
        ));
    }
    let rewrite = shifted_rewrite(replacement, groups, shift).ok_or_else(|| {
        refused_function(
            name,
            "no rule converts a replacement naming a missing group or escaping another character"
                .to_owned(),
        )
    })?;
    let (regex, rewrite) = match global {
        true => (flagged(pattern, insensitive), rewrite),
        false => (
            format!(r"\A(?s:(.*?))({})", flagged(pattern, insensitive)),
            format!(r"\1{rewrite}"),
        ),
    };
    Ok(computed(
        format!(
            "REGEXP_REPLACE({}, {}, {})",
            x.sql,
            regex_literal(&regex),
            regex_literal(&rewrite)
        ),
        DuckdbType::Varchar,
        true,
    ))
}

/// `regexp_extract` of the whole match or one group of a known pattern, the other groups made non-capturing as BigQuery's REGEXP_EXTRACT returns its one group, or a STRUCT of the first groups by name; `''` where the match or group is missing, as DuckDB returns.
fn extracted(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (x, pattern, group, options) = match args {
        [x, pattern] => (x, pattern, None, None),
        [x, pattern, group] => (x, pattern, Some(group), None),
        [x, pattern, group, options] => (x, pattern, Some(group), Some(options)),
        _ => return Err(arity(name, args.len())),
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, x, site)?;
    let pattern = text(name, pattern, site)?;
    let insensitive = options_of(name, options, site, false)?;
    if is_null(&x) || is_null(&pattern) || group.is_some_and(is_null) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let Some(pattern) = known_text(&pattern) else {
        return Err(refused_function(
            name,
            "no rule converts regexp_extract of a pattern known only when it runs".to_owned(),
        ));
    };
    let groups = regex_groups(pattern).ok_or_else(|| unshaped(name))?;
    let extract = |keep: usize| -> Result<String, Refusal> {
        let kept = capturing_only(pattern, keep).ok_or_else(|| {
            refused_function(
                name,
                "no rule converts regexp_extract of a group nested in another or after an alternation at the top"
                    .to_owned(),
            )
        })?;
        Ok(format!(
            "IFNULL(REGEXP_EXTRACT({0}, {1}), LEFT({0}, 0))",
            x.sql,
            regex_literal(&flagged(&kept, insensitive))
        ))
    };
    match group.map(|group| &group.constant) {
        Some(Some(Constant::List(names))) => {
            let names = names
                .iter()
                .map(|name| match name {
                    Constant::Text(name) => Some(name.clone()),
                    _ => None,
                })
                .collect::<Option<Vec<String>>>()
                .filter(|names| !names.is_empty() && names.len() <= groups)
                .ok_or_else(|| {
                    refused_function(
                        name,
                        "no rule converts regexp_extract of names other than texts, one for each of the first groups"
                            .to_owned(),
                    )
                })?;
            let fields = names
                .into_iter()
                .enumerate()
                .map(|(index, field)| {
                    Ok((field, computed(extract(index + 1)?, DuckdbType::Varchar, true)))
                })
                .collect::<Result<Vec<_>, Refusal>>()?;
            Ok(unless_null(&[&x], built(name, fields)?, site))
        }
        None => Ok(computed(extract(0)?, DuckdbType::Varchar, true)),
        Some(Some(Constant::Int(group))) if *group > i128::from(DUCKDB_MAX_GROUP) => {
            Err(refused_function(
                name,
                format!("DuckDB raises for a group number past {DUCKDB_MAX_GROUP}"),
            ))
        }
        Some(Some(Constant::Int(group))) if *group > groups as i128 => {
            Ok(computed(format!("LEFT({}, 0)", x.sql), DuckdbType::Varchar, true))
        }
        Some(Some(Constant::Int(group))) if *group >= 0 => Ok(computed(
            extract(*group as usize)?,
            DuckdbType::Varchar,
            true,
        )),
        _ => Err(refused_function(
            name,
            "no rule converts regexp_extract of a group other than a known number from 0 or a list of names"
                .to_owned(),
        )),
    }
}

/// Whether known options ask to ignore case; `global` when `g` is allowed. Options other than `c`, `i` and that `g` are refused.
pub(crate) fn options_of(
    name: &str,
    options: Option<&Emitted>,
    site: Site<'_>,
    global: bool,
) -> Result<bool, Refusal> {
    let Some(options) = options else {
        return Ok(false);
    };
    let options = text(name, options, site)?;
    let Some(known) = known_text(&options) else {
        return Err(refused_function(
            name,
            "no rule converts regular-expression options known only when they run".to_owned(),
        ));
    };
    if !known
        .chars()
        .all(|option| matches!(option, 'c' | 'i') || (global && option == 'g'))
    {
        return Err(refused_function(
            name,
            format!("no rule converts the regular-expression options '{known}'"),
        ));
    }
    let insensitive = known
        .chars()
        .rev()
        .find(|option| matches!(option, 'c' | 'i'));
    Ok(insensitive == Some('i'))
}

/// Whether a known pattern is of the syntax RE2 and the regex crate read alike: no class set operators, which RE2 reads as literals, no nested class or `\<` and `\>`, no count past RE2's limit, balanced unnamed groups, and a pattern the regex crate accepts.
pub(crate) fn re2_subset(pattern: &str) -> bool {
    let rust_only = ["&&", "--", "~~"].iter().any(|set| pattern.contains(set))
        || pattern
            .split(['{', ',', '}'])
            .any(|part| match part.parse::<u32>() {
                Ok(count) => count > RE2_REPEAT_LIMIT,
                Err(error) => matches!(error.kind(), IntErrorKind::PosOverflow),
            });
    if rust_only
        || !unnested(pattern)
        || regex_groups(pattern).is_none()
        || regex::Regex::new(pattern).is_err()
    {
        return false;
    }
    true
}

/// Whether a pattern has no `[` inside a bracket expression other than a `[:name:]` class and no `\<` or `\>`, which the regex crate reads as a nested class and as word boundaries, and RE2 as a `[` and as angle brackets.
fn unnested(pattern: &str) -> bool {
    let mut characters = pattern.chars().peekable();
    let mut in_class = false;
    while let Some(character) = characters.next() {
        match character {
            '\\' if matches!(characters.next(), None | Some('<' | '>')) => return false,
            '[' if !in_class => {
                in_class = true;
                characters.next_if_eq(&'^');
                characters.next_if_eq(&']');
            }
            '[' => {
                if characters.next_if_eq(&':').is_none() {
                    return false;
                }
                characters.next_if_eq(&'^');
                if characters.next_if(char::is_ascii_alphabetic).is_none() {
                    return false;
                }
                while characters.next_if(char::is_ascii_alphabetic).is_some() {}
                if characters.next_if_eq(&':').is_none() || characters.next_if_eq(&']').is_none() {
                    return false;
                }
            }
            ']' if in_class => in_class = false,
            _ => {}
        }
    }
    true
}

/// The capture groups of a known pattern whose parentheses balance outside classes and escapes; `None` for any other, or one naming its groups.
pub(crate) fn regex_groups(pattern: &str) -> Option<usize> {
    let mut groups = 0;
    let mut depth: usize = 0;
    let mut characters = pattern.chars().peekable();
    let mut in_class = false;
    while let Some(character) = characters.next() {
        match character {
            '\\' => {
                characters.next()?;
            }
            '[' if !in_class => {
                in_class = true;
                if characters.peek() == Some(&'^') {
                    characters.next();
                }
                if characters.peek() == Some(&']') {
                    characters.next();
                }
            }
            '[' if in_class && characters.peek() == Some(&':') && !named_class(&mut characters) => {
                return None;
            }
            ']' if in_class => in_class = false,
            '(' if !in_class => {
                depth += 1;
                if characters.peek() == Some(&'?') {
                    characters.next();
                    if matches!(characters.peek(), Some('P' | '<')) {
                        return None;
                    }
                } else {
                    groups += 1;
                }
            }
            ')' if !in_class => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    (depth == 0 && !in_class).then_some(groups)
}

/// Skips a class named inside a bracket expression, such as `[:alpha:]` once its `[` is read, so its `]` does not close the bracket; false where no letters and `:]` follow.
fn named_class(characters: &mut Peekable<Chars<'_>>) -> bool {
    characters.next();
    characters.next_if_eq(&'^');
    let mut letters = 0;
    while characters.next_if(char::is_ascii_alphabetic).is_some() {
        letters += 1;
    }
    letters > 0 && characters.next_if_eq(&':').is_some() && characters.next_if_eq(&']').is_some()
}

/// A known replacement with each `\N` group moved up by `shift`; `None` when it names a group past `groups` or escapes another character.
fn shifted_rewrite(replacement: &str, groups: usize, shift: usize) -> Option<String> {
    let mut written = String::with_capacity(replacement.len());
    let mut characters = replacement.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            written.push(character);
            continue;
        }
        match characters.next()? {
            '\\' => written.push_str(r"\\"),
            digit => {
                let group = digit.to_digit(10)? as usize;
                if group > groups {
                    return None;
                }
                written.push('\\');
                written.push_str(&(group + shift).to_string());
            }
        }
    }
    Some(written)
}

/// The pattern ignoring case when `insensitive`.
pub(crate) fn flagged(pattern: &str, insensitive: bool) -> String {
    match insensitive {
        true => format!("(?i){pattern}"),
        false => pattern.to_owned(),
    }
}

/// A GoogleSQL literal of a regular expression: raw where it holds a backslash and may be, so its backslashes read as written.
pub(crate) fn regex_literal(regex: &str) -> String {
    let raw = regex.contains('\\')
        && !regex.contains(['\'', '\n', '\r'])
        && regex.chars().rev().take_while(|c| *c == '\\').count() % 2 == 0;
    match raw {
        true => format!("r'{regex}'"),
        false => string_literal(regex),
    }
}

/// A DuckDB GLOB pattern as an RE2 byte pattern between `\A` and `\z`; `None` for a form no rule reads.
fn glob_regex(pattern: &str) -> Option<String> {
    let mut regex = String::new();
    let bytes = pattern.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'*' => regex.push_str("(?s:.*)"),
            b'?' => regex.push_str("(?s:.)"),
            b'\\' => {
                index += 1;
                let escaped = *bytes.get(index)?;
                regex.push_str(&literal_byte(escaped));
            }
            b'[' => {
                let mut class = String::from("[");
                index += 1;
                if bytes.get(index) == Some(&b'!') {
                    class.push('^');
                    index += 1;
                }
                let start = index;
                loop {
                    let byte = *bytes.get(index)?;
                    if byte == b']' && index > start {
                        break;
                    }
                    if !byte.is_ascii() || byte == b'\\' {
                        return None;
                    }
                    match byte {
                        b'-' if index > start && bytes.get(index + 1) != Some(&b']') => {
                            class.push('-')
                        }
                        byte => class.push_str(&literal_byte(byte)),
                    }
                    index += 1;
                }
                class.push(']');
                regex.push_str(&class);
            }
            byte => regex.push_str(&literal_byte(byte)),
        }
        index += 1;
    }
    Some(regex)
}

/// One byte matched literally: a letter or digit as it is, any other as `\xHH`.
fn literal_byte(byte: u8) -> String {
    match byte.is_ascii_alphanumeric() {
        true => char::from(byte).to_string(),
        false => format!("\\x{byte:02x}"),
    }
}

fn negated_when(x: Emitted, negated: bool) -> Emitted {
    match negated {
        true => computed(format!("NOT {}", x.operand()), DuckdbType::Boolean, false),
        false => x,
    }
}

fn unshaped(name: &str) -> Refusal {
    refused_function(
        name,
        "no rule converts a pattern whose parentheses or classes do not balance, or that names its groups"
            .to_owned(),
    )
}

fn is_null(x: &Emitted) -> bool {
    matches!(x.constant, Some(Constant::Null))
}

fn known_text(x: &Emitted) -> Option<&str> {
    match &x.constant {
        Some(Constant::Text(value)) => Some(value),
        _ => None,
    }
}

/// A known pattern with every capturing group but the `keep`-th made non-capturing, so BigQuery's REGEXP_EXTRACT_ALL returns that group, or the whole match for 0; `None` where the kept group may take no part in a match, which DuckDB reads as NULL and BigQuery as ''.
pub(crate) fn capturing_only(pattern: &str, keep: usize) -> Option<String> {
    let characters: Vec<char> = pattern.chars().collect();
    let mut written = String::with_capacity(pattern.len() + 8);
    let (mut index, mut group, mut depth, mut in_class) = (0, 0, 0usize, false);
    let mut kept_at: Option<usize> = None;
    let mut alternation = false;
    while index < characters.len() {
        let character = characters[index];
        match character {
            '\\' => {
                written.push(character);
                index += 1;
                if let Some(next) = characters.get(index) {
                    written.push(*next);
                }
            }
            '[' if !in_class => {
                in_class = true;
                written.push(character);
                for opening in ['^', ']'] {
                    if characters.get(index + 1) == Some(&opening) {
                        index += 1;
                        written.push(opening);
                    }
                }
            }
            '[' if in_class && characters.get(index + 1) == Some(&':') => {
                let rest: String = characters[index + 1..].iter().collect();
                let mut named = rest.chars().peekable();
                let length = match named_class(&mut named) {
                    true => 1 + rest.chars().count() - named.count(),
                    false => 1,
                };
                written.extend(&characters[index..index + length]);
                index += length - 1;
            }
            ']' if in_class => {
                in_class = false;
                written.push(character);
            }
            '(' if !in_class => {
                depth += 1;
                if characters.get(index + 1) == Some(&'?') {
                    written.push(character);
                } else {
                    group += 1;
                    match group == keep {
                        true if depth == 1 => {
                            kept_at = Some(written.len());
                            written.push(character);
                        }
                        true => return None,
                        false => written.push_str("(?:"),
                    }
                }
            }
            ')' if !in_class => {
                depth = depth.checked_sub(1)?;
                written.push(character);
                if depth == 0
                    && kept_at.is_some()
                    && group == keep
                    && optional_after(&characters[index + 1..])
                {
                    return None;
                }
            }
            '|' if !in_class && depth == 0 => {
                alternation = true;
                written.push(character);
            }
            character => written.push(character),
        }
        index += 1;
    }
    match (keep, kept_at, alternation) {
        (0, _, _) => Some(written),
        (_, Some(_), false) => Some(written),
        _ => None,
    }
}

/// Whether the text after an atom starts with a quantifier that allows none of it: `?`, `*` or `{0`.
fn optional_after(rest: &[char]) -> bool {
    match rest {
        ['?' | '*', ..] => true,
        ['{', rest @ ..] => {
            let digits: String = rest.iter().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u32>().map_or(true, |least| least == 0)
        }
        _ => false,
    }
}

/// Whether a known pattern may match empty text; true wherever the reading is unsure.
pub(crate) fn matches_empty(pattern: &str) -> bool {
    let characters: Vec<char> = pattern.chars().collect();
    !matches!(
        nonempty_alternatives(&characters, 0),
        Some((true, end)) if end == characters.len()
    )
}

/// Reads alternatives from `start` up to a closing `)` or the end: whether every one needs a character, and where the reading stopped; `None` when unsure.
fn nonempty_alternatives(characters: &[char], start: usize) -> Option<(bool, usize)> {
    let mut index = start;
    let mut every = true;
    let mut current = false;
    while let Some(&character) = characters.get(index) {
        let atom = match character {
            ')' => break,
            '|' => {
                every &= current;
                current = false;
                index += 1;
                continue;
            }
            '^' | '$' => {
                index += 1;
                false
            }
            '\\' => {
                let next = *characters.get(index + 1)?;
                index += 2;
                match next {
                    'b' | 'B' | 'A' | 'z' => false,
                    'Q' | 'E' | 'C' => return None,
                    'p' | 'P' => {
                        if characters.get(index) == Some(&'{') {
                            while characters.get(index)? != &'}' {
                                index += 1;
                            }
                        }
                        index += 1;
                        true
                    }
                    _ => true,
                }
            }
            '[' => {
                index += 1;
                if characters.get(index) == Some(&'^') {
                    index += 1;
                }
                if characters.get(index) == Some(&']') {
                    index += 1;
                }
                loop {
                    match *characters.get(index)? {
                        '\\' => index += 2,
                        '[' if characters.get(index + 1) == Some(&':') => {
                            index += 2;
                            while *characters.get(index)? != ']' {
                                index += 1;
                            }
                            index += 1;
                        }
                        ']' => break,
                        _ => index += 1,
                    }
                }
                index += 1;
                true
            }
            '(' => {
                index += 1;
                if characters.get(index) == Some(&'?') {
                    while !matches!(characters.get(index), Some(':' | ')')) {
                        characters.get(index)?;
                        index += 1;
                    }
                    if characters.get(index) == Some(&')') {
                        index += 1;
                        continue;
                    }
                    index += 1;
                }
                let (inner, after) = nonempty_alternatives(characters, index)?;
                index = after;
                if characters.get(index) != Some(&')') {
                    return None;
                }
                index += 1;
                inner
            }
            '*' | '+' | '?' | '{' => return None,
            _ => {
                index += 1;
                true
            }
        };
        let optional = optional_after(&characters[index..]);
        index = skip_quantifier(characters, index)?;
        current |= atom && !optional;
    }
    Some((every && current, index))
}

/// The position after the quantifier and its lazy `?` at `start`, if any; `None` where a brace does not close.
fn skip_quantifier(characters: &[char], start: usize) -> Option<usize> {
    let mut index = start;
    match characters.get(index) {
        Some('?' | '*' | '+') => index += 1,
        Some('{') => {
            while *characters.get(index)? != '}' {
                index += 1;
            }
            index += 1;
        }
        _ => return Some(index),
    }
    if characters.get(index) == Some(&'?') {
        index += 1;
    }
    Some(index)
}

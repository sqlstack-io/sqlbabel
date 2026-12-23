//! DuckDB text functions over a ClickHouse input.

use std::num::IntErrorKind;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::patterns::regex_groups;
use crate::duckdb::conversion::_helpers::queries::clickhouse::{literal, unsupported};
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// The largest count RE2 accepts in a counted repetition such as `a{1000}`.
const RE2_REPEAT_LIMIT: u32 = 1000;

/// A known text literal, refused when it is not text or holds NUL.
fn known_text(node: &Value, log: &ProvenanceLog) -> Result<String, Refusal> {
    match literal(node, log)?.constant {
        Some(Constant::Text(text)) if !text.contains('\0') => Ok(text),
        _ => Err(unsupported("text argument")),
    }
}

/// `text` as a ClickHouse string literal, whose backslashes escape.
fn quoted_text(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// A known RE2 pattern as ClickHouse must read it: DuckDB's dot stops at a newline where ClickHouse's crosses it, and `i` ignores case; checked by the regex crate without the class set operators RE2 reads as literals or counts past RE2's limit.
fn pattern(node: &Value, options: Option<&str>, log: &ProvenanceLog) -> Result<String, Refusal> {
    let pattern = known_text(node, log)?;
    let rust_only = ["&&", "--", "~~"].iter().any(|set| pattern.contains(set))
        || pattern
            .split(['{', ',', '}'])
            .any(|part| match part.parse::<u32>() {
                Ok(count) => count > RE2_REPEAT_LIMIT,
                Err(error) => matches!(error.kind(), IntErrorKind::PosOverflow),
            });
    if rust_only || regex_groups(&pattern).is_none() || regex::Regex::new(&pattern).is_err() {
        return Err(unsupported("regular expression"));
    }
    let options = options.unwrap_or_default();
    if !options.chars().all(|option| matches!(option, 'c' | 'i')) {
        return Err(unsupported("regular-expression options"));
    }
    let insensitive = options.ends_with('i');
    let flags = if insensitive { "(?i-s)" } else { "(?-s)" };
    Ok(format!("{flags}{pattern}"))
}

/// DuckDB's text calls the writer converts; `None` for any other.
pub(crate) fn text_call(
    name: &str,
    (args, nodes): (&[(String, DuckdbType)], &[Value]),
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let text = DuckdbType::Varchar;
    Ok(Some(match (name, args, nodes) {
        ("regexp_matches" | "regexp_full_match", [(s, ty), _, rest @ ..], [_, p, options @ ..])
            if *ty == text && rest.len() <= 1 =>
        {
            let options = options
                .first()
                .map(|node| known_text(node, log))
                .transpose()?;
            let mut regex = pattern(p, options.as_deref(), log)?;
            if matches!(name, "regexp_full_match") {
                let (flags, body) = regex.split_at(regex.find(')').map_or(0, |i| i + 1));
                regex = format!(r"{flags}\A(?:{body})\z");
            }
            (
                format!("toBool(match({s}, {}))", quoted_text(&regex)),
                DuckdbType::Boolean,
            )
        }
        ("regexp_replace", [(s, ty), _, _, rest @ ..], [_, p, r, options @ ..])
            if *ty == text && rest.len() <= 1 =>
        {
            let (options, global) = match options.first() {
                Some(node) => {
                    let known = known_text(node, log)?;
                    let global = known.contains('g');
                    let kept: String = known.chars().filter(|c| *c != 'g').collect();
                    (Some(kept), global)
                }
                None => (None, false),
            };
            let regex = pattern(p, options.as_deref(), log)?;
            let groups = regex_groups(&regex).ok_or_else(|| unsupported("regular expression"))?;
            let rewrite = known_text(r, log)?;
            if !rewrite_holds(&rewrite, groups) {
                return Err(unsupported("regexp_replace rewrite"));
            }
            let empty = regex_syntax::parse(&regex)
                .map_or(true, |hir| hir.properties().minimum_len() == Some(0));
            if global && empty {
                return Err(unsupported("regexp_replace of an empty match"));
            }
            let func = if global {
                "replaceRegexpAll"
            } else {
                "replaceRegexpOne"
            };
            (
                format!(
                    "{func}({s}, {}, {})",
                    quoted_text(&regex),
                    quoted_text(&rewrite)
                ),
                text,
            )
        }
        ("regexp_extract", [(s, ty), _, rest @ ..], [_, p, more @ ..])
            if *ty == text && rest.get(2).is_none() =>
        {
            let group = match more.first() {
                None => 0,
                Some(node) => match literal(node, log)?.constant {
                    Some(Constant::Int(n)) => u32::try_from(n).map_err(|_| unsupported("group"))?,
                    _ => return Err(unsupported("regexp_extract group")),
                },
            };
            let options = more.get(1).map(|node| known_text(node, log)).transpose()?;
            let regex = pattern(p, options.as_deref(), log)?;
            let groups = regex_groups(&regex).ok_or_else(|| unsupported("regular expression"))?;
            if usize::try_from(group).map_or(true, |group| group > groups) {
                return Err(unsupported("regexp_extract group"));
            }
            (
                format!("regexpExtract({s}, {}, {group})", quoted_text(&regex)),
                text,
            )
        }
        _ => return Ok(None),
    }))
}

/// Whether a known rewrite holds only `\N` for N up to `groups` and `\\`, the escapes RE2 accepts.
fn rewrite_holds(rewrite: &str, groups: usize) -> bool {
    let mut characters = rewrite.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            continue;
        }
        match characters.next() {
            Some('\\') => {}
            Some(digit) if digit.to_digit(10).is_some_and(|n| n as usize <= groups) => {}
            _ => return false,
        }
    }
    true
}

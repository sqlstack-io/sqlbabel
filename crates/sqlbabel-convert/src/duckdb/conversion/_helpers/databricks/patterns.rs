//! Translate the nonempty ASCII pattern subset shared by RE2 and Java.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    column, expression, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::patterns::regex_groups;
use crate::duckdb::conversion::_helpers::support::tree::refused_function;
use crate::duckdb::conversion::constants::TEXT_RULE;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

/// Only repeat single atoms. An empty match would advance differently on the two engines.
fn common(pattern: &str) -> Option<String> {
    let body = pattern.replace("[[:alpha:]", "[a-zA-Z");
    let mut chars = body.strip_prefix('^').unwrap_or(&body).chars().peekable();
    let mut required = false;
    while let Some(c) = chars.next() {
        match c {
            '(' | ')' => continue,
            '[' => {
                let mut previous = None;
                loop {
                    let ch = chars.next()?;
                    if ch == ']' && previous.is_some() {
                        break;
                    }
                    if !ch.is_ascii_alphanumeric()
                        && !matches!(ch, ',' | ' ' | '_' | '-' | '(' | ')' | ']')
                    {
                        return None;
                    }
                    if ch == '-'
                        && let Some(start) = previous
                        && chars.peek() != Some(&']')
                    {
                        let end = chars.next()?;
                        if !end.is_ascii_alphanumeric() || end < start {
                            return None;
                        }
                    }
                    previous = Some(ch);
                }
            }
            '\\' if chars.next() == Some('w') => (),
            _ if c.is_ascii_alphanumeric() || matches!(c, ',' | '-' | '_' | ' ') => (),
            _ => return None,
        }
        if chars.next_if_eq(&'*').is_none() {
            chars.next_if_eq(&'+');
            required = true;
        }
    }
    required.then_some(body)
}

pub(super) fn regex_call(
    name: &str,
    raw: &[Value],
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Boolean, Varchar};
    let _rule = log.rule(TEXT_RULE);
    let invalid = || {
        refused_function(
            name,
            "expected a shared nonempty literal pattern and constant options".to_owned(),
        )
    };
    let [arg, pattern, rest @ ..] = raw else {
        return Err(invalid());
    };
    let (sql, ty) = expression(arg, input, log)?;
    if ty != Varchar {
        return Err(invalid());
    }
    let mut body = common(literal(pattern)?).ok_or_else(invalid)?;
    let groups = regex_groups(&body).ok_or_else(invalid)?;
    let (index, options) = match (name, rest) {
        ("regexp_extract" | "regexp_extract_all", [group, opts @ ..]) => {
            let Some("number") = group["literal"]["literal_type"].as_str() else {
                return Err(invalid());
            };
            let Some([digit @ b'0'..=b'9']) = group["literal"]["value"].as_str().map(str::as_bytes)
            else {
                return Err(invalid());
            };
            (usize::from(digit - b'0'), opts)
        }
        ("regexp_replace", [_, opts @ ..]) => (0, opts),
        _ => (0, rest),
    };
    if index > groups {
        return Err(invalid());
    }
    let flags = match options {
        [] => "",
        [option] => literal(option)?,
        _ => return Err(invalid()),
    };
    match flags {
        "" | "c" => (),
        "g" if matches!(name, "regexp_replace") => (),
        "i" => {
            let safe = |s: &str| !s.contains(['K', 'ſ']);
            if let Some(col) = arg.get("column") {
                let (key, _) = column(col, &input.columns)?;
                let (_, values) = input
                    .text_values
                    .iter()
                    .find(|(k, _)| *k == key)
                    .ok_or_else(invalid)?;
                if !values.iter().all(|s| safe(s)) {
                    return Err(invalid());
                }
            } else if !safe(literal(arg)?) {
                return Err(invalid());
            }
            body = format!("(?i){body}");
        }
        _ => return Err(invalid()),
    }
    let regex = string_literal(&body);
    let list = DuckdbType::list_of(Varchar);
    Ok(match name {
        "regexp_matches" => (format!("({sql} RLIKE {regex})"), Boolean),
        "regexp_full_match" => {
            let full = string_literal(&format!(r"\A(?:{body})\z"));
            (format!("({sql} RLIKE {full})"), Boolean)
        }
        "regexp_split_to_array" => (format!("SPLIT({sql}, {regex}, -1)"), list),
        "regexp_extract" => (format!("REGEXP_EXTRACT({sql}, {regex}, {index})"), Varchar),
        "regexp_extract_all" => (format!("REGEXP_EXTRACT_ALL({sql}, {regex}, {index})"), list),
        "regexp_replace" if !rest.is_empty() => {
            let rewrite = literal(&rest[0])?;
            if rewrite.contains(['$', '\\']) {
                return Err(invalid());
            }
            let (pattern, replacement) = if matches!(flags, "g") {
                (regex, string_literal(rewrite))
            } else {
                if rewrite.starts_with(|c: char| c.is_ascii_digit()) {
                    return Err(invalid());
                }
                (
                    string_literal(&format!(r"\A(?s:(.*?))(?:{body})")),
                    string_literal(&format!("$1{rewrite}")),
                )
            };
            (
                format!("REGEXP_REPLACE({sql}, {pattern}, {replacement})"),
                Varchar,
            )
        }
        _ => return Err(invalid()),
    })
}

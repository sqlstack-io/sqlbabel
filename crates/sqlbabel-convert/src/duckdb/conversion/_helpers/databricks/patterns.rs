//! Translate the nonempty ASCII pattern subset shared by RE2 and Java.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::patterns::regex_groups;
use crate::duckdb::conversion::_helpers::support::tree::refused_function;
use crate::duckdb::conversion::constants::TEXT_RULE;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType, Element};

/// Only repeat single atoms. An empty match would advance differently on the two engines.
pub(super) fn common(pattern: &str) -> Option<String> {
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
            '\\' if matches!(chars.next(), Some('w' | '.')) => (),
            _ if c.is_ascii_alphanumeric() || matches!(c, ',' | '-' | '_' | ' ' | '.') => (),
            _ => return None,
        }
        if chars.next_if_eq(&'*').is_some() {
            chars.next_if_eq(&'?');
        } else {
            chars.next_if_eq(&'+');
            required = true;
        }
    }
    required.then(|| {
        if body.contains('.') {
            format!("(?d){body}")
        } else {
            body
        }
    })
}

/// Full matches can accept empty strings without advancing to another match.
fn full_guard(pattern: &str) -> Option<String> {
    if matches!(
        pattern,
        "[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}"
            | "[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{11,12}"
    ) {
        return Some(pattern.to_owned());
    }
    let class = if let Some(class) = pattern.strip_suffix('*') {
        class
    } else {
        let (class, tail) = pattern.strip_prefix('(')?.split_once("+( ")?;
        if tail != format!("{class}+)*)?") || class.contains(' ') {
            return None;
        }
        class
    };
    let ranges = class.strip_prefix('[')?.strip_suffix(']')?;
    if !ranges
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b' '))
    {
        return None;
    }
    common(class)?;
    Some(pattern.to_owned())
}

/// A first-only replacement captures the prefix, shifting each source group by one.
fn replacement(text: &str, groups: usize, global: bool) -> Option<String> {
    let mut out = if global {
        String::new()
    } else {
        "$1".to_owned()
    };
    let mut after_group = !global;
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                let index = chars.next()?.to_digit(10)? as usize;
                if index == 0 || index > groups {
                    return None;
                }
                out.push_str(&format!("${}", index + usize::from(!global)));
                after_group = true;
            }
            '$' => return None,
            _ if after_group && ch.is_ascii_digit() => return None,
            _ => {
                out.push(ch);
                after_group = false;
            }
        }
    }
    Some(string_literal(&out))
}

/// Count groups before adding Java flags and pass case folding through the same checks as an explicit option.
fn literal_pattern(pattern: &str, allow_inline: bool) -> Option<(String, usize, bool)> {
    let mut pattern = pattern;
    let mut inline = "";
    if allow_inline {
        for flag in ["(?i)", "(?s)", "(?is)"] {
            if let Some(body) = pattern.strip_prefix(flag) {
                pattern = body;
                inline = flag;
                break;
            }
        }
    }
    let mut body = if let Some(prefix) = pattern.strip_suffix('$') {
        format!(r"{}\z", common(prefix)?)
    } else if allow_inline && inline.is_empty() {
        full_guard(pattern).or_else(|| common(pattern))?
    } else {
        common(pattern)?
    };
    let groups = regex_groups(&body)?;
    if inline.contains('s') {
        body = format!("(?s){body}");
    }
    Some((body, groups, inline.contains('i')))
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
    if matches!(name, "regexp_full_match")
        && rest.is_empty()
        && let Some(node) = pattern.get("column")
    {
        let (key, ty) = bound_column(node, input)?;
        let Some((_, values)) = input.text_values.iter().find(|(k, _)| *k == key) else {
            return Err(invalid());
        };
        if ty != Varchar {
            return Err(invalid());
        }
        if !values.is_empty()
            && values
                .iter()
                .all(|s| s.starts_with(r"\Q") && !s.contains(r"\E"))
        {
            return Ok((format!("({sql} = SUBSTRING(`{key}`, 3))"), Boolean));
        }
        if values
            .iter()
            .flat_map(|s| s.split('|'))
            .any(|part| part.contains(['(', ')', ':']) || common(part).is_none())
        {
            if let Some(col) = arg.get("column") {
                let (subject, _) = bound_column(col, input)?;
                if input
                    .text_values
                    .iter()
                    .any(|(k, rows)| *k == subject && rows.is_empty())
                {
                    return Ok(("CAST(NULL AS BOOLEAN)".to_owned(), Boolean));
                }
            }
            return Err(invalid());
        }
        let start = string_literal(r"(?d)\A(?:");
        let end = string_literal(r")\z");
        return Ok((
            format!("({sql} RLIKE CONCAT({start}, `{key}`, {end}))"),
            Boolean,
        ));
    }
    if matches!(name, "regexp_extract_all")
        && rest.is_empty()
        && let Some(width) = literal(pattern)?
            .strip_prefix(".{1,")
            .and_then(|s| s.strip_suffix('}'))
        && let Ok(n @ 1..=1000) = width.parse::<u16>()
        && width == n.to_string()
    {
        return Ok((
            format!("REGEXP_EXTRACT_ALL({sql}, '(?d).{{1,{n}}}', 0)"),
            DuckdbType::list_of(Varchar),
        ));
    }
    let (mut body, groups, ignore_case) = literal_pattern(
        literal(pattern)?,
        matches!(name, "regexp_full_match") && rest.is_empty(),
    )
    .ok_or_else(invalid)?;
    if let ("regexp_extract_all", [names]) = (name, rest)
        && let Some(fields) = names["array"]["expressions"].as_array()
    {
        let [first, second] = fields.as_slice() else {
            return Err(invalid());
        };
        let (a, b) = (literal(first)?, literal(second)?);
        let simple = |key: &str| {
            !key.is_empty() && key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        };
        if groups != fields.len() || !simple(a) || !simple(b) || a.eq_ignore_ascii_case(b) {
            return Err(invalid());
        }
        let regex = string_literal(&body);
        let text = Element::of(Varchar).ok_or_else(invalid)?;
        return Ok((
            format!(
                "ZIP_WITH(REGEXP_EXTRACT_ALL({sql}, {regex}, 1), REGEXP_EXTRACT_ALL({sql}, {regex}, 2), (x, y) -> NAMED_STRUCT('{a}', x, '{b}', y))"
            ),
            DuckdbType::Pairs(text, text),
        ));
    }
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
    if index > groups && !matches!(name, "regexp_extract") {
        return Err(invalid());
    }
    let flags = match options {
        [] if ignore_case => "i",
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
                let (key, _) = bound_column(col, input)?;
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
        "regexp_extract" if index > groups => (format!("IF({sql} IS NULL, NULL, '')"), Varchar),
        "regexp_extract" => (format!("REGEXP_EXTRACT({sql}, {regex}, {index})"), Varchar),
        "regexp_extract_all" => (format!("REGEXP_EXTRACT_ALL({sql}, {regex}, {index})"), list),
        "regexp_replace" if !rest.is_empty() => {
            let rewrite = literal(&rest[0])?;
            let global = matches!(flags, "g");
            let replacement = replacement(rewrite, groups, global).ok_or_else(invalid)?;
            let pattern = if global {
                regex
            } else {
                string_literal(&format!(r"\A(?s:(.*?))(?:{body})"))
            };
            (
                format!("REGEXP_REPLACE({sql}, {pattern}, {replacement})"),
                Varchar,
            )
        }
        _ => return Err(invalid()),
    })
}

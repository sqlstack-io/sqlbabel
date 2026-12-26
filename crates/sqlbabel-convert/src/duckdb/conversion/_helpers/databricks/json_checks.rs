//! CHECK_JSON over a closed text column, with each text mapped to the reader's verdict.

use regex::Regex;
use serde_json::Value;
use sqlbabel_blocks::text::main::json_check::json_check;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::casts::closed_table;
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::variant_documents::invalid;
use crate::duckdb::conversion::models::DuckdbType;

/// The whitespace class of the reader's `\s`.
const SPACE: &str = r"[\t\n\x0C\r ]";
/// The longest integer the reader's JSON read keeps without a fidelity check.
const DIGITS: usize = 15;

fn full(text: &str, pattern: &str) -> Result<bool, Refusal> {
    Regex::new(&format!(r"\A(?:{pattern})\z"))
        .map(|re| re.is_match(text))
        .map_err(|_| invalid())
}

/// Valid JSON of strings without escapes, booleans, nulls and short whole numbers, with at most one key.
fn simple(text: &str) -> Result<bool, Refusal> {
    let strings = Regex::new(r#""[^"\\]*""#).map_err(|_| invalid())?;
    let words = Regex::new(r"true|false|null").map_err(|_| invalid())?;
    let numbers = Regex::new(r"[-0-9]+").map_err(|_| invalid())?;
    let rest = words
        .replace_all(&strings.replace_all(text, ""), "")
        .into_owned();
    if !full(&rest, &format!(r"(?:{SPACE}|[\[\]{{}}:,0-9-])*"))? || rest.matches(':').count() > 1 {
        return Ok(false);
    }
    for number in numbers.find_iter(&rest) {
        if !full(
            number.as_str(),
            &format!("-?(?:0|[1-9][0-9]{{0,{}}})", DIGITS - 1),
        )? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Text the reader's trying read makes NULL: markup, or a document whose brackets stay open.
fn unfinished(text: &str) -> Result<bool, Refusal> {
    if full(text, &format!("(?s){SPACE}*<.*"))? {
        return Ok(true);
    }
    let strings = Regex::new(r#""(?:[^"\\]|\\.)*""#).map_err(|_| invalid())?;
    let unquoted = strings.replace_all(text, "");
    let head = unquoted.split('"').next().unwrap_or_default();
    if !full(head, &format!(r"(?s){SPACE}*[\[{{][^'`/#\\]*"))? {
        return Ok(false);
    }
    let mut depth: i64 = 0;
    for c in head.chars() {
        match c {
            '[' | '{' => depth += 1,
            ']' | '}' => {
                depth -= 1;
                if depth <= 0 {
                    return Ok(false);
                }
            }
            _ => {}
        }
    }
    Ok(depth > 0)
}

/// Whether CHECK_JSON finds no diagnostic in `text`, where the reader's verdict is certain.
fn verdict(text: &str) -> Result<Option<bool>, Refusal> {
    if !text.is_ascii() {
        return Ok(None);
    }
    if full(text, &format!("{SPACE}*"))?
        || full(
            text,
            &format!(r"{SPACE}*\[(?:{SPACE}*-?[0-9]+{SPACE}*,)+{SPACE}*\]{SPACE}*"),
        )?
    {
        return Ok(Some(true));
    }
    if full(
        text,
        &format!(r#"{SPACE}*\{{{SPACE}*"[^"\\]*"{SPACE}*:{SPACE}*\}}{SPACE}*"#),
    )? {
        return Ok(Some(false));
    }
    match serde_json::from_str::<Value>(text) {
        Ok(_) => Ok(simple(text)?.then_some(true)),
        Err(error) if error.is_syntax() || error.is_eof() => Ok(unfinished(text)?.then_some(false)),
        Err(_) => Err(invalid()),
    }
}

/// `CHECK_JSON(x) IS NULL` over the closed text column `key`, whose reader site is `tag`.
pub(super) fn checked_json(
    expr: &Value,
    (source, tag): (&str, &str),
    (key, values): (&str, &[String]),
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let parsed = format!(
        "sqlbabel.json_checked_v7('{tag}', CAST(src AS VARCHAR), true, CAST([] AS VARCHAR[]), ['$'])"
    );
    if !matches_formula(expr, &format!("({} IS NULL)", json_check(source, &parsed)))? {
        return Ok(None);
    }
    let mut rows: Vec<(&str, String)> = Vec::new();
    for text in values {
        let found = if verdict(text)?.ok_or_else(invalid)? {
            "CAST(NULL AS BOOLEAN)"
        } else {
            "TRUE"
        };
        rows.push((text.as_str(), found.to_owned()));
    }
    Ok(Some((
        format!("({} IS NULL)", closed_table(key, &rows, "BOOLEAN")),
        DuckdbType::Boolean,
    )))
}

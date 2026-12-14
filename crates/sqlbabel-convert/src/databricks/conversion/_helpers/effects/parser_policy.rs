//! INSERT projections under an explicit LEGACY_TIME_PARSER_POLICY.

use serde_json::Value;
use sqlbabel_diagnostics::failures::constants::TIME_PARSER_DISAGREEMENT;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::functions::dates::iso_date_holds;
use crate::databricks::conversion::_helpers::support::tree::{
    node_kind, refused_syntax, string_literal, understood,
};
use crate::databricks::conversion::constants::{
    INVALID_TIMESTAMP_ERROR, ISO_DATE_FORMAT, TIMESTAMP_TEXT_FRAGMENT,
};
use crate::databricks::settings::constants::{FIRST_GREGORIAN_YEAR, LEAP_DAY, LEGACY_PARSER};

/// Normalize literal dates for the ordinary INSERT type checks. Only an unconditional single row may replace the checked statement with a parser raise.
pub(crate) fn under_policy(
    mut node: Value,
    policy: Option<&str>,
) -> Result<(Value, Option<String>), Refusal> {
    let refused = || {
        refused_syntax("stmt_set_legacy_time_parser_policy", "no rule converts this statement after SET LEGACY_TIME_PARSER_POLICY changed how Databricks evaluates it".to_owned())
    };
    let Some(policy @ (LEGACY_PARSER | "CORRECTED" | "EXCEPTION")) = policy else {
        return Err(refused());
    };
    let insert = node.get("insert").ok_or_else(refused)?;
    understood(
        insert,
        "insert",
        &["table", "columns", "query", "table_keyword"],
    )
    .map_err(|_| refused())?;
    let select = insert.pointer("/query/select").ok_or_else(refused)?;
    understood(select, "select", &["expressions", "from"]).map_err(|_| refused())?;
    let reads_table = select.get("from").is_some_and(|from| !from.is_null());
    if reads_table
        && !matches!(select.pointer("/from/expressions").and_then(Value::as_array).map(Vec::as_slice), Some([source]) if source.get("table").is_some())
    {
        return Err(refused());
    }
    let expressions = node
        .pointer_mut("/insert/query/select/expressions")
        .and_then(Value::as_array_mut)
        .ok_or_else(refused)?;
    let mut parsed = false;
    let mut error = None;
    for expression in expressions {
        if expression.get("literal").is_some() || (reads_table && pattern_free(expression)) {
            continue;
        }
        if reads_table
            || parsed
            || expression
                .pointer("/cast/to/data_type")
                .and_then(Value::as_str)
                != Some("string")
        {
            return Err(refused());
        }
        let call = expression
            .pointer_mut("/cast/this/function")
            .ok_or_else(refused)?;
        if !call
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| name.eq_ignore_ascii_case("to_date"))
        {
            return Err(refused());
        }
        let [text, format] = call
            .get_mut("args")
            .and_then(Value::as_array_mut)
            .ok_or_else(refused)?
            .as_mut_slice()
        else {
            return Err(refused());
        };
        if string_literal(format) != Some(ISO_DATE_FORMAT) {
            return Err(refused());
        }
        let (date, raise) =
            parsed_date(string_literal(text).ok_or_else(refused)?, policy).ok_or_else(refused)?;
        text["literal"]["value"] = Value::String(date);
        parsed = true;
        error = raise;
    }
    Ok((node, error))
}

/// A simple column projection, with no time pattern to interpret.
fn pattern_free(value: &Value) -> bool {
    match node_kind(value) {
        Some(("column" | "literal", _)) => true,
        Some(("add", add)) => ["left", "right"]
            .iter()
            .all(|key| add.get(key).is_some_and(pattern_free)),
        Some(("function", call)) => {
            call.get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| name.eq_ignore_ascii_case("upper"))
                && call
                    .get("args")
                    .and_then(Value::as_array)
                    .is_some_and(|args| args.iter().all(pattern_free))
        }
        _ => false,
    }
}

/// Legacy accepts one-digit months and days. A Julian leap day absent from the Gregorian calendar rebases to March 1; leave the cutover and other historical dates unconverted.
fn parsed_date(text: &str, policy: &str) -> Option<(String, Option<String>)> {
    let mut parts = text.split('-');
    let year = parts.next()?;
    let month = parts.next()?;
    let day = parts.next()?;
    if parts.next().is_some()
        || ![month, day]
            .iter()
            .all(|part| (1..=2).contains(&part.len()))
    {
        return None;
    }
    let date = format!("{year}-{month:0>2}-{day:0>2}");
    let valid = iso_date_holds(&date)?;
    let Ok(year) = year.parse::<u32>() else {
        return None;
    };
    if year < FIRST_GREGORIAN_YEAR {
        return (policy == LEGACY_PARSER
            && year > 0
            && year.is_multiple_of(100)
            && !valid
            && date.ends_with(LEAP_DAY))
        .then(|| (format!("{year:04}-03-01"), None));
    }
    let error = match (policy, text != date, valid) {
        ("EXCEPTION", true, true) => Some(format!("SELECT error('{TIME_PARSER_DISAGREEMENT}')")),
        ("CORRECTED", true, _) => Some(format!(
            "SELECT error('{TIMESTAMP_TEXT_FRAGMENT}: {INVALID_TIMESTAMP_ERROR}')"
        )),
        _ => None,
    };
    Some((date, error))
}

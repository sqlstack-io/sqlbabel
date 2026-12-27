//! Cast text from a closed set of inline rows. A computed row invalidates the proof.

use serde_json::Value;
use sqlbabel_blocks::blocks::constants::CONVERSION_WHITESPACE_CHARS;
use sqlbabel_blocks::blocks::main::text_to_float::text_to_float;
use sqlbabel_blocks::blocks::main::text_to_number::text_to_number;
use sqlbabel_blocks::blocks::models::{NumberText, TextFailure};
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::{DIGEST_DIGITS, SIGNED_INTEGER_RESULT};
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::_helpers::databricks::clock_precision::{reading, time_sort_key};
use crate::duckdb::conversion::_helpers::databricks::collections::list_set;
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, cast_type, expression, guard_failure, string_literal, typed_text,
};
use crate::duckdb::conversion::_helpers::databricks::formatting::{doubles, parsed_size};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::inline_text::enum_projection;
use crate::duckdb::conversion::_helpers::databricks::json::{json_call, numeric_path};
use crate::duckdb::conversion::_helpers::databricks::maps::map_projection;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::databricks::variants::variant_projection;
use crate::duckdb::conversion::_helpers::expressions::casts::{
    decimal_text_value, integer_text, target_type,
};
use crate::duckdb::conversion::_helpers::expressions::json_numbers::printed_double;
use crate::duckdb::conversion::_helpers::support::recognition::parsed_expression as formula_tree;
use crate::duckdb::conversion::_helpers::support::tree::{field, outside, understood};
use crate::duckdb::conversion::constants::{
    BYTE_DECIMAL_DIGITS, BYTE_HEX_DIGITS, CAST_RULE, MAX_DECIMAL_PRECISION, MAX_FRACTION_DIGITS,
    STRING_LITERAL_TYPE, TEXT_RULE, UINT64_DECIMAL_DIGITS,
};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};
use sqlbabel_blocks::steps::main::same::same;

/// DuckDB checks the whole mantissa before applying the exponent.
fn shared_decimal(s: &str, precision: u8, scale: u8) -> bool {
    if let Some((mantissa, exponent)) = s.split_once(['e', 'E']) {
        return precision > scale
            && matches!(mantissa, "1" | "-1")
            && exponent
                .parse::<i8>()
                .is_ok_and(|n| n <= 0 && n.unsigned_abs() <= scale + 1);
    }
    decimal_text_value(s, scale).is_some() && s.trim_ascii() == s
        || !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphabetic())
}

/// Both strict casts must succeed on every input before removing duplicate checks.
pub(super) fn mixed_extreme(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Ok((op, [left, right])) = scalar(&node["function"]) else {
        return Ok(None);
    };
    if !matches!(op.as_str(), "greatest" | "least") {
        return Ok(None);
    }
    let parse = &left["paren"]["this"]["case"]["whens"][0][1]["cast"]["this"];
    let case = &parse["paren"]["this"]["case"];
    let text = &case["whens"][0][0]["is_null"]["this"]["column"];
    let other = &right["paren"]["this"]["case"]["whens"][0][1]["cast"]["this"];
    let Some(number) = other.get("column").filter(|_| !text.is_null()) else {
        return Ok(None);
    };
    let (a, DuckdbType::Varchar) = bound_column(text, input)? else {
        return Ok(None);
    };
    let (b, DuckdbType::Decimal { scale: 0, .. }) = bound_column(number, input)? else {
        return Ok(None);
    };
    let Some((_, values)) = input.text_values.iter().find(|(key, _)| key == &a) else {
        return Ok(None);
    };
    if !input.small_decimals.contains(&b)
        || !values.iter().all(|s| {
            s.trim_ascii() == s
                && decimal_text_value(s, 5).is_some_and(|v| v.unsigned_abs() < 10_u128.pow(18))
        })
    {
        return Ok(None);
    }
    let steps =
        &case["else_"]["subscript"]["this"]["function"]["args"][1]["lambda"]["body"]["case"];
    let mut expected = text_to_number(
        &qualified(text)?,
        NumberText::Typed(
            SnowflakeType::Number {
                precision: 18,
                scale: 5,
            },
            TextFailure::Text,
        ),
        &ProvenanceLog::default(),
    )
    .map_err(|reason| outside("cast", reason))?;
    let (Some(range), Some(invalid)) = (
        guard_failure(&steps["whens"][0][1])?,
        guard_failure(&steps["else_"])?,
    ) else {
        return Ok(None);
    };
    let (range, invalid) = (literal(range)?, literal(invalid)?);
    expected = expected
        .replace(
            &raised("sqlbabel:100039: Numeric value out of range"),
            &raised(range),
        )
        .replace(
            &raised("sqlbabel:100038: Numeric value is not recognized"),
            &raised(invalid),
        );
    let guarded = |arg: &str| {
        format!(
            "(CASE WHEN length(concat_ws('', CAST({expected} AS VARCHAR))) >= 0 THEN CAST({arg} AS DECIMAL(38,5)) END)"
        )
    };
    if !matches_formula(left, &guarded(&expected))?
        || !matches_formula(right, &guarded(&qualified(number)?))?
    {
        return Ok(None);
    }
    let _rule = log.rule(CAST_RULE);
    Ok(Some((
        format!(
            "{}(CAST(CASE WHEN `{a}` IS NULL THEN NULL WHEN `{a}` RLIKE '^[+-]?([0-9]+[.]?[0-9]*|[.][0-9]+)$' THEN COALESCE(TRY_CAST(`{a}` AS DECIMAL(18,5)), RAISE_ERROR({})) ELSE RAISE_ERROR({}) END AS DECIMAL(38,5)), CAST(`{b}` AS DECIMAL(38,5)))",
            op.to_ascii_uppercase(),
            string_literal(range),
            string_literal(invalid)
        ),
        DuckdbType::Decimal {
            precision: 38,
            scale: 5,
        },
    )))
}

/// Keep exact decimal strings out of floating-point arithmetic, including short exponents.
pub(super) fn decimal_string(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let args = &node["subscript"]["this"]["function"]["args"];
    let Some(column) = args[0]["array"]["expressions"][0].get("column") else {
        return Ok(None);
    };
    let error = "DECFLOAT outside exact decimal text bounds";
    let failure = &args[1]["lambda"]["body"]["case"]["else_"];
    if !matches!(guard_failure(failure), Ok(Some(message)) if literal(message).ok() == Some(error))
    {
        return Ok(None);
    }
    let (key, DuckdbType::Varchar) = bound_column(column, input)? else {
        return Ok(None);
    };
    let source = qualified(column)?;
    let empty = "[eE][+-]?[0-9]*";
    let invalid = "[a-zA-Z]*|[+-]?[iI][nN][fF]";
    let plain = "-?(0|[1-9][0-9]*)([.][0-9]+)?";
    let zero = "-?0([.]0+)?";
    let exponent = "-?[1-9][0-9]{0,16}[.][0-9][eE][1-9]";
    let unsupported = raised(error);
    let expected = format!(
        "list_transform([{source}], lambda s: CASE WHEN s IS NULL THEN NULL \
         WHEN regexp_full_match(s, '{empty}') THEN '0' \
         WHEN regexp_full_match(s, '{invalid}') THEN NULL \
         WHEN regexp_full_match(s, '{plain}') AND len(replace(ltrim(s, '-'), '.', '')) <= 38 THEN \
         CASE WHEN regexp_full_match(s, '{zero}') THEN '0' WHEN contains(s, '.') THEN rtrim(rtrim(s, '0'), '.') ELSE s END \
         WHEN regexp_full_match(s, '{exponent}') THEN replace(left(s, len(s) - 2), '.', '') || repeat('0', CAST(right(s, 1) AS INTEGER) - 1) \
         ELSE {unsupported} END)[1]"
    );
    if !matches_formula(node, &expected)? {
        return Ok(None);
    }
    let _rule = log.rule(CAST_RULE);
    let sql = format!(
        "CASE WHEN `{key}` IS NULL THEN NULL WHEN `{key}` RLIKE r'\\A{empty}\\z' THEN '0' WHEN `{key}` RLIKE r'\\A(?:{invalid})\\z' THEN NULL \
         WHEN `{key}` RLIKE r'\\A{plain}\\z' AND LENGTH(REPLACE(LTRIM('-', `{key}`), '.', '')) <= 38 THEN \
         CASE WHEN `{key}` RLIKE r'\\A{zero}\\z' THEN '0' WHEN CONTAINS(`{key}`, '.') THEN RTRIM('.', RTRIM('0', `{key}`)) ELSE `{key}` END \
         WHEN `{key}` RLIKE r'\\A{exponent}\\z' THEN CONCAT(REPLACE(LEFT(`{key}`, LENGTH(`{key}`) - 2), '.', ''), REPEAT('0', CAST(RIGHT(`{key}`, 1) AS INT) - 1)) ELSE RAISE_ERROR('{error}') END"
    );
    Ok(Some((sql, DuckdbType::Varchar)))
}

/// Recognize the whole tolerant parser, including its failure policy and optional mask.
pub(super) fn parsed_decimal(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let outer = &node["subscript"]["this"]["function"]["args"];
    let grouped = !outer.is_null();
    let body = if grouped {
        &outer[1]["lambda"]["body"]
    } else {
        node
    };
    let case = &body["paren"]["this"]["case"];
    let steps =
        &case["else_"]["subscript"]["this"]["function"]["args"][1]["lambda"]["body"]["case"];
    let to = &steps["whens"][0][0]["and"]["right"]["gt"]["right"]["cast"]["to"];
    if to.is_null() {
        return Ok(None);
    }
    let Ok(ty @ DuckdbType::Decimal { precision, scale }) = target_type(to) else {
        return Ok(None);
    };
    let arg = if grouped {
        &outer[0]["array"]["expressions"][0]["subscript"]["this"]["function"]["args"][0]["array"]["expressions"]
            [0]
    } else {
        &case["whens"][0][0]["is_null"]["this"]
    };
    if !grouped
        && let Some(text) = arg["literal"]["value"].as_str()
        && arg["literal"]["literal_type"] == STRING_LITERAL_TYPE
    {
        return parsed_literal(node, text, ty, log);
    }
    let Some(column) = arg.get("column") else {
        return Ok(None);
    };
    let (key, DuckdbType::Varchar) = bound_column(column, input)? else {
        return Ok(None);
    };
    let _rule = log.rule(CAST_RULE);
    let source = qualified(column)?;
    let (source, value) = if grouped {
        let error = raised("Number text outside the recorded grouped format");
        let pattern = "[$][0-9],[0-9]{3}[.][0-9]{2}";
        (
            format!(
                "list_transform([{source}], lambda s: CASE WHEN s IS NULL THEN NULL WHEN regexp_full_match(s, '{pattern}') THEN replace(substr(s, 2), ',', '') ELSE CAST({error} AS VARCHAR) END)[1]"
            ),
            format!(
                "CASE WHEN `{key}` IS NULL THEN NULL WHEN LENGTH(`{key}`) = 9 AND `{key}` RLIKE '^{pattern}$' THEN REPLACE(SUBSTR(`{key}`, 2), ',', '') ELSE RAISE_ERROR('Number text outside the recorded grouped format') END"
            ),
        )
    } else {
        let Some((_, values)) = input.text_values.iter().find(|(k, _)| *k == key) else {
            return Ok(None);
        };
        for failure in [TextFailure::Null, TextFailure::Text, TextFailure::Variant] {
            let target = NumberText::Typed(SnowflakeType::Number { precision, scale }, failure);
            let expected = text_to_number(&source, target, &ProvenanceLog::default())
                .map_err(|reason| outside("cast", reason))?;
            if !matches_unidentified(node, &expected)? {
                continue;
            }
            let sql_type = format!("DECIMAL({precision},{scale})");
            if matches!(failure, TextFailure::Null)
                && values.iter().all(|s| shared_decimal(s, precision, scale))
            {
                return Ok(Some((format!("TRY_CAST(`{key}` AS {sql_type})"), ty)));
            }
            let mut rows: Vec<(&str, String)> = Vec::new();
            for text in values {
                let Some(result) = number_cell(node, text, (precision, scale)) else {
                    return Ok(None);
                };
                rows.push((text.as_str(), result));
            }
            return Ok(Some((closed_table(&key, &rows, &sql_type), ty)));
        }
        return Ok(None);
    };
    let target = NumberText::Typed(
        SnowflakeType::Number { precision, scale },
        TextFailure::Null,
    );
    let expected = text_to_number(&source, target, &ProvenanceLog::default())
        .map_err(|reason| outside("cast", reason))?;
    Ok(matches_formula(node, &expected)?.then(|| {
        (
            format!("TRY_CAST({value} AS DECIMAL({precision},{scale}))"),
            ty,
        )
    }))
}

/// One text's NUMBER reader result as Databricks SQL, raising the reader's own messages.
fn number_cell(node: &Value, text: &str, (precision, scale): (u8, u8)) -> Option<String> {
    let sql_type = format!("DECIMAL({precision},{scale})");
    let (overflow, unread) = failure_messages(node);
    Some(match read_number(trimmed(text), precision, scale)? {
        Parsed::Value(digits) => format!("CAST('{digits}' AS {sql_type})"),
        Parsed::Overflow => failed(overflow.as_deref(), &sql_type),
        Parsed::Unread => failed(unread.as_deref(), &sql_type),
    })
}

/// The NUMBER reader over one text literal reduces to that literal's result.
fn parsed_literal(
    node: &Value,
    text: &str,
    ty: DuckdbType,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let DuckdbType::Decimal { precision, scale } = ty else {
        return Ok(None);
    };
    let source = format!("'{}'", text.replace('\'', "''"));
    for failure in [TextFailure::Null, TextFailure::Text, TextFailure::Variant] {
        let target = NumberText::Typed(SnowflakeType::Number { precision, scale }, failure);
        let expected = text_to_number(&source, target, &ProvenanceLog::default())
            .map_err(|reason| outside("cast", reason))?;
        if matches_unidentified(node, &expected)? {
            let _rule = log.rule(CAST_RULE);
            return Ok(number_cell(node, text, (precision, scale)).map(|sql| (sql, ty)));
        }
    }
    Ok(None)
}

/// Recognize the whole text-to-FLOAT reader over a closed text column and give each text its result.
pub(super) fn parsed_float(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(column) =
        node["paren"]["this"]["case"]["whens"][0][0]["is_null"]["this"].get("column")
    else {
        return Ok(None);
    };
    let (key, DuckdbType::Varchar) = bound_column(column, input)? else {
        return Ok(None);
    };
    let Some((_, values)) = input.text_values.iter().find(|(k, _)| *k == key) else {
        return Ok(None);
    };
    let source = qualified(column)?;
    for failure in [TextFailure::Null, TextFailure::Text] {
        let expected = text_to_float(&source, (failure, false), &ProvenanceLog::default());
        if !matches_unidentified(node, &expected)? {
            continue;
        }
        let (_, unread) = failure_messages(node);
        let mut rows: Vec<(&str, String)> = Vec::new();
        for text in values {
            let result = match read_float(trimmed(text)) {
                Some(value) if value.is_infinite() && is_decimal_text(trimmed(text)) => {
                    match failure {
                        TextFailure::Null => "CAST(NULL AS DOUBLE)".to_owned(),
                        _ => return Ok(None),
                    }
                }
                Some(value) => double_literal(value),
                None if is_hexadecimal(trimmed(text)) => return Ok(None),
                None => failed(unread.as_deref(), "DOUBLE"),
            };
            rows.push((text.as_str(), result));
        }
        let _rule = log.rule(CAST_RULE);
        return Ok(Some((
            closed_table(&key, &rows, "DOUBLE"),
            DuckdbType::Double,
        )));
    }
    Ok(None)
}

enum Parsed {
    Value(String),
    Overflow,
    Unread,
}

fn trimmed(text: &str) -> &str {
    text.trim_matches(CONVERSION_WHITESPACE_CHARS)
}

/// `[+-]?([0-9]+[.]?[0-9]*|[.][0-9]+)`, the mantissa of DECIMAL_TEXT_PATTERN.
fn is_mantissa(text: &str) -> bool {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (whole, fraction) = match unsigned.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (unsigned, None),
    };
    let digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    digits(whole)
        && fraction.is_none_or(digits)
        && (!whole.is_empty() || fraction.is_some_and(|f| !f.is_empty()))
}

fn is_exponent(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// DIGITLESS_NUMBER_PATTERN, matched in full: a point or exponent marker without a digit before it.
fn is_digitless(text: &str) -> bool {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let exponent = |rest: &str| {
        let digits = rest.strip_prefix(['+', '-']).unwrap_or(rest);
        digits.bytes().all(|b| b.is_ascii_digit())
    };
    match unsigned.strip_prefix('.') {
        Some(rest) => rest.is_empty() || rest.strip_prefix(['e', 'E']).is_some_and(exponent),
        None => unsigned.strip_prefix(['e', 'E']).is_some_and(exponent),
    }
}

/// DECIMAL_TEXT_PATTERN, matched in full.
fn is_decimal_text(text: &str) -> bool {
    match text.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => is_mantissa(mantissa) && is_exponent(exponent),
        None => is_mantissa(text),
    }
}

/// The NUMBER reader's result for trimmed text, reading the mantissa into the type before its exponent.
fn read_number(text: &str, precision: u8, scale: u8) -> Option<Parsed> {
    if is_digitless(text) {
        return Some(Parsed::Value(decimal_digits(0, scale)));
    }
    let plain = text.strip_suffix(['e', 'E']).filter(|m| is_mantissa(m));
    let plain = plain.unwrap_or(text);
    if !is_decimal_text(plain) {
        return Some(Parsed::Unread);
    }
    let (negative, unsigned) = match plain.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, plain.strip_prefix('+').unwrap_or(plain)),
    };
    let (mantissa, exponent) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let longest = usize::from(MAX_DECIMAL_PRECISION);
    if fraction.len() > longest
        || unsigned.len() != mantissa.len() && whole.len() + fraction.len() > longest
    {
        return None;
    }
    if whole.trim_start_matches('0').len() > usize::from(precision - scale) {
        return Some(Parsed::Overflow);
    }
    let digits = format!("{whole}{fraction}");
    let digits = digits.trim_start_matches('0');
    let (Ok(power), Ok(places)) = (exponent.parse::<i64>(), i64::try_from(fraction.len())) else {
        return None;
    };
    let shift = power.checked_sub(places)?.checked_add(i64::from(scale))?;
    let limit = usize::from(precision);
    let value = if digits.is_empty() {
        0
    } else if let Ok(up) = u32::try_from(shift) {
        let Ok(width) = usize::try_from(up) else {
            return None;
        };
        if digits.len() + width > limit {
            return Some(Parsed::Overflow);
        }
        let Ok(n) = digits.parse::<i128>() else {
            return None;
        };
        n * 10_i128.pow(up)
    } else {
        let Ok(dropped) = usize::try_from(shift.unsigned_abs()) else {
            return None;
        };
        match digits.len().checked_sub(dropped) {
            None => 0,
            Some(kept) if kept > limit => return Some(Parsed::Overflow),
            Some(kept) => {
                let Ok(whole) = format!("0{}", &digits[..kept]).parse::<i128>() else {
                    return None;
                };
                whole + i128::from(digits.as_bytes()[kept] >= b'5')
            }
        }
    };
    if value >= 10_i128.pow(u32::from(precision)) {
        return Some(Parsed::Overflow);
    }
    Some(Parsed::Value(decimal_digits(
        if negative { -value } else { value },
        scale,
    )))
}

fn decimal_digits(value: i128, scale: u8) -> String {
    let digits = format!(
        "{:0>width$}",
        value.unsigned_abs(),
        width = usize::from(scale) + 1
    );
    let (whole, fraction) = digits.split_at(digits.len() - usize::from(scale));
    let sign = if value < 0 { "-" } else { "" };
    match fraction {
        "" => format!("{sign}{whole}"),
        _ => format!("{sign}{whole}.{fraction}"),
    }
}

/// Snowflake reads signed `0x` text as a number, which the reader refuses to read.
fn is_hexadecimal(text: &str) -> bool {
    text.trim_start_matches(['+', '-'])
        .get(..2)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("0x"))
}

/// The FLOAT reader's value for trimmed text, or None where it reports unreadable text.
fn read_float(text: &str) -> Option<f64> {
    if is_decimal_text(text) {
        let Ok(value) = text.parse::<f64>() else {
            return None;
        };
        return Some(value);
    }
    let lower = text.to_ascii_lowercase();
    match lower.as_str() {
        "inf" | "+inf" | "infinity" => Some(f64::INFINITY),
        "-inf" | "-infinity" => Some(f64::NEG_INFINITY),
        "nan" | "-nan" => Some(f64::NAN),
        _ => None,
    }
}

fn double_literal(value: f64) -> String {
    let text = match value {
        v if v.is_nan() => "NaN".to_owned(),
        f64::INFINITY => "Infinity".to_owned(),
        f64::NEG_INFINITY => "-Infinity".to_owned(),
        v => format!("{v:?}"),
    };
    format!("CAST('{text}' AS DOUBLE)")
}

/// Raise tags hash the enclosing statement, so an embedded reader compares without them.
fn matches_unidentified(node: &Value, formula: &str) -> Result<bool, Refusal> {
    let mut bare = node.clone();
    strip_raise_ids(&mut bare);
    let mut expected = formula_tree(formula)?;
    strip_raise_ids(&mut expected);
    Ok(!expected.is_null() && same(&bare, &expected))
}

fn strip_raise_ids(value: &mut Value) {
    match value {
        Value::String(text) if text.starts_with("sqlbabel:") => {
            if let Some((tag, rest)) = text.split_once('#')
                && let Some((_, message)) = rest.split_once(':')
            {
                *text = format!("{tag}:{message}");
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strip_raise_ids),
        Value::Object(fields) => fields.values_mut().for_each(strip_raise_ids),
        _ => {}
    }
}

fn raise_texts(value: &Value) -> Vec<&str> {
    match value {
        Value::String(text) if text.starts_with("sqlbabel:") => vec![text.as_str()],
        Value::Array(items) => items.iter().flat_map(raise_texts).collect(),
        Value::Object(fields) => fields.values().flat_map(raise_texts).collect(),
        _ => Vec::new(),
    }
}

/// The node's own out-of-range and unrecognised-text raise messages; None where it yields NULL.
fn failure_messages(node: &Value) -> (Option<String>, Option<String>) {
    let found: Vec<&str> = raise_texts(node);
    let overflow = found.iter().find(|m| m.contains("out of range"));
    let unread = found.iter().find(|m| !m.contains("out of range"));
    (
        overflow.map(|m| (*m).to_owned()),
        unread.map(|m| (*m).to_owned()),
    )
}

fn failed(message: Option<&str>, sql_type: &str) -> String {
    match message {
        Some(message) => format!(
            "CAST(RAISE_ERROR({}) AS {sql_type})",
            string_literal(message)
        ),
        None => format!("CAST(NULL AS {sql_type})"),
    }
}

/// Each distinct text of a closed input column maps to its own proven result.
pub(super) fn closed_table(key: &str, rows: &[(&str, String)], sql_type: &str) -> String {
    let mut sql = format!("CASE WHEN `{key}` IS NULL THEN CAST(NULL AS {sql_type})");
    for (text, result) in rows {
        sql.push_str(&format!(
            " WHEN `{key}` = {} THEN {result}",
            string_literal(text)
        ));
    }
    sql.push_str(&format!(
        " ELSE CAST(RAISE_ERROR('a text outside the closed input') AS {sql_type}) END"
    ));
    sql
}

/// Only a final result can change representation. Never feed the new type to another operation.
pub(super) fn signed_result(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let tolerant = node.get("try_cast").is_some();
    if let Some(cast) = node.get("cast").or_else(|| node.get("try_cast")) {
        let to = &cast["to"];
        if tolerant
            && !matches!(
                to["data_type"].as_str(),
                Some("uint8" | "uint16" | "uint32" | "uint64")
            )
        {
            return Ok(None);
        }
        let limit = 10_i128.pow(38) - 1;
        let (low, high) = match to["data_type"].as_str() {
            Some("uint128") => (0, limit),
            Some("custom")
                if to["name"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("bignum")) =>
            {
                (-limit, limit)
            }
            Some("uint8" | "uint16" | "uint32" | "uint64") => target_type(to)?
                .integer_range()
                .ok_or_else(|| outside("cast", "expected an unsigned integer".to_owned()))?,
            _ => return Ok(None),
        };
        understood(cast, "cast", &["this", "to"])?;
        understood(to, "type", &["data_type", "name", "spelling"])?;
        let Some(source) = cast["this"].get("column") else {
            return Ok(None);
        };
        let (key, ty) = bound_column(source, input)?;
        let Some((_, values)) = input.text_values.iter().find(|(alias, _)| *alias == key) else {
            return Ok(None);
        };
        if ty != DuckdbType::Varchar {
            return Ok(None);
        }
        let _rule = log.rule(CAST_RULE);
        let number = format!("CAST(`{key}` AS DECIMAL(38,0))");
        let sql = if tolerant {
            if !values.iter().all(|s| {
                matches!(s.as_str(), "-0")
                    || s.parse::<i128>()
                        .is_ok_and(|n| n.to_string() == *s && n.unsigned_abs() <= limit as u128)
                    || s.strip_prefix("-0.").is_some_and(|digits| {
                        !digits.is_empty() && digits.as_bytes().iter().all(u8::is_ascii_digit)
                    })
            }) {
                return Ok(None);
            }
            log.divergence(SIGNED_INTEGER_RESULT, "node:try_cast");
            format!(
                "CASE WHEN `{key}` NOT LIKE '-0.%' AND {number} BETWEEN 0 AND {high} THEN {number} END"
            )
        } else {
            if !values.iter().all(|s| {
                s.parse::<i128>()
                    .is_ok_and(|n| (low..=high).contains(&n) && n.to_string() == *s)
            }) {
                return Err(outside(
                    "cast",
                    format!("{SIGNED_INTEGER_RESULT} requires decimal integers in {low}..={high}"),
                ));
            }
            log.divergence(SIGNED_INTEGER_RESULT, "node:cast");
            number
        };
        return Ok(Some((
            sql,
            DuckdbType::Decimal {
                precision: 38,
                scale: 0,
            },
        )));
    }
    let Ok((op, args)) = scalar(&node["function"]) else {
        return Ok(None);
    };
    let result = match (op.as_str(), args) {
        ("timetz_byte_comparable", [arg]) if arg.get("cast").is_some() => {
            let key = time_sort_key(&arg["cast"])?;
            let _rule = log.rule(CAST_RULE);
            log.divergence(SIGNED_INTEGER_RESULT, "fn:timetz_byte_comparable");
            return Ok(Some((
                format!("CAST('{key}' AS BIGINT)"),
                DuckdbType::BIGINT,
            )));
        }
        ("parse_formatted_bytes", [arg]) if arg.get("column").is_some() => {
            let (key, ty) = bound_column(&arg["column"], input)?;
            let Some((_, values)) = input.text_values.iter().find(|(k, _)| *k == key) else {
                return Ok(None);
            };
            if ty != DuckdbType::Varchar {
                return Ok(None);
            }
            let _rule = log.rule(TEXT_RULE);
            parsed_size(&key, values).map(|sql| (sql, DuckdbType::Unsigned { bits: 64 }))
        }
        ("uuid_extract_version", [arg]) if arg.get("column").is_some() => {
            let (key, ty) = bound_column(&arg["column"], input)?;
            if ty != DuckdbType::Uuid {
                return Ok(None);
            }
            let _rule = log.rule(TEXT_RULE);
            log.divergence(SIGNED_INTEGER_RESULT, "fn:uuid_extract_version");
            return Ok(Some((
                format!("CAST(ASCII(SUBSTRING(`{key}`, 15, 1)) - 48 AS BIGINT)"),
                DuckdbType::BIGINT,
            )));
        }
        ("enum_code", [_]) => {
            let Some((code, _)) = enum_projection(node, input, log)? else {
                return Ok(None);
            };
            log.divergence(SIGNED_INTEGER_RESULT, "fn:enum_code");
            return Ok(Some((
                format!("CAST({code} AS SMALLINT)"),
                DuckdbType::Signed { bits: 16 },
            )));
        }
        ("list_unique" | "array_unique", [arg]) => {
            let (set, _) = list_set(&op, (arg, None), input, log)?;
            Some((
                format!("ARRAY_SIZE({set})"),
                DuckdbType::Unsigned { bits: 64 },
            ))
        }
        ("md5_number" | "md5_number_upper" | "md5_number_lower", [arg])
            if arg.get("column").is_some() =>
        {
            return digest_result(&op, arg, input, log);
        }
        ("cardinality" | "map_extract_value", _) => map_projection(node, input, log)?,
        ("variant_array_length", _) => variant_projection(node, input, log)?,
        ("json_array_length", [doc, rest @ ..]) => Some(json_call(&op, (doc, rest), input, log)?),
        _ => None,
    };
    let Some((sql, DuckdbType::Unsigned { bits: 64 })) = result else {
        return Ok(None);
    };
    log.divergence(SIGNED_INTEGER_RESULT, &format!("fn:{op}"));
    Ok(Some((format!("CAST({sql} AS BIGINT)"), DuckdbType::BIGINT)))
}

pub(super) fn text_values(node: &Value, index: usize) -> Option<Vec<String>> {
    let mut values: Vec<String> = Vec::new();
    let mut rows = vec![node];
    while let Some(row) = rows.pop() {
        if let Some(union) = row.get("union") {
            rows.extend([&union["right"], &union["left"]]);
            continue;
        }
        let cell = &row["select"]["expressions"][index]["alias"]["this"];
        let value = cell.get("cast").map_or(cell, |cast| &cast["this"]);
        if value.get("null").is_some() {
            continue;
        }
        if !matches!(value["literal"]["literal_type"].as_str(), Some("string")) {
            return None;
        }
        values.push(value["literal"]["value"].as_str()?.to_owned());
    }
    Some(values)
}

/// DuckDB checks whole digits before applying a negative exponent.
fn oversized_mantissa(text: &str, whole: u8) -> bool {
    let Some((digits, exponent)) = text.split_once(['e', 'E']) else {
        return false;
    };
    digits.as_bytes().iter().all(u8::is_ascii_digit)
        && digits.trim_start_matches('0').len() > usize::from(whole)
        && exponent.parse::<i8>().is_ok_and(|power| power < 0)
}

/// An integer mantissa times a positive power of ten, provably outside INT.
fn exponent_overflow(text: &str) -> bool {
    let Some((base, power)) = text.split_once(['e', 'E']) else {
        return false;
    };
    let (Some(n), Ok(exponent)) = (integer_text(base), power.parse::<u32>()) else {
        return false;
    };
    text.trim_ascii() == text && n != 0 && exponent > i32::MAX.ilog10()
}

fn exact_float(s: &str) -> bool {
    s.len() <= f64::DIGITS as usize
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+'))
        && s.parse::<f32>()
            .is_ok_and(|x| s.parse::<f64>() == Ok(f64::from(x)))
}

fn date_or_invalid_word(s: &str) -> bool {
    if s.bytes().all(|b| b.is_ascii_alphabetic()) {
        return !matches!(
            s.to_ascii_lowercase().as_str(),
            "epoch" | "infinity" | "today" | "tomorrow" | "yesterday" | "now"
        );
    }
    s.len() == "YYYY-MM-DD".len()
        && !s.starts_with("0000")
        && s.bytes()
            .zip(b"YYYY-MM-DD")
            .all(|(c, pattern)| match pattern {
                b'-' => c == b'-',
                _ => c.is_ascii_digit(),
            })
}

fn radix_integer(name: &str, values: &[String]) -> Option<String> {
    let mut sql = format!("CASE `{name}`");
    for value in values {
        let raw = value.trim_start_matches(' ');
        let (prefix, digits) = raw.split_at_checked(2)?;
        let radix = match prefix {
            "0x" | "0X" => 16,
            "0b" | "0B" => 2,
            _ => return None,
        };
        let trimmed = digits.trim_end_matches(' ');
        if trimmed.is_empty() || !trimmed.chars().all(|c| c.is_digit(radix)) {
            return None;
        }
        let number = i32::from_str_radix(digits, radix)
            .map_or_else(|_| "CAST(NULL AS INT)".to_owned(), |n| n.to_string());
        sql.push_str(&format!(" WHEN {} THEN {number}", string_literal(value)));
    }
    Some(format!("{sql} END"))
}

/// Render the sign before SQL equality can collapse negative zero into positive zero.
fn double_text(node: &Value, input: &DatabricksInput) -> Option<String> {
    let render = |x: f64| {
        let repr = format!("{x:e}");
        if repr
            .split('e')
            .next()?
            .bytes()
            .filter(u8::is_ascii_digit)
            .count()
            > f64::DIGITS as usize
        {
            return None;
        }
        printed_double(x)
    };
    if let Some(product) = node.get("mul") {
        let factor = &product["left"]["neg"]["this"]["literal"];
        if matches!(factor["literal_type"].as_str(), Some("number"))
            && matches!(factor["value"].as_str(), Some("1" | "1.0"))
        {
            return doubles(&product["right"], input, |x| {
                x.is_finite().then(|| render(-x))?
            });
        }
        return None;
    }
    if let Ok((name, [arg, fallback])) = scalar(&node["function"])
        && matches!(name.as_str(), "coalesce")
        && let Some(cast) = fallback.get("cast")
        && matches!(target_type(&cast["to"]), Ok(DuckdbType::Double))
        && matches!(
            cast["this"]["literal"]["literal_type"].as_str(),
            Some("string")
        )
    {
        let Ok(x) = cast["this"]["literal"]["value"].as_str()?.parse::<f64>() else {
            return None;
        };
        if !x.is_finite() {
            return None;
        }
        return Some(format!(
            "COALESCE({}, {})",
            doubles(arg, input, render)?,
            string_literal(&render(x)?)
        ));
    }
    doubles(node, input, render)
}

pub(super) fn text_projection(
    cast: &Value,
    tolerant: bool,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if let Some(op) = cast["this"].get("operator")
        && matches!(op["operator"]["var"]["this"].as_str(), Some("->>"))
    {
        understood(cast, "cast", &["this", "to"])?;
        let target = target_type(&cast["to"])?;
        if !numeric_path(op, input, target, tolerant) {
            return Ok(None);
        }
        let _rule = log.rule(CAST_RULE);
        let (sql, _) = expression(&cast["this"], input, log)?;
        let prefix = if tolerant { "TRY_" } else { "" };
        let spelling = cast_type(target, target)?;
        return Ok(Some((format!("{prefix}CAST({sql} AS {spelling})"), target)));
    }
    if !tolerant
        && matches!(target_type(&cast["to"]), Ok(DuckdbType::Varchar))
        && let Some(sql) = double_text(&cast["this"], input)
    {
        understood(cast, "cast", &["this", "to"])?;
        let _rule = log.rule(CAST_RULE);
        return Ok(Some((sql, DuckdbType::Varchar)));
    }
    let Some(key) = cast["this"].get("column") else {
        return Ok(None);
    };
    let (name, source) = bound_column(key, input)?;
    let fields = understood(cast, "cast", &["this", "to"])?;
    let target = match target_type(field(fields, "to")) {
        Ok(target) => target,
        Err(_)
            if matches!(cast["to"]["data_type"].as_str(), Some("float"))
                && cast["to"]["length"].is_null()
                && cast["to"]["scale"].is_null()
                && (cast["to"]["precision"].is_null()
                    || cast["to"]["precision"].as_u64().is_some_and(|bits| {
                        (1..=u64::from(f32::MANTISSA_DIGITS)).contains(&bits)
                    })) =>
        {
            DuckdbType::Float
        }
        Err(_) => return Ok(None),
    };
    if source != DuckdbType::Varchar {
        return Ok(None);
    }
    let Some((_, values)) = input.text_values.iter().find(|(alias, _)| *alias == name) else {
        return Ok(None);
    };
    if target == DuckdbType::Float && values.iter().all(|s| exact_float(s)) {
        let _rule = log.rule(CAST_RULE);
        return Ok(Some((format!("CAST(`{name}` AS FLOAT)"), target)));
    }
    if tolerant {
        if target == DuckdbType::INTEGER
            && !values.is_empty()
            && let Some(sql) = radix_integer(&name, values)
        {
            let _rule = log.rule(CAST_RULE);
            return Ok(Some((sql, target)));
        }
        let invalid_word = |s: &str| s.bytes().all(|b| b.is_ascii_alphabetic());
        if let DuckdbType::Decimal { precision, scale } = target
            && !values.is_empty()
            && values
                .iter()
                .all(|s| oversized_mantissa(s, precision - scale))
        {
            let _rule = log.rule(CAST_RULE);
            return Ok(Some((
                format!("CAST(NULL AS DECIMAL({precision},{scale}))"),
                target,
            )));
        }
        let spelling = match target {
            DuckdbType::Date if values.iter().all(|s| date_or_invalid_word(s)) => "DATE".to_owned(),
            DuckdbType::INTEGER
                if values.iter().all(|s| {
                    invalid_word(s) || integer_text(s).is_some() || exponent_overflow(s)
                }) =>
            {
                "INT".to_owned()
            }
            DuckdbType::Hugeint if values.iter().all(|s| integer_text(s).is_some()) => {
                "DECIMAL(38,0)".to_owned()
            }
            DuckdbType::Decimal { precision, scale }
                if values.iter().all(|s| {
                    invalid_word(s)
                        || decimal_text_value(s, scale).is_some()
                        || s.split_once(['e', 'E']).is_some_and(|(digits, exponent)| {
                            !digits.is_empty()
                                && digits.as_bytes().iter().all(u8::is_ascii_digit)
                                && exponent.parse::<u8>().is_ok_and(|power| {
                                    digits.len() + usize::from(power)
                                        <= usize::from(precision - scale)
                                })
                        })
                }) =>
            {
                format!("DECIMAL({precision},{scale})")
            }
            _ => return Ok(None),
        };
        let _rule = log.rule(CAST_RULE);
        return Ok(Some((format!("TRY_CAST(`{name}` AS {spelling})"), target)));
    }
    if target == DuckdbType::INTEGER
        && values.iter().any(|s| s.contains('.'))
        && values.iter().all(|s| {
            s.trim_ascii() == s
                && decimal_text_value(s, 0)
                    .is_some_and(|x| (i128::from(i32::MIN)..=i128::from(i32::MAX)).contains(&x))
        })
    {
        let _rule = log.rule(CAST_RULE);
        return Ok(Some((
            format!("CAST(CAST(`{name}` AS DECIMAL(38,0)) AS INT)"),
            target,
        )));
    }
    if target == DuckdbType::Json {
        for value in values {
            if serde_json::from_str::<Value>(value).is_err() {
                return Ok(None);
            }
        }
        let _rule = log.rule(CAST_RULE);
        return Ok(Some((format!("`{name}`"), target)));
    }
    let spelling = match target {
        DuckdbType::Signed { bits: 8 } => "TINYINT".to_owned(),
        DuckdbType::Signed { bits: 16 } => "SMALLINT".to_owned(),
        DuckdbType::Hugeint => "DECIMAL(38,0)".to_owned(),
        _ => match cast_type(target, target) {
            Ok(spelling) => spelling,
            Err(_) => return Ok(None),
        },
    };
    let Some(sql) = converted(&name, values, target, &spelling) else {
        return Ok(None);
    };
    let _rule = log.rule(CAST_RULE);
    Ok(Some((sql, target)))
}

fn converted(name: &str, values: &[String], target: DuckdbType, spelling: &str) -> Option<String> {
    use DuckdbType::{Blob, Boolean, Date, Decimal, Double, Signed, Timestamp, TimestampTz};
    let valid = match target {
        Signed { .. } | DuckdbType::Hugeint => values
            .iter()
            .all(|s| s.trim_ascii() == s && integer_text(s).is_some()),
        Decimal { precision, scale } => values.iter().all(|s| {
            s.trim_ascii() == s
                && decimal_text_value(s, scale)
                    .is_some_and(|n| n.abs() < 10_i128.pow(precision.into()))
        }),
        Boolean => values.iter().all(|s| {
            matches!(
                s.to_ascii_lowercase().as_str(),
                "true" | "false" | "t" | "f" | "1" | "0"
            )
        }),
        DuckdbType::List(element) | DuckdbType::Array { element, .. }
            if element.get() == DuckdbType::INTEGER =>
        {
            for text in values {
                let Ok(items) = serde_json::from_str::<Vec<i32>>(text) else {
                    return None;
                };
                if let DuckdbType::Array { size, .. } = target
                    && items.len() != size as usize
                {
                    return None;
                }
            }
            return Some(format!("FROM_JSON(`{name}`, 'ARRAY<INT>')"));
        }
        Blob | Date | Double | Timestamp | TimestampTz | DuckdbType::Uuid => {
            if values.is_empty() {
                return Some(format!("CAST(`{name}` AS {spelling})"));
            }
            let mut sql = format!("CASE `{name}`");
            for text in values {
                let value = match typed_text(text, target) {
                    Some(value) => value,
                    None if target == Timestamp => reading(text, target, MAX_FRACTION_DIGITS)?,
                    None => return None,
                };
                sql.push_str(&format!(" WHEN {} THEN {value}", string_literal(text)));
            }
            return Some(format!("{sql} END"));
        }
        _ => return None,
    };
    valid.then(|| format!("CAST(`{name}` AS {spelling})"))
}

/// CONV accepts partial input, so only use it for nonempty, bounded hexadecimal digits.
pub(super) fn hex_decimal(
    cast: &Value,
    precision: u8,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let value = &cast["this"];
    let value = value.get("paren").map_or(value, |p| &p["this"]);
    let Some(concat) = value.get("concat") else {
        return Ok(None);
    };
    understood(cast, "cast", &["this", "to"])?;
    let fields = understood(concat, "concat", &["left", "right"])?;
    let digits = field(fields, "right");
    if !matches!(literal(field(fields, "left")), Ok("0x")) {
        return Ok(None);
    }
    let Ok((op, args)) = scalar(&digits["function"]) else {
        return Ok(None);
    };
    let Some(width) = args.get(1).and_then(integer) else {
        return Ok(None);
    };
    let sql = match (target_type(&cast["to"])?, op.as_str(), args) {
        (DuckdbType::Unsigned { bits: 64 }, "left" | "right", [digest, _])
            if precision >= UINT64_DECIMAL_DIGITS
                && (1..=16).contains(&width)
                && matches!(scalar(&digest["function"]), Ok((name, [_])) if matches!(name.as_str(), "md5" | "sha1" | "sha256")) =>
        {
            let (hash, _) = expression(digest, input, log)?;
            format!("{}({hash}, {width})", op.to_ascii_uppercase())
        }
        (DuckdbType::INTEGER, "rpad", [hex, _, fill])
            if precision >= BYTE_DECIMAL_DIGITS
                && width == BYTE_HEX_DIGITS
                && matches!(literal(fill), Ok("0"))
                && matches!(scalar(&hex["function"]), Ok((name, [_])) if name == "hex") =>
        {
            expression(digits, input, log)?.0
        }
        _ => return Ok(None),
    };
    Ok(Some(format!(
        "CAST(CONV({sql}, 16, 10) AS DECIMAL({precision},0))"
    )))
}

/// Fold little-endian bytes into two decimal limbs to avoid DECIMAL(39).
fn digest_digits(key: &str) -> String {
    let base = 10_i128.pow(30);
    let next = "(acc.lo * 256 + CAST(CONV(octet, 16, 10) AS INT))";
    format!(
        "AGGREGATE(REVERSE(REGEXP_EXTRACT_ALL(MD5(`{key}`), '..', 0)), \
                 NAMED_STRUCT('hi', 0L, 'lo', CAST(0 AS DECIMAL(30,0))), \
                 (acc, octet) -> NAMED_STRUCT('hi', acc.hi * 256L + ({next} DIV {base}), \
                 'lo', CAST({next} % {base} AS DECIMAL(30,0))), \
                 acc -> IF(acc.hi = 0, CAST(acc.lo AS STRING), \
                 CONCAT(CAST(acc.hi AS STRING), LPAD(CAST(acc.lo AS STRING), 30, '0'))))"
    )
}

fn digest_result(
    op: &str,
    arg: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let (key, ty) = bound_column(&arg["column"], input)?;
    let full = matches!(op, "md5_number");
    if ty != DuckdbType::Varchar && !(full && ty == DuckdbType::Blob) {
        return Ok(None);
    }
    let _rule = log.rule(TEXT_RULE);
    if full {
        log.divergence(DIGEST_DIGITS, "fn:md5_number");
        return Ok(Some((digest_digits(&key), DuckdbType::Varchar)));
    }
    let start = if matches!(op, "md5_number_upper") {
        1
    } else {
        17
    };
    let bytes = format!("REGEXP_EXTRACT_ALL(SUBSTRING(MD5(`{key}`), {start}, 16), '..', 0)");
    log.divergence(SIGNED_INTEGER_RESULT, &format!("fn:{op}"));
    Ok(Some((
        format!("CAST(CONV(ARRAY_JOIN(REVERSE({bytes}), ''), 16, 10) AS DECIMAL(38,0))"),
        DuckdbType::Decimal {
            precision: 38,
            scale: 0,
        },
    )))
}

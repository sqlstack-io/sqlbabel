//! JSON numbers as DuckDB prints them: an integer keeps its digits, `-0` aside, and a real becomes its shortest round-trip digits, fixed while 1e-6 ≤ |x| < 1e21 with `.0` on a whole value and `1.5e-7` outside; BigQuery keeps the stored text, so the converted SQL writes each number again, raising where BigQuery's `CAST(x AS STRING)` cannot give those digits: a shortest form of 16 significant digits, or a value below the normal range.

use std::num::FpCategory;

use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::constants::{
    DOUBLE_PRINT_ERROR, JSON_ESCAPE_PATTERN, JSON_NEGATIVE_ZERO, JSON_NUMBER_ERROR,
    JSON_TOKEN_PATTERN, SMALLEST_NORMAL_DOUBLE,
};

/// The JSON number token `t` as DuckDB prints it, raising where BigQuery cannot print it alike.
pub(crate) fn number_text(t: &str) -> String {
    digits(
        t,
        &format!(
            "CASE WHEN NOT REGEXP_CONTAINS(t, r'[.eE]') THEN IF(t = '-0', '0', t) \
             WHEN x = 0 THEN IF(STARTS_WITH(t, '-'), '-0.0', '0.0') \
             WHEN {unprintable} THEN ERROR({error}) \
             WHEN e BETWEEN -6 AND 20 THEN CONCAT(IF(x < 0, '-', ''), IF(e >= 0, \
             CONCAT(RPAD(SUBSTR(d, 1, e + 1), e + 1, '0'), '.', IFNULL(NULLIF(SUBSTR(d, e + 2), ''), '0')), \
             CONCAT('0.', REPEAT('0', -e - 1), d))) \
             ELSE CONCAT(IF(x < 0, '-', ''), SUBSTR(d, 1, 1), IF(LENGTH(d) > 1, CONCAT('.', SUBSTR(d, 2)), ''), 'e', e) END",
            unprintable = unprintable(),
            error = string_literal(JSON_NUMBER_ERROR),
        ),
    )
}

/// Text holding the value of the JSON number token `t` as DuckDB reads it back, for a cast to DECIMAL: its digits when an integer, else BigQuery's shortest digits, raising where they are not DuckDB's.
pub(crate) fn number_value_text(t: &str) -> String {
    digits(
        t,
        &format!(
            "CASE WHEN NOT REGEXP_CONTAINS(t, r'[.eE]') THEN t WHEN x = 0 THEN '0' \
             WHEN {unprintable} THEN ERROR({error}) ELSE CAST(x AS STRING) END",
            unprintable = unprintable(),
            error = string_literal(JSON_NUMBER_ERROR),
        ),
    )
}

/// The minified JSON text `q` written as DuckDB writes it: a string's `\u` escapes with upper-case digits and U+2028 and U+2029 unescaped, and with `numbers` every number as DuckDB prints it; NULL where `q` is.
pub(crate) fn json_text(q: &str, numbers: bool) -> String {
    let number = match numbers {
        true => format!(
            "WHEN REGEXP_CONTAINS(p, r'^-?[0-9]') THEN {} ",
            number_text("p")
        ),
        false => String::new(),
    };
    format!(
        "IF({q} IS NULL, NULL, ARRAY_TO_STRING(ARRAY(SELECT CASE {number}\
         WHEN STARTS_WITH(p, '\"') AND STRPOS(p, r'\\u') > 0 THEN {string} ELSE p END \
         FROM UNNEST(REGEXP_EXTRACT_ALL({q}, r'{JSON_TOKEN_PATTERN}')) AS p WITH OFFSET AS k ORDER BY k), ''))",
        string = escaped("p"),
    )
}

/// The JSON string token `p` with BigQuery's `\u` escapes written as DuckDB writes them.
fn escaped(p: &str) -> String {
    format!(
        "ARRAY_TO_STRING(ARRAY(SELECT IF(STARTS_WITH(s, r'\\u'), \
         IF(s IN (r'\\u2028', r'\\u2029'), CODE_POINTS_TO_STRING([IF(s = r'\\u2028', 8232, 8233)]), \
         CONCAT(r'\\u', UPPER(SUBSTR(s, 3)))), s) \
         FROM UNNEST(REGEXP_EXTRACT_ALL({p}, r'{JSON_ESCAPE_PATTERN}')) AS s WITH OFFSET AS m ORDER BY m), '')"
    )
}

/// The JSON number token `token` as DuckDB prints it, worked out when the query converts; `None` when it reads no number.
pub(crate) fn printed_number(token: &str) -> Option<String> {
    if !token.contains(['.', 'e', 'E']) {
        return Some(match token {
            JSON_NEGATIVE_ZERO => "0".to_owned(),
            _ => token.to_owned(),
        });
    }
    let Ok(value) = token.parse::<f64>() else {
        return None;
    };
    let sign = match token.starts_with('-') {
        true => "-",
        false => "",
    };
    let scientific = format!("{:e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e')?;
    let Ok(exponent) = exponent.parse::<i32>() else {
        return None;
    };
    let digits = mantissa.replace('.', "");
    let body = match exponent {
        _ if digits.trim_start_matches('0').is_empty() => "0.0".to_owned(),
        0..=20 => {
            let Ok(whole) = usize::try_from(exponent + 1) else {
                return None;
            };
            let fraction = digits
                .get(whole..)
                .filter(|rest| !rest.is_empty())
                .unwrap_or("0");
            format!("{:0<whole$}.{fraction}", &digits[..digits.len().min(whole)])
        }
        -6..=-1 => {
            let Ok(zeros) = usize::try_from(-exponent - 1) else {
                return None;
            };
            format!("0.{}{digits}", "0".repeat(zeros))
        }
        _ => match digits.split_at(1) {
            (first, "") => format!("{first}e{exponent}"),
            (first, rest) => format!("{first}.{rest}e{exponent}"),
        },
    };
    Some(format!("{sign}{body}"))
}

/// The condition that the JSON token `q` is a number: it starts with a digit or a minus sign.
pub(crate) fn number_condition(q: &str) -> String {
    format!("REGEXP_CONTAINS({q}, r'^-?[0-9]')")
}

/// Where BigQuery's shortest digits are not DuckDB's: below the normal range, or a shortest form of 16 significant digits, which BigQuery prints with 17 and which either 16-digit neighbour of the 17 reads back as.
fn unprintable() -> String {
    format!(
        "ABS(x) < {SMALLEST_NORMAL_DOUBLE} OR LENGTH(d) = 16 OR LENGTH(d) = 17 AND (\
         CAST(CONCAT(SUBSTR(d, 1, 16), 'e', e - 15) AS FLOAT64) = ABS(x) OR \
         CAST(CONCAT(CAST(CAST(SUBSTR(d, 1, 16) AS INT64) + 1 AS STRING), 'e', e - 15) AS FLOAT64) = ABS(x))"
    )
}

/// The DOUBLE `v` as DuckDB writes it as text, as Python's `repr` does: its shortest round-trip digits, positional while 1e-4 ≤ |v| < 1e16 with `.0` on a whole value and `1e-05` or `1.5e+16` outside; raising where BigQuery cannot give those digits, and for a NaN, whose sign DuckDB prints and BigQuery cannot read.
pub(crate) fn printed_double_sql(v: &str) -> String {
    format!(
        "WITH(x AS {v}, {parts}, CASE WHEN IS_INF(x) THEN IF(x > 0, 'inf', '-inf') \
         WHEN x = 0 THEN IF(IEEE_DIVIDE(1, x) < 0, '-0.0', '0.0') \
         WHEN IS_NAN(x) OR {unprintable} THEN ERROR({error}) \
         WHEN e BETWEEN -4 AND 15 THEN CONCAT(IF(x < 0, '-', ''), IF(e >= 0, \
         CONCAT(RPAD(SUBSTR(d, 1, e + 1), e + 1, '0'), '.', IFNULL(NULLIF(SUBSTR(d, e + 2), ''), '0')), \
         CONCAT('0.', REPEAT('0', -e - 1), d))) \
         ELSE CONCAT(IF(x < 0, '-', ''), SUBSTR(d, 1, 1), IF(LENGTH(d) > 1, CONCAT('.', SUBSTR(d, 2)), ''), \
         'e', IF(e < 0, '-', '+'), IF(ABS(e) < 10, '0', ''), ABS(e)) END)",
        parts = parts(),
        unprintable = unprintable(),
        error = string_literal(DOUBLE_PRINT_ERROR),
    )
}

/// The DOUBLE `v` as DuckDB writes it in JSON: `NaN`, `Infinity` and `-Infinity`, `-0.0`, else its shortest round-trip digits, fixed while 1e-6 <= |v| < 1e21 with `.0` on a whole value and `1e-7` outside; raising where BigQuery cannot give those digits.
pub(crate) fn json_double_sql(v: &str) -> String {
    format!(
        "WITH(x AS {v}, {parts}, CASE WHEN IS_NAN(x) THEN 'NaN' WHEN IS_INF(x) THEN IF(x > 0, 'Infinity', '-Infinity') \
         WHEN x = 0 THEN IF(IEEE_DIVIDE(1, x) < 0, '-0.0', '0.0') \
         WHEN {unprintable} THEN ERROR({error}) \
         WHEN e BETWEEN -6 AND 20 THEN CONCAT(IF(x < 0, '-', ''), IF(e >= 0, \
         CONCAT(RPAD(SUBSTR(d, 1, e + 1), e + 1, '0'), '.', IFNULL(NULLIF(SUBSTR(d, e + 2), ''), '0')), \
         CONCAT('0.', REPEAT('0', -e - 1), d))) \
         ELSE CONCAT(IF(x < 0, '-', ''), SUBSTR(d, 1, 1), IF(LENGTH(d) > 1, CONCAT('.', SUBSTR(d, 2)), ''), 'e', e) END)",
        parts = parts(),
        unprintable = unprintable(),
        error = string_literal(DOUBLE_PRINT_ERROR),
    )
}

/// Round shortest digits to even, keeping the unique round-trip spelling at asymmetric power-of-two boundaries.
pub(crate) fn printed_double(value: f64) -> Option<String> {
    let sign = match value.is_sign_negative() {
        true => "-",
        false => "",
    };
    match value.classify() {
        FpCategory::Nan => return Some(format!("{sign}nan")),
        FpCategory::Infinite => return Some(format!("{sign}inf")),
        FpCategory::Zero => return Some(format!("{sign}0.0")),
        FpCategory::Subnormal | FpCategory::Normal => {}
    }
    let magnitude = value.abs();
    if magnitude > (1_u128 << u64::BITS) as f64
        && magnitude.to_bits().trailing_zeros() >= f64::MANTISSA_DIGITS - 1
    {
        return None;
    }
    let shortest = format!("{magnitude:e}");
    let (mantissa, _) = shortest.split_once('e')?;
    let precision = mantissa
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    let candidate = format!("{magnitude:.precision$e}");
    let scientific = match candidate.parse::<f64>() {
        Ok(rounded) if rounded.to_bits() == magnitude.to_bits() => candidate,
        Ok(_) => shortest,
        Err(_) => return None,
    };
    let (mantissa, exponent) = scientific.split_once('e')?;
    let Ok(exponent) = exponent.parse::<i32>() else {
        return None;
    };
    let digits = mantissa.replace('.', "");
    let body = match exponent {
        0..=15 => {
            let whole = usize::try_from(exponent + 1).unwrap_or_default();
            let fraction = digits
                .get(whole..)
                .filter(|rest| !rest.is_empty())
                .unwrap_or("0");
            format!("{:0<whole$}.{fraction}", &digits[..digits.len().min(whole)])
        }
        -4..=-1 => {
            let zeros = usize::try_from(-exponent - 1).unwrap_or_default();
            format!("0.{}{digits}", "0".repeat(zeros))
        }
        _ => {
            let (first, rest) = digits.split_at(1);
            let point = match rest {
                "" => String::new(),
                rest => format!(".{rest}"),
            };
            let exponent_sign = match exponent < 0 {
                true => '-',
                false => '+',
            };
            format!(
                "{first}{point}e{exponent_sign}{:02}",
                exponent.unsigned_abs()
            )
        }
    };
    Some(format!("{sign}{body}"))
}

/// `result` over the number token `t`, its value `x`, BigQuery's significant digits `d` of |x| and the decimal exponent `e` of the first of them.
fn digits(t: &str, result: &str) -> String {
    format!(
        "WITH(t AS {t}, x AS SAFE_CAST(t AS FLOAT64), {parts}, {result})",
        parts = parts()
    )
}

/// The bindings over a FLOAT64 `x`: BigQuery's text `g` of |x|, its significant digits `d` and the decimal exponent `e` of the first of them.
fn parts() -> &'static str {
    "g AS CAST(ABS(x) AS STRING), \
     i AS REGEXP_EXTRACT(g, r'^([0-9]+)'), f AS IFNULL(REGEXP_EXTRACT(g, r'\\.([0-9]+)'), ''), \
     d AS RTRIM(LTRIM(CONCAT(i, f), '0'), '0'), \
     e AS LENGTH(i) - 1 - (LENGTH(CONCAT(i, f)) - LENGTH(LTRIM(CONCAT(i, f), '0'))) \
     + IFNULL(CAST(REGEXP_EXTRACT(g, r'e([+-][0-9]+)') AS INT64), 0)"
}

//! BigQuery spellings: identifiers, string and bytes literals, and constants.

use crate::duckdb::conversion::constants::{
    DOUBLE_ZERO, MICROS_PER_HOUR, MICROS_PER_MINUTE, MICROS_PER_SECOND, RESERVED_WORDS,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Field, Span};

/// A BigQuery identifier for `name`: as written when GoogleSQL reads it so, otherwise quoted in backticks.
pub(crate) fn quoted(name: &str) -> String {
    let mut characters = name.chars();
    let plain = characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|rest| rest.is_ascii_alphanumeric() || rest == '_')
        && !RESERVED_WORDS.contains(&name.to_ascii_uppercase().as_str());
    match plain {
        true => name.to_owned(),
        false => format!("`{}`", escaped(name, '`')),
    }
}

/// A GoogleSQL string literal reading `value`.
pub(crate) fn string_literal(value: &str) -> String {
    format!("'{}'", escaped(value, '\''))
}

/// A GoogleSQL bytes literal reading `value`, every byte outside letters, digits and spaces escaped.
pub(crate) fn bytes_literal(value: &[u8]) -> String {
    let text: String = value
        .iter()
        .map(|byte| match byte.is_ascii_alphanumeric() || *byte == b' ' {
            true => char::from(*byte).to_string(),
            false => format!("\\x{byte:02x}"),
        })
        .collect();
    format!("b'{text}'")
}

/// `value` with backslashes, the quote and control characters escaped as GoogleSQL reads them.
fn escaped(value: &str, quote: char) -> String {
    let mut text = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => text.push_str("\\\\"),
            '\n' => text.push_str("\\n"),
            '\r' => text.push_str("\\r"),
            '\t' => text.push_str("\\t"),
            character if character == quote => {
                text.push('\\');
                text.push(character);
            }
            character if character.is_control() => {
                text.push_str(&format!("\\u{:04x}", u32::from(character)));
            }
            character => text.push(character),
        }
    }
    text
}

/// The BigQuery SQL of a known value of `data_type`, typed so BigQuery reads that type.
pub(crate) fn constant_sql(constant: &Constant, data_type: DuckdbType) -> String {
    match (constant, data_type) {
        (Constant::Null, DuckdbType::Null) => "NULL".to_owned(),
        (Constant::Null, data_type) => format!("CAST(NULL AS {})", data_type.bigquery_name()),
        (Constant::Bool(true), _) => "TRUE".to_owned(),
        (Constant::Bool(false), _) => "FALSE".to_owned(),
        (Constant::Int(value), _) => value.to_string(),
        (Constant::Decimal(unscaled), DuckdbType::Decimal { scale, .. }) => {
            format!(
                "{} '{}'",
                data_type.bigquery_name(),
                decimal_text(*unscaled, scale)
            )
        }
        (Constant::Decimal(unscaled), _) => format!("NUMERIC '{unscaled}'"),
        (Constant::Double(value), _) => double_sql(*value),
        (Constant::Text(value), _) => string_literal(value),
        (Constant::Bytes(value), _) => bytes_literal(value),
        (Constant::Temporal(sql), _) => sql.clone(),
        (Constant::Interval(span), _) => interval_sql(*span),
        (Constant::List(items), data_type) => {
            let element = match data_type {
                DuckdbType::List(element) | DuckdbType::Array { element, .. } => element.get(),
                _ => DuckdbType::Null,
            };
            let typed = items.iter().any(|item| *item != Constant::Null);
            let items: Vec<String> = items
                .iter()
                .map(|item| match (item, typed) {
                    (Constant::Null, true) => "NULL".to_owned(),
                    (item, _) => constant_sql(item, element),
                })
                .collect();
            match typed {
                true => format!("[{}]", items.join(", ")),
                false => format!("{}[{}]", data_type.bigquery_name(), items.join(", ")),
            }
        }
        (Constant::Struct(fields), _) => format!(
            "STRUCT({})",
            fields
                .iter()
                .map(|(name, data_type, value)| match name.is_empty() {
                    true => constant_sql(value, *data_type),
                    false => format!("{} AS {}", constant_sql(value, *data_type), quoted(name)),
                })
                .collect::<Vec<String>>()
                .join(", ")
        ),
    }
}

/// The BigQuery type of a STRUCT of `fields`, such as `STRUCT<a INT64, b STRING>`.
pub(crate) fn struct_type_sql(fields: &[Field]) -> String {
    let types: Vec<String> = fields
        .iter()
        .map(|field| match field.name.is_empty() {
            true => field.data_type.bigquery_name().to_owned(),
            false => format!(
                "{} {}",
                quoted(&field.name),
                field.data_type.bigquery_name()
            ),
        })
        .collect();
    format!("STRUCT<{}>", types.join(", "))
}

/// BigQuery's literal for an interval: `INTERVAL n unit` when one part holds it, else `INTERVAL 'Y-M D H:M:S' YEAR TO SECOND` with each part's own sign.
pub(crate) fn interval_sql(span: Span) -> String {
    let Span {
        months,
        days,
        micros,
    } = span;
    let units = [
        (MICROS_PER_HOUR, "HOUR"),
        (MICROS_PER_MINUTE, "MINUTE"),
        (MICROS_PER_SECOND, "SECOND"),
        (1_000, "MILLISECOND"),
        (1, "MICROSECOND"),
    ];
    match (months, days, micros) {
        (0, 0, 0) => "INTERVAL 0 DAY".to_owned(),
        (months, 0, 0) if months % 12 == 0 => format!("INTERVAL {} YEAR", months / 12),
        (months, 0, 0) => format!("INTERVAL {months} MONTH"),
        (0, days, 0) => format!("INTERVAL {days} DAY"),
        (0, 0, micros) => {
            let (size, unit) = units
                .iter()
                .find(|(size, _)| micros % size == 0)
                .copied()
                .unwrap_or((1, "MICROSECOND"));
            format!("INTERVAL {} {unit}", micros / size)
        }
        _ => {
            let sign = |negative: bool| if negative { "-" } else { "" };
            let whole = micros.unsigned_abs();
            let fraction = whole % 1_000_000;
            let seconds = whole / 1_000_000;
            let fraction = match fraction {
                0 => String::new(),
                fraction => format!(".{fraction:06}"),
            };
            format!(
                "INTERVAL '{}{}-{} {days} {}{}:{}:{}{fraction}' YEAR TO SECOND",
                sign(months < 0),
                months.unsigned_abs() / 12,
                months.unsigned_abs() % 12,
                sign(micros < 0),
                seconds / 3600,
                seconds / 60 % 60,
                seconds % 60,
            )
        }
    }
}

/// The exact decimal text of `unscaled` divided by ten to `scale`, such as `-1.25`.
pub(crate) fn decimal_text(unscaled: i128, scale: u8) -> String {
    let digits = unscaled.unsigned_abs().to_string();
    let sign = if unscaled < 0 { "-" } else { "" };
    let scale = usize::from(scale);
    match scale {
        0 => format!("{sign}{digits}"),
        _ => {
            let padded = format!("{digits:0>width$}", width = scale + 1);
            let (whole, fraction) = padded.split_at(padded.len() - scale);
            format!("{sign}{whole}.{fraction}")
        }
    }
}

/// A FLOAT64 BigQuery reads as `value`: a literal when finite, else a cast of its name.
fn double_sql(value: f64) -> String {
    match value {
        value if value.is_nan() => "CAST('nan' AS FLOAT64)".to_owned(),
        value if value == f64::INFINITY => "CAST('inf' AS FLOAT64)".to_owned(),
        value if value == f64::NEG_INFINITY => "CAST('-inf' AS FLOAT64)".to_owned(),
        value if value == DOUBLE_ZERO && value.is_sign_negative() => {
            "CAST('-0' AS FLOAT64)".to_owned()
        }
        value => {
            let text = format!("{value:?}");
            match text.contains(['.', 'e']) {
                true => text,
                false => format!("{text}.0"),
            }
        }
    }
}

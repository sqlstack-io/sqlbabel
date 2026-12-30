//! Names and values as each warehouse reads them. Nothing else puts a query's own text into SQL.

use crate::tree::constants::{MAX_DIGITS, MAX_SCALE};
use crate::tree::models::{Column, DecimalConstant, DoubleConstant, Value};
use crate::writing::constants::{NUMERIC_SCALE, NUMERIC_WHOLE};
use crate::writing::errors::Refusal;
use crate::writing::models::Warehouse;

pub(crate) fn value(value: &Value, warehouse: Warehouse) -> Result<String, Refusal> {
    match value {
        Value::Null => Ok("NULL".to_owned()),
        Value::Boolean(true) => Ok("TRUE".to_owned()),
        Value::Boolean(false) => Ok("FALSE".to_owned()),
        Value::Integer(number) => Ok(number.to_string()),
        Value::Decimal(number) => decimal(*number, warehouse),
        Value::Double(number) => double(*number, warehouse),
        Value::Text(text) => quoted(text, '\'', text_escape(warehouse)),
    }
}

/// BigQuery and ClickHouse read a bare `1.5` as a floating-point number, so there its type is written too. Databricks, PostgreSQL and DuckDB read `5` as a whole number and `5.` as a decimal.
fn decimal(number: DecimalConstant, warehouse: Warehouse) -> Result<String, Refusal> {
    let scale = usize::from(number.scale);
    let digits = number.unscaled.unsigned_abs().to_string();
    if digits.len() > MAX_DIGITS || number.scale > MAX_SCALE {
        return Err(Refusal::Unwritable);
    }
    let digits = format!("{digits:0>width$}", width = scale + 1);
    let (whole, fraction) = digits.split_at(digits.len() - scale);
    let sign = if number.unscaled < 0 { "-" } else { "" };
    let point = if fraction.is_empty() { "" } else { "." };
    let text = format!("{sign}{whole}{point}{fraction}");
    Ok(match warehouse {
        Warehouse::Databricks | Warehouse::Postgres | Warehouse::DuckDb if scale == 0 => {
            format!("{text}.")
        }
        Warehouse::Snowflake | Warehouse::Databricks | Warehouse::Postgres | Warehouse::DuckDb => {
            text
        }
        Warehouse::BigQuery if scale <= NUMERIC_SCALE && whole.len() <= NUMERIC_WHOLE => {
            format!("NUMERIC '{text}'")
        }
        Warehouse::BigQuery => format!("BIGNUMERIC '{text}'"),
        Warehouse::ClickHouse => format!("toDecimal128('{text}', {scale})"),
    })
}

/// The shortest digits that read back as the same number, such as `1.5e0`. Snowflake and PostgreSQL would take that for an exact decimal, so there its type is written too.
fn double(number: DoubleConstant, warehouse: Warehouse) -> Result<String, Refusal> {
    let value = f64::from_bits(number.bits);
    if !value.is_finite() {
        return Err(Refusal::Unwritable);
    }
    Ok(match warehouse {
        Warehouse::Snowflake => format!("{value:e}::FLOAT"),
        Warehouse::Postgres => format!("{value:e}::float8"),
        Warehouse::Databricks | Warehouse::BigQuery | Warehouse::ClickHouse | Warehouse::DuckDb => {
            format!("{value:e}")
        }
    })
}

pub(crate) fn column(column: &Column, warehouse: Warehouse) -> Result<String, Refusal> {
    let name = identifier(&column.name, warehouse)?;
    match &column.relation {
        Some(relation) => Ok(format!("{}.{name}", identifier(relation, warehouse)?)),
        None => Ok(name),
    }
}

fn identifier(name: &str, warehouse: Warehouse) -> Result<String, Refusal> {
    if name.is_empty() {
        return Err(Refusal::Unwritable);
    }
    match warehouse {
        Warehouse::Snowflake | Warehouse::Postgres | Warehouse::DuckDb => {
            quoted(name, '"', Escape::Doubled)
        }
        Warehouse::Databricks => quoted(name, '`', Escape::Doubled),
        Warehouse::BigQuery | Warehouse::ClickHouse => quoted(name, '`', Escape::Backslash),
    }
}

/// How a quote inside quotes is written.
#[derive(Clone, Copy)]
enum Escape {
    /// Written twice; a backslash is an ordinary character.
    Doubled,
    /// After a backslash, as are backslashes and line breaks.
    Backslash,
}

fn text_escape(warehouse: Warehouse) -> Escape {
    match warehouse {
        Warehouse::Postgres | Warehouse::DuckDb => Escape::Doubled,
        Warehouse::Snowflake
        | Warehouse::Databricks
        | Warehouse::BigQuery
        | Warehouse::ClickHouse => Escape::Backslash,
    }
}

fn quoted(text: &str, quote: char, escape: Escape) -> Result<String, Refusal> {
    let mut sql = String::from(quote);
    for character in text.chars() {
        match (escape, character) {
            (_, '\0') => return Err(Refusal::Unwritable),
            (Escape::Doubled, _) if character == quote => sql.extend([quote, quote]),
            (Escape::Backslash, '\n') => sql.push_str("\\n"),
            (Escape::Backslash, '\r') => sql.push_str("\\r"),
            (Escape::Backslash, _) if character == quote || character == '\\' => {
                sql.extend(['\\', character]);
            }
            _ => sql.push(character),
        }
    }
    sql.push(quote);
    Ok(sql)
}

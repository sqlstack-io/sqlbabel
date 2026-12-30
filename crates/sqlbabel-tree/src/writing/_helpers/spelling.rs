//! Names and values as each warehouse reads them. Nothing else puts a query's own text into SQL.

use crate::tree::models::{Column, Value};
use crate::writing::errors::Refusal;
use crate::writing::models::Warehouse;

pub(crate) fn value(value: &Value, warehouse: Warehouse) -> Result<String, Refusal> {
    match value {
        Value::Null => Ok("NULL".to_owned()),
        Value::Boolean(true) => Ok("TRUE".to_owned()),
        Value::Boolean(false) => Ok("FALSE".to_owned()),
        Value::Integer(number) => Ok(number.to_string()),
        Value::Text(text) => quoted(text, '\'', text_escape(warehouse)),
    }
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

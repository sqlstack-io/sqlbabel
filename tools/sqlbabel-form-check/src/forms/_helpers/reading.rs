//! One expression read by its own warehouse's reader.

use sqlbabel_parse::Dialect;
use sqlbabel_parse::parse_native;
use sqlbabel_syntax::Expression;
use sqlbabel_tree::operations::models::{DecimalType, FloatWidth, WholeType};
use sqlbabel_tree::tree::models::{Column, ColumnType, Node, TypedColumn, Unread};

use crate::forms::models::{Asked, Kind};

/// A reader's entry.
type Reader = fn(&Expression, &[TypedColumn]) -> Result<Node, Unread>;

/// The tree of `asked`, or why there is none.
pub(crate) fn read(asked: &Asked) -> Result<Node, String> {
    let (dialect, reader) = reader(&asked.warehouse)?;
    let parsed = parse_native(&format!("SELECT {}", asked.sql), dialect)
        .map_err(|failure| failure.message)?;
    let [Expression::Select(select)] = parsed.statements.as_slice() else {
        return Err("not one SELECT".to_owned());
    };
    let [expression] = select.expressions.as_slice() else {
        return Err("not one expression".to_owned());
    };
    let columns: Vec<TypedColumn> = asked
        .columns
        .iter()
        .map(|column| TypedColumn {
            column: Column {
                relation: None,
                name: column.name.clone(),
            },
            kind: match column.kind {
                Kind::Decimal(precision, scale) => {
                    ColumnType::Decimal(DecimalType { precision, scale })
                }
                Kind::Whole(bits, signed) => ColumnType::Whole(WholeType { bits, signed }),
                Kind::Float(32) => ColumnType::Float(FloatWidth::Single),
                Kind::Float(64) => ColumnType::Float(FloatWidth::Double),
                Kind::Floats(32) => ColumnType::FloatList(FloatWidth::Single),
                Kind::Floats(64) => ColumnType::FloatList(FloatWidth::Double),
                Kind::Float(_) | Kind::Floats(_) => ColumnType::Other,
            },
        })
        .collect();
    reader(expression, &columns).map_err(|unread| format!("{unread:?}"))
}

fn reader(warehouse: &str) -> Result<(Dialect, Reader), String> {
    Ok(match warehouse {
        "snowflake" => (
            Dialect::Snowflake,
            sqlbabel_read_snowflake::expressions::main::read_expression::read_expression,
        ),
        "databricks" => (
            Dialect::Databricks,
            sqlbabel_read_databricks::expressions::main::read_expression::read_expression,
        ),
        "bigquery" => (
            Dialect::BigQuery,
            sqlbabel_read_bigquery::expressions::main::read_expression::read_expression,
        ),
        "postgres" => (
            Dialect::PostgreSQL,
            sqlbabel_read_postgres::expressions::main::read_expression::read_expression,
        ),
        "clickhouse" => (
            Dialect::ClickHouse,
            sqlbabel_read_clickhouse::expressions::main::read_expression::read_expression,
        ),
        "duckdb" => (
            Dialect::DuckDB,
            sqlbabel_read_duckdb::expressions::main::read_expression::read_expression,
        ),
        other => return Err(format!("no reader for {other}")),
    })
}

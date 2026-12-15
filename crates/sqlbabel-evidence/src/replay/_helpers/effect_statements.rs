//! Running an effect case's probes and statements on one DuckDB connection, and reading what each statement reports.

use crate::replay::_helpers::query::{execute, query};
use crate::replay::errors::QueryError;
use arrow::array::{Array, Int64Array};
use arrow::datatypes::DataType;
use duckdb::Connection;
use sqlbabel_compare::values::models::ResultSet;

use crate::replay::constants::{COUNT_COLUMN, OWN_TRANSACTION, SUCCESS_COLUMN};
use crate::replay::models::ReplayedStatement;

/// Each probe's rows, or the first probe's error.
pub(crate) fn read_probes(
    connection: &Connection,
    probes: &[String],
) -> Result<Vec<ResultSet>, String> {
    probes
        .iter()
        .map(|probe| {
            query(connection, probe).map_err(|error| format!("the probe `{probe}` failed: {error}"))
        })
        .collect()
}

/// What `statement` did: its affected rows, no count, rows, or DuckDB's error; and the rows themselves where it returned rows. A statement that begins a transaction of its own, as a conversion writing two statements as one unit does, and fails inside it is rolled back, so it changes nothing.
pub(crate) fn run_statement(
    connection: &Connection,
    statement: &str,
) -> Result<(ReplayedStatement, Option<ResultSet>), String> {
    Ok(match execute(connection, statement) {
        Ok(result) => match reported(&result) {
            ReplayedStatement::Rows => (ReplayedStatement::Rows, Some(result)),
            outcome => (outcome, None),
        },
        Err(QueryError::Export(error)) => return Err(error),
        Err(QueryError::Engine(error)) => {
            if statement.trim_start().starts_with(OWN_TRANSACTION) {
                connection.execute_batch("ROLLBACK").map_err(|error| {
                    format!("the failed statement's transaction did not roll back: {error}")
                })?;
            }
            (ReplayedStatement::Raised(error), None)
        }
    })
}

/// What a completed statement's result says: one `Count` row is its affected rows, an empty `Count` or a `Success` column reports none, and anything else is rows.
fn reported(result: &ResultSet) -> ReplayedStatement {
    let fields = result.schema.fields();
    let [field] = fields.as_ref() else {
        return ReplayedStatement::Rows;
    };
    let mut counts: Vec<i64> = Vec::new();
    for batch in &result.batches {
        if let Some(array) = batch.column(0).as_any().downcast_ref::<Int64Array>() {
            counts.extend((0..array.len()).map(|row| array.value(row)));
        }
    }
    match (field.name().as_str(), field.data_type(), counts.as_slice()) {
        (SUCCESS_COLUMN, DataType::Boolean, _) | (COUNT_COLUMN, DataType::Int64, []) => {
            ReplayedStatement::Uncounted
        }
        (COUNT_COLUMN, DataType::Int64, [count]) => {
            u64::try_from(*count).map_or(ReplayedStatement::Rows, ReplayedStatement::Counted)
        }
        _ => ReplayedStatement::Rows,
    }
}

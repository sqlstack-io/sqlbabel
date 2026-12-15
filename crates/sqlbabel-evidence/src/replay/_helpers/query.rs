//! Preserve unsigned 128-bit values before DuckDB can export them as signed decimals.

use std::sync::Arc;

use arrow::array::{ArrayRef, Decimal128Array, Decimal256Array, FixedSizeBinaryArray};
use arrow::datatypes::{DataType, Field, Schema, i256};
use arrow::record_batch::RecordBatch;
use duckdb::core::{LogicalTypeHandle, LogicalTypeId};
use duckdb::{Connection, Statement};
use sqlbabel_compare::values::models::ResultSet;

/// Read the statement once, including statements that change the database and return rows.
pub(crate) fn query(connection: &Connection, sql: &str) -> Result<ResultSet, String> {
    let mut statement = connection.prepare(sql).map_err(|error| error.to_string())?;
    let types: Vec<_> = (0..statement.column_count())
        .map(|index| statement.column_logical_type(index))
        .collect();
    if !types.iter().any(unsigned) {
        return rows(&mut statement);
    }
    if types
        .iter()
        .any(|kind| kind.id() != LogicalTypeId::UHugeint && unsigned(kind))
    {
        return Err("nested UHUGEINT cannot be compared exactly".to_owned());
    }
    let lossless = connection
        .query_row(
            "SELECT current_setting('arrow_lossless_conversion')",
            [],
            |row| row.get::<_, bool>(0),
        )
        .map_err(|error| error.to_string())?;
    if !lossless {
        connection
            .execute_batch("SET arrow_lossless_conversion = true")
            .map_err(|error| error.to_string())?;
    }
    let result = rows(&mut statement);
    if !lossless {
        connection
            .execute_batch("SET arrow_lossless_conversion = false")
            .map_err(|error| error.to_string())?;
    }
    exact_rows(result?, &types)
}

fn unsigned(kind: &LogicalTypeHandle) -> bool {
    kind.id() == LogicalTypeId::UHugeint
        || (0..kind.num_children()).any(|index| unsigned(&kind.child(index)))
}

fn rows(statement: &mut Statement<'_>) -> Result<ResultSet, String> {
    let arrow = statement
        .query_arrow([])
        .map_err(|error| error.to_string())?;
    Ok(ResultSet {
        schema: arrow.get_schema(),
        batches: arrow.collect(),
    })
}

/// Lossless export gives both kinds of 128-bit integer as native-endian bytes.
fn exact_rows(result: ResultSet, types: &[LogicalTypeHandle]) -> Result<ResultSet, String> {
    let fields: Vec<_> = result
        .schema
        .fields()
        .iter()
        .zip(types)
        .map(|(field, kind)| {
            let data_type = match kind.id() {
                LogicalTypeId::UHugeint => DataType::Decimal256(39, 0),
                LogicalTypeId::Hugeint => DataType::Decimal128(38, 0),
                _ => return Arc::clone(field),
            };
            Arc::new(Field::new(field.name(), data_type, field.is_nullable()))
        })
        .collect();
    let schema = Arc::new(Schema::new(fields));
    let mut batches: Vec<RecordBatch> = Vec::new();
    for batch in result.batches {
        let mut columns = batch.columns().to_vec();
        for (column, kind) in columns.iter_mut().zip(types) {
            if matches!(kind.id(), LogicalTypeId::UHugeint | LogicalTypeId::Hugeint) {
                *column = integer(column, kind.id())?;
            }
        }
        batches.push(
            RecordBatch::try_new(Arc::clone(&schema), columns)
                .map_err(|error| error.to_string())?,
        );
    }
    Ok(ResultSet { schema, batches })
}

fn integer(column: &ArrayRef, kind: LogicalTypeId) -> Result<ArrayRef, String> {
    let bytes = column
        .as_any()
        .downcast_ref::<FixedSizeBinaryArray>()
        .ok_or_else(|| format!("expected lossless bytes for {kind:?}"))?;
    let mut values: Vec<Option<[u8; 16]>> = Vec::new();
    for value in bytes {
        values.push(
            value
                .map(TryInto::try_into)
                .transpose()
                .map_err(|_| format!("invalid width for {kind:?}"))?,
        );
    }
    if kind == LogicalTypeId::UHugeint {
        let numbers: Decimal256Array = values
            .into_iter()
            .map(|value| value.map(unsigned_integer))
            .collect();
        Ok(Arc::new(
            numbers
                .with_precision_and_scale(39, 0)
                .map_err(|error| error.to_string())?,
        ))
    } else {
        let numbers: Decimal128Array = values
            .into_iter()
            .map(|value| value.map(i128::from_ne_bytes))
            .collect();
        Ok(Arc::new(
            numbers
                .with_precision_and_scale(38, 0)
                .map_err(|error| error.to_string())?,
        ))
    }
}

fn unsigned_integer(bits: [u8; 16]) -> i256 {
    i256::from_parts(u128::from_ne_bytes(bits), 0)
}

//! The column checks and row rules shared by the comparisons with a replay.

use arrow::datatypes::DataType;
use sqlbabel_policy::policy::main::matching_type_equality::matching_type_equality;
use sqlbabel_policy::policy::models::{
    ColumnNameMatching, ComparatorPolicy, TimestampTzComparison, TypeEquality,
};

use crate::comparison::_helpers::rows::RowRules;
use crate::comparison::_helpers::type_names::duckdb_type_name;
use crate::comparison::constants::{
    ARRAY_START, DUCKDB_LOGICAL_TYPE, HUGEINT, INT128, SEMI_STRUCTURED_TYPES, STRUCT_START,
    UNNAMED_DUCKDB_FIELD, UNNAMED_RECORDED_FIELD,
};
use crate::comparison::models::{Mismatch, MismatchKind, RecordedResult, RowOrder};
use crate::values::models::ResultSet;

/// The replay's column count, names and declared types against the recording's.
pub(crate) fn check_columns(
    recorded: &RecordedResult,
    replayed: &ResultSet,
    comparator: &ComparatorPolicy,
) -> Result<(), Mismatch> {
    let fields = replayed.schema.fields();
    if fields.len() != recorded.columns.len() {
        return Err(Mismatch {
            kind: MismatchKind::ColumnCount,
            detail: format!(
                "recorded {} columns, replay returned {}",
                recorded.columns.len(),
                fields.len()
            ),
        });
    }
    for (index, (column, field)) in recorded.columns.iter().zip(fields.iter()).enumerate() {
        let names_match = match comparator.column_names {
            ColumnNameMatching::Exact => column.name == *field.name(),
            ColumnNameMatching::CaseInsensitive => column.name.eq_ignore_ascii_case(field.name()),
        };
        if !names_match {
            return Err(Mismatch {
                kind: MismatchKind::ColumnName,
                detail: format!(
                    "column {index}: recorded `{}`, replay returned `{}`",
                    column.name,
                    field.name()
                ),
            });
        }
        let duckdb_type = duckdb_type_name(field.data_type());
        let original = recorded.rows.schema.field(index).data_type();
        let matches = if column.snowflake_type == INT128
            && matches!(original, DataType::Decimal128(38, 0))
            && original == field.data_type()
            && field
                .metadata()
                .get(DUCKDB_LOGICAL_TYPE)
                .is_some_and(|kind| kind == HUGEINT)
            && matching_type_equality(&comparator.type_equality, INT128, HUGEINT).is_some()
        {
            true
        } else if matches!(original, DataType::Map(..))
            || matches!(field.data_type(), DataType::Map(..))
        {
            matches!(original, DataType::Map(..))
                && matches!(field.data_type(), DataType::Map(..))
                && admitted(&comparator.type_equality, &column.snowflake_type, original)
                && admitted(
                    &comparator.type_equality,
                    &column.snowflake_type,
                    field.data_type(),
                )
        } else if column.snowflake_type == crate::comparison::constants::SPATIAL_INTEGER_TYPE {
            matching_type_equality(
                &comparator.type_equality,
                &column.snowflake_type,
                "SPATIAL_INTEGER",
            )
            .is_some()
                && matches!(field.data_type(), DataType::Int8 | DataType::Int64)
                && recorded.rows.schema.field(index).data_type() == field.data_type()
        } else if column.snowflake_type == crate::comparison::constants::VECTOR_TYPE {
            matching_type_equality(
                &comparator.type_equality,
                crate::comparison::constants::VECTOR_TYPE,
                "FIXED_ARRAY",
            )
            .is_some()
                && matches!(
                    (recorded.rows.schema.field(index).data_type(), field.data_type()),
                    (DataType::FixedSizeList(a, n), DataType::FixedSizeList(b, m))
                        if n == m && a.data_type() == b.data_type()
                            && matches!(a.data_type(), DataType::Int32 | DataType::Float32)
                )
        } else {
            admitted(
                &comparator.type_equality,
                &column.snowflake_type,
                field.data_type(),
            )
        };
        if !matches {
            return Err(Mismatch {
                kind: MismatchKind::ColumnType,
                detail: format!(
                    "column `{}`: no declared type equality admits Snowflake {} and DuckDB {duckdb_type}",
                    column.name, column.snowflake_type
                ),
            });
        }
    }
    Ok(())
}

/// Whether a declared type equality admits the recorded type `recorded` and DuckDB's `data_type`: as written, or, for a recorded `ARRAY<element>` or `STRUCT<name type, ...>` beside a DuckDB list or struct, element by element and field by field, each field of the same name or both unnamed.
fn admitted(type_equality: &[TypeEquality], recorded: &str, data_type: &DataType) -> bool {
    if let DataType::Map(entries, _) = data_type {
        let Some(inner) = recorded
            .strip_prefix("MAP<")
            .and_then(|ty| ty.strip_suffix('>'))
        else {
            return false;
        };
        let DataType::Struct(fields) = entries.data_type() else {
            return false;
        };
        let parts = top_level_parts(inner);
        let ([key, value], [keys, values]) = (parts.as_slice(), fields.as_ref()) else {
            return false;
        };
        return admitted(type_equality, key, keys.data_type())
            && admitted(type_equality, value, values.data_type());
    }
    if matching_type_equality(type_equality, recorded, &duckdb_type_name(data_type)).is_some() {
        return true;
    }
    let nested = |start: &str| {
        recorded
            .strip_prefix(start)
            .and_then(|rest| rest.strip_suffix('>'))
    };
    match (nested(ARRAY_START), nested(STRUCT_START), data_type) {
        (
            Some(element),
            None,
            DataType::List(field) | DataType::LargeList(field) | DataType::FixedSizeList(field, _),
        ) => admitted(type_equality, element, field.data_type()),
        (None, Some(members), DataType::Struct(fields)) => {
            let members = top_level_parts(members);
            members.len() == fields.len()
                && members
                    .iter()
                    .zip(fields.iter())
                    .enumerate()
                    .all(|(index, (member, field))| {
                        member.split_once(' ').is_some_and(|(name, member_type)| {
                            same_field(name, field.name(), index)
                                && admitted(type_equality, member_type, field.data_type())
                        })
                    })
        }
        _ => false,
    }
}

/// Whether the recorded field `recorded` and DuckDB's field `duckdb` at `index` are one field: the same name, or both unnamed.
fn same_field(recorded: &str, duckdb: &str, index: usize) -> bool {
    recorded == duckdb
        || (recorded == format!("{UNNAMED_RECORDED_FIELD}{}", index + 1)
            && duckdb == format!("{UNNAMED_DUCKDB_FIELD}{}", index + 1))
}

/// Split between fields, skipping commas inside nested types and decimal parameters.
fn top_level_parts(text: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = Vec::new();
    let (mut depth, mut start) = (0_usize, 0_usize);
    for (index, character) in text.char_indices() {
        match character {
            '<' | '(' => depth += 1,
            '>' | ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(text[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(text[start..].trim());
    parts
}

/// The value rules of `comparator` for `recorded`'s columns.
pub(crate) fn row_rules(
    recorded: &RecordedResult,
    order: RowOrder,
    comparator: &ComparatorPolicy,
) -> RowRules {
    RowRules {
        order,
        float32_ulps: comparator.float_ulps.float32,
        float64_ulps: comparator.float_ulps.float64,
        float64_column_ulps: comparator.float64_column_ulps.clone(),
        ignore_zone_labels: comparator.timestamp_tz == TimestampTzComparison::Instant,
        json_columns: recorded
            .columns
            .iter()
            .map(|column| SEMI_STRUCTURED_TYPES.contains(&column.snowflake_type.as_str()))
            .collect(),
    }
}

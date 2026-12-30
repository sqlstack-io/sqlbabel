//! `converts_itself`: where a warehouse makes the wanted decimal of a whole number without being told.

use sqlbabel_tree::operations::main::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::models::{DecimalType, WholeType};
use sqlbabel_tree::tree::models::ColumnType;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::main::column_type::column_type;

/// Whether `warehouse` uses a `value` beside a decimal as a `result`. PostgreSQL and BigQuery use every digit it has.
pub(crate) fn converts_itself(value: WholeType, result: DecimalType, warehouse: Warehouse) -> bool {
    let own = |precision: u8| {
        result
            == DecimalType {
                precision,
                scale: 0,
            }
    };
    match (column_type(value, warehouse), warehouse) {
        (Some(ColumnType::Decimal(stored)), _) => stored == result,
        (Some(ColumnType::Whole(_)), Warehouse::Postgres | Warehouse::BigQuery) => {
            digits_of_whole(value).is_some_and(own)
        }
        (Some(ColumnType::Whole(stored)), Warehouse::Databricks) => match stored.bits {
            64 => own(20),
            _ => digits_of_whole(stored).is_some_and(own),
        },
        (Some(ColumnType::Whole(stored)), Warehouse::DuckDb) if stored.bits <= 64 => {
            digits_of_whole(stored).is_some_and(own)
        }
        _ => false,
    }
}

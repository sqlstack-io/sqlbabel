//! `converts_itself`: where a warehouse makes the wanted decimal of a whole number without being told.

use sqlbabel_tree::operations::main::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::models::{DecimalType, NumberType, WholeType};
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::main::column_type::column_type;

/// Whether `warehouse` uses a `value` beside a decimal as a `result`. PostgreSQL and BigQuery use every digit it has. ClickHouse puts it in the storage of the decimal it is `beside`, which must hold the wanted one.
pub(crate) fn converts_itself(
    value: WholeType,
    result: DecimalType,
    warehouse: Warehouse,
    beside: Option<DecimalType>,
) -> bool {
    let own = |precision: u8| {
        result
            == DecimalType {
                precision,
                scale: 0,
            }
    };
    match (column_type(value, warehouse), warehouse) {
        (Some(NumberType::Decimal(stored)), _) => stored == result,
        (Some(NumberType::Whole(_)), Warehouse::Postgres | Warehouse::BigQuery) => {
            digits_of_whole(value).is_some_and(own)
        }
        (Some(NumberType::Whole(stored)), Warehouse::Databricks) => match stored.bits {
            64 => own(20),
            _ => digits_of_whole(stored).is_some_and(own),
        },
        (Some(NumberType::Whole(stored)), Warehouse::DuckDb) if stored.bits <= 64 => {
            digits_of_whole(stored).is_some_and(own)
        }
        (Some(NumberType::Whole(stored)), Warehouse::ClickHouse) => {
            beside.is_some_and(|other| storage(other.precision) >= storage(result.precision))
                && (result.precision == storage(result.precision)
                    || digits_of_whole(stored).is_some_and(own))
        }
        _ => false,
    }
}

/// The digits of the storage ClickHouse keeps a decimal of `digits` digits in.
fn storage(digits: u8) -> u8 {
    [9, 18, 38]
        .into_iter()
        .find(|stored| digits <= *stored)
        .unwrap_or(76)
}

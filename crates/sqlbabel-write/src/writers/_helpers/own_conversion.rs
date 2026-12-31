//! `converts_itself`: where a warehouse makes the wanted decimal of a whole number without being told.

use sqlbabel_tree::operations::main::exact::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::main::exact::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::models::{DecimalType, ExtremeOf, NumberType, Operation, WholeType};
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::main::column_type::column_type;

/// The most bits of a whole number that DuckDB and ClickHouse turn into an exact decimal wherever a recipe needs one.
const CONVERTED_BITS: u16 = 64;
/// The most decimals that fit in 38 digits beside the 20 that Databricks counts for a BIGINT.
pub(crate) const MOST_DECIMALS_BESIDE: u8 = 18;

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
        (Some(NumberType::Whole(stored)), Warehouse::DuckDb) if stored.bits <= CONVERTED_BITS => {
            digits_of_whole(stored).is_some_and(own)
        }
        (Some(NumberType::Whole(stored)), Warehouse::ClickHouse)
            if stored.bits <= CONVERTED_BITS =>
        {
            beside.is_some_and(|other| storage(other.precision) >= storage(result.precision))
                && (result.precision == storage(result.precision)
                    || digits_of_whole(stored).is_some_and(own))
        }
        _ => false,
    }
}

/// A greatest or least of a whole number and a decimal, as one of two decimals, so that the whole number is written without a cast. Every warehouse then turns it into a decimal by itself, but Databricks and DuckDB give the answer more digits than it needs, so this is only for an answer that no other operation uses. They count up to 20 digits for it, and can round where those and the decimals pass 38.
pub(crate) fn extreme_of_decimals(operation: Operation) -> Operation {
    let mut other = operation;
    if let Operation::Extreme {
        value:
            ExtremeOf::Exact {
                left,
                right,
                result: NumberType::Decimal(result),
            },
        ..
    } = &mut other
    {
        for side in [left, right] {
            if let NumberType::Whole(whole) = *side
                && whole.bits <= CONVERTED_BITS
                && result.scale <= MOST_DECIMALS_BESIDE
                && let Some(decimal) = exact_decimal(*side)
            {
                *side = NumberType::Decimal(decimal);
            }
        }
    }
    other
}

/// The digits of the storage ClickHouse keeps a decimal of `digits` digits in.
pub(crate) fn storage(digits: u8) -> u8 {
    [9, 18, 38]
        .into_iter()
        .find(|stored| digits <= *stored)
        .unwrap_or(76)
}

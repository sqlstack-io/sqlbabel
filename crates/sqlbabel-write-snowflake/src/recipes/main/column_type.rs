//! `column_type`: the Snowflake column type each whole-number type becomes.

use sqlbabel_tree::operations::models::{DecimalType, WholeType};
use sqlbabel_tree::tree::models::ColumnType;

/// Snowflake has no whole-number types, so a NUMBER with enough digits. `None` when Snowflake has no type that holds every value.
pub fn column_type(kind: WholeType) -> Option<ColumnType> {
    Some(match (kind.bits, kind.signed) {
        (8, _) => decimal(3),
        (16, _) => decimal(5),
        (32, _) => decimal(10),
        (64, true) => decimal(19),
        (64, false) => decimal(20),
        _ => return None,
    })
}

fn decimal(precision: u8) -> ColumnType {
    ColumnType::Decimal(DecimalType {
        precision,
        scale: 0,
    })
}

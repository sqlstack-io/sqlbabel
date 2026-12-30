//! `column_type`: the PostgreSQL column type each whole-number type becomes.

use sqlbabel_tree::operations::models::{DecimalType, WholeType};
use sqlbabel_tree::tree::models::ColumnType;

/// The smallest type that holds every value of `kind`. `None` when PostgreSQL has no type that holds every value.
pub fn column_type(kind: WholeType) -> Option<ColumnType> {
    Some(match (kind.bits, kind.signed) {
        (8, _) | (16, true) => whole(16),
        (16, false) | (32, true) => whole(32),
        (32, false) | (64, true) => whole(64),
        (64, false) => decimal(20),
        (128, _) => decimal(39),
        (256, _) => decimal(78),
        _ => return None,
    })
}

fn whole(bits: u16) -> ColumnType {
    ColumnType::Whole(WholeType { bits, signed: true })
}

fn decimal(precision: u8) -> ColumnType {
    ColumnType::Decimal(DecimalType {
        precision,
        scale: 0,
    })
}

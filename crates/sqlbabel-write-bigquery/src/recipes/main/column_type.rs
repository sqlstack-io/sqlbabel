//! `column_type`: the BigQuery column type each whole-number type becomes.

use sqlbabel_tree::operations::models::{DecimalType, WholeType};
use sqlbabel_tree::tree::models::ColumnType;

/// INT64 where it holds every value of `kind`, then a NUMERIC or a BIGNUMERIC. A BIGNUMERIC holds every 128-bit number. `None` when BigQuery has no type that holds every value.
pub fn column_type(kind: WholeType) -> Option<ColumnType> {
    Some(match (kind.bits, kind.signed) {
        (8 | 16 | 32, _) | (64, true) => whole(64),
        (64, false) => decimal(20),
        (128, _) => decimal(39),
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

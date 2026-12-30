//! Every approved known difference. A change here needs a reviewer's approval.

use crate::writers::models::KnownDifference;

/// ClickHouse's `/` fails on `NULL / 0`.
pub const NULL_OVER_ZERO: KnownDifference = KnownDifference {
    name: "NULL divided by zero",
    reason: "ClickHouse's `/` fails when NULL is divided by zero. Other warehouses return NULL. Any other number divided by zero still fails.",
    largest_gap: "none: no number changes",
};

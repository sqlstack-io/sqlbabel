//! Every approved known difference. A change here needs a reviewer's approval.

use crate::writers::models::KnownDifference;

/// ClickHouse's `/` fails on `NULL / 0`.
pub const NULL_OVER_ZERO: KnownDifference = KnownDifference {
    name: "NULL divided by zero",
    reason: "ClickHouse's `/` fails when NULL is divided by zero. Other warehouses return NULL. Any other number divided by zero still fails.",
    largest_gap: "none: no number changes",
};

/// PostgreSQL's `/` picks its decimals from the two values, which no other warehouse can do.
pub const QUOTIENT_DECIMALS: KnownDifference = KnownDifference {
    name: "decimals of a PostgreSQL divide",
    reason: "PostgreSQL picks how many decimals a divide keeps from the two values. The answer here keeps as many as fit, from 16 to 20, for every row.",
    largest_gap: "5e-17 of the exact answer, plus 5e-17",
};

/// The most digits every warehouse's decimal holds.
pub(crate) const MAX_PRECISION: u8 = 38;
/// The fewest decimals that may stand in for PostgreSQL's.
pub(crate) const FEWEST_DECIMALS: u8 = 16;
/// The most: as many as PostgreSQL keeps for `1 / 3`.
pub(crate) const MOST_DECIMALS: u8 = 20;

//! `power`: Databricks's SQL for one number to the power of another.

use sqlbabel_tree::operations::main::sql::power_sql::power_sql;
use sqlbabel_tree::operations::models::{BelowZero, OnePower, PastFloat, PowerLimit, PowerRules};
use sqlbabel_tree::writing::models::{Piece, PowerWords};

/// `POWER`. `FLOOR` gives a whole-number type here, which does not hold every number, so `RINT` says what is whole.
pub(crate) fn power(rules: PowerRules) -> Option<Vec<Piece>> {
    let own = PowerRules {
        zero_to_negative: PowerLimit::Float,
        zero_to_minus_infinity: PowerLimit::Float,
        negative_to_fraction: BelowZero::Nan,
        minus_infinity_to_fraction: PowerLimit::Float,
        negative_to_nan: BelowZero::Nan,
        one: OnePower::Nan,
        past: PastFloat::InfinityOrZero,
        measured_max_ulps: 1,
        measured_max_ulps_near_one: 1,
    };
    power_sql(
        rules,
        PowerWords {
            own,
            power: "POWER(#, @)",
            power_of_size: "POWER(ABS(#), @)",
            is_nan: "ISNAN(@)",
            is_fraction: "RINT(@) <> @",
            nan: "CAST('NaN' AS DOUBLE)",
            infinity: "CAST('inf' AS DOUBLE)",
            minus_infinity: "CAST('-inf' AS DOUBLE)",
            signed_infinity: None,
            zero_fails: (
                "",
                " THEN CAST(RAISE_ERROR('zero to a negative power') AS DOUBLE)",
            ),
            negative_fails: (
                "",
                " THEN CAST(RAISE_ERROR('invalid power of a negative base') AS DOUBLE)",
            ),
        },
    )
}

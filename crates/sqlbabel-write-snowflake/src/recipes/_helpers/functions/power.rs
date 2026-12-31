//! `power`: Snowflake's SQL for one number to the power of another.

use sqlbabel_tree::operations::main::sql::power_sql::power_sql;
use sqlbabel_tree::operations::models::{BelowZero, OnePower, PastFloat, PowerLimit, PowerRules};
use sqlbabel_tree::writing::models::{Piece, PowerWords};

/// `POWER`. Snowflake has no way to fail on purpose, but text that is not a number fails when it is made one, and its error holds the text.
pub(crate) fn power(rules: PowerRules) -> Option<Vec<Piece>> {
    let own = PowerRules {
        zero_to_negative: PowerLimit::Float,
        zero_to_minus_infinity: PowerLimit::Float,
        negative_to_fraction: BelowZero::Error,
        minus_infinity_to_fraction: PowerLimit::Error,
        negative_to_nan: BelowZero::Error,
        one: OnePower::One,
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
            is_nan: "@ = 'NaN'",
            is_fraction: "FLOOR(@) < @",
            nan: "'NaN'::FLOAT",
            infinity: "'inf'::FLOAT",
            minus_infinity: "'-inf'::FLOAT",
            signed_infinity: None,
            zero_fails: ("", " THEN CAST('zero to a negative power' AS FLOAT)"),
            negative_fails: ("", " THEN POWER(#, 0.5)"),
        },
    )
}

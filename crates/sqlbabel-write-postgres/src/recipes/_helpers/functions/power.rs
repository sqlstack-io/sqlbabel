//! `power`: PostgreSQL's SQL for one number to the power of another.

use sqlbabel_tree::operations::main::sql::power_sql::power_sql;
use sqlbabel_tree::operations::models::{BelowZero, OnePower, PastFloat, PowerLimit, PowerRules};
use sqlbabel_tree::writing::models::{Piece, PowerWords};

/// `POWER`. PostgreSQL has no way to fail on purpose, so a failure is one of its own: 0 to the power of -1, or a number below zero to the power of a half.
pub(crate) fn power(rules: PowerRules) -> Option<Vec<Piece>> {
    let own = PowerRules {
        zero_to_negative: PowerLimit::Error,
        zero_to_minus_infinity: PowerLimit::Error,
        negative_to_fraction: BelowZero::Error,
        minus_infinity_to_fraction: PowerLimit::Error,
        negative_to_nan: BelowZero::Nan,
        one: OnePower::One,
        past: PastFloat::Error,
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
            nan: "'NaN'::float8",
            infinity: "'inf'::float8",
            minus_infinity: "'-inf'::float8",
            signed_infinity: Some(
                "CAST(REPLACE(CAST(POWER(#, ABS(@)) AS text), '0', 'inf') AS float8)",
            ),
            zero_fails: ("", " THEN POWER(#, -1)"),
            negative_fails: ("", " THEN POWER(#, 0.5)"),
        },
    )
}

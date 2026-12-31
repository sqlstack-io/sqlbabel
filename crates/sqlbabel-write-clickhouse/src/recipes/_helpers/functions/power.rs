//! `power`: ClickHouse's SQL for one number to the power of another.

use sqlbabel_tree::operations::main::sql::power_sql::power_sql;
use sqlbabel_tree::operations::models::{BelowZero, OnePower, PastFloat, PowerLimit, PowerRules};
use sqlbabel_tree::writing::models::{Piece, PowerWords};

/// `pow`, which never fails. The whole test for an error is inside `throwIf`, as for a divide.
pub(crate) fn power(rules: PowerRules) -> Option<Vec<Piece>> {
    let own = PowerRules {
        zero_to_negative: PowerLimit::Float,
        zero_to_minus_infinity: PowerLimit::Float,
        negative_to_fraction: BelowZero::Nan,
        minus_infinity_to_fraction: PowerLimit::Float,
        negative_to_nan: BelowZero::Nan,
        one: OnePower::One,
        past: PastFloat::InfinityOrZero,
        measured_max_ulps: 2,
        measured_max_ulps_near_one: 89,
    };
    power_sql(
        rules,
        PowerWords {
            own,
            power: "pow(#, @)",
            power_of_size: "pow(abs(#), @)",
            is_nan: "isNaN(@)",
            is_fraction: "floor(@) < @",
            nan: "nan",
            infinity: "inf",
            minus_infinity: "-inf",
            signed_infinity: None,
            zero_fails: ("throwIf(", ", 'zero to a negative power') THEN NULL"),
            negative_fails: (
                "throwIf(",
                ", 'invalid power of a negative base') THEN NULL",
            ),
        },
    )
}

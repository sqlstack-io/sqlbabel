//! `power`: BigQuery's SQL for one number to the power of another.

use sqlbabel_tree::operations::main::sql::power_sql::power_sql;
use sqlbabel_tree::operations::models::{BelowZero, OnePower, PastFloat, PowerLimit, PowerRules};
use sqlbabel_tree::writing::models::{Piece, PowerWords};

/// `POWER`, which fails on 0 to a power below zero. `SAFE.` makes every failure of it NULL.
pub(crate) fn power(rules: PowerRules) -> Option<Vec<Piece>> {
    let own = PowerRules {
        zero_to_negative: PowerLimit::Error,
        zero_to_minus_infinity: PowerLimit::Float,
        negative_to_fraction: BelowZero::Error,
        minus_infinity_to_fraction: PowerLimit::Float,
        negative_to_nan: BelowZero::Nan,
        one: OnePower::One,
        past: PastFloat::ErrorOrZero,
        measured_max_ulps: 1,
        measured_max_ulps_near_one: 1,
    };
    let safe = PowerRules {
        zero_to_negative: PowerLimit::Null,
        negative_to_fraction: BelowZero::Null,
        past: PastFloat::NullOrZero,
        ..own
    };
    if rules == safe {
        return Some(vec![
            Piece::Sql("SAFE.POWER("),
            Piece::Operand(0),
            Piece::Sql(", "),
            Piece::Operand(1),
            Piece::Sql(")"),
        ]);
    }
    power_sql(
        rules,
        PowerWords {
            own,
            power: "POWER(#, @)",
            power_of_size: "POWER(ABS(#), @)",
            is_nan: "IS_NAN(@)",
            is_fraction: "FLOOR(@) < @",
            nan: "CAST('NaN' AS FLOAT64)",
            infinity: "CAST('inf' AS FLOAT64)",
            minus_infinity: "CAST('-inf' AS FLOAT64)",
            signed_infinity: Some("IEEE_DIVIDE(1, POWER(#, ABS(@)))"),
            zero_fails: ("", " THEN ERROR('zero to a negative power')"),
            negative_fails: ("", " THEN ERROR('invalid power of a negative base')"),
        },
    )
}

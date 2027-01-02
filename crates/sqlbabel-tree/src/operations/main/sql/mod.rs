//! SQL that reads the same on more than one warehouse.

pub mod bucket_function;
pub mod bucket_sql;
pub mod capped_power;
pub mod digits_sql;
pub mod extreme_sql;
pub mod filled;
pub mod filled_numbers;
pub mod first_decimal;
pub mod float_on_zero;
pub mod guarded_remainder;
pub mod null_past;
pub mod null_past_float;
pub mod operator_sql;
pub mod power_sql;
pub mod replaced_whole;
pub mod safe_divide;
pub mod signed_remainder;
pub mod step_sql;
pub mod whole_within;
pub mod with_names;

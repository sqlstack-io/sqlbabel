//! `all_steps`: every registered step.

use crate::steps::_helpers::catalogue::moments::{
    CORR, FLOAT_SUM, REGR_INTERCEPT, REGR_R2, REGR_SLOPE, REGR_SXX, REGR_SXY, REGR_SYY,
};
use crate::steps::_helpers::catalogue::numbers::{
    ADD, DIVIDE, MULTIPLY, NUMBER_TO_FLOAT, SUBTRACT,
};
use crate::steps::_helpers::catalogue::spatial::{
    COMPACT, COMPACT_ORDERED, COMPACT_ORDERED_STRINGS, COMPACT_STRINGS, DISK, DISK_STRINGS,
    UNCOMPACT, UNCOMPACT_STRINGS,
};
use crate::steps::_helpers::catalogue::temporal::{
    ADD_DAY, ADD_MONTH, ADD_QUARTER, ADD_WEEK, ADD_YEAR, CHECK_AMOUNT, DATE_DAY, DATE_DAYOFWEEK,
    DATE_DAYOFWEEKISO, DATE_DAYOFYEAR, DATE_MONTH, DATE_QUARTER, DATE_WEEK, DATE_YEAR,
    DATE_YEAROFWEEK, DIFF_DAY, DIFF_MONTH, DIFF_QUARTER, DIFF_WEEK, DIFF_YEAR, EPOCH_MICROSECONDS,
    EPOCH_MILLISECONDS, EPOCH_SECONDS, FROM_PARTS, NEXT_DAY, OFFSET_TEXT, PREVIOUS_DAY,
    TIME_DIFF_HOUR, TIME_DIFF_MICROSECOND, TIME_DIFF_MILLISECOND, TIME_DIFF_MINUTE,
    TIME_DIFF_SECOND, TRUNC_DAY, TRUNC_MONTH, TRUNC_QUARTER, TRUNC_WEEK, TRUNC_YEAR,
};
use crate::steps::_helpers::catalogue::variants::{
    ARRAY_CONTAINS, ARRAY_SIZE, VARIANT_OUTPUT, VARIANT_TEXT,
};
use crate::steps::models::Step;

/// Every registered step, each id once.
pub fn all_steps() -> &'static [Step] {
    &[
        ARRAY_SIZE,
        ARRAY_CONTAINS,
        VARIANT_OUTPUT,
        VARIANT_TEXT,
        ADD,
        SUBTRACT,
        MULTIPLY,
        DIVIDE,
        NUMBER_TO_FLOAT,
        FLOAT_SUM,
        CORR,
        REGR_R2,
        REGR_SLOPE,
        REGR_INTERCEPT,
        REGR_SXX,
        REGR_SXY,
        REGR_SYY,
        EPOCH_SECONDS,
        EPOCH_MILLISECONDS,
        EPOCH_MICROSECONDS,
        OFFSET_TEXT,
        COMPACT,
        COMPACT_ORDERED,
        UNCOMPACT,
        COMPACT_STRINGS,
        COMPACT_ORDERED_STRINGS,
        UNCOMPACT_STRINGS,
        DISK,
        DISK_STRINGS,
        NEXT_DAY,
        PREVIOUS_DAY,
        DATE_YEAR,
        DATE_QUARTER,
        DATE_MONTH,
        DATE_DAY,
        DATE_WEEK,
        DATE_YEAROFWEEK,
        DATE_DAYOFWEEK,
        DATE_DAYOFWEEKISO,
        DATE_DAYOFYEAR,
        TRUNC_YEAR,
        DIFF_YEAR,
        TRUNC_QUARTER,
        DIFF_QUARTER,
        TRUNC_MONTH,
        DIFF_MONTH,
        TRUNC_WEEK,
        DIFF_WEEK,
        TRUNC_DAY,
        DIFF_DAY,
        TIME_DIFF_HOUR,
        TIME_DIFF_MINUTE,
        TIME_DIFF_SECOND,
        TIME_DIFF_MILLISECOND,
        TIME_DIFF_MICROSECOND,
        FROM_PARTS,
        CHECK_AMOUNT,
        ADD_YEAR,
        ADD_QUARTER,
        ADD_MONTH,
        ADD_WEEK,
        ADD_DAY,
    ]
}

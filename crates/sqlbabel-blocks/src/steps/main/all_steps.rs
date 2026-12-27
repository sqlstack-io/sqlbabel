//! `all_steps`: every registered step.

use crate::steps::_helpers::auto_dates::{AUTO_DATE, TRY_AUTO_DATE};
use crate::steps::_helpers::moments::FLOAT_SUM;
use crate::steps::_helpers::numbers::{ADD, DIVIDE, MULTIPLY, NUMBER_TO_FLOAT, SUBTRACT};
use crate::steps::_helpers::variants::{ARRAY_CONTAINS, ARRAY_SIZE, VARIANT_OUTPUT, VARIANT_TEXT};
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
        AUTO_DATE,
        TRY_AUTO_DATE,
    ]
}

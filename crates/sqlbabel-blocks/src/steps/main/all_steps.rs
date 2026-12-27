//! `all_steps`: every registered step.

use crate::steps::_helpers::auto_dates::{AUTO_DATE, TRY_AUTO_DATE};
use crate::steps::_helpers::moments::{
    CORR, COVAR_POP, COVAR_SAMP, FLOAT_SUM, REGR_AVGX, REGR_AVGY, REGR_INTERCEPT, REGR_R2,
    REGR_SLOPE, REGR_SXX, REGR_SXY, REGR_SYY,
};
use crate::steps::_helpers::numbers::{ADD, DIVIDE, MULTIPLY, NUMBER_TO_FLOAT, SUBTRACT};
use crate::steps::_helpers::ordering::{ASC_FIRST, ASC_LAST, DESC_FIRST, DESC_LAST};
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
        CORR,
        COVAR_POP,
        COVAR_SAMP,
        REGR_AVGX,
        REGR_AVGY,
        REGR_R2,
        REGR_SLOPE,
        REGR_INTERCEPT,
        REGR_SXX,
        REGR_SXY,
        REGR_SYY,
        ASC_FIRST,
        ASC_LAST,
        DESC_FIRST,
        DESC_LAST,
    ]
}

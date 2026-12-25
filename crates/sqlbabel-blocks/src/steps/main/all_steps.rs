//! `all_steps`: every registered step.

use crate::steps::_helpers::numbers::{ADD, DIVIDE, MULTIPLY, SUBTRACT};
use crate::steps::_helpers::variants::{ARRAY_CONTAINS, ARRAY_SIZE};
use crate::steps::models::Step;

/// Every registered step, each id once.
pub fn all_steps() -> &'static [Step] {
    &[ARRAY_SIZE, ARRAY_CONTAINS, ADD, SUBTRACT, MULTIPLY, DIVIDE]
}

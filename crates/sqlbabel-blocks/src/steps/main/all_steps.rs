//! `all_steps`: every registered step.

use crate::steps::_helpers::variants::ARRAY_SIZE;
use crate::steps::models::Step;

/// Every registered step, each id once.
pub fn all_steps() -> &'static [Step] {
    &[ARRAY_SIZE]
}

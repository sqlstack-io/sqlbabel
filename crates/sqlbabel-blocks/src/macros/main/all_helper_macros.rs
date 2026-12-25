//! `all_helper_macros`: every registered helper macro.

use crate::macros::_helpers::registry::helper_macros;
use crate::macros::models::HelperMacro;

/// Every helper macro, with the body each version keeps once released.
pub fn all_helper_macros() -> [HelperMacro; 38] {
    helper_macros()
}

//! `canonical_column`: every value of one Arrow column as canonical values.

use arrow::array::Array;

use crate::values::_helpers::decode::column_values;
use crate::values::models::CanonicalValue;

/// The values of `array`, or why its Arrow type has no canonical form.
pub fn canonical_column(array: &dyn Array) -> Result<Vec<CanonicalValue>, String> {
    column_values(array)
}

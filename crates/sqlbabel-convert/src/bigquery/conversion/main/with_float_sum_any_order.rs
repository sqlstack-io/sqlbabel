//! `with_float_sum_any_order`: select the accumulation policy for one conversion.

use crate::bigquery::conversion::_helpers::support::float_order::replaced;

/// Allow DuckDB's own SUM and AVG when the caller accepts their possible change of value.
pub fn with_float_sum_any_order<T>(allowed: bool, convert: impl FnOnce() -> T) -> T {
    let _restore = replaced(allowed);
    convert()
}

//! `with_aggregate_options`: select the accumulation policy for one conversion.

use crate::bigquery::conversion::_helpers::support::aggregate_options::replaced;
use crate::bigquery::conversion::models::AggregateOptions;

/// Apply the caller's choices only while converting this script.
pub fn with_aggregate_options<T>(allowed: AggregateOptions, convert: impl FnOnce() -> T) -> T {
    let _restore = replaced(allowed);
    convert()
}

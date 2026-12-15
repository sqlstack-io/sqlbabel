//! `with_bigquery_options`: select the BigQuery conversion policy for one conversion.

use crate::bigquery::conversion::_helpers::support::bigquery_options::replaced;
use crate::bigquery::conversion::models::BigqueryOptions;

/// Apply the caller's choices only while converting this script.
pub fn with_bigquery_options<T>(allowed: BigqueryOptions, convert: impl FnOnce() -> T) -> T {
    let _restore = replaced(allowed);
    convert()
}

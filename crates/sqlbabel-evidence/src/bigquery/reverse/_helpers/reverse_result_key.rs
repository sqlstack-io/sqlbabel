//! `reverse_result_key`: the name of the BigQuery recording of one DuckDB case's conversion.

use crate::bigquery::reverse::constants::REVERSE_KEY_FORMAT;
use crate::results::main::content_sha256::content_sha256;

/// SHA-256 of the key format, the case reference and the converted SQL, so a changed conversion is unrecorded.
pub(crate) fn reverse_result_key(reference: &str, converted_sql: &str) -> String {
    content_sha256(format!("{REVERSE_KEY_FORMAT}\n{reference}\n{converted_sql}").as_bytes())
}

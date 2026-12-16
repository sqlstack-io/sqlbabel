//! The name of a target recording of a converted DuckDB case.

use crate::results::main::content_sha256::content_sha256;

/// SHA-256 of the key format, the case reference and the converted SQL, so a changed conversion is unrecorded.
pub(crate) fn reverse_result_key(format: &str, reference: &str, converted_sql: &str) -> String {
    content_sha256(format!("{format}\n{reference}\n{converted_sql}").as_bytes())
}

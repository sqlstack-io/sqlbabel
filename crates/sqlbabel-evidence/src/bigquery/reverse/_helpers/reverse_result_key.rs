//! `reverse_result_key`: the name of the BigQuery recording of one DuckDB case's conversion, and the script BigQuery records for it.

use crate::bigquery::reverse::constants::REVERSE_KEY_FORMAT;
use crate::results::main::content_sha256::content_sha256;

/// SHA-256 of the key format, the case reference and the converted SQL, so a changed conversion is unrecorded.
pub(crate) fn reverse_result_key(reference: &str, converted_sql: &str) -> String {
    content_sha256(format!("{REVERSE_KEY_FORMAT}\n{reference}\n{converted_sql}").as_bytes())
}

/// The script BigQuery records for a query conversion: its setup statements, such as temporary function definitions, then the query, joined by `;` and a line break; the query alone, keyed as before, when there is no setup.
pub(crate) fn recorded_script(setup: &[String], sql: &str) -> String {
    match setup.is_empty() {
        true => sql.to_owned(),
        false => format!("{};\n{sql}", setup.join(";\n")),
    }
}

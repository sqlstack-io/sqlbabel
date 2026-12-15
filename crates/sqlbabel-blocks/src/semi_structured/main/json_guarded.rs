//! `json_guarded`: JSON text as a VARIANT, raising where DuckDB might read it differently.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::macros::constants::{
    DATABRICKS_JSON_CHECKED_V1, DATABRICKS_JSON_CHECKED_V2, JSON_CHECKED_V2, JSON_CHECKED_V3,
};
use crate::semi_structured::_helpers::guarded::{guarded_read, guarded_whole_read};
use crate::semi_structured::models::{CheckedRead, JsonCheck};

/// Text as DuckDB `JSON`, raising where `check`'s reader may read it differently, a literal the fast check clears read by `json`.
pub fn json_guarded(sql: &str, trying: bool, check: JsonCheck<'_>, log: &ProvenanceLog) -> String {
    let (checked, reads) = match check {
        JsonCheck::Snowflake(reads) if trying => (JSON_CHECKED_V3, reads),
        JsonCheck::Snowflake(reads) => (JSON_CHECKED_V2, reads),
        JsonCheck::Jackson(reads) => (DATABRICKS_JSON_CHECKED_V1, reads),
        JsonCheck::JacksonArray => {
            let read = CheckedRead {
                checked: DATABRICKS_JSON_CHECKED_V2,
                sql,
                trying,
            };
            return guarded_whole_read(read, log);
        }
    };
    let read = CheckedRead {
        checked,
        sql,
        trying,
    };
    guarded_read(read, reads, log)
}

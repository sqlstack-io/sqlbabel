//! ARRAY_REMOVE_AT on a JSON array.

use sqlbabel_diagnostics::failures::constants::NOT_AN_ARRAY_ARGUMENT;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::arrays::_helpers::elements::{bound, elements, json_array, json_error};
use crate::arrays::constants::{JSON_ARRAY_REMOVE_AT, NOT_AN_ARRAY_MESSAGE};

/// Drop the zero-based position, counting negative positions from the end. An out-of-range index matches nothing.
pub fn json_array_remove_at(array: &str, position: &str, log: &ProvenanceLog) -> String {
    log.building_block(JSON_ARRAY_REMOVE_AT);
    let kept = json_array(&format!(
        "list_filter({}, lambda item, i: i - 1 <> CASE WHEN q['p'] < 0 THEN CAST(json_array_length(q['a']) AS BIGINT) + q['p'] ELSE q['p'] END)",
        elements("q['a']")
    ));
    bound(
        &format!("struct_pack(a := CAST({array} AS JSON), p := {position})"),
        "q",
        &format!(
            "CASE WHEN q['a'] IS NULL OR q['p'] IS NULL THEN NULL WHEN json_type(q['a']) <> 'ARRAY' THEN {} ELSE {kept} END",
            json_error(NOT_AN_ARRAY_ARGUMENT, NOT_AN_ARRAY_MESSAGE)
        ),
    )
}

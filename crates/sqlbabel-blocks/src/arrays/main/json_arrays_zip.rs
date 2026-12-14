//! ARRAYS_ZIP on JSON arrays.

use sqlbabel_diagnostics::failures::constants::NOT_AN_ARRAY_ARGUMENT;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::arrays::_helpers::elements::{bound, json_array, json_error};
use crate::arrays::constants::{JSON_ARRAYS_ZIP, NOT_AN_ARRAY_MESSAGE};

/// Build one object per position, retaining missing positions as JSON null fields.
pub fn json_arrays_zip(arrays: &[String], log: &ProvenanceLog) -> String {
    log.building_block(JSON_ARRAYS_ZIP);
    let fields = (1..=arrays.len())
        .map(|i| format!("'${i}', a[{i}][pos + 1]"))
        .collect::<Vec<_>>()
        .join(", ");
    let zipped = json_array(&format!(
        "list_transform(range(list_max(list_transform(a, lambda x: len(x)))), lambda pos: json_object({fields}))"
    ));
    let rows = bound(
        "list_transform(inputs, lambda x: json_extract(x, '$[*]'))",
        "a",
        &zipped,
    );
    bound(
        &format!("[{}]", arrays.join(", ")),
        "inputs",
        &format!(
            "CASE WHEN list_count(inputs) < len(inputs) THEN NULL WHEN list_contains(list_transform(inputs, lambda x: json_type(x) <> 'ARRAY'), TRUE) THEN {} ELSE {rows} END",
            json_error(NOT_AN_ARRAY_ARGUMENT, NOT_AN_ARRAY_MESSAGE)
        ),
    )
}

//! `json_object_delete`: OBJECT_DELETE of text keys.

use sqlbabel_diagnostics::failures::constants::VARIANT_NOT_CAST;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::semi_structured::constants::{JSON_OBJECT_DELETE, NOT_AN_OBJECT_MESSAGE};
use crate::variants::_helpers::objects::{
    bound, json_error, key_list, object_entries, sorted_object,
};

/// The object without `keys`, matched exactly; NULL or JSON null give NULL, a non-object raises.
pub fn json_object_delete(sql: &str, keys: &[String], log: &ProvenanceLog) -> String {
    log.building_block(JSON_OBJECT_DELETE);
    bound(
        &format!("struct_pack(o := {sql}, k := {})", key_list(keys)),
        "p",
        &format!(
            "(CASE WHEN p['o'] IS NULL OR json_type(p['o']) = 'NULL' THEN NULL WHEN json_type(p['o']) <> 'OBJECT' THEN {} ELSE {} END)",
            json_error(VARIANT_NOT_CAST, NOT_AN_OBJECT_MESSAGE),
            sorted_object(&format!(
                "list_filter({}, lambda e: NOT list_contains(p['k'], e['key']))",
                object_entries("p['o']")
            ))
        ),
    )
}

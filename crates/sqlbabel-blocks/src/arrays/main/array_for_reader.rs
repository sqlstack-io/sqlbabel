//! `array_for_reader`: direct array construction for null-aware consumers.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::arrays::_helpers::elements::bound;
use crate::semi_structured::constants::JSON_ARRAY_CONSTRUCT;

/// Resolve undefined elements before serialising, while SQL NULL and JSON null still differ.
pub fn array_for_reader(values: &[String], flatten: bool, log: &ProvenanceLog) -> String {
    log.building_block(JSON_ARRAY_CONSTRUCT);
    let body = if flatten {
        "CASE WHEN len(a) <> list_count(a) THEN NULL ELSE to_json(a) END"
    } else {
        "to_json(list_filter(a, lambda e: e IS NOT NULL))"
    };
    bound(
        &format!("CAST([{}] AS JSON[])", values.join(", ")),
        "a",
        body,
    )
}

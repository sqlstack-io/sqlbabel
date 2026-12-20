//! `json_order_key`: a JSON-held VARIANT's sort key, in ARRAY_SORT's recorded order of kinds.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::arrays::constants::JSON_ORDER_KEY;
use crate::macros::constants::VARIANT_ORDER_V1;
use crate::macros::main::helper_call::helper_call;
use crate::raises::constants::UNIDENTIFIED_SITE;

/// Compare within a container kind only when more than one distinct value can occur.
pub fn json_order_key(value: &str, compare: &str, log: &ProvenanceLog) -> String {
    log.building_block(JSON_ORDER_KEY);
    helper_call(VARIANT_ORDER_V1, &[UNIDENTIFIED_SITE, value, compare])
}

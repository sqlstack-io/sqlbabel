//! `exact_float_average`: divide an order-independent sum by its non-NULL count.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::floats::_helpers::sums::guarded_sum;
use crate::floats::constants::EXACT_FLOAT_SUM;

/// Raise for an order-dependent total before it can affect a comparison or grouping key.
pub fn exact_float_average(value: &str, over: &str, log: &ProvenanceLog) -> String {
    log.building_block(EXACT_FLOAT_SUM);
    let total = guarded_sum(value, "", over, "an AVG of FLOAT values");
    format!("({total} / nullif(count({value}){over}, 0))")
}

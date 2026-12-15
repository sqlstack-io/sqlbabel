//! `exact_float_sum`: SUM of FLOAT where every order of addition gives one value, else a raise.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::floats::_helpers::sums::guarded_sum;
use crate::floats::constants::EXACT_FLOAT_SUM;

/// `sum(distinct value) over` where every order of addition agrees exactly; otherwise raising.
pub fn exact_float_sum(value: &str, distinct: &str, over: &str, log: &ProvenanceLog) -> String {
    log.building_block(EXACT_FLOAT_SUM);
    guarded_sum(value, distinct, over, "a FLOAT sum")
}

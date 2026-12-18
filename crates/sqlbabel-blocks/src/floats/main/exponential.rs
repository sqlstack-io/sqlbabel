//! `exponential`: EXP as a double, including overflow to positive infinity.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::floats::constants::EXPONENTIAL;

/// EXP overflows to infinity and underflows to zero in both engines.
pub fn exponential(value: &str, log: &ProvenanceLog) -> String {
    log.building_block(EXPONENTIAL);
    format!("exp(CAST({value} AS DOUBLE))")
}

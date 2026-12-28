//! Covariance uses the FLOAT operands for arithmetic and the original numbers for NULL tests.

use crate::floats::main::summed::summed;
use crate::steps::_helpers::catalogue::moments::{COVAR_POP, COVAR_SAMP};
use crate::steps::_helpers::sites::marking::{closed, opened};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

/// Mark the casts where the sums consume them. NUMBER to FLOAT preserves nullness.
pub fn marked_covariance(
    population: bool,
    operands: [&str; 3],
    originals: (&str, &str),
    log: &ProvenanceLog,
) -> Result<String, String> {
    let (step, name) = if population {
        (COVAR_POP, "COVAR_POP")
    } else {
        (COVAR_SAMP, "COVAR_SAMP")
    };
    let (site, args) = opened(&step, &operands, &[], log)?;
    let sql = summed(name, &args, Some(originals), log)?;
    Ok(closed(site, &sql, log))
}

//! Covariance and means over complete DuckDB pairs with order-independent sums.

use crate::floats::_helpers::sums::guarded_sum;
use crate::floats::constants::PAIR_SUMS;
use crate::floats::main::pair_sums::pair_sums;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

/// Build one pair step, including its internal guarded sums.
pub(crate) fn summed(
    name: &str,
    operands: &[String],
    originals: Option<(&str, &str)>,
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [x, y, over] = operands else {
        return Err("a pair statistic takes two coordinates and a window".to_owned());
    };
    log.building_block(PAIR_SUMS);
    Ok(pair_sums(
        name,
        ((x, y), originals.unwrap_or((x, y)), over),
        ("DOUBLE", |a: &str, op, b: &str| format!("{a} {op} {b}")),
        |value| guarded_sum(value, "", over, "a FLOAT sum"),
    ))
}

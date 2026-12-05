//! `double_written`: a FLOAT held at the root of a VARIANT, as Snowflake writes it as JSON.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::held::_helpers::guards::bound;
use crate::held::constants::{HELD_DOUBLE_FORMAT, VARIANT_WRITTEN};

/// A double `variant_double_leaf` held at a VARIANT's root, as `%.15e`, `NaN` or `[-]Infinity`.
pub fn double_written(sql: &str, log: &ProvenanceLog) -> String {
    log.building_block(VARIANT_WRITTEN);
    bound(
        &format!("CAST(CAST({sql} AS JSON) AS DOUBLE)"),
        "written_double",
        &format!(
            "(CASE WHEN isnan(written_double) THEN 'NaN' WHEN written_double = 'inf' THEN 'Infinity' \
             WHEN written_double = '-inf' THEN '-Infinity' \
             ELSE printf('{HELD_DOUBLE_FORMAT}', written_double) END)"
        ),
    )
}

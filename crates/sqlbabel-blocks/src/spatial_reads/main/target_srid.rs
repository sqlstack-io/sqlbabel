//! `target_srid`: the reader's refusal of transform targets other than Web Mercator.

use crate::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::UNSUPPORTED_SRID;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;

/// A transform to a reference other than Web Mercator raises Snowflake's error or stays outside the domain.
pub fn target_srid(shape: &str, target: &str, guard: &str) -> String {
    let invalid = raised(&tagged_message(UNSUPPORTED_SRID, "Unsupported target SRID"));
    format!(
        "list_transform([row({shape},{target})],lambda pair: CASE WHEN pair[1] IS NULL OR pair[2] IS NULL THEN NULL \
                 WHEN pair[1]['srid']=4326 AND pair[2] BETWEEN 100000 AND 2147483647 THEN CAST({invalid} AS VARCHAR) ELSE CAST({guard} AS VARCHAR) END)[1]"
    )
}

//! `split_to_rows`: SPLIT_TO_TABLE's rows for a text, as a DuckDB subquery.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::text::constants::SPLIT_TO_ROWS;

/// An empty delimiter keeps the text whole. Either NULL argument gives no rows.
pub fn split_to_rows(
    text: &str,
    delimiter: &str,
    known_nonempty: bool,
    log: &ProvenanceLog,
) -> String {
    log.building_block(SPLIT_TO_ROWS);
    let parts = if known_nonempty {
        format!("string_split({text}, {delimiter})")
    } else {
        format!(
            "list_transform([row({text}, {delimiter})], lambda pair: CASE \
            WHEN pair[1] IS NULL OR pair[2] IS NULL THEN NULL WHEN pair[2] = '' THEN [pair[1]] \
            ELSE string_split(pair[1], pair[2]) END)[1]"
        )
    };
    format!(
        "SELECT CAST(generate_subscripts(_SPLIT_INPUT.parts, 1) AS DECIMAL(38,0)) AS \"INDEX\", \
         unnest(_SPLIT_INPUT.parts) AS \"VALUE\" \
         FROM (SELECT {parts} AS parts) AS _SPLIT_INPUT"
    )
}

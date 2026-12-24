//! Web Mercator coordinates of a decoded point, and the reader's refusal of other targets.

use crate::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::UNSUPPORTED_SRID;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;

/// Web Mercator on the WGS84 semimajor axis. Keep integer inputs away from the polar cutoff.
pub fn mercator(reader: &str, explicit: bool, guard: &str) -> Option<String> {
    let srid = if explicit { "IN (0,4326)" } else { "= 4326" };
    let value = match reader {
        "ST_X" => "6378137 * radians(p[1][1])",
        "ST_Y" => "6378137 * asinh(tan(radians(p[1][2])))",
        "ST_SRID" | "IS_NULL" => "3857",
        _ => return None,
    };
    Some(format!(
        "CASE WHEN g['srid'] {srid} AND starts_with(w,'POINT(') AND abs(p[1][1]) <= 180 AND abs(p[1][2]) <= 85 THEN {value} ELSE {guard} END"
    ))
}

/// A transform to a reference other than Web Mercator raises Snowflake's error or stays outside the domain.
pub fn target_srid(shape: &str, target: &str, guard: &str) -> String {
    let invalid = raised(&tagged_message(UNSUPPORTED_SRID, "Unsupported target SRID"));
    format!(
        "list_transform([row({shape},{target})],lambda pair: CASE WHEN pair[1] IS NULL OR pair[2] IS NULL THEN NULL \
                 WHEN pair[1]['srid']=4326 AND pair[2] BETWEEN 100000 AND 2147483647 THEN CAST({invalid} AS VARCHAR) ELSE CAST({guard} AS VARCHAR) END)[1]"
    )
}

//! The ordering key for JSON-held VARIANTs.

use crate::arrays::constants::{ARRAY_SORT_ORDER, EXACT_DOUBLE_LIMIT, SORT_KIND_ORDER};
use crate::macros::constants::{COMPARE_PARAMETER, SITE_PARAMETER, VALUE_PARAMETER};
use crate::raises::main::site_raised::site_raised;

/// Keep integers exact and compare containers without ordering their serialized JSON.
pub(crate) fn order_body() -> String {
    let mut ranks: Vec<String> = Vec::new();
    for (rank, kinds) in SORT_KIND_ORDER.iter().enumerate() {
        for kind in *kinds {
            ranks.push(format!("WHEN '{kind}' THEN {rank}"));
        }
    }
    let unordered = site_raised(
        &format!(
            "{ARRAY_SORT_ORDER}: unsupported VARIANT container comparison or fractional number at or beyond {EXACT_DOUBLE_LIMIT}"
        ),
        SITE_PARAMETER,
        None,
    );
    let ranks = ranks.join(" ");
    format!(
        "list_transform([CAST({VALUE_PARAMETER} AS JSON)], lambda ok: CASE WHEN ok IS NULL THEN NULL \
         ELSE struct_pack(r := CASE WHEN (json_type(ok) = 'DOUBLE' \
         AND abs(CAST(ok AS DOUBLE)) >= {EXACT_DOUBLE_LIMIT}) \
         THEN {unordered} ELSE CAST(CASE json_type(ok) {ranks} END AS INTEGER) END, \
         b := CASE WHEN json_type(ok) = 'BOOLEAN' THEN CAST(ok AS BOOLEAN) END, \
         n := CASE WHEN json_type(ok) IN ('UBIGINT', 'BIGINT', 'DOUBLE') THEN CAST(ok AS DOUBLE) END, \
         i := CASE WHEN json_type(ok) IN ('UBIGINT', 'BIGINT') THEN CAST(ok AS HUGEINT) END, \
         s := CASE WHEN json_type(ok) = 'VARCHAR' THEN json_extract_string(ok, '$') END, \
         o := CASE WHEN {COMPARE_PARAMETER} AND json_type(ok) = 'OBJECT' THEN \
         CASE WHEN len(json_keys(ok)) > 1 THEN {unordered} ELSE \
         list_transform(json_keys(ok), lambda k: create_sort_key(k, 'DESC NULLS LAST')) END END, \
         v := CASE WHEN {COMPARE_PARAMETER} AND json_type(ok) = 'OBJECT' THEN \
         list_transform(json_extract(ok, '$.*'), lambda v: CASE WHEN json_type(v) IN ('UBIGINT', 'BIGINT') \
         THEN CAST(v AS HUGEINT) ELSE {unordered} END) END, \
         a := CASE WHEN {COMPARE_PARAMETER} AND json_type(ok) = 'ARRAY' THEN \
         list_transform(json_extract(ok, '$[*]'), lambda e: struct_pack(\
         r := CASE WHEN json_type(e) IN ('ARRAY', 'OBJECT', 'DOUBLE') THEN {unordered} \
         ELSE CASE json_type(e) {ranks} END END, \
         b := CASE WHEN json_type(e) = 'BOOLEAN' THEN CAST(e AS BOOLEAN) END, \
         i := CASE WHEN json_type(e) IN ('UBIGINT', 'BIGINT') THEN CAST(e AS HUGEINT) END, \
         s := CASE WHEN json_type(e) = 'VARCHAR' THEN json_extract_string(e, '$') END)) END) END)[1]"
    )
}

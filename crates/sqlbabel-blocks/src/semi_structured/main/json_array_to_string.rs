//! `json_array_to_string`: ARRAY_TO_STRING of a VARIANT array.

use sqlbabel_diagnostics::failures::constants::{NOT_AN_ARRAY_ARGUMENT, VARIANT_NOT_CAST};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::raises::main::raised::raised;
use crate::semi_structured::_helpers::guards::bound;
use crate::semi_structured::_helpers::writing::{Root, sorted_text};
use crate::semi_structured::constants::{
    ARRAY_ELEMENT_NOT_TEXT_MESSAGE, JSON_ARRAY_TO_STRING, NOT_AN_ARRAY_ARGUMENT_MESSAGE,
};

/// The elements joined by `separator`: strings as text, other values as Snowflake writes JSON.
pub fn json_array_to_string((sql, separator): (&str, &str), log: &ProvenanceLog) -> String {
    log.building_block(JSON_ARRAY_TO_STRING);
    let elements = "json_extract(p[1], '$[*]')";
    bound(
        &format!("row({sql}, {separator})"),
        "p",
        &format!(
            "(CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL \
             WHEN json_type(p[1]) <> 'ARRAY' THEN CAST({} AS VARCHAR) \
             WHEN list_contains(list_transform({elements}, lambda e: json_type(e)), 'NULL') \
             THEN CAST({} AS VARCHAR) \
             ELSE coalesce(list_aggr(list_transform({elements}, lambda e, i: \
             (CASE WHEN i = 1 THEN '' ELSE p[2] END) || CASE \
             WHEN json_type(e) = 'VARCHAR' THEN json_extract_string(e, '$') \
             ELSE {written} END), 'string_agg', ''), '') END)",
            raised(&tagged_message(
                NOT_AN_ARRAY_ARGUMENT,
                NOT_AN_ARRAY_ARGUMENT_MESSAGE
            )),
            raised(&tagged_message(
                VARIANT_NOT_CAST,
                ARRAY_ELEMENT_NOT_TEXT_MESSAGE
            )),
            written = sorted_text("e", Root::Json),
        ),
    )
}

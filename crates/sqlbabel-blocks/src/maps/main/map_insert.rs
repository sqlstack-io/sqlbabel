//! `map_insert`: MAP_INSERT of one text key and whole-number value.

use sqlbabel_diagnostics::failures::constants::{NULL_MAP_VALUE, OBJECT_KEY_EXISTS};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;

use crate::raises::main::raised::raised;

/// `map` with `value` at `key`; NULL for a NULL key, raising for a NULL value or, unless `update`, a present key.
pub fn map_insert(map: &str, key: &str, value: &str, update: &str) -> String {
    let null = raised(&tagged_message(
        NULL_MAP_VALUE,
        "NULL value in non-nullable map",
    ));
    let duplicate = raised(&tagged_message(OBJECT_KEY_EXISTS, "Duplicate field key"));
    format!(
        "list_transform([({map}, {key}, {value})], lambda entry: CASE \
        WHEN entry[2] IS NULL THEN NULL \
        WHEN entry[3] IS NULL THEN CAST({null} AS MAP(VARCHAR, DECIMAL(38,0))) \
        WHEN NOT {update} AND map_contains(entry[1], entry[2]) THEN CAST({duplicate} AS MAP(VARCHAR, DECIMAL(38,0))) \
        ELSE map_concat(entry[1], map([entry[2]], [entry[3]])) END)[1]"
    )
}

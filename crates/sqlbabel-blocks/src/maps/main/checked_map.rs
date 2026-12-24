//! `checked_map`: MAP_CONSTRUCT, dropping NULL keys and raising on a repeated key.

use sqlbabel_diagnostics::failures::constants::OBJECT_KEY_EXISTS;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;

use crate::raises::main::raised::raised;

/// The map of `entries`, `(key, value)` tuples of the map `types`, raising when a key repeats.
pub fn checked_map(entries: &str, types: &str) -> String {
    let error = raised(&tagged_message(OBJECT_KEY_EXISTS, "Duplicate field key"));
    format!(
        "list_transform([list_filter([{entries}], lambda pair: pair[1] IS NOT NULL)], \
        lambda pairs: CASE WHEN list_unique(list_transform(pairs, lambda pair: pair[1])) < len(pairs) \
        THEN CAST({error} AS MAP({types})) ELSE map_from_entries(pairs) END)[1]"
    )
}

//! `remove_stale`: removing pending files no unrecorded case names.

use std::collections::BTreeSet;
use std::path::Path;

use crate::constants::{CASE_HASH_LENGTH, METADATA_EXTENSION};
use crate::errors::EvidenceError;

/// Removes every pending file in `out` that `wanted` does not name, returning how many.
pub(crate) fn remove_stale(out: &Path, wanted: &BTreeSet<String>) -> Result<usize, EvidenceError> {
    let entries = std::fs::read_dir(out)
        .map_err(|error| EvidenceError::Io(format!("{}: {error}", out.display())))?;
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let is_pending_file = path
            .extension()
            .is_some_and(|extension| extension == METADATA_EXTENSION)
            && stem.len() == CASE_HASH_LENGTH
            && stem.chars().all(|character| character.is_ascii_hexdigit());
        if is_pending_file && !wanted.contains(&name) {
            std::fs::remove_file(entry.path())
                .map_err(|error| EvidenceError::Io(format!("{name}: {error}")))?;
            removed += 1;
        }
    }
    Ok(removed)
}

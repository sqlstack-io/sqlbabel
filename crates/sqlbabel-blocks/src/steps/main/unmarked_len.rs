//! `unmarked_len`: the length of SQL without its step markers.

use crate::steps::constants::{MARKER_CLOSE, MARKER_OPEN};

/// The length of `sql` without its step markers, the length the text has once its sites are read.
pub fn unmarked_len(sql: &str) -> usize {
    let mut length = 0;
    let mut inside = false;
    for c in sql.chars() {
        match (inside, c) {
            (false, MARKER_OPEN) => inside = true,
            (true, MARKER_CLOSE) => inside = false,
            (false, _) => length += c.len_utf8(),
            (true, _) => {}
        }
    }
    length
}

//! Whether the zone functions converted on this thread may read a region name by DuckDB's zone rules.

use std::cell::Cell;

thread_local! {
    static ZONE_RULES: Cell<bool> = const { Cell::new(true) };
}

/// Restores the setting it replaced when dropped, so a panic during a conversion leaves none behind.
pub(crate) struct Restore(bool);

impl Drop for Restore {
    fn drop(&mut self) {
        ZONE_RULES.with(|rules| rules.set(self.0));
    }
}

/// Sets whether region names are read by DuckDB's zone rules until the returned guard drops.
pub(crate) fn replaced(allowed: bool) -> Restore {
    Restore(ZONE_RULES.with(|rules| rules.replace(allowed)))
}

/// Whether region names are read by DuckDB's zone rules now: true unless [`replaced`] set otherwise.
pub(crate) fn allowed() -> bool {
    ZONE_RULES.with(Cell::get)
}

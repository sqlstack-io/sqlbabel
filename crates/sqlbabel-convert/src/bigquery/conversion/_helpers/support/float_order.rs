//! The current script's choice of accumulation order, scoped like Databricks zone rules.

use std::cell::Cell;

thread_local! {
    static ANY_ORDER: Cell<bool> = const { Cell::new(false) };
}

/// Restore the outer conversion's choice even when a conversion unwinds.
pub(crate) struct Restore(bool);

impl Drop for Restore {
    fn drop(&mut self) {
        ANY_ORDER.set(self.0);
    }
}

/// Set the choice until the returned guard drops.
pub(crate) fn replaced(allowed: bool) -> Restore {
    Restore(ANY_ORDER.replace(allowed))
}

/// Whether this conversion may emit an unguarded floating sum or average.
pub(crate) fn allowed() -> bool {
    ANY_ORDER.get()
}

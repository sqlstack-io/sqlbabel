//! Aggregate allowances scoped to the current script.

use crate::bigquery::conversion::models::AggregateOptions;
use std::cell::Cell;

thread_local! {
    static OPTIONS: Cell<AggregateOptions> = Cell::default();
}

/// Restore the outer conversion's choice even when a conversion unwinds.
pub(crate) struct Restore(AggregateOptions);

impl Drop for Restore {
    fn drop(&mut self) {
        OPTIONS.set(self.0);
    }
}

/// Set the choice until the returned guard drops.
pub(crate) fn replaced(allowed: AggregateOptions) -> Restore {
    Restore(OPTIONS.replace(allowed))
}

/// The allowances in effect for this conversion.
pub(crate) fn current() -> AggregateOptions {
    OPTIONS.get()
}

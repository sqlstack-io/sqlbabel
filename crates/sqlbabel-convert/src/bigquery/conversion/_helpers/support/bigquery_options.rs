//! BigQuery allowances scoped to the current script.

use crate::bigquery::conversion::models::BigqueryOptions;
use std::cell::Cell;

thread_local! {
    static OPTIONS: Cell<BigqueryOptions> = Cell::default();
}

/// Restore the outer conversion's choice even when a conversion unwinds.
pub(crate) struct Restore(BigqueryOptions);

impl Drop for Restore {
    fn drop(&mut self) {
        OPTIONS.set(self.0);
    }
}

/// Set the choice until the returned guard drops.
pub(crate) fn replaced(allowed: BigqueryOptions) -> Restore {
    Restore(OPTIONS.replace(allowed))
}

/// The allowances in effect for this conversion.
pub(crate) fn current() -> BigqueryOptions {
    OPTIONS.get()
}

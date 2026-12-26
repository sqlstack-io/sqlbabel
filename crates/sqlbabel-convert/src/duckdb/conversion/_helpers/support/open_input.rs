//! Whether the conversion running on this thread may read the values of its closed inputs.

use std::cell::Cell;

thread_local! {
    /// Set while a conversion translates its closed inputs as any rows of their types.
    static OPEN: Cell<bool> = const { Cell::new(false) };
}

/// Restores the setting it replaced when dropped, so a panic inside an open conversion cannot leave it set.
struct Restore(bool);

impl Drop for Restore {
    fn drop(&mut self) {
        OPEN.with(|open| open.set(self.0));
    }
}

/// Whether the writer must translate the query's inline input rows, and a setup's closed tables, as any rows of their types: it may then read no value, nullness, order or size from them.
pub(crate) fn input_open() -> bool {
    OPEN.with(Cell::get)
}

/// Runs `run` with open input set on this thread.
pub(crate) fn opened<T>(run: impl FnOnce() -> T) -> T {
    let _restore = Restore(OPEN.with(|open| open.replace(true)));
    run()
}

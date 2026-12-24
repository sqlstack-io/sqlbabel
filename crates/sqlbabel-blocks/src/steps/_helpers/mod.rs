//! Marking and reading step markers.

pub(crate) mod markers;
/// Marking sites: readers call it once a step is registered, so until then only the tests do.
#[cfg(test)]
pub(crate) mod marking;

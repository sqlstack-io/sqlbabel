//! Report type aliases.

use crate::check::models::ReleaseNote;

/// The releases one kind of note names for a case.
pub(crate) type ReleasesOf = fn(&ReleaseNote) -> Vec<&String>;

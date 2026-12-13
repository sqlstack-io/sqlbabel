//! Results type aliases.

use std::collections::{BTreeMap, BTreeSet};

/// The forms each statement matching only within ULPs or within an estimate is charged to, by reference.
pub(crate) type ChargedForms<'a> = BTreeMap<&'a str, BTreeSet<String>>;

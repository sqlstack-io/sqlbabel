//! Results type aliases.

use std::collections::{BTreeMap, BTreeSet};

use crate::results::models::ObligationState;

/// The forms each statement matching only within ULPs or within an estimate is charged to, by reference.
pub(crate) type ChargedForms<'a> = BTreeMap<&'a str, BTreeSet<String>>;

/// Each obligation's state, and each declared refusal's credited cited cases.
pub(crate) type ObligationStates = (
    BTreeMap<String, ObligationState>,
    BTreeMap<String, BTreeSet<String>>,
);

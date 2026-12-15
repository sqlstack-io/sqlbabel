//! Resolve the wildcard after combining a project's choices with the caller's.

use std::collections::BTreeMap;

use crate::config::constants::ALLOW_ALL;
use crate::policy::constants::PROJECT_UDF;
use crate::policy::models::Policy;

/// Leave named vetoes in place. Only a Python runtime can provide project functions.
pub fn expand_allow(mut allow: BTreeMap<String, bool>, policy: &Policy) -> BTreeMap<String, bool> {
    if allow.remove(ALLOW_ALL) == Some(true) {
        for name in policy
            .divergences
            .keys()
            .filter(|name| name.as_str() != PROJECT_UDF)
        {
            allow.entry(name.clone()).or_insert(true);
        }
    }
    allow
}

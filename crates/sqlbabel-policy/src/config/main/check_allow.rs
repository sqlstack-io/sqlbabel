//! `check_allow`: known differences a caller allows or refuses, checked against the dialects' policies.

use std::collections::{BTreeMap, BTreeSet};

use crate::config::constants::ALLOW_ALL;
use crate::policy::constants::{PROJECT_UDF, REMOVED_DIFFERENCES};
use crate::policy::main::nearest_name::nearest_name;
use crate::policy::models::Policy;

/// Refuse names in `allow`, written in `table`, that none of `policies` knows, saying to delete a removed one, and `project_udf`, which `runtime_fix` allows.
pub fn check_allow(
    allow: &BTreeMap<String, bool>,
    policies: &[&Policy],
    (table, runtime_fix): (&str, &str),
) -> Result<(), String> {
    let known: BTreeSet<&str> = policies
        .iter()
        .flat_map(|policy| policy.divergences.keys())
        .map(String::as_str)
        .collect();
    let runtime = allow
        .contains_key(PROJECT_UDF)
        .then(|| format!("{table} cannot allow `{PROJECT_UDF}`: {runtime_fix}"));
    let problems: Vec<String> = allow
        .keys()
        .filter(|name| name.as_str() != ALLOW_ALL && !known.contains(name.as_str()))
        .map(|name| {
            if REMOVED_DIFFERENCES.contains(&name.as_str()) {
                return format!(
                    "{table} names `{name}`, a known difference that was removed: delete the key"
                );
            }
            match nearest_name(name, known.iter().copied()) {
                Some(near) => {
                    format!("{table} names no known difference `{name}`; did you mean `{near}`?")
                }
                None => format!(
                    "{table} names no known difference `{name}`; `sqlbabel explain \
                     --differences` lists them"
                ),
            }
        })
        .chain(runtime)
        .collect();
    match problems.is_empty() {
        true => Ok(()),
        false => Err(problems.join("; ")),
    }
}

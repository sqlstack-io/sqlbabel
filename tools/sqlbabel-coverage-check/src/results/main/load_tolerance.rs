//! `load_tolerance`: the constructs a policy's divergences let differ within ULPs.

use std::collections::BTreeSet;
use std::path::Path;

use crate::formats::main::content_sha256::content_sha256;
use crate::results::constants::TOLERANCE_KEYS;

/// The constructs of every divergence in the policy at `path` that sets a ULP tolerance, and the file's SHA-256, or every problem: a divergence setting one must name its constructs.
pub fn load_tolerance(path: &Path) -> Result<(BTreeSet<String>, String), Vec<String>> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| vec![format!("{}: {error}", path.display())])?;
    let policy: toml::Table =
        toml::from_str(&text).map_err(|error| vec![format!("{}: {error}", path.display())])?;
    let mut constructs: BTreeSet<String> = BTreeSet::new();
    let mut problems: Vec<String> = Vec::new();
    let divergences = policy.get("divergences").and_then(toml::Value::as_table);
    for (id, divergence) in divergences.into_iter().flatten() {
        let named = tolerant_constructs(divergence);
        if named.as_ref().is_some_and(Vec::is_empty) {
            problems.push(format!(
                "{}: divergence {id} sets a ULP tolerance but names no constructs",
                path.display()
            ));
        }
        constructs.extend(named.into_iter().flatten());
    }
    match problems.is_empty() {
        true => Ok((constructs, content_sha256(text.as_bytes()))),
        false => Err(problems),
    }
}

/// The constructs `divergence` names when it sets a ULP tolerance, or nothing when it sets none.
fn tolerant_constructs(divergence: &toml::Value) -> Option<Vec<String>> {
    let divergence = divergence.as_table()?;
    TOLERANCE_KEYS
        .iter()
        .any(|key| divergence.contains_key(*key))
        .then(|| {
            divergence
                .get("constructs")
                .and_then(toml::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(toml::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
}

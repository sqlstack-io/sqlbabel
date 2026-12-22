//! `load_tolerance`: the constructs a policy's divergences let differ within ULPs or an estimate's bound.

use std::collections::BTreeSet;
use std::path::Path;

use crate::formats::constants::SNOWFLAKE_DIALECT;
use crate::formats::main::content_sha256::content_sha256;
use crate::results::constants::{CLICKHOUSE_TARGET, DATABRICKS_TARGET, TOLERANCE_KEYS};
use crate::results::models::ResultsPolicy;

/// The constructs of every divergence in the policy at `path` that sets a ULP tolerance or is an estimate, those of the estimates alone, and the file's SHA-256, or every problem: such a divergence must name its constructs.
pub fn load_tolerance(path: &Path) -> Result<ResultsPolicy, Vec<String>> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| vec![format!("{}: {error}", path.display())])?;
    let policy: toml::Table =
        toml::from_str(&text).map_err(|error| vec![format!("{}: {error}", path.display())])?;
    let (constructs, estimates, problems) = tolerant_divergences(path, &policy);
    let target_directory = match policy.get("duckdb_target").and_then(toml::Value::as_str) {
        Some(CLICKHOUSE_TARGET) => Some(CLICKHOUSE_TARGET),
        Some(DATABRICKS_TARGET) => Some(DATABRICKS_TARGET),
        Some(SNOWFLAKE_DIALECT) => Some(SNOWFLAKE_DIALECT),
        _ => None,
    };
    match problems.is_empty() {
        true => Ok(ResultsPolicy {
            constructs,
            estimates,
            digest: content_sha256(text.as_bytes()),
            target_directory,
        }),
        false => Err(problems),
    }
}

/// The constructs of every divergence in `policy` that sets a ULP tolerance or is an estimate, those of the estimates alone, and a problem for each such divergence naming no constructs.
fn tolerant_divergences(
    path: &Path,
    policy: &toml::Table,
) -> (BTreeSet<String>, BTreeSet<String>, Vec<String>) {
    let mut constructs: BTreeSet<String> = BTreeSet::new();
    let mut estimates: BTreeSet<String> = BTreeSet::new();
    let mut problems: Vec<String> = Vec::new();
    let divergences = policy.get("divergences").and_then(toml::Value::as_table);
    for (id, divergence) in divergences.into_iter().flatten() {
        let named = tolerant_constructs(divergence);
        if named.as_ref().is_some_and(|(names, _)| names.is_empty()) {
            problems.push(format!(
                "{}: divergence {id} sets a ULP tolerance or an estimate but names no constructs",
                path.display()
            ));
        }
        if let Some((names, true)) = &named {
            estimates.extend(names.iter().cloned());
        }
        constructs.extend(named.into_iter().flat_map(|(names, _)| names));
    }
    (constructs, estimates, problems)
}

/// The constructs `divergence` names when it sets a ULP tolerance or is an estimate, with whether it is an estimate, or nothing otherwise.
fn tolerant_constructs(divergence: &toml::Value) -> Option<(Vec<String>, bool)> {
    let divergence = divergence.as_table()?;
    let estimate = divergence.get("estimate").and_then(toml::Value::as_bool) == Some(true);
    (estimate
        || TOLERANCE_KEYS
            .iter()
            .any(|key| divergence.contains_key(*key)))
    .then(|| {
        let names: Vec<String> = divergence
            .get("constructs")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
            .map(str::to_owned)
            .collect();
        (names, estimate)
    })
}

//! Select the newest proof without letting a broken revision expose an older proof.

use std::path::{Path, PathBuf};

use crate::steps::_helpers::hashes::file_sha256;
use crate::steps::_helpers::proven::proven;
use crate::steps::constants::{INPUTS_FILE, RUNS_FILE};
use crate::steps::models::ProofRevision;

/// Resolve consecutive revisions under the append-only `receipts` directory, checking every superseded input hash and seal.
pub fn proof_directory(root: &Path, step: &str, writer: &str) -> Result<PathBuf, String> {
    let revisions = root.join("receipts");
    match revisions.symlink_metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if step.starts_with("snowflake.metric_") {
                proven(root, (step, writer))?;
            }
            return Ok(root.to_owned());
        }
        Err(error) => return Err(error.to_string()),
        Ok(metadata) if !metadata.is_dir() => {
            return Err("invalid proof revision directory".to_owned());
        }
        Ok(_) => (),
    }
    latest_revision(root, &revisions, step, writer)
}

fn latest_revision(
    root: &Path,
    revisions: &Path,
    step: &str,
    writer: &str,
) -> Result<PathBuf, String> {
    let mut active = root.to_owned();
    let entries = std::fs::read_dir(revisions).map_err(|error| error.to_string())?;
    for (index, entry) in entries.enumerate() {
        if !entry
            .and_then(|item| item.file_type())
            .map_err(|error| error.to_string())?
            .is_dir()
        {
            return Err("invalid proof revision directory".to_owned());
        }
        let next = revisions.join((index + 1).to_string());
        let metadata = std::fs::read(next.join("revision.json"))
            .map_err(|error| format!("{}: {error}", next.display()))?;
        let revision: ProofRevision =
            serde_json::from_slice(&metadata).map_err(|e| e.to_string())?;
        if revision.reason.trim().is_empty() || revision.reason.contains(['\r', '\n']) {
            return Err("a proof revision needs a one-line reason".to_owned());
        }
        if revision.supersedes != file_sha256(&active, INPUTS_FILE)? {
            return Err("proof revision does not match the previous inputs".to_owned());
        }
        let receipt = proven(&next, (step, writer))?;
        if index == 0 {
            proven(root, (step, writer))?;
        }
        file_sha256(&next, "run.json")?;
        file_sha256(&next, "writer.run.sql")?;
        for k in 0..receipt.mutations.len() {
            file_sha256(&next, &format!("mutation-{k}.run.sql"))?;
        }
        if !receipt.runs.is_empty() {
            file_sha256(&next, RUNS_FILE)?;
        }
        active = next;
    }
    if active == root {
        return Err("missing proof revision".to_owned());
    }
    Ok(active)
}

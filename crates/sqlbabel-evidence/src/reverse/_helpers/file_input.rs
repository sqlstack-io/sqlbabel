//! Resolve a recorded volume file only for the DuckDB execution of a reverse query.

use std::borrow::Cow;
use std::path::Path;

use crate::constants::CASE_HASH_LENGTH;
use crate::results::main::content_sha256::content_sha256;

/// The file digest in the target path is part of the recording key.
pub(super) fn replay_sql<'a>(
    source: &'a str,
    target: &str,
    results: &Path,
) -> Result<Cow<'a, str>, String> {
    let Some((_, tail)) = target.split_once(" FROM read_files('/Volumes/") else {
        return Ok(Cow::Borrowed(source));
    };
    let invalid = || "expected a single content-addressed volume file in both queries".to_owned();
    let (path, _) = tail.split_once('\'').ok_or_else(invalid)?;
    let file = path.rsplit('/').next().ok_or_else(invalid)?;
    let (digest, ext) = file.split_once('.').ok_or_else(invalid)?;
    let literal = format!("'/Volumes/{path}'");
    if digest.len() != CASE_HASH_LENGTH
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        || !matches!(ext, "csv" | "jsonl" | "parquet" | "txt" | "bin")
        || source.matches(&literal).count() != 1
    {
        return Err(invalid());
    }
    let local = results
        .parent()
        .ok_or_else(invalid)?
        .join("fixtures")
        .join(file);
    let bytes = std::fs::read(&local).map_err(|err| format!("{file}: {err}"))?;
    if content_sha256(&bytes) != digest {
        return Err(format!("{file}: volume input digest mismatch"));
    }
    let local = local.to_str().ok_or_else(invalid)?.replace('\'', "''");
    Ok(Cow::Owned(source.replacen(
        &literal,
        &format!("'{local}'"),
        1,
    )))
}

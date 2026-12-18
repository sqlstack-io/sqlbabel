//! Resolve a recorded volume file only for the DuckDB execution of a reverse query.

use std::borrow::Cow;
use std::io::{Read, Write};
use std::path::Path;

use crate::constants::CASE_HASH_LENGTH;
use crate::results::main::content_sha256::content_sha256;
use crate::reverse::constants::MAX_EFFECT_INPUT_BYTES;

/// The file digest in the target path is part of the recording key.
pub(super) fn replay_sql<'a>(
    source: &'a str,
    target: &str,
    results: &Path,
) -> Result<Cow<'a, str>, String> {
    resolve(source, target, results, None)
}

/// Resolve only the sole COPY statement, never a setup, probe or multi-statement script.
pub(crate) fn copy_input(
    source: &[String],
    target: &[String],
    results: &Path,
) -> Result<Option<(String, tempfile::NamedTempFile)>, String> {
    let ([sql], [converted]) = (source, target) else {
        return Ok(None);
    };
    if !sql
        .split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("copy"))
        || !converted.starts_with("INSERT INTO `")
        || !converted.contains(" FROM read_files('/Volumes/")
    {
        return Ok(None);
    }
    let mut file = tempfile::Builder::new()
        .suffix(".csv")
        .tempfile()
        .map_err(|error| error.to_string())?;
    let statement = resolve(sql, converted, results, Some(&mut file))?;
    Ok(Some((statement.into_owned(), file)))
}

fn resolve<'a>(
    source: &'a str,
    target: &str,
    results: &Path,
    copy: Option<&mut tempfile::NamedTempFile>,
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
    let bytes = if copy.is_some() {
        if !matches!(ext, "csv") || !local.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
            return Err(invalid());
        }
        let mut bytes: Vec<u8> = Vec::new();
        std::fs::File::open(&local)
            .and_then(|input| {
                input
                    .take(MAX_EFFECT_INPUT_BYTES + 1)
                    .read_to_end(&mut bytes)
            })
            .map_err(|err| format!("{file}: {err}"))?;
        if bytes.len() as u64 > MAX_EFFECT_INPUT_BYTES {
            return Err(format!("{file}: effect input exceeds the size limit"));
        }
        bytes
    } else {
        std::fs::read(&local).map_err(|err| format!("{file}: {err}"))?
    };
    if content_sha256(&bytes) != digest {
        return Err(format!("{file}: volume input digest mismatch"));
    }
    let local = if let Some(output) = copy {
        output.write_all(&bytes).map_err(|err| err.to_string())?;
        output.path()
    } else {
        local.as_path()
    };
    let local = local.to_str().ok_or_else(invalid)?.replace('\'', "''");
    Ok(Cow::Owned(source.replacen(
        &literal,
        &format!("'{local}'"),
        1,
    )))
}

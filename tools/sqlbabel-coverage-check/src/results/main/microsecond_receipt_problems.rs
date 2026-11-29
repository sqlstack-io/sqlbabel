//! `microsecond_receipt_problems`: microsecond re-recordings statements were judged against, missing or stale.

use std::path::Path;

use crate::formats::main::content_sha256::content_sha256;
use crate::results::constants::MICROSECOND_RECEIPT_DIRS;
use crate::results::models::RecordedStatement;

/// Why a statement's microsecond receipt is not both re-recordings under `suite` with that Arrow file.
pub fn microsecond_receipt_problems(statements: &[RecordedStatement], suite: &Path) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    for statement in statements {
        let Some(receipt) = &statement.microsecond_receipt else {
            continue;
        };
        for directory in MICROSECOND_RECEIPT_DIRS {
            let named = |extension: &str| {
                suite
                    .join(directory)
                    .join(format!("{}.{extension}", statement.hash))
            };
            let label = format!("{}: {directory}/{}", statement.reference, statement.hash);
            match receipt_sha256s((&named("json"), &named("arrow"))) {
                Err(problem) => problems.push(format!("{label}: {problem}")),
                Ok(None) => problems.push(format!("{label}: missing microsecond receipt")),
                Ok(Some((named, found))) if named != *receipt || found != *receipt => {
                    problems.push(format!(
                        "{label}: stale microsecond receipt, its metadata names {named} and its \
                         Arrow file is {found}, not {receipt}"
                    ));
                }
                Ok(Some(_)) => {}
            }
        }
    }
    problems
}

/// The Arrow SHA-256 a result's metadata names, and its Arrow file's; `None` when either file is absent.
fn receipt_sha256s((metadata, arrow): (&Path, &Path)) -> Result<Option<(String, String)>, String> {
    let (Some(text), Some(bytes)) = (read_present(metadata)?, read_present(arrow)?) else {
        return Ok(None);
    };
    let value: serde_json::Value = serde_json::from_slice(&text)
        .map_err(|error| format!("{}: {error}", metadata.display()))?;
    let named = value
        .get("arrow_sha256")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Ok(Some((named, content_sha256(&bytes))))
}

/// A file's bytes, `None` when it does not exist, or the problem reading it.
fn read_present(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

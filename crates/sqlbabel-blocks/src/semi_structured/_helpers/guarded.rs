//! The call reading JSON text through a read check macro, shared by the guarded building blocks.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::macros::main::helper_call::helper_call;
use crate::raises::constants::UNIDENTIFIED_SITE;
use crate::semi_structured::_helpers::paths::{path_list, plain_step, scoped_paths};
use crate::semi_structured::_helpers::plain_json::plain_json;
use crate::semi_structured::constants::JSON_GUARDED;
use crate::semi_structured::models::{CheckedRead, PathStep};

/// Text as DuckDB `JSON` through `read`'s read check macro, a literal the fast check clears read by `json`; only `reads`' paths are checked for repeats.
pub(crate) fn guarded_read(
    read: CheckedRead<'_>,
    reads: Option<&[Vec<PathStep>]>,
    log: &ProvenanceLog,
) -> String {
    let CheckedRead {
        checked,
        sql,
        trying,
    } = read;
    log.building_block(JSON_GUARDED);
    if literal_text(sql).is_some_and(|text| plain_json(&text)) {
        return format!("json({sql})");
    }
    let (objects, values) = match reads {
        Some(paths) if paths.iter().flatten().all(plain_step) => scoped_paths(paths),
        _ => (Vec::new(), vec!["$".to_owned()]),
    };
    helper_call(
        checked,
        &[
            UNIDENTIFIED_SITE,
            &format!("CAST({sql} AS VARCHAR)"),
            if trying { "true" } else { "false" },
            &path_list(&objects),
            &path_list(&values),
        ],
    )
}

/// Text as DuckDB `JSON` through `read`'s read check macro, which takes no paths, a literal the fast check clears read by `json`.
pub(crate) fn guarded_whole_read(read: CheckedRead<'_>, log: &ProvenanceLog) -> String {
    let CheckedRead {
        checked,
        sql,
        trying,
    } = read;
    log.building_block(JSON_GUARDED);
    if literal_text(sql).is_some_and(|text| plain_json(&text)) {
        return format!("json({sql})");
    }
    helper_call(
        checked,
        &[
            UNIDENTIFIED_SITE,
            &format!("CAST({sql} AS VARCHAR)"),
            if trying { "true" } else { "false" },
        ],
    )
}

/// The text of the single-quoted literal `sql`, its doubled quotes undone; `None` for other SQL.
fn literal_text(sql: &str) -> Option<String> {
    let inner = sql.strip_prefix('\'')?.strip_suffix('\'')?;
    let mut text = String::with_capacity(inner.len());
    let mut characters = inner.chars();
    while let Some(character) = characters.next() {
        if character == '\'' && characters.next() != Some('\'') {
            return None;
        }
        text.push(character);
    }
    Some(text)
}

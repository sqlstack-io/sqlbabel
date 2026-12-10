//! Reading a list of nondeterministic cases, and comparing a listed case with its changing columns set aside.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use sqlbabel_compare::comparison::main::compare_recordings::compare_recordings;
use sqlbabel_compare::comparison::models::{RecordedResult, RowOrder};
use sqlbabel_compare::values::models::ResultSet;

use crate::audit::models::{NondeterministicCase, NondeterministicList};
use crate::errors::EvidenceError;
use crate::results::main::load_result::load_result;
use crate::results::models::StoredResult;

/// How a listed case's repeat compares once the values of its listed columns are set aside.
pub(crate) enum SetAside {
    /// Everything else is identical.
    Same,
    /// Something else differs: the outcome, a column's name or type, the row count, or another column's values.
    Differs(String),
    /// The list is wrong for this case: its stored result has no rows, or lacks a listed column.
    Misnamed(String),
}

/// Each case `list` names; fails when the list does not parse, names a case twice, or lists no column for one.
pub(crate) fn listed_cases(
    list: &Path,
) -> Result<BTreeMap<String, NondeterministicCase>, EvidenceError> {
    let text = std::fs::read_to_string(list)
        .map_err(|error| EvidenceError::Io(format!("{}: {error}", list.display())))?;
    let parsed: NondeterministicList = toml::from_str(&text).map_err(|error| {
        EvidenceError::InvalidCases(vec![format!("{}: {error}", list.display())])
    })?;
    let mut cases: BTreeMap<String, NondeterministicCase> = BTreeMap::new();
    let mut problems: Vec<String> = Vec::new();
    for case in parsed.case {
        if case.columns.is_empty() {
            problems.push(format!(
                "{} lists no column for {}",
                list.display(),
                case.reference
            ));
        }
        if let Some(earlier) = cases.insert(case.reference.clone(), case) {
            problems.push(format!(
                "{} lists {} twice",
                list.display(),
                earlier.reference
            ));
        }
    }
    match problems.is_empty() {
        true => Ok(cases),
        false => Err(EvidenceError::InvalidCases(problems)),
    }
}

/// The stored and fresh recordings of `hash` compared exactly, but for the values of `columns`.
pub(crate) fn set_aside(
    (stored, fresh): (&Path, &Path),
    hash: &str,
    order: RowOrder,
    columns: &[String],
) -> SetAside {
    let (stored, fresh) = match (load_result(stored, hash), load_result(fresh, hash)) {
        (Ok(Some(stored)), Ok(Some(fresh))) => (stored, fresh),
        _ => return SetAside::Differs("a recording could not be read".to_owned()),
    };
    let Some(stored_rows) = &stored.rows else {
        return SetAside::Misnamed("its stored result has no rows".to_owned());
    };
    let names: Vec<&str> = stored_rows
        .columns
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    let unknown: Vec<&str> = columns
        .iter()
        .map(String::as_str)
        .filter(|name| !names.contains(name))
        .collect();
    if !unknown.is_empty() {
        return SetAside::Misnamed(format!("its result has no column {}", unknown.join(", ")));
    }
    let Some(fresh_rows) = &fresh.rows else {
        return SetAside::Differs(outcomes(&stored, &fresh));
    };
    if stored_rows.columns != fresh_rows.columns {
        return SetAside::Differs("the stored and fresh columns differ".to_owned());
    }
    match (without(stored_rows, columns), without(fresh_rows, columns)) {
        (Ok(stored_kept), Ok(fresh_kept)) => {
            match compare_recordings(&stored_kept, &fresh_kept, order) {
                Ok(()) => SetAside::Same,
                Err(mismatch) => {
                    SetAside::Differs(format!("with {} set aside, {mismatch}", columns.join(", ")))
                }
            }
        }
        (Err(error), _) | (_, Err(error)) => SetAside::Differs(error),
    }
}

fn outcomes(stored: &StoredResult, fresh: &StoredResult) -> String {
    format!(
        "stored outcome {:?}, fresh outcome {:?} {:?}",
        stored.metadata.outcome,
        fresh.metadata.outcome,
        fresh
            .metadata
            .error
            .as_ref()
            .and_then(|error| error.sqlstate.as_deref())
    )
}

/// `result` without `columns`, its row count kept.
fn without(result: &RecordedResult, columns: &[String]) -> Result<RecordedResult, String> {
    let kept: Vec<usize> = (0..result.columns.len())
        .filter(|index| !columns.contains(&result.columns[*index].name))
        .collect();
    let schema = result
        .rows
        .schema
        .project(&kept)
        .map_err(|error| error.to_string())?;
    let batches = result
        .rows
        .batches
        .iter()
        .map(|batch| batch.project(&kept))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok(RecordedResult {
        columns: kept
            .iter()
            .map(|index| result.columns[*index].clone())
            .collect(),
        rows: ResultSet {
            schema: Arc::new(schema),
            batches,
        },
    })
}

//! The SQLite evidence profile.

use arrow::array::Array;
use arrow::record_batch::RecordBatch;
use sqlbabel_compare::comparison::models::RecordedResult;
use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::cases::models::{CaseDefinition, Spelling, StateProbe};
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::results::models::{RecordedFailure, ResultMetadata};
use crate::sqlite::profile::_helpers::bindings::binding_problems;
use crate::sqlite::profile::_helpers::cells::classed_result;
use crate::sqlite::profile::_helpers::effect_scope::effect_scope_problems;
use crate::sqlite::profile::_helpers::failures::sqlite_kind;
use crate::sqlite::profile::_helpers::probes::sqlite_probe;
use crate::sqlite::profile::_helpers::source_sql::values_source_sql;

/// Input rows as one `VALUES` list of literals the `WITH` clause names, each keeping its own storage class; results stored with each cell's class.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SqliteEvidence;

impl EvidenceProfile for SqliteEvidence {
    fn source_sql(&self, case: &CaseDefinition, spelling: Spelling) -> Option<String> {
        Some(values_source_sql(case, spelling))
    }

    fn effect_problems(&self, label: &str, case: &CaseDefinition) -> Vec<String> {
        effect_scope_problems(label, case)
    }

    fn binding_problems(&self, label: &str, case: &CaseDefinition) -> Vec<String> {
        binding_problems(label, case)
    }

    fn probe_sql(&self, probe: &StateProbe) -> Result<String, String> {
        sqlite_probe(probe)
    }

    fn records_rows_alone(&self) -> bool {
        false
    }

    fn recorded_result(
        &self,
        metadata: &ResultMetadata,
        rows: &ResultSet,
    ) -> Option<Result<RecordedResult, EvidenceError>> {
        Some(classed_result(metadata, rows))
    }

    fn failure_kind(&self, failure: &RecordedFailure) -> Option<Option<ErrorKind>> {
        Some(sqlite_kind(failure))
    }

    fn untyped_nulls(&self, rows: &RecordedResult, index: usize) -> bool {
        rows.rows.batches.iter().all(|batch: &RecordBatch| {
            let column = batch.column(index);
            column.logical_null_count() == column.len()
        })
    }

    fn divergence_changes_types(&self) -> bool {
        true
    }
}

//! The BigQuery evidence profile.

use sqlbabel_compare::comparison::models::RecordedResult;
use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_diagnostics::failures::models::ErrorKind;

use crate::bigquery::profile::_helpers::cells::cell_result;
use crate::bigquery::profile::_helpers::effect_scope::effect_scope_problems;
use crate::bigquery::profile::_helpers::failures::bigquery_kind;
use crate::bigquery::profile::_helpers::probes::bigquery_probe;
use crate::bigquery::profile::_helpers::source_sql::union_source_sql;
use crate::cases::models::{CaseDefinition, Spelling, StateProbe};
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::results::models::{RecordedFailure, ResultMetadata};

/// Input rows as a `UNION ALL` of `SELECT`s of `CAST` literals; results stored as the jobs API's cell text; effect probes read through `INFORMATION_SCHEMA`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BigqueryEvidence;

impl EvidenceProfile for BigqueryEvidence {
    fn source_sql(&self, case: &CaseDefinition, spelling: Spelling) -> Option<String> {
        Some(union_source_sql(case, spelling))
    }

    fn effect_problems(&self, label: &str, case: &CaseDefinition) -> Vec<String> {
        effect_scope_problems(label, case)
    }

    fn probe_sql(&self, probe: &StateProbe) -> Result<String, String> {
        bigquery_probe(probe)
    }

    fn records_rows_alone(&self) -> bool {
        false
    }

    fn recorded_result(
        &self,
        metadata: &ResultMetadata,
        rows: &ResultSet,
    ) -> Option<Result<RecordedResult, EvidenceError>> {
        Some(cell_result(metadata, rows))
    }

    fn failure_kind(&self, failure: &RecordedFailure) -> Option<Option<ErrorKind>> {
        Some(bigquery_kind(failure))
    }
}

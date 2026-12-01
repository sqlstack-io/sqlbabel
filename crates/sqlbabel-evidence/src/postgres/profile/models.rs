//! The PostgreSQL evidence profile.

use sqlbabel_compare::comparison::models::RecordedResult;
use sqlbabel_compare::values::models::ResultSet;

use crate::cases::models::{CaseDefinition, Spelling, StateProbe};
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::postgres::profile::_helpers::cells::text_result;
use crate::postgres::profile::_helpers::effect_scope::{
    begin_atomic_function, effect_scope_problems,
};
use crate::postgres::profile::_helpers::failures::postgres_kind;
use crate::postgres::profile::_helpers::probes::postgres_probe;
use crate::postgres::profile::_helpers::source_sql::values_source_sql;
use crate::results::models::{RecordedFailure, ResultMetadata};
use sqlbabel_diagnostics::failures::models::ErrorKind;

/// Input rows as one parenthesised `VALUES` list of `CAST` literals; results stored as PostgreSQL's text output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PostgresEvidence;

impl EvidenceProfile for PostgresEvidence {
    fn source_sql(&self, case: &CaseDefinition, spelling: Spelling) -> Option<String> {
        Some(values_source_sql(case, spelling))
    }

    fn effect_problems(&self, label: &str, case: &CaseDefinition) -> Vec<String> {
        effect_scope_problems(label, case)
    }

    fn one_statement_with_semicolons(&self, statement: &str) -> bool {
        begin_atomic_function(statement)
    }

    fn probe_sql(&self, probe: &StateProbe) -> Result<String, String> {
        postgres_probe(probe)
    }

    fn records_rows_alone(&self) -> bool {
        false
    }

    fn recorded_result(
        &self,
        metadata: &ResultMetadata,
        rows: &ResultSet,
    ) -> Option<Result<RecordedResult, EvidenceError>> {
        Some(text_result(metadata, rows))
    }

    fn failure_kind(&self, failure: &RecordedFailure) -> Option<Option<ErrorKind>> {
        Some(postgres_kind(failure))
    }
}

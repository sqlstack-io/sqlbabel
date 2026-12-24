//! The Databricks SQL evidence profile.

use sqlbabel_compare::comparison::models::RecordedResult;
use sqlbabel_compare::values::models::ResultSet;

use crate::cases::models::{CaseDefinition, Spelling, StateProbe};
use crate::databricks::journal::constants::WINDOW_LITERAL_OPENING;
use crate::databricks::profile::_helpers::case_names::marked_statement;
use crate::databricks::profile::_helpers::cells::{decode_nested, text_result};
use crate::databricks::profile::_helpers::ctas::full_readback;
use crate::databricks::profile::_helpers::effect_scope::{atomic_block, effect_scope_problems};
use crate::databricks::profile::_helpers::failures::databricks_kind;
use crate::databricks::profile::_helpers::probes::{databricks_probe, moves_schema};
use crate::databricks::profile::_helpers::source_sql::values_source_sql;
use crate::databricks::profile::constants::{EMPTY_SEED, NOT_NULL_MARKER};
use crate::dialects::types::EvidenceProfile;
use crate::errors::EvidenceError;
use crate::replay::models::ReplayedStatement;
use crate::results::models::{EffectReceipt, RecordedFailure, ResultMetadata};
use crate::reverse::types::ReverseTarget;
use sqlbabel_diagnostics::failures::models::ErrorKind;
use sqlbabel_policy::policy::models::EvidenceDialect;

/// Input rows as one `VALUES` list of `CAST` literals; results stored as the text Databricks returned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DatabricksEvidence;

impl ReverseTarget for DatabricksEvidence {
    fn dialect(&self) -> EvidenceDialect {
        EvidenceDialect::Databricks
    }

    fn key_format(&self) -> &'static str {
        "sqlbabel-reverse/databricks/1"
    }

    fn count_exception(
        &self,
        sql: (&[String], &[String]),
        receipt: &EffectReceipt,
        index: usize,
        replayed: &ReplayedStatement,
    ) -> bool {
        full_readback(sql, receipt, index, replayed)
    }

    fn decode_rows(
        &self,
        result: RecordedResult,
        _binary: &[String],
    ) -> Result<RecordedResult, String> {
        decode_nested(result)
    }

    fn missing_first_element(&self, recorded: &RecordedFailure) -> bool {
        recorded
            .message
            .as_deref()
            .is_some_and(|message| message.starts_with(EMPTY_SEED))
    }
}

impl EvidenceProfile for DatabricksEvidence {
    fn source_sql(&self, case: &CaseDefinition, spelling: Spelling) -> Option<String> {
        Some(values_source_sql(case, spelling))
    }

    fn effect_problems(&self, label: &str, case: &CaseDefinition) -> Vec<String> {
        effect_scope_problems(label, case)
    }

    fn pending_statement(&self, statement: &str) -> Result<String, String> {
        marked_statement(statement)
    }

    fn one_statement_with_semicolons(&self, statement: &str) -> bool {
        atomic_block(statement)
    }

    fn probe_sql(&self, probe: &StateProbe) -> Result<String, String> {
        databricks_probe(probe, (false, false))
    }

    fn effect_probe_sql(
        &self,
        probe: &StateProbe,
        statements: &[String],
    ) -> Result<String, String> {
        databricks_probe(probe, moves_schema(statements)?)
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

    fn claimable_type(&self, type_name: &str) -> String {
        type_name.replace(NOT_NULL_MARKER, "")
    }

    fn failure_kind(&self, failure: &RecordedFailure) -> Option<Option<ErrorKind>> {
        Some(databricks_kind(failure))
    }

    fn compile_rejection(&self, message: &str) -> Option<&'static str> {
        let position = message.strip_prefix(WINDOW_LITERAL_OPENING)?;
        let (line, column) = position.split_once(" pos ")?;
        let digits =
            |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        if digits(line) && digits(column) {
            WINDOW_LITERAL_OPENING.strip_suffix("; line ")
        } else {
            None
        }
    }
}

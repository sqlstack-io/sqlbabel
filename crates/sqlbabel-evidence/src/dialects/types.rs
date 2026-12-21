//! What an evidence profile answers.

use sqlbabel_compare::comparison::models::RecordedResult;
use sqlbabel_compare::values::models::ResultSet;

use crate::cases::models::{CaseDefinition, Spelling, StateProbe};
use crate::errors::EvidenceError;
use crate::results::models::{RecordedFailure, ResultMetadata};
use sqlbabel_diagnostics::failures::models::ErrorKind;

/// How one warehouse writes its cases and stores its rows where they differ from the shared form.
pub trait EvidenceProfile: std::fmt::Debug + Sync {
    /// Whether a read-only command runs on its own, without the generated input CTE.
    fn standalone_query(&self, _query: &str) -> bool {
        false
    }

    /// Whether the whole setup is a closed fixture for a warehouse-specific metadata read.
    fn metadata_setup(&self, _case: &CaseDefinition) -> bool {
        false
    }

    /// The SQL a case runs on the warehouse when written its own way; `None` for the shared form.
    fn source_sql(&self, _case: &CaseDefinition, _spelling: Spelling) -> Option<String> {
        None
    }

    /// Why a case's parameter bindings cannot be recorded as written; a profile whose recorder binds no parameters refuses every binding.
    fn binding_problems(&self, label: &str, case: &CaseDefinition) -> Vec<String> {
        match case.bindings.is_empty() {
            true => Vec::new(),
            false => vec![format!(
                "{label}: this warehouse's recorder binds no parameters"
            )],
        }
    }

    /// Whether `statement`, which holds a `;`, is still one statement the recorder runs whole: only where the warehouse's grammar needs `;` inside a statement; every other statement holding one is refused, since a recorder could run it as several.
    fn one_statement_with_semicolons(&self, _statement: &str) -> bool {
        false
    }

    /// Why an effect case could reach outside the scope it runs in, read with the warehouse's own parser; a profile that does not check effect cases refuses every one.
    fn effect_problems(&self, label: &str, case: &CaseDefinition) -> Vec<String> {
        match case.effect {
            Some(_) => vec![format!(
                "{label}: this warehouse's evidence records no effect cases"
            )],
            None => Vec::new(),
        }
    }

    /// An effect case's setup or statement as the recorder runs it, such as with the schemas and catalogs the case names as its own marked for the recorder to name; the statement itself where the warehouse marks none.
    fn pending_statement(&self, statement: &str) -> Result<String, String> {
        Ok(statement.to_owned())
    }

    /// `probe` as a query in the warehouse's SQL whose columns and row order match the DuckDB probe; a profile that records no effect cases reads none.
    fn probe_sql(&self, _probe: &StateProbe) -> Result<String, String> {
        Err("this warehouse's evidence records no effect cases, so it reads no probes".to_owned())
    }

    /// `probe` as the recorder reads it after `statements`, an effect case's setup and statements; `probe_sql`'s query unless they move the session to another schema.
    fn effect_probe_sql(
        &self,
        probe: &StateProbe,
        _statements: &[String],
    ) -> Result<String, String> {
        self.probe_sql(probe)
    }

    /// Whether an input row may be recorded alone, as the shared form's row sources are.
    fn records_rows_alone(&self) -> bool {
        true
    }

    /// The recorded rows `metadata` describes when stored its own way; `None` for typed Arrow.
    fn recorded_result(
        &self,
        _metadata: &ResultMetadata,
        _rows: &ResultSet,
    ) -> Option<Result<RecordedResult, EvidenceError>> {
        None
    }

    /// The kind of a recorded error the warehouse names its own way; `None` to read Snowflake's codes.
    fn failure_kind(&self, _failure: &RecordedFailure) -> Option<Option<ErrorKind>> {
        None
    }

    /// Whether a failure outside the compile SQLSTATE classes identifies a compile-time rejection.
    fn compile_failure(&self, _failure: &RecordedFailure) -> bool {
        false
    }

    /// A known compile rejection without a SQLSTATE, stripped of its source position.
    fn compile_rejection(&self, _message: &str) -> Option<&'static str> {
        None
    }

    /// A recorded result type as a conversion claims it; a profile whose types carry markers no conversion can claim, such as nullability, drops them.
    fn claimable_type(&self, type_name: &str) -> String {
        type_name.to_owned()
    }

    /// Whether every recorded cell of column `index` is a NULL of no type, which no claimed type contradicts; `false` where a NULL keeps its column's type.
    fn untyped_nulls(&self, _rows: &RecordedResult, _index: usize) -> bool {
        false
    }

    /// Whether a declared divergence can change the recorded result's types, as SQLite's integer overflow gives a REAL, so a case DuckDB diverged on as declared is not held to its claimed types; `false` checks every case's claim before replay.
    fn divergence_changes_types(&self) -> bool {
        false
    }
}

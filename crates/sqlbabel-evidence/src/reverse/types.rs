//! What a target records for a DuckDB conversion.

use std::path::Path;

use sqlbabel_compare::comparison::models::RecordedResult;
use sqlbabel_diagnostics::failures::models::ErrorKind;
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::models::{EvidenceDialect, Policy};

use crate::cases::models::LoadedCase;
use crate::constants::EVIDENCE_FORMAT;
use crate::dialects::types::EvidenceProfile;
use crate::pending::models::{PendingCase, PendingEffect};
use crate::replay::models::ReplayedStatement;
use crate::results::main::content_sha256::content_sha256;
use crate::results::models::{EffectReceipt, RecordedFailure, SessionDefaults};
use crate::reverse::_helpers::effect_judge::{
    converted_parts, effect_key, replayable_effect, reverse_effect_judge,
};
use crate::reverse::constants::EMPTY_REDUCTION;
use crate::reverse::models::ReverseJudged;
use crate::verify::models::{EffectConversion, Verdict};
use crate::verify::types::CaseConverter;

/// Recording and replay must agree on the target, script and versioned receipt namespace.
pub trait ReverseTarget: EvidenceProfile {
    /// The warehouse that ran the converted SQL.
    fn dialect(&self) -> EvidenceDialect;

    /// The target's versioned prefix for recording keys.
    fn key_format(&self) -> &'static str;

    /// Whether the receipt meets any additional conditions on a declared count exception.
    fn count_exception(
        &self,
        _sql: (&[String], &[String]),
        _receipt: &EffectReceipt,
        _index: usize,
        _replayed: &ReplayedStatement,
    ) -> bool {
        true
    }

    /// Key a conversion by its target namespace, case reference and emitted SQL.
    fn result_key(&self, reference: &str, sql: &str) -> String {
        content_sha256(format!("{}\n{reference}\n{sql}", self.key_format()).as_bytes())
    }

    /// Decode target renderings that DuckDB returns as native values in this direction, including the `binary` columns the script recorded in hex.
    fn decode_rows(
        &self,
        result: RecordedResult,
        _binary: &[String],
    ) -> Result<RecordedResult, String> {
        Ok(result)
    }

    /// Classify a DuckDB error only understood alongside this target's recorded failure.
    fn source_failure(&self, error: &str, recorded: &RecordedFailure) -> Option<ErrorKind> {
        (error == EMPTY_REDUCTION && self.missing_first_element(recorded))
            .then_some(ErrorKind::InvalidArgument)
    }

    /// Whether the target tried to seed a reduction from position zero of an empty array.
    fn missing_first_element(&self, _recorded: &RecordedFailure) -> bool {
        false
    }

    /// The exact SQL recorded, with its `binary` result columns in whatever text the target reads back. A query-only target cannot run a setup script.
    fn script(&self, setup: &[String], sql: String, _binary: &[String]) -> Option<String> {
        setup.is_empty().then_some(sql)
    }

    /// A conversion error with successful source rows fails unless the target proves a declared difference.
    fn diverged(
        &self,
        _case: &LoadedCase,
        message: &str,
        _policy: &Policy,
        _conversion: (&str, &Provenance),
    ) -> Verdict {
        Verdict::Failed {
            reason: format!(
                "{} raised, but DuckDB returned rows: {}",
                self.dialect().title(),
                message.lines().next().unwrap_or_default()
            ),
        }
    }

    /// Compare the recorded conversion with the DuckDB statements and table readings.
    fn judge_effect(
        &self,
        case: &LoadedCase,
        results: (&Path, Option<&SessionDefaults>),
        policy: &Policy,
        converter: &dyn CaseConverter,
    ) -> Option<ReverseJudged> {
        Some(reverse_effect_judge(
            case,
            results,
            (self, policy),
            converter,
        ))
    }

    /// The pending file of effect case `case`'s conversion: its target setup, its statements as the SQL the recorder matches, and its probes; `None` when the reverse arm does not replay it or it does not convert.
    fn effect_pending(
        &self,
        case: &LoadedCase,
        converter: &dyn CaseConverter,
        duckdb_version: &str,
    ) -> Option<PendingCase> {
        if !replayable_effect(case) {
            return None;
        }
        let EffectConversion::Converted {
            setup,
            statements,
            probes,
            ..
        } = converter.convert_effect(case)
        else {
            return None;
        };
        let converted = (setup.as_slice(), statements.as_slice(), probes.as_slice());
        let key = effect_key(self, &case.reference, converted);
        let parts = converted_parts(case, converted);
        let mut setup = setup;
        for sql in &mut setup {
            if sql.starts_with("CREATE SCHEMA ") || sql.starts_with("USE SCHEMA ") {
                match self.pending_statement(sql) {
                    Ok(marked) if marked != *sql => *sql = marked,
                    _ => return None,
                }
            }
        }
        let statements = if statements
            .first()
            .is_some_and(|sql| sql.starts_with("CREATE SCHEMA "))
        {
            statements
                .iter()
                .map(|sql| match self.pending_statement(sql) {
                    Ok(marked) if marked != *sql => Some(marked),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()?
        } else {
            statements
        };
        Some(PendingCase {
            format: EVIDENCE_FORMAT,
            case_hash: key,
            case_reference: case.reference.clone(),
            source_dialect: self.dialect().name().to_owned(),
            session_parameters: case.session_parameters.clone(),
            pinned_parameters: case.pinned_parameters.clone(),
            source_sql: statements.join(";\n"),
            duckdb_version: duckdb_version.to_owned(),
            values: None,
            compile_error: None,
            expected_error: None,
            setup_sql: Vec::new(),
            setup,
            effect: Some(PendingEffect {
                statements,
                probes,
                returning: case.effect.as_ref()?.returning,
                parts,
            }),
            bindings: Vec::new(),
            clock: None,
        })
    }
}

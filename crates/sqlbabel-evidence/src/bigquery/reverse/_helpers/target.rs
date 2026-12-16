//! BigQuery scripts, effects and guard failures for DuckDB conversions.

use crate::bigquery::profile::models::BigqueryEvidence;
use crate::bigquery::reverse::_helpers::effect_judge::{
    converted_parts, effect_key, replayable_effect, reverse_effect_judge,
};
use crate::bigquery::reverse::constants::{RECORDED_DIALECT, REVERSE_KEY_FORMAT};
use crate::cases::models::LoadedCase;
use crate::constants::EVIDENCE_FORMAT;
use crate::pending::models::{PendingCase, PendingEffect};
use crate::results::models::SessionDefaults;
use crate::reverse::models::ReverseJudged;
use crate::reverse::types::ReverseTarget;
use crate::verify::main::divergence_error::divergence_error;
use crate::verify::models::{EffectConversion, Verdict};
use crate::verify::types::CaseConverter;
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::models::{EvidenceDialect, Policy};
use std::path::Path;

impl ReverseTarget for BigqueryEvidence {
    fn dialect(&self) -> EvidenceDialect {
        EvidenceDialect::Bigquery
    }

    fn key_format(&self) -> &'static str {
        REVERSE_KEY_FORMAT
    }

    fn script(&self, setup: &[String], sql: String) -> Option<String> {
        Some(recorded_script(setup, &sql))
    }

    fn judge_effect(
        &self,
        case: &LoadedCase,
        results: (&Path, Option<&SessionDefaults>),
        policy: &Policy,
        converter: &dyn CaseConverter,
    ) -> Option<ReverseJudged> {
        Some(reverse_effect_judge(case, results, policy, converter))
    }

    /// The pending file of effect case `case`'s conversion: its BigQuery setup, its statements as the SQL the recorder matches, and its probes; `None` when the reverse arm does not replay it or it does not convert.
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
        let key = effect_key(&case.reference, converted);
        let parts = converted_parts(case, converted);
        Some(PendingCase {
            format: EVIDENCE_FORMAT,
            case_hash: key,
            case_reference: case.reference.clone(),
            source_dialect: RECORDED_DIALECT.to_owned(),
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
                returning: false,
                parts,
            }),
            bindings: Vec::new(),
            clock: None,
        })
    }

    /// Where BigQuery raised and DuckDB returned rows: a divergence the conversion relied on whose error BigQuery raised, or a failure. The conversion's own `ERROR(...)` guard raising fails unless the case expects the divergence that guard declares.
    fn diverged(
        &self,
        case: &LoadedCase,
        bigquery_message: &str,
        policy: &Policy,
        (sql, provenance): (&str, &Provenance),
    ) -> Verdict {
        let first_line = bigquery_message.lines().next().unwrap_or_default();
        let quoted = first_line.replace('\\', "\\\\").replace('\'', "\\'");
        let expected_guard = case.expected_divergence.as_ref().and_then(|expected| {
            provenance
                .divergences
                .contains_key(expected)
                .then_some(())?;
            divergence_error(bigquery_message, expected, policy).map(|matched| (expected, matched))
        });
        if let Some((divergence, matched)) = expected_guard {
            return Verdict::Diverged {
                divergence: divergence.clone(),
                error: bigquery_message.to_owned(),
                matched: matched.replacen("DuckDB error", "BigQuery error", 1),
                rows_proven: false,
            };
        }
        if sql.contains(&format!("ERROR('{quoted}')")) {
            return Verdict::Failed {
                reason: format!(
                    "the conversion's own guard raised, but DuckDB returned rows: {first_line}"
                ),
            };
        }
        let relied = provenance
            .divergences
            .keys()
            .filter(|id| {
                case.expected_divergence
                    .as_ref()
                    .is_none_or(|expected| expected == *id)
            })
            .find_map(|id| Some((id, divergence_error(bigquery_message, id, policy)?)));
        match relied {
            Some((divergence, matched)) => Verdict::Diverged {
                divergence: divergence.clone(),
                error: bigquery_message.to_owned(),
                matched: matched.replacen("DuckDB error", "BigQuery error", 1),
                rows_proven: false,
            },
            None => Verdict::Failed {
                reason: format!(
                    "BigQuery raised, but DuckDB returned rows: {}",
                    bigquery_message.lines().next().unwrap_or_default()
                ),
            },
        }
    }
}

/// The script BigQuery records for a query conversion: its setup statements, such as temporary function definitions, then the query, joined by `;` and a line break; the query alone, keyed as before, when there is no setup.
pub(crate) fn recorded_script(setup: &[String], sql: &str) -> String {
    match setup.is_empty() {
        true => sql.to_owned(),
        false => format!("{};\n{sql}", setup.join(";\n")),
    }
}

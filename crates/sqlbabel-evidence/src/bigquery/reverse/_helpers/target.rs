//! BigQuery scripts and guard failures for DuckDB conversions.

use crate::bigquery::profile::models::BigqueryEvidence;
use crate::bigquery::reverse::constants::REVERSE_KEY_FORMAT;
use crate::bigquery::reverse::main::_recorded_script::recorded_script;
use crate::cases::models::LoadedCase;
use crate::results::models::RecordedFailure;
use crate::reverse::types::ReverseTarget;
use crate::verify::main::divergence_error::divergence_error;
use crate::verify::models::Verdict;
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::models::{EvidenceDialect, Policy};

impl ReverseTarget for BigqueryEvidence {
    fn dialect(&self) -> EvidenceDialect {
        EvidenceDialect::Bigquery
    }

    fn key_format(&self) -> &'static str {
        REVERSE_KEY_FORMAT
    }

    fn script(&self, setup: &[String], sql: String, _binary: &[String]) -> Option<String> {
        Some(recorded_script(setup, &sql))
    }

    fn missing_first_element(&self, recorded: &RecordedFailure) -> bool {
        recorded.sqlstate.as_deref() == Some("invalidQuery")
            && recorded.message.as_deref() == Some("Array index 0 is out of bounds (overflow)")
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

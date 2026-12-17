//! What a target records for a DuckDB conversion.

use std::path::Path;

use sqlbabel_compare::comparison::models::RecordedResult;
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::models::{EvidenceDialect, Policy};

use crate::cases::models::LoadedCase;
use crate::dialects::types::EvidenceProfile;
use crate::pending::models::PendingCase;
use crate::results::models::SessionDefaults;
use crate::reverse::models::ReverseJudged;
use crate::verify::models::Verdict;
use crate::verify::types::CaseConverter;

/// Recording and replay must agree on the target, script and versioned receipt namespace.
pub trait ReverseTarget: EvidenceProfile {
    /// The warehouse that ran the converted SQL.
    fn dialect(&self) -> EvidenceDialect;

    /// The target's versioned prefix for recording keys.
    fn key_format(&self) -> &'static str;

    /// Decode target renderings that DuckDB returns as native values in this direction.
    fn decode_rows(&self, result: RecordedResult) -> Result<RecordedResult, String> {
        Ok(result)
    }

    /// The exact SQL recorded. A query-only target cannot run a setup script.
    fn script(&self, setup: &[String], sql: String) -> Option<String> {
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

    /// No effect can be recorded until the target defines its setup and read-back.
    fn effect_pending(
        &self,
        _case: &LoadedCase,
        _converter: &dyn CaseConverter,
        _version: &str,
    ) -> Option<PendingCase> {
        None
    }

    /// `None` refuses an effect for which the target has no replay rule.
    fn judge_effect(
        &self,
        _case: &LoadedCase,
        _results: (&Path, Option<&SessionDefaults>),
        _policy: &Policy,
        _converter: &dyn CaseConverter,
    ) -> Option<ReverseJudged> {
        None
    }
}

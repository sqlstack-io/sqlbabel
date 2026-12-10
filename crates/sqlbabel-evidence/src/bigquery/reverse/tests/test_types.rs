//! Table rows of the reverse verify tests.

use std::collections::BTreeMap;

use sqlbabel_diagnostics::provenance::models::Provenance;

use crate::cases::models::LoadedCase;
use crate::verify::models::Conversion;
use crate::verify::types::CaseConverter;

/// A stand-in conversion: fixed BigQuery SQL, relying on the divergences named.
#[derive(Debug)]
pub(crate) struct FixedConversion {
    /// The BigQuery SQL every case converts to.
    pub sql: &'static str,
    /// The divergences the conversion relies on.
    pub divergences: &'static [&'static str],
}

impl CaseConverter for FixedConversion {
    fn convert(&self, _case: &LoadedCase) -> Conversion {
        let mut provenance = Provenance::default();
        for id in self.divergences {
            provenance
                .divergences
                .insert((*id).to_owned(), ["node:add".to_owned()].into());
        }
        Conversion::Converted {
            sql: self.sql.to_owned(),
            setup: Vec::new(),
            provenance: Box::new(provenance),
            raises: BTreeMap::new(),
            python: None,
        }
    }
}

/// One DuckDB case, the conversion recorded and the one verified, BigQuery's answer, and the verdict expected.
pub(crate) struct ReverseTestCase {
    /// What the row shows.
    pub description: &'static str,
    /// The case's DuckDB query.
    pub query: &'static str,
    /// The divergence the case expects, if any.
    pub expected_divergence: Option<&'static str>,
    /// The conversion whose pending file BigQuery answered.
    pub recorded: FixedConversion,
    /// The conversion verify judges.
    pub verified: FixedConversion,
    /// BigQuery's journal fields, `None` when nothing is recorded.
    pub answer: Option<serde_json::Value>,
    /// The verdict's tag: `passed`, `failed`, `pending` or `diverged`.
    pub expected_verdict: &'static str,
    /// Whether DuckDB's and BigQuery's errors agree.
    pub expected_errors_agree: bool,
    /// Whether both raised and BigQuery's error is a relied divergence's own.
    pub expected_divergence_raise: bool,
    /// Recordings no current conversion names.
    pub expected_unreferenced: usize,
}

/// A DuckDB case whose conversion picks one row's value, BigQuery's answer, and the verdict expected.
pub(crate) struct PickTestCase {
    /// What the row shows.
    pub description: &'static str,
    /// The case's DuckDB query.
    pub query: &'static str,
    /// BigQuery's journal fields.
    pub answer: serde_json::Value,
    /// The verdict's tag: `passed` or `failed`.
    pub expected_verdict: &'static str,
}

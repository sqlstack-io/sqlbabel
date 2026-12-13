//! Table rows of the reverse verify tests.

use std::collections::BTreeMap;

use sqlbabel_diagnostics::provenance::models::Provenance;

use crate::cases::models::LoadedCase;
use crate::verify::models::{Conversion, EffectConversion};
use crate::verify::types::CaseConverter;

/// A stand-in conversion: fixed BigQuery SQL, relying on the divergences named.
#[derive(Debug)]
pub(crate) struct FixedConversion {
    /// The BigQuery SQL every case converts to.
    pub sql: &'static str,
    /// The divergences the conversion relies on.
    pub divergences: &'static [&'static str],
    /// The setup statements it needs first, such as temporary function definitions.
    pub setup: &'static [&'static str],
}

impl CaseConverter for FixedConversion {
    fn convert(&self, _case: &LoadedCase) -> Conversion {
        let mut provenance = Provenance::default();
        for id in self.divergences {
            provenance
                .column_divergences
                .insert((*id).to_owned(), [0].into());
            provenance
                .divergences
                .insert((*id).to_owned(), ["node:add".to_owned()].into());
        }
        Conversion::Converted {
            sql: self.sql.to_owned(),
            setup: self.setup.iter().map(|sql| (*sql).to_owned()).collect(),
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

/// A stand-in effect conversion: a fixed BigQuery setup of table `t`, one statement and a probe reading `t`.
#[derive(Debug)]
pub(crate) struct FixedEffect {
    /// The BigQuery statement the case's statement converts to.
    pub statement: &'static str,
    /// The divergences the conversion relies on.
    pub divergences: &'static [&'static str],
}

impl CaseConverter for FixedEffect {
    fn convert(&self, _case: &LoadedCase) -> Conversion {
        Conversion::Refused {
            reasons: vec!["no query".to_owned()],
            constructs: vec!["statement".to_owned()],
        }
    }

    fn convert_effect(&self, _case: &LoadedCase) -> EffectConversion {
        EffectConversion::Converted {
            setup: vec![
                "CREATE TABLE t (a INT64)".to_owned(),
                "INSERT INTO t VALUES (1), (2)".to_owned(),
            ],
            statements: vec![self.statement.to_owned()],
            probes: vec!["SELECT * FROM t".to_owned()],
            provenance: Box::new(relied(self.divergences)),
        }
    }
}

/// One DuckDB effect case's conversion recorded and verified, BigQuery's receipt, and the verdict expected.
pub(crate) struct ReverseEffectTestCase {
    /// What the row shows.
    pub description: &'static str,
    /// The conversion whose pending file BigQuery answered.
    pub recorded: &'static FixedEffect,
    /// BigQuery's journal fields, `None` when nothing is recorded.
    pub answer: Option<serde_json::Value>,
    /// The conversion verify judges.
    pub verified: &'static FixedEffect,
    /// The divergence the case expects, if any.
    pub expects: Option<&'static str>,
    /// The verdict's tag: `passed`, `failed` or `pending`.
    pub expected_verdict: &'static str,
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

/// A provenance relying on `divergences`.
fn relied(divergences: &[&str]) -> Provenance {
    let mut provenance = Provenance::default();
    for id in divergences {
        provenance
            .divergences
            .insert((*id).to_owned(), ["node:update".to_owned()].into());
    }
    provenance
}

/// Differences in the first column and its neighbor, in ULPs.
pub(crate) struct RoundingTestCase {
    pub description: &'static str,
    pub converter: &'static FixedConversion,
    pub first: u64,
    pub second: u64,
    pub expected_verdict: &'static str,
    pub expected_limit: Option<u64>,
}

/// A query and the recording key's original SQL.
pub(crate) struct ScriptTestCase {
    pub description: &'static str,
    pub query: &'static str,
    pub expected_script: &'static str,
}

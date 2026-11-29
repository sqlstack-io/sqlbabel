use crate::cases::models::LoadedCase;
use crate::verify::models::Conversion;
use crate::verify::types::CaseConverter;

/// Test-only converter for SQLite cases: replays the source SQL unchanged, claims `claimed` as each case's one result type, and relies on the divergence a case expects.
#[derive(Debug)]
pub(crate) struct SqliteClaimsForTests {
    pub(crate) claimed: &'static str,
}

impl CaseConverter for SqliteClaimsForTests {
    fn convert(&self, case: &LoadedCase) -> Conversion {
        let mut provenance = sqlbabel_diagnostics::provenance::models::Provenance::default();
        if let Some(divergence) = &case.expected_divergence {
            provenance
                .divergences
                .entry(divergence.clone())
                .or_default()
                .insert(case.construct.clone());
        }
        Conversion::Converted {
            sql: case.source_sql.clone(),
            setup: Vec::new(),
            provenance: Box::new(provenance),
            raises: std::collections::BTreeMap::new(),
            python: None,
        }
    }

    fn source_types(&self, _case: &LoadedCase) -> Option<Vec<String>> {
        Some(vec![self.claimed.to_owned()])
    }
}

/// SQLite cases of one form, the one cell SQLite answered each with by case id, a type the conversion claims, and each case's verdict and text its reason holds.
pub(crate) struct SqliteClaimTestCase {
    pub(crate) description: &'static str,
    pub(crate) cases: &'static [&'static str],
    pub(crate) answers: &'static [(&'static str, Option<&'static str>)],
    pub(crate) claimed: &'static str,
    pub(crate) expected_verdicts: &'static [&'static str],
    pub(crate) expected_reasons: &'static [&'static str],
}

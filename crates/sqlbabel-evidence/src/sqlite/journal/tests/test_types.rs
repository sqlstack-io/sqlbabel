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

/// One journal line answering a SQLite effect case: its statement's outcome, whether it names its own pending case, and what importing it writes.
pub(crate) struct EffectImportTestCase {
    pub(crate) description: &'static str,
    /// The journal's outcome of the case's one statement.
    pub(crate) statement: &'static str,
    /// Whether the line names its own pending case's hash, else the other case's.
    pub(crate) own_hash: bool,
    pub(crate) expected_effects: usize,
    pub(crate) expected_pending: usize,
    /// Whether the receipt reads back with the case's part hashes.
    pub(crate) expected_receipt: bool,
}

/// Two cases running one query with different bound values, and what importing a line answering the first writes.
pub(crate) struct BoundImportTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    /// The two cases' bindings, each a TOML inline array.
    pub(crate) bindings: (&'static str, &'static str),
    pub(crate) expected_import: BoundImport,
}

/// How two bound cases compare, and which receipts importing a line answering the first writes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct BoundImport {
    pub(crate) same_sql: bool,
    pub(crate) same_hash: bool,
    pub(crate) imported_rows: usize,
    pub(crate) answered_recorded: bool,
    pub(crate) other_recorded: bool,
}

/// A case file's text with bindings the recorder cannot bind, and a fragment of the problem naming the case.
pub(crate) struct BindingLoadTestCase {
    pub(crate) description: &'static str,
    pub(crate) case: String,
    pub(crate) expected_problem: &'static str,
}

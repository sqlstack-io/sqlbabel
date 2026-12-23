use sqlbabel_compare::values::models::CanonicalValue;

/// One ClickHouse journal line's fields after `key`, `construct`, `sql_sha256` and `recorded_at`, and what importing it twice did.
pub(crate) struct ImportTestCase {
    pub(crate) description: &'static str,
    pub(crate) fields: serde_json::Value,
    pub(crate) expected_import: Import,
}

/// What importing one journal line twice did to its pending case.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Import {
    /// Results written with rows by the first import.
    pub(crate) rows: usize,
    /// Results written with an error by the first import.
    pub(crate) errors: usize,
    /// The recorded error's code.
    pub(crate) errno: Option<i64>,
    /// The stored result's column type names, as verify compares them with a claim, and its values read back through the profile.
    pub(crate) read_back: Option<(Vec<String>, Vec<Vec<CanonicalValue>>)>,
    /// Why the case stayed pending, or the expected part of it when that is present.
    pub(crate) pending_reason: Option<String>,
    /// How many results the second import found already recorded.
    pub(crate) already_recorded: usize,
}

/// One effect journal line's statement answers and the case it names, and the counts and statement types its receipt records, or part of why the case stays pending.
pub(crate) struct EffectImportTestCase {
    pub(crate) description: &'static str,
    pub(crate) case_hash: &'static str,
    pub(crate) statements: serde_json::Value,
    pub(crate) expected_receipt: Result<Vec<(Option<u64>, &'static str)>, &'static str>,
}

/// One effect journal import: how many statement outcomes the journal line holds, and what importing it wrote.
pub(crate) struct EffectImportTestCase {
    pub(crate) description: &'static str,
    /// Statement outcomes in the journal line for the case's one statement.
    pub(crate) outcomes: usize,
    /// Whether the line names its own pending case's hash, else the other case's.
    pub(crate) own_hash: bool,
    pub(crate) expected_effects: usize,
    pub(crate) expected_pending: usize,
    /// Whether the receipt reads back with the case's part hashes.
    pub(crate) expected_receipt: bool,
}

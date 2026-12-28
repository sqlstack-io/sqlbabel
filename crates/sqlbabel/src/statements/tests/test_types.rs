use crate::statements::models::Outcome;

pub(crate) struct SpellingsTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_keys: &'static [&'static str],
}

pub(crate) struct RejectionTestCase {
    pub(crate) description: &'static str,
    /// The rejection under test, refused with this code on this key.
    pub(crate) rejection: (&'static str, &'static str),
    /// Another case: its reference, outcome, code and key.
    pub(crate) sibling: (&'static str, Outcome, &'static str, &'static str),
    /// The references that declare `compile_error`, besides the rejection's.
    pub(crate) declared: &'static [&'static str],
    pub(crate) expected_outcome: Outcome,
    /// The valid cases it names as keeping it refused.
    pub(crate) expected_siblings: &'static [&'static str],
}

pub(crate) struct ConstructsTestCase {
    pub(crate) description: &'static str,
    /// The `compile_error = …` line of the case.
    pub(crate) compile_error_line: &'static str,
    pub(crate) expected_ok: bool,
}

pub(crate) struct ProbedConstructsTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    /// The keys looked for in its constructs.
    pub(crate) probed: &'static [&'static str],
    /// The probed keys its constructs hold.
    pub(crate) expected_keys: &'static [&'static str],
}

/// PostgreSQL SQL, the spelling keys its scanner reads that a test expects, and those it expects absent.
pub(crate) struct PostgresSpellingsTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    /// The case's input columns, by name and PostgreSQL type.
    pub(crate) columns: &'static [(&'static str, &'static str)],
    pub(crate) expected_keys: &'static [&'static str],
    pub(crate) expected_absent_keys: &'static [&'static str],
}

pub(crate) struct EffectRefusalTestCase {
    pub(crate) description: &'static str,
    pub(crate) operation: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_refused: &'static str,
    pub(crate) expected_node: &'static str,
    pub(crate) expected_add: bool,
}

pub(crate) struct EffectSpellingsTestCase {
    pub(crate) description: &'static str,
    /// An effect case's statements, separated by `;` and a line break.
    pub(crate) sql: &'static str,
    pub(crate) expected_keys: &'static [&'static str],
    pub(crate) expected_absent_keys: &'static [&'static str],
}

/// SQLite SQL, the spelling keys its tokens must give, and keys they must not.
pub(crate) struct SqliteSpellingsTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_keys: &'static [&'static str],
    pub(crate) expected_absent_keys: &'static [&'static str],
}

/// A PostgreSQL case over an integer and a timestamptz column, and whether its column types hold timestamptz's.
pub(crate) struct ColumnTypesTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_timestamptz: bool,
}

/// A case over one STRUCT input column `x1`, in a dialect's policy and with its type and value spellings, and whether its column types count `x1`.
pub(crate) struct StructColumnTypesTestCase {
    pub(crate) description: &'static str,
    pub(crate) policy: &'static str,
    pub(crate) construct: &'static str,
    pub(crate) session_profile: &'static str,
    pub(crate) struct_type: &'static str,
    pub(crate) row: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_counted: bool,
}

/// One PostgreSQL statement and the call names it joins only by words, never by commas.
pub(crate) struct WordJoinedCallsTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_names: &'static [&'static str],
}

/// A page of the SQLite catalogue, and the names the reader's own list of its functions must equal.
pub(crate) struct AggregatePageTestCase {
    pub(crate) description: &'static str,
    /// The `source` of the catalogue forms the page documents.
    pub(crate) source: &'static str,
    pub(crate) expected_names: &'static [&'static str],
}

pub(crate) struct RefusedStatementTestCase {
    pub(crate) description: &'static str,
    pub(crate) setup: &'static [&'static str],
    pub(crate) statements: &'static [&'static str],
    /// Whether the refusal stopped at a setup statement, and a key of that statement's own; `None` when the case converts.
    pub(crate) expected_stopped: Option<(bool, &'static str)>,
}

/// A DuckDB effect and the statements each target must cite, or `None` on refusal.
pub(crate) struct ReverseCitationTestCase {
    pub(crate) description: &'static str,
    pub(crate) statement: &'static str,
    pub(crate) expected_pending: Outcome,
    pub(crate) expected_cited: Option<&'static str>,
    pub(crate) expected_databricks: Option<&'static str>,
}

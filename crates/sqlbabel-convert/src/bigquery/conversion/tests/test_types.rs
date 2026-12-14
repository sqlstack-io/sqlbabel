/// A query after the shared fixture and a part of the DuckDB SQL it must convert to.
pub(crate) struct ConvertTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_select: &'static str,
}

/// A query after the shared fixture and the constructs whose conversion relies on the divergence `zone_rules`, none where it reads no region's rules.
pub(crate) struct ZoneRulesTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_constructs: &'static [&'static str],
}

/// A query after the shared fixture that conversion refuses, the construct its refusal names, and a part of its reason.
pub(crate) struct RefuseTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_construct: &'static str,
    pub(crate) expected_reason: &'static str,
}

/// A query after the shared fixture and the result columns, by position, that rely on a divergence once converted.
pub(crate) struct ColumnDivergenceTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_columns: &'static [usize],
}

/// An effect case's setup, statements and probed tables, and the DuckDB statements then probes they convert to, or a part of the reason they are refused.
pub(crate) struct EffectTestCase {
    pub(crate) description: &'static str,
    pub(crate) setup: &'static [&'static str],
    pub(crate) statements: &'static [&'static str],
    pub(crate) probes: &'static [&'static str],
    pub(crate) expected: &'static [&'static str],
    pub(crate) expected_refusal: &'static str,
}

/// An RE2 pattern and whether every match of it holds a character.
pub(crate) struct NeverEmptyTestCase {
    pub(crate) description: &'static str,
    pub(crate) pattern: &'static str,
    pub(crate) expected_never_empty: bool,
}

/// An RE2 pattern and how many capturing groups it holds, `None` where a class does not close.
pub(crate) struct CaptureGroupsTestCase {
    pub(crate) description: &'static str,
    pub(crate) pattern: &'static str,
    pub(crate) expected_groups: Option<usize>,
}

/// A clock expression and the expected SQL fragment, absent for a refused call.
pub(crate) struct ClockTestCase {
    pub(crate) description: &'static str,
    pub(crate) expected_sql: Option<&'static str>,
}

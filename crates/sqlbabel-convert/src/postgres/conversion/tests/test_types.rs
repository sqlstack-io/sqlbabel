use sqlbabel_diagnostics::refusals::models::RefusalCategory;

use crate::postgres::conversion::models::PostgresType;

/// A query over the fixture, text its DuckDB SQL must hold, and the result columns' types.
pub(crate) struct ConvertTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_sql: &'static [&'static str],
    pub(crate) expected_types: &'static [PostgresType],
}

/// A query over the fixture, the divergence it relies on with its constructs, and text its DuckDB SQL must hold.
pub(crate) struct DivergenceTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) divergence: &'static str,
    pub(crate) expected_constructs: Option<&'static [&'static str]>,
    pub(crate) expected_sql: &'static str,
}

/// A refused query over the fixture and the construct its refusal names.
pub(crate) struct ConstructTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_construct: &'static str,
}

/// A query over the fixture and whether conversion refuses it.
pub(crate) struct RefuseTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_refused: bool,
}

/// A refused query over the fixture and a fragment its refusal's reason names.
pub(crate) struct ReasonTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_reason: &'static str,
}

/// A refused query over the fixture and the category of its refusal.
pub(crate) struct CategoryTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_category: RefusalCategory,
}

/// An effect case's setup and statements, and the DuckDB statements they convert to or a fragment of the refusal.
pub(crate) struct EffectTestCase {
    pub(crate) description: &'static str,
    pub(crate) setup: &'static [&'static str],
    pub(crate) statements: &'static [&'static str],
    /// The converted statements; none when the conversion refuses.
    pub(crate) expected_statements: &'static [&'static str],
    /// A fragment of the refusal's reason; empty when the statements convert.
    pub(crate) expected_refusal: &'static str,
}

/// An effect case one of whose statements is refused as a whole, and the construct key the refusal names.
pub(crate) struct EffectRefusalTestCase {
    pub(crate) description: &'static str,
    pub(crate) setup: &'static [&'static str],
    pub(crate) statements: &'static [&'static str],
    pub(crate) expected_construct: &'static str,
}

/// A query over the fixture and the function calls its conversion records, each with its arguments' type families.
pub(crate) struct RecordedCallTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    /// Each call written `NAME(FAMILY, ...)`, sorted.
    pub(crate) expected_calls: &'static [&'static str],
}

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

/// A refused query over the fixture and the category of its refusal.
pub(crate) struct CategoryTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_category: RefusalCategory,
}

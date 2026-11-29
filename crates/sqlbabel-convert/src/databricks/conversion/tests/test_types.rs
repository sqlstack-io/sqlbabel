use sqlbabel_diagnostics::refusals::models::RefusalCategory;

use crate::databricks::conversion::models::DatabricksType;

/// A query over the fixture, text its DuckDB SQL must hold, and the result columns' types.
pub(crate) struct ConvertTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_sql: &'static [&'static str],
    pub(crate) expected_types: &'static [DatabricksType],
}

/// A query over the fixture and text its refusal's reason must hold.
pub(crate) struct RefuseTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_reason: &'static str,
}

/// A query over the fixture and the divergences its conversion relies on.
pub(crate) struct DivergenceTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_divergences: &'static [&'static str],
}

/// A refused query and the key of the construct its refusal names.
pub(crate) struct RefusedConstructTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_key: &'static str,
}

/// A converted query and the result columns, by position, that rely on each divergence.
pub(crate) struct ColumnDivergenceTestCase {
    pub(crate) fixture: &'static str,
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_columns: &'static [(&'static str, &'static [usize])],
}

/// A refused statement and the category its first refusal has.
pub(crate) struct CategoryTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_category: RefusalCategory,
}

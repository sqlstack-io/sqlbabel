use crate::clickhouse::conversion::models::ClickHouseType;

pub(crate) struct ConstructorTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_signature: Result<&'static str, &'static str>,
}

pub(crate) struct FieldTestCase {
    pub(crate) description: &'static str,
    pub(crate) kind: &'static str,
    pub(crate) field: &'static str,
    pub(crate) expected_accepted: bool,
}

/// A query over the fixture, text its DuckDB SQL must hold, and the result columns' types.
pub(crate) struct ConvertTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_sql: &'static [&'static str],
    pub(crate) expected_types: &'static [ClickHouseType],
}

/// A refused query over the fixture and the construct its refusal names.
pub(crate) struct ConstructTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_construct: &'static str,
}

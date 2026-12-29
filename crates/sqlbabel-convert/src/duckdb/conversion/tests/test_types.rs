use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::tokens::models::Dialect;

#[cfg(feature = "clickhouse")]
pub(crate) struct SourceMappingTestCase {
    pub(crate) description: &'static str,
    pub(crate) tables: serde_json::Value,
    pub(crate) expected_mention: &'static str,
}

pub(crate) struct CatalogueTestCase {
    pub(crate) description: &'static str,
    pub(crate) statements: &'static [&'static str],
    pub(crate) probes: &'static [(&'static str, &'static str)],
    pub(crate) expected_sql: Option<&'static str>,
}

pub(crate) struct ScriptTestCase {
    pub(crate) description: &'static str,
    pub(crate) statements: Vec<String>,
    pub(crate) expected_sql: Option<&'static str>,
}

pub(crate) struct AverageTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_columns: &'static [usize],
}

pub(crate) struct MappingTestCase {
    pub(crate) description: &'static str,
    pub(crate) logical: &'static str,
    pub(crate) physical: &'static str,
    pub(crate) expected_name: Option<&'static str>,
}

pub(crate) struct MetricTestCase {
    pub(crate) description: &'static str,
    pub(crate) setup: Option<String>,
    pub(crate) query: String,
    pub(crate) expected_sql: Option<&'static str>,
}

pub(crate) struct PairMomentTestCase {
    pub(crate) description: &'static str,
    pub(crate) replace: (&'static str, &'static str),
    pub(crate) expected_guarded_product: Option<bool>,
}

pub(crate) struct SignedResultTestCase {
    pub(crate) description: &'static str,
    pub(crate) expected_min: i128,
    pub(crate) expected_max: i128,
}

/// A script with its own setup and the SQL expected for its observed write.
pub(crate) struct ObservedWriteTestCase {
    pub(crate) description: &'static str,
    pub(crate) setup: &'static [&'static str],
    pub(crate) statements: &'static [&'static str],
    pub(crate) probe: &'static str,
    pub(crate) expected_sql: Option<&'static str>,
}

pub(crate) struct ReturningTestCase {
    pub(crate) description: &'static str,
    pub(crate) statement: &'static str,
    pub(crate) expected_sql: Option<&'static str>,
}

/// A setup table that collides with a generated enum lookup view.
pub(crate) struct EnumCollisionTestCase {
    pub(crate) description: &'static str,
    pub(crate) table: &'static str,
    pub(crate) expected_reason: &'static str,
}

/// A joined mutation with literal source rows and its SQL or refusal.
pub(crate) struct JoinedMutationTestCase {
    pub(crate) description: &'static str,
    pub(crate) rows: &'static str,
    pub(crate) statement: &'static str,
    pub(crate) expected_sql: Result<&'static str, &'static str>,
}

/// A query over the shared fixture and the whole BigQuery SQL it must convert to, after the fixture.
pub(crate) struct ConvertTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_sql: &'static str,
}

/// A query over the shared fixture, the BigQuery SQL it converts to after the fixture, and the temporary functions its setup defines, in order.
pub(crate) struct JavascriptTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_sql: &'static str,
    pub(crate) expected_helpers: &'static [&'static str],
}

/// A query over the shared fixture that conversion refuses, and a part of the reason it gives.
pub(crate) struct ReasonTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: String,
    pub(crate) expected_reason: &'static str,
}

/// A query with a step call, the writer converting it, whether a reader's site table placed it, and what the conversion or its refusal mentions.
pub(crate) struct StepCallTestCase {
    pub(crate) description: &'static str,
    pub(crate) writer: Dialect,
    pub(crate) query: &'static str,
    pub(crate) placed: bool,
    pub(crate) expected_mention: &'static str,
}

/// Whether each input mode accepts a query.
pub(crate) struct InputFactsTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: String,
    pub(crate) expected_fixture: bool,
    pub(crate) expected_open: bool,
}

/// A writer's conversion of a query that relies on its fixture's rows, and its ending under open input, or `None` where open input refuses it.
pub(crate) struct OpenInputTestCase {
    pub(crate) description: &'static str,
    pub(crate) convert: fn(&str) -> Result<String, Refusal>,
    pub(crate) query: &'static str,
    pub(crate) expected_ending: Option<&'static str>,
}

pub(crate) struct RefuseTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_reason: &'static str,
}

/// Precision opt-ins and the affected columns or refusal they produce.
pub(crate) struct PrecisionTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) numeric: bool,
    pub(crate) time: bool,
    pub(crate) expected_columns: Result<&'static [(&'static str, usize)], &'static str>,
}

/// A query over the shared fixture and whether its conversion relies on DuckDB's session time zone being UTC.
pub(crate) struct SessionZoneTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_assumed: bool,
}

/// A list operation and whether its output exposes an unspecified element order.
pub(crate) struct ListOrderTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_unordered: bool,
}

/// A query over the shared fixture and whether its conversion may raise where a list outgrows GENERATE_ARRAY.
pub(crate) struct ListSizeTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_raise: bool,
}

/// A query over the shared fixture, the whole BigQuery SQL it must convert to after the fixture, and the divergences it relies on.
pub(crate) struct ReliedTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_sql: &'static str,
    pub(crate) expected_divergences: &'static [&'static str],
}

/// An effect case's statements over the standard setup, the BigQuery statements expected, and the divergences relied on.
pub(crate) struct EffectTestCase {
    pub(crate) description: &'static str,
    pub(crate) statements: &'static [&'static str],
    pub(crate) probes: &'static [&'static str],
    pub(crate) expected_statements: &'static [&'static str],
    pub(crate) expected_divergences: &'static [&'static str],
}

/// An effect case's statements over the standard setup that conversion refuses, and a part of the reason it gives.
pub(crate) struct EffectRefuseTestCase {
    pub(crate) description: &'static str,
    pub(crate) statements: &'static [&'static str],
    pub(crate) expected_reason: &'static str,
}

/// A query with the rounding allowance on just its direct gamma results.
pub(crate) struct GammaTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_columns: &'static [usize],
}

/// A result whose representation may differ only in the outermost projection.
pub(crate) struct DirectTestCase {
    pub(crate) description: &'static str,
    pub(crate) value: &'static str,
    pub(crate) expected_difference: &'static str,
    pub(crate) expected_by_default: bool,
}

/// A helper call refused for its inputs or the view restriction.
pub(crate) struct HelperRefusalTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) view: bool,
    pub(crate) expected_reason: &'static str,
}

pub(crate) struct IntegerJsonTestCase {
    pub(crate) description: &'static str,
    pub(crate) value: &'static str,
    pub(crate) expected_string_cast: bool,
}

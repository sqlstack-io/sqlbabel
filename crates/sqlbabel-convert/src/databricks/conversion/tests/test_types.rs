use sqlbabel_diagnostics::provenance::models::Estimate;
use sqlbabel_diagnostics::refusals::models::RefusalCategory;

use crate::databricks::conversion::models::DatabricksType;

/// A query over the fixture, text its DuckDB SQL must hold, and the result columns' types.
pub(crate) struct ConvertTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_sql: &'static [&'static str],
    pub(crate) expected_types: &'static [DatabricksType],
}

/// A type and its name as TYPEOF writes it, if any recording shows that name.
pub(crate) struct CatalogNameTestCase {
    pub(crate) description: &'static str,
    pub(crate) data_type: DatabricksType,
    pub(crate) expected_name: Option<&'static str>,
}

/// A query over the fixture and text its refusal's reason must hold.
pub(crate) struct RefuseTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_reason: &'static str,
}

/// A query over the fixture calling an approximate aggregate, text its conversion must hold, and the estimate it declares.
pub(crate) struct EstimateTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_sql: &'static str,
    pub(crate) expected_estimate: Estimate,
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

/// A refused effect case and the key of the construct its refusal names.
pub(crate) struct EffectConstructTestCase {
    pub(crate) description: &'static str,
    pub(crate) setup: &'static [&'static str],
    pub(crate) statements: &'static [&'static str],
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

/// An effect case's setup and statements, and their DuckDB statements or a fragment of the refusal's reason.
pub(crate) struct EffectTestCase {
    pub(crate) description: &'static str,
    pub(crate) setup: &'static [&'static str],
    pub(crate) statements: &'static [&'static str],
    /// The converted statements; none when the conversion refuses.
    pub(crate) expected_statements: &'static [&'static str],
    /// A fragment of the refusal's reason; empty when the statements convert.
    pub(crate) expected_refusal: &'static str,
}

/// One effect probe and its DuckDB query; empty when the probe is refused.
pub(crate) struct ProbeTestCase {
    pub(crate) description: &'static str,
    pub(crate) catalogue: Option<&'static str>,
    pub(crate) table: Option<&'static str>,
    pub(crate) names: &'static [&'static str],
    /// The statements under test before the probe reads.
    pub(crate) statements: &'static [&'static str],
    /// The setup the probe adds: a session probe starts DuckDB in the zone a Databricks session starts in.
    pub(crate) expected_setup: &'static str,
    pub(crate) expected_probe: &'static str,
}

/// A script under a zone other than UTC, and the refusal its conversion gives, if any.
pub(crate) struct ZoneTestCase {
    pub(crate) description: &'static str,
    pub(crate) setup: &'static [&'static str],
    pub(crate) statements: &'static [&'static str],
    pub(crate) expected_refusal: Option<&'static str>,
}

/// Form-links text, a statement key a refusal names, and whether the links account for it exactly once.
pub(crate) struct StatementKeyTestCase {
    pub(crate) description: &'static str,
    pub(crate) links: &'static str,
    pub(crate) key: &'static str,
    pub(crate) expected_accounted: bool,
}

/// Keys added to every key a refusal can name, and those of them all the form links do not account for exactly once.
pub(crate) struct RefusalKeysTestCase {
    pub(crate) description: &'static str,
    pub(crate) added_keys: &'static [&'static str],
    pub(crate) expected_unaccounted: &'static [&'static str],
}

/// The text of statement-key constants, and the `stmt_` keys it spells that no refusal key or CREATE TABLE property holds.
pub(crate) struct KeyConstantsTestCase {
    pub(crate) description: &'static str,
    pub(crate) constants: &'static str,
    pub(crate) expected_missing: &'static [&'static str],
}

/// A converted query, and each divergence its runtime guards rely on with the constructs it is recorded on.
pub(crate) struct GuardConstructTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_constructs: &'static [(&'static str, &'static [&'static str])],
}

/// A converted query and each divergence it relies on with the constructs that rely on it.
pub(crate) struct ConstructDivergenceTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_divergences: &'static [(&'static str, &'static [&'static str])],
}

pub(crate) struct GapTestCase {
    pub(crate) description: &'static str,
    pub(crate) text: &'static str,
    pub(crate) expected_interval: Option<(i32, i32, i64)>,
}

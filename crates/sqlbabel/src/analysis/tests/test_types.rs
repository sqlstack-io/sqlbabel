use sqlbabel_convert::snowflake::conversion::models::ConversionBudget;
use sqlbabel_diagnostics::refusals::models::RefusalCategory;
use sqlbabel_semantics::schemas::models::Holding;

pub(crate) struct MetricBindingTestCase {
    pub(crate) description: &'static str,
    pub(crate) expression: &'static str,
    pub(crate) expected_bound: bool,
}

pub(crate) struct LocalScriptTestCase {
    pub(crate) description: &'static str,
    pub(crate) steps: &'static str,
    pub(crate) expected_converted: bool,
}

pub(crate) struct StageReplayTestCase {
    pub(crate) description: &'static str,
    pub(crate) probe: &'static str,
    pub(crate) expected_value: &'static str,
}

pub(crate) struct JsonReaderTestCase {
    pub(crate) description: &'static str,
    pub(crate) document: &'static str,
    pub(crate) expected_automatic_rows: &'static [&'static str],
}

pub(crate) struct AnalyzeTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_summary: AnalysisSummary,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AnalysisSummary {
    pub(crate) parsed: bool,
    pub(crate) statements: usize,
    pub(crate) categories: Vec<RefusalCategory>,
    pub(crate) converted: bool,
}

pub(crate) struct EquivalenceCasesTestCase {
    pub(crate) description: &'static str,
    pub(crate) expected_mismatches: Vec<String>,
}

pub(crate) struct DivergenceModeTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) strict: bool,
    pub(crate) expected_outcome: DivergenceModeOutcome,
}

pub(crate) struct PythonModeTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) strict: bool,
    pub(crate) runtime: bool,
    pub(crate) expected_outcome: DivergenceModeOutcome,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DivergenceModeOutcome {
    pub(crate) converted: bool,
    pub(crate) divergences: Vec<(String, Vec<String>)>,
    pub(crate) categories: Vec<RefusalCategory>,
}

#[derive(Debug)]
pub(crate) struct FunctionBodyTestCase {
    pub(crate) description: &'static str,
    pub(crate) name: &'static str,
    pub(crate) body: &'static str,
    pub(crate) call: &'static str,
    pub(crate) expected_values: Vec<String>,
}

pub(crate) struct EventResultTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) payload: &'static str,
    pub(crate) expected_values: Vec<String>,
}

pub(crate) struct CaseProvenanceTestCase {
    pub(crate) description: &'static str,
    pub(crate) reference: &'static str,
    pub(crate) expected_rules: Vec<String>,
}

pub(crate) struct GuardedConditionTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_gated: bool,
}

pub(crate) struct LargeLiteralTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: String,
    pub(crate) expected_converted: bool,
    pub(crate) expected_budget_seconds: u64,
}

pub(crate) struct CompositionTestCase {
    pub(crate) description: &'static str,
    pub(crate) columns: usize,
    pub(crate) depths: [usize; 3],
    /// How many times the time at the first depth the last depth may take: linear, with room for noise.
    pub(crate) expected_max_time_ratio: u32,
}

pub(crate) struct BudgetTestCase {
    pub(crate) description: &'static str,
    pub(crate) budget: ConversionBudget,
    pub(crate) expected_category: Option<RefusalCategory>,
    pub(crate) expected_reason_fragment: &'static str,
}

pub(crate) struct LocationTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) declared: Option<&'static str>,
    pub(crate) budget: Option<ConversionBudget>,
    pub(crate) expected_places: Vec<(RefusalCategory, &'static str, [usize; 2])>,
}

pub(crate) struct FunctionLocationTestCase {
    pub(crate) description: &'static str,
    pub(crate) body: &'static str,
    pub(crate) expected_places: Vec<(RefusalCategory, &'static str, [usize; 2])>,
}

pub(crate) struct RowCountTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_rows: Result<usize, Vec<String>>,
}

pub(crate) struct RaisePlacesTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_places: Result<Vec<Vec<[usize; 2]>>, Vec<String>>,
}

pub(crate) struct RaisedPlacesTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_places: Result<Vec<[usize; 2]>, Vec<String>>,
}

pub(crate) struct ReformattedTestCase {
    pub(crate) description: &'static str,
    pub(crate) texts: &'static [&'static str],
    pub(crate) expected_identical: Result<bool, Vec<String>>,
}

pub(crate) struct StructuredTypeTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_refusal: Result<usize, Vec<String>>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CollectedSummary {
    pub(crate) constructs: Vec<String>,
    pub(crate) possibly_incomplete: bool,
}

pub(crate) struct CollectedRefusalsTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_summary: CollectedSummary,
}

pub(crate) struct CollectionIsolationTestCase {
    pub(crate) description: &'static str,
    pub(crate) converting: &'static [&'static str],
    pub(crate) refused: &'static str,
    /// Converting statements, refusals collected, and whether the SQL stayed byte-identical.
    pub(crate) expected_outcome: (usize, usize, bool),
}

pub(crate) struct PlacedStepsTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) holding: Holding,
    pub(crate) expected_steps: &'static [&'static str],
}

pub(crate) struct FirstValueTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    /// The first value as text, or a fragment of the refusal reason or DuckDB error.
    pub(crate) expected_outcome: Result<&'static str, &'static str>,
}

/// A `FirstValueTestCase` whose SQL is built from shared parts.
pub(crate) struct BuiltFirstValueTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: String,
    /// The first value as text, or a fragment of the refusal reason or DuckDB error.
    pub(crate) expected_outcome: Result<&'static str, &'static str>,
}

pub(crate) struct ArgumentCopiesTestCase {
    pub(crate) description: &'static str,
    /// A query writing `ARGUMENT` once in its source.
    pub(crate) wrapper: &'static str,
    /// The most times the converted SQL may write the argument.
    pub(crate) expected_most_copies: usize,
}

pub(crate) struct EmittedGrowthTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_bindings: usize,
}

pub(crate) struct SessionTimeZoneTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) strict: bool,
    pub(crate) utc_session: bool,
    pub(crate) expected_outcome: DivergenceModeOutcome,
}

pub(crate) struct LoadOverrideTestCase {
    pub(crate) name: &'static str,
    pub(crate) description: &'static str,
    pub(crate) text: &'static str,
    pub(crate) expected_outcome: Result<(&'static str, usize), &'static str>,
}

pub(crate) struct EverydayCorpusTestCase {
    pub(crate) description: &'static str,
    pub(crate) directory: &'static str,
    pub(crate) expected_regressions: Vec<String>,
    pub(crate) expected_rejections_not_caught: Vec<&'static str>,
}

/// The everyday corpus file.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EverydayCorpus {
    pub(crate) query: Vec<EverydayQuery>,
}

/// One everyday query and the outcome recorded for it.
#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EverydayQuery {
    pub(crate) category: String,
    pub(crate) sql: String,
    pub(crate) expect: String,
    pub(crate) expect_repository: String,
    /// Snowflake's recorded verdict, `compiles` or `rejects <errno>`, where one was recorded.
    #[serde(default)]
    pub(crate) snowflake: Option<String>,
    /// The strict translation's result on the corpus's fixture rows, where it has them.
    #[serde(default)]
    pub(crate) result: Option<String>,
    /// The repository-policy translation's result on the fixture rows.
    #[serde(default)]
    pub(crate) result_repository: Option<String>,
    /// Set where Snowflake's verdict on the query is not recorded yet.
    #[serde(default)]
    pub(crate) uncertain: bool,
}

/// Single-line converted SQL and its expected layout.
pub(crate) struct LayoutTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_layout: &'static str,
}

/// SQL the formatter refuses, and the reason its check gives.
pub(crate) struct LayoutFallbackTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_reason: &'static str,
}

/// Helper macros laid out and created in DuckDB, and the failures expected.
pub(crate) struct LayoutCreationTestCase {
    pub(crate) description: &'static str,
    pub(crate) expected_failures: Vec<String>,
}

pub(crate) struct SetResultTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: String,
    /// Each result column as its name and DuckDB type.
    pub(crate) expected_columns: Vec<&'static str>,
    /// The rows as text, sorted.
    pub(crate) expected_rows: Vec<Vec<String>>,
}

/// A converted query's column names and DuckDB types, then its rows as text, sorted.
pub(crate) type ShopResult = (Vec<String>, Vec<Vec<String>>);

/// Override files in one folder, by file name, and the error loading them names.
pub(crate) struct WithOverridesTestCase {
    pub(crate) description: &'static str,
    pub(crate) files: &'static [(&'static str, &'static str)],
    /// The error with the folder written `<dir>`.
    pub(crate) expected_error: &'static str,
}

pub(crate) struct SourceTypesTestCase {
    pub(crate) description: &'static str,
    pub(crate) policy: &'static str,
    pub(crate) case_file: &'static str,
    pub(crate) expected_types: Option<Vec<&'static str>>,
}

pub(crate) struct SqliteOverflowTestCase {
    pub(crate) description: &'static str,
    pub(crate) rows: &'static str,
    pub(crate) operation: &'static str,
    /// DuckDB's value, or the kind of error it raises, such as `Out of Range Error`.
    pub(crate) expected_value: Result<duckdb::types::Value, &'static str>,
}

pub(crate) struct BoundReplayTestCase {
    pub(crate) description: &'static str,
    pub(crate) case_file: &'static str,
    pub(crate) expected_row: (i64, String, Vec<u8>),
    pub(crate) expected_source_types: Option<Vec<String>>,
}

pub(crate) struct OwnLayoutTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    /// `Some(true)` when verify takes the line as its own layout, `None` when it fails it.
    pub(crate) expected_own_layout: Option<bool>,
}

/// An integer update, including a predicate that leaves the table untouched.
pub(crate) struct SnowflakeReplayTestCase {
    pub(crate) description: &'static str,
    pub(crate) statement: &'static str,
    pub(crate) expected_count: u64,
    pub(crate) expected_first: &'static str,
}

/// A Databricks REPLACE run through the converter and DuckDB: the rows of the query it replaces with, and what the statement reports and the table holds afterwards.
pub(crate) struct ReplaceReplayTestCase {
    pub(crate) description: &'static str,
    pub(crate) query_rows: &'static str,
    pub(crate) expected_outcome: &'static str,
    pub(crate) expected_rows: &'static str,
}

/// One dialect's recorded translation cases, whose calls as written the converter must record one for one.
pub(crate) struct WrittenCallsTestCase {
    pub(crate) description: &'static str,
    /// The environment variable naming the dialect's pinned evidence root.
    pub(crate) evidence_root: &'static str,
    /// The dialect's directory under `convert/`, and its policy file under `crates/sqlbabel-policy`.
    pub(crate) dialect: &'static str,
    /// Counts the call nodes of one statement in the dialect.
    pub(crate) call_nodes: fn(&str) -> usize,
    /// The cases whose recorded calls differ from their call nodes in number.
    pub(crate) expected_miscounted: &'static [&'static str],
}

pub(crate) struct StrictReplayTestCase {
    pub(crate) policy_file: &'static str,
    pub(crate) description: &'static str,
    pub(crate) dialect: sqlbabel_policy::policy::models::EvidenceDialect,
    pub(crate) convert: fn(
        &sqlbabel_evidence::cases::models::LoadedCase,
        &crate::analysis::models::PipelineConverter,
    ) -> Vec<&'static str>,
    pub(crate) expected_changes: &'static [String],
}

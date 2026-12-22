//! The policy schema. Every struct rejects unknown keys.

use std::collections::BTreeMap;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::policy::_helpers::parsing::parse_policy;
use crate::policy::errors::PolicyError;

/// The whole policy file.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// The schema version; see `SCHEMA_VERSION`.
    pub schema_version: u32,
    /// How recorded and replayed results are compared.
    pub comparator: ComparatorPolicy,
    /// Session settings cases are recorded and replayed under, by profile name.
    pub session_profiles: BTreeMap<String, SessionProfile>,
    /// The edge-case input tags every case file of a category must cover, by category.
    pub edge_cases: BTreeMap<String, EdgeCaseRequirement>,
    /// Constructs whose source values DuckDB cannot reproduce but whose behaviour is consistent.
    #[serde(default)]
    pub divergences: BTreeMap<String, Divergence>,
    /// Limits on converting one statement; absent, the built-in defaults apply.
    #[serde(default)]
    pub conversion_budget: Option<ConversionBudgetPolicy>,
    /// The warehouse the cases were recorded on; absent, Snowflake.
    #[serde(default)]
    pub source_dialect: EvidenceDialect,
    /// Where a DuckDB query's conversion is recorded. Existing policies record on BigQuery.
    #[serde(default)]
    pub duckdb_target: DuckdbTarget,
    /// Effect statements only one engine reports an affected-row count for, by the source engine's command tag, each with why; every other count is compared.
    #[serde(default)]
    pub uncounted_statements: BTreeMap<String, String>,
    /// Recorded cases whose guard raises a divergence, by `<file>#<id>` under the cases directory, for cases whose file cannot name it; a listed case may not also declare `expected_divergence`.
    #[serde(default)]
    pub expected_divergences: BTreeMap<String, String>,
}

/// Recording targets for DuckDB input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DuckdbTarget {
    /// BigQuery GoogleSQL.
    #[default]
    Bigquery,
    /// ClickHouse SQL.
    ClickHouse,
    /// Databricks SQL.
    Databricks,
    /// Snowflake SQL.
    Snowflake,
}

/// The warehouse a policy's cases were recorded on, which fixes how a case's source SQL is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceDialect {
    /// Snowflake: input rows as a `UNION ALL` of typed `SELECT`s.
    #[default]
    Snowflake,
    /// Databricks SQL: input rows as one `VALUES` list of `CAST` literals.
    Databricks,
    /// PostgreSQL: input rows as one parenthesised `VALUES` list of `CAST` literals.
    Postgres,
    /// SQLite: input rows as a `VALUES` list of literals named by the `WITH` clause, each value keeping its own storage class.
    Sqlite,
    /// BigQuery: input rows as a `UNION ALL` of `SELECT`s of `CAST` literals, BigQuery having no `VALUES`.
    Bigquery,
    /// DuckDB → BigQuery: DuckDB source SQL, whose BigQuery conversion is recorded on BigQuery.
    Duckdb,
    /// ClickHouse: input rows as a `values()` table function with the declared column types, named by the `WITH` clause.
    #[serde(rename = "clickhouse")]
    ClickHouse,
}

impl EvidenceDialect {
    /// The name a case hash and a pending file record.
    pub fn name(self) -> &'static str {
        match self {
            Self::Snowflake => "snowflake",
            Self::Databricks => "databricks",
            Self::Postgres => "postgres",
            Self::Sqlite => "sqlite",
            Self::Bigquery => "bigquery",
            Self::Duckdb => "duckdb",
            Self::ClickHouse => "clickhouse",
        }
    }

    /// The dialect's name as its vendor writes it, for messages.
    pub fn title(self) -> &'static str {
        match self {
            Self::Snowflake => "Snowflake",
            Self::Databricks => "Databricks",
            Self::Postgres => "PostgreSQL",
            Self::Sqlite => "SQLite",
            Self::Bigquery => "BigQuery",
            Self::Duckdb => "DuckDB",
            Self::ClickHouse => "ClickHouse",
        }
    }

    /// Whether this is Snowflake, the dialect a result names by leaving its dialect out.
    pub fn is_snowflake(&self) -> bool {
        *self == Self::Snowflake
    }
}

/// How long converting one statement may take and how much SQL it may emit, before it is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversionBudgetPolicy {
    /// Wall time for converting one statement, in milliseconds.
    pub milliseconds: u64,
    /// Emitted SQL may be this many times the source text the statement came from.
    pub size_ratio: u64,
    /// Emitted SQL up to this many bytes is always within budget.
    pub minimum_bytes: u64,
}

/// Comparator settings.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparatorPolicy {
    /// How result column names are matched.
    pub column_names: ColumnNameMatching,
    /// DuckDB's `default_null_order` during replay.
    pub null_order: NullOrder,
    /// How zoned timestamps compare.
    pub timestamp_tz: TimestampTzComparison,
    /// Allowed distance in units in the last place, by replayed float type.
    pub float_ulps: FloatUlps,
    /// Snowflake and DuckDB result types that count as equal.
    pub type_equality: Vec<TypeEquality>,
    /// Wider 64-bit float limits by result column position, set by verify, never by a policy file.
    #[serde(skip)]
    pub float64_column_ulps: BTreeMap<usize, u64>,
}

/// How result column names are matched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnNameMatching {
    /// Names must be byte-identical.
    #[default]
    Exact,
    /// Names must be equal after ASCII upper-casing; Snowflake upper-cases unquoted names.
    CaseInsensitive,
}

/// DuckDB's `default_null_order` values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NullOrder {
    /// NULLs first in both directions.
    NullsFirst,
    /// NULLs last in both directions.
    NullsLast,
    /// NULLs first ascending, last descending.
    NullsFirstOnAscLastOnDesc,
    /// NULLs last ascending, first descending.
    #[default]
    NullsLastOnAscFirstOnDesc,
}

impl NullOrder {
    /// The DuckDB setting value.
    pub fn duckdb_setting(self) -> &'static str {
        match self {
            Self::NullsFirst => "nulls_first",
            Self::NullsLast => "nulls_last",
            Self::NullsFirstOnAscLastOnDesc => "nulls_first_on_asc_last_on_desc",
            Self::NullsLastOnAscFirstOnDesc => "nulls_last_on_asc_first_on_desc",
        }
    }
}

/// How zoned timestamps compare.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimestampTzComparison {
    /// The same instant.
    Instant,
    /// The same instant and the same zone label.
    #[default]
    InstantAndZone,
}

/// Allowed float distance in units in the last place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloatUlps {
    /// For 32-bit replayed floats.
    pub float32: u32,
    /// For 64-bit replayed floats.
    pub float64: u32,
}

/// A Snowflake result type and the DuckDB result type that counts as equal to it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypeEquality {
    /// A Snowflake type pattern such as `NUMBER(p,s)`; lower-case names bind parameters.
    pub snowflake: String,
    /// A DuckDB type pattern such as `DECIMAL(p,s)`, using only names the Snowflake side binds.
    pub duckdb: String,
    /// Why the two types hold the same values.
    pub reason: String,
    /// Parameters, named on both sides, that the DuckDB type may hold larger than the recorded type binds, such as a decimal scale wider than the widest recorded value's; none by default, where every parameter is equal.
    #[serde(default)]
    pub wider: Vec<String>,
    /// DuckDB-side parameters the recorded type does not bind, each key a parameter such as `s` or a difference such as `p - s`, with the inclusive range it must fall in; none by default, where the DuckDB side binds no parameter of its own.
    #[serde(default)]
    pub free: BTreeMap<String, [i64; 2]>,
}

/// Session settings for recording and replay.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionProfile {
    /// What the profile is for.
    pub description: String,
    /// Snowflake session parameters set while recording; part of every case hash.
    pub snowflake: BTreeMap<String, SessionValue>,
    /// Parsing and formatting parameters set while recording and checked, but not hashed.
    #[serde(default)]
    pub pinned: BTreeMap<String, SessionValue>,
    /// Defaults of the schema the cases run in, such as `DEFAULT_COLLATION`: never set, read once into the recorded session defaults and checked.
    #[serde(default)]
    pub fixture_schema: BTreeMap<String, SessionValue>,
    /// DuckDB's `TimeZone` during replay.
    pub duckdb_time_zone: String,
}

/// A session parameter value.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum SessionValue {
    /// A boolean parameter.
    Boolean(bool),
    /// An integer parameter.
    Integer(i64),
    /// A text parameter.
    Text(String),
}

impl SessionValue {
    /// The value as text: booleans in lower case, integers in digits, text as written.
    pub fn text(&self) -> String {
        match self {
            Self::Boolean(flag) => flag.to_string(),
            Self::Integer(number) => number.to_string(),
            Self::Text(text) => text.clone(),
        }
    }
}

/// The input tags a category's case files must cover between them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeCaseRequirement {
    /// What the category covers.
    pub description: String,
    /// Tags that at least one case of every case file must carry.
    pub required: Vec<String>,
    /// Whether the category's cases carry no tag at all: cases kept because evidence is append-only, which measure no form.
    #[serde(default)]
    pub tagless: bool,
}

/// A known divergence and how each mode treats it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Divergence {
    /// Construct keys such as `fn:HASH`.
    pub constructs: Vec<String>,
    /// How the recorded cases are replayed: converting with it, or refusing it.
    pub replay: DivergenceMode,
    /// What users get without a `sqlbabel.toml` saying otherwise.
    pub default: BuiltinDefault,
    /// Why values differ and what stays consistent.
    pub reason: String,
    /// Whether relying on it can return a different value, or only raise.
    pub failure: DivergenceFailure,
    /// DuckDB's own errors that are this divergence's failure, as `*` patterns over a first line.
    #[serde(default)]
    pub native_errors: Vec<String>,
    /// A named assumption: relying on it gives a wrong value, not an error, where it does not hold.
    #[serde(default)]
    pub assumption: bool,
    /// Whether `--strict` still lets a conversion rely on it: only a guard that raises where the engines differ, never a different value.
    #[serde(default)]
    pub kept_under_strict: bool,
    /// How many units in the last place a 64-bit float may differ by in a case relying on it.
    #[serde(default)]
    pub float64_ulps: u32,
    /// Per data family, the last-place units a 64-bit float may differ by; others compare exactly.
    #[serde(default)]
    pub float64_family_ulps: BTreeMap<String, u64>,
    /// Whether the source returns an estimate whose documented bound the conversion records: a case relying on it is judged against that bound and never reads as matching.
    #[serde(default)]
    pub estimate: bool,
}

/// What relying on a known divergence can do where DuckDB and Snowflake differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DivergenceFailure {
    /// The converted SQL raises wherever DuckDB could differ, and never returns a different value.
    Loud,
    /// The converted SQL can return a different value.
    Value,
    /// The converted SQL returns one of the group's values, which may be another than the source's.
    Member,
}

/// How the recorded cases are replayed with a known divergence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DivergenceMode {
    /// Convert with a warning naming the location and the reason.
    Warn,
    /// Refuse.
    Refuse,
}

/// The built-in default for a known divergence, which a user's `[allow]` can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuiltinDefault {
    /// Converted with a warning unless the user refuses it.
    Allow,
    /// Refused unless the user allows it.
    Refuse,
}

/// A parsed type pattern such as `NUMBER(p,s)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypePattern {
    /// The upper-case type name.
    pub base: String,
    /// The parameters.
    pub arguments: Vec<PatternArgument>,
}

/// One type-pattern parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatternArgument {
    /// A fixed number.
    Literal(i64),
    /// A lower-case name bound by the first match.
    Variable(String),
    /// An upper-case keyword, such as the `ANY` of `GEOMETRY(ANY)`, or a quoted one, such as the `'ASIA/KOLKATA'` of `DATETIME64(3,'ASIA/KOLKATA')`, quotes kept, matching only itself.
    Keyword(String),
}

/// A policy file's text, validated as `load_policy` validates a file; for callers without files.
impl FromStr for Policy {
    type Err = PolicyError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        parse_policy(text)
    }
}

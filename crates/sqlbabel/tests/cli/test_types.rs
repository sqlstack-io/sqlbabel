pub(crate) struct CommandTestCase {
    pub(crate) description: &'static str,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) mention: &'static str,
    pub(crate) expected_outcome: CommandOutcome,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CommandOutcome {
    pub(crate) exit_code: Option<i32>,
    pub(crate) wrote_pending_files: bool,
    pub(crate) stderr_mentions: bool,
}

pub(crate) struct DivergenceTestCase {
    pub(crate) description: &'static str,
    pub(crate) case_marker: &'static str,
    pub(crate) policy_default: &'static str,
    pub(crate) expected_outcome: DivergenceOutcome,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DivergenceOutcome {
    pub(crate) exit_code: Option<i32>,
    pub(crate) verdict: String,
}

pub(crate) struct ReviewTestCase {
    pub(crate) description: &'static str,
    pub(crate) file: &'static str,
    pub(crate) expected_lines: &'static [&'static str],
}

/// One `sqlbabel review` of a copy of the repository: its exit code and export directory.
pub(crate) struct ReviewedRepository {
    pub(crate) exit_code: Option<i32>,
    pub(crate) directory: tempfile::TempDir,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReviewOutcome {
    pub(crate) exit_code: Option<i32>,
    pub(crate) missing_lines: Vec<String>,
}

pub(crate) struct ErrorCheckTestCase {
    pub(crate) description: &'static str,
    pub(crate) recorded_error: Option<(i64, &'static str)>,
    pub(crate) audited_message: Option<&'static str>,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) expected_outcome: ErrorCheckOutcome,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ErrorCheckOutcome {
    pub(crate) exit_code: Option<i32>,
    pub(crate) verdict: String,
    pub(crate) error_check: String,
    pub(crate) snowflake_message: Option<String>,
}

#[derive(Debug)]
pub(crate) struct FunctionMacroTestCase {
    pub(crate) description: &'static str,
    pub(crate) returns: &'static str,
    pub(crate) body: &'static str,
    pub(crate) call: &'static str,
    pub(crate) flags: &'static [&'static str],
    pub(crate) expected_outcome: FunctionMacroOutcome,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FunctionMacroOutcome {
    pub(crate) exit_code: Option<i32>,
    pub(crate) values: Vec<String>,
}

pub(crate) struct CoverageTestCase {
    pub(crate) description: &'static str,
    pub(crate) key_families: &'static str,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) expected_outcome: CoverageOutcome,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CoverageOutcome {
    pub(crate) exit_code: Option<i32>,
    pub(crate) shape_gaps: Vec<String>,
    pub(crate) hazard_gaps: Vec<String>,
}

pub(crate) struct PendingFlagsTestCase {
    pub(crate) description: &'static str,
    pub(crate) expected_flags: Vec<(String, Option<bool>, Option<bool>)>,
}

/// The listed references, whether the copied case shares the original's hash, and the pending files.
pub(crate) struct PendingHashesTestCase {
    pub(crate) description: &'static str,
    pub(crate) expected_outcome: (Vec<&'static str>, bool, usize),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ConvertOutcome {
    pub(crate) exit_code: Option<i32>,
    pub(crate) printed_sql: bool,
    pub(crate) json_converted: Option<bool>,
    pub(crate) stderr_mentions: bool,
}

pub(crate) struct ConvertTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) flags: &'static [&'static str],
    pub(crate) mention: &'static str,
    pub(crate) expected_outcome: ConvertOutcome,
}

/// A conversion run beside a `sqlbabel.toml` holding `config`, with what its output mentions and its exit code.
pub(crate) struct DiscoveredConfigTestCase {
    pub(crate) description: &'static str,
    pub(crate) config: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) flags: &'static [&'static str],
    pub(crate) mention: &'static str,
    pub(crate) expected_exit_code: Option<i32>,
}

/// A script converted under the defaults and under `--strict`, with what each mentions.
pub(crate) struct StrictModeTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_default_mention: &'static str,
    pub(crate) expected_default_exit_code: i32,
    pub(crate) expected_strict_mention: &'static str,
    pub(crate) expected_strict_exit_code: i32,
}

pub(crate) struct ScriptTestCase {
    pub(crate) description: &'static str,
    pub(crate) dialect: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_stdout: &'static str,
    pub(crate) expected_mention: &'static str,
}

pub(crate) struct MergeMatchTestCase {
    pub(crate) description: &'static str,
    pub(crate) dialect: &'static str,
    /// The tables before the MERGE.
    pub(crate) setup: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) table: &'static str,
    /// The target's rows after the MERGE, or `Err(true)` where the source dialect rejects it with DuckDB's matched-twice error.
    pub(crate) expected_outcome: Result<&'static [&'static str], bool>,
}

/// A Databricks MERGE run on DuckDB: its affected-row count and the target's keys afterwards.
pub(crate) struct MergeCountTestCase {
    pub(crate) description: &'static str,
    /// The tables, their rows and the MERGE.
    pub(crate) script: &'static str,
    pub(crate) expected_affected: i64,
    pub(crate) expected_keys: &'static [i64],
}

pub(crate) struct ZoneScriptTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) table: &'static str,
    pub(crate) expected_rows: &'static [&'static str],
}

pub(crate) struct ConvertedRunTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_error: Option<&'static str>,
}

pub(crate) struct ColumnNameTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) flags: &'static [&'static str],
    pub(crate) expected_names: Vec<String>,
}

pub(crate) struct PolicyFreeTestCase {
    pub(crate) description: &'static str,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) policy_file: Option<&'static str>,
    pub(crate) expected_exit_code: Option<i32>,
}

pub(crate) struct ValueTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_value: &'static str,
}

pub(crate) struct ReadCheckTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_value: Option<&'static str>,
    pub(crate) expected_repeat_raised: bool,
}

/// A query over FLATTEN rows: the value it returns on DuckDB, or whether it raises flatten_tie_order.
pub(crate) struct FlattenOrderTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_value: Option<&'static str>,
    pub(crate) expected_tie_raised: bool,
}

pub(crate) struct RunErrorTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_mention: &'static str,
}

/// Databricks SQL converted with `flags` and run on DuckDB: its first column, `None` when it raises, and what its error mentions, empty when it runs.
pub(crate) struct FlaggedColumnTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) flags: &'static [&'static str],
    pub(crate) expected_value: Option<&'static str>,
    pub(crate) expected_mention: &'static str,
}

pub(crate) struct PythonRunTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) handlers: &'static [(&'static str, &'static str)],
    pub(crate) expected_refused_without_runtime: Option<bool>,
    pub(crate) expected_functions: serde_json::Value,
    pub(crate) expected_rows: &'static [&'static [&'static str]],
}

pub(crate) struct CountedCallsTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) handlers: &'static [(&'static str, &'static str)],
    pub(crate) expected_distinct_values: usize,
}

pub(crate) struct PythonRefusalTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_mention: &'static str,
}

pub(crate) struct CrossingTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) handler: (&'static str, &'static str),
    pub(crate) expected_mention: &'static str,
}

pub(crate) struct OverrideTestCase {
    pub(crate) description: &'static str,
    pub(crate) strict: bool,
    /// `NAME=<sha256>` to pass as verified; empty means the body's own hash.
    pub(crate) verified_sha256: Option<&'static str>,
    pub(crate) expected_value: Option<&'static str>,
    pub(crate) expected_refusal: Option<&'static str>,
}

pub(crate) struct OverrideFailureTestCase {
    pub(crate) description: &'static str,
    pub(crate) body: &'static str,
    pub(crate) expected_mention: &'static str,
}

pub(crate) struct DedicatedOverrideTestCase {
    pub(crate) description: &'static str,
    pub(crate) replaces: &'static str,
    pub(crate) body: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_value: Option<&'static str>,
    pub(crate) expected_failure: Option<&'static str>,
}

pub(crate) struct ConvertDiagnosticTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) flags: &'static [&'static str],
    pub(crate) expected_text: &'static str,
    pub(crate) expected_json: (&'static str, &'static str, u64, u64),
}

pub(crate) struct PlacedNameTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_text: &'static str,
    pub(crate) expected_span: (&'static str, u64, u64),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FunctionStdinOutcome {
    pub(crate) exit_code: Option<i32>,
    pub(crate) converted: Option<bool>,
    pub(crate) first_code: Option<String>,
    pub(crate) stderr_lines: Vec<String>,
}

pub(crate) struct FunctionStdinTestCase {
    pub(crate) description: &'static str,
    pub(crate) name: &'static str,
    pub(crate) body: &'static str,
    pub(crate) expected_outcome: FunctionStdinOutcome,
}

pub(crate) struct OutputFormatTestCase {
    pub(crate) description: &'static str,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) expected_exit_code: Option<i32>,
    pub(crate) expected_stdout_prefix: &'static str,
}

pub(crate) struct ExplainTestCase {
    pub(crate) description: &'static str,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) policy_file: Option<&'static str>,
    pub(crate) input: &'static str,
    pub(crate) expected_exit_code: Option<i32>,
    pub(crate) expected_stdout_mentions: &'static [&'static str],
    pub(crate) expected_stderr_mention: &'static str,
}

pub(crate) struct ColorTestCase {
    pub(crate) description: &'static str,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) sql: &'static str,
    pub(crate) environment: &'static [(&'static str, &'static str)],
    pub(crate) expected_exit_code: Option<i32>,
    pub(crate) expected_stdout: &'static str,
    pub(crate) expected_stderr: &'static str,
}

pub(crate) struct CheckCommandTestCase {
    pub(crate) description: &'static str,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) sql: &'static str,
    pub(crate) expected_exit_code: Option<i32>,
    pub(crate) expected_stdout_prefix: &'static str,
    pub(crate) expected_stderr_mention: &'static str,
}

/// A dialect whose rule examples in dialect_rules.toml `check` must each report under their code.
pub(crate) struct RuleExampleTestCase {
    pub(crate) description: &'static str,
    pub(crate) dialect: &'static str,
    pub(crate) expected_examples: usize,
}

pub(crate) struct CallDepthCommandTestCase {
    pub(crate) description: &'static str,
    pub(crate) arguments: &'static [&'static str],
    /// The SQL is a SELECT of this many nested ABS calls.
    pub(crate) levels: usize,
    pub(crate) expected_exit_code: Option<i32>,
    pub(crate) expected_stderr_mentions: &'static [&'static str],
    /// Text stderr must not hold, such as a code the case must not report.
    pub(crate) expected_stderr_absences: &'static [&'static str],
}

pub(crate) struct FailureKindTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) flags: &'static [&'static str],
    pub(crate) expected_converted: bool,
    pub(crate) expected_failures: &'static [(&'static str, &'static str)],
}

pub(crate) struct CompareTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) ordered: bool,
    pub(crate) arrow_sha256: Option<&'static str>,
    pub(crate) expected_outcome: &'static str,
}

/// A recorded error the environment answered, and what `verify --translation-statements` writes for it.
pub(crate) struct EnvironmentFaultTestCase {
    pub(crate) description: &'static str,
    pub(crate) reason: &'static str,
    pub(crate) expected_outcome: &'static str,
    pub(crate) expected_fault: &'static str,
}

/// A recorded case and what `verify --translation-statements` must write for it.
pub(crate) struct TranslationStatementTestCase {
    pub(crate) description: &'static str,
    pub(crate) id: &'static str,
    pub(crate) expected_outcome: &'static str,
    pub(crate) expected_codes: &'static [&'static str],
    pub(crate) expected_refused: &'static [&'static str],
    /// One construct its statement must list as used.
    pub(crate) expected_use: &'static str,
}

/// A flat chain of `terms` copies of an operand joined by `operator`, and how converting it ends.
pub(crate) struct DeepChainTestCase {
    pub(crate) description: &'static str,
    pub(crate) operator: &'static str,
    pub(crate) operand: &'static str,
    pub(crate) terms: usize,
    pub(crate) expected_exit: Option<i32>,
    /// Text standard error must hold, such as the refusal's code.
    pub(crate) expected_mention: &'static str,
}

/// A statement refused for a divergence under some flags, and the help it must give.
pub(crate) struct DivergenceHelpTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) flags: &'static [&'static str],
    pub(crate) expected_help: &'static str,
}

/// A malformed source file and the words its error must use.
pub(crate) struct SourceErrorTestCase {
    pub(crate) description: &'static str,
    pub(crate) sources: &'static str,
    pub(crate) expected_error: &'static str,
}

/// Convert flags and the SQL convert prints under them, from standard output or `--json`'s `sql`.
pub(crate) struct LayoutFlagsTestCase {
    pub(crate) description: &'static str,
    pub(crate) flags: &'static [&'static str],
    pub(crate) expected_sql: &'static str,
}

/// A file of a project, by its path under the project folder.
#[derive(Clone, Copy)]
pub(crate) struct ProjectFile {
    pub(crate) path: &'static str,
    /// Repository files whose text comes first, such as the repository's policy file.
    pub(crate) repository: &'static [&'static str],
    pub(crate) text: &'static str,
}

/// A project's files, its `sqlbabel.toml` among them, the convert flags, and what the report must hold.
pub(crate) struct ProjectTestCase {
    pub(crate) description: &'static str,
    pub(crate) files: &'static [ProjectFile],
    /// The project's folder under the folder convert runs in; `""` for that folder itself.
    pub(crate) folder: &'static str,
    pub(crate) flags: &'static [&'static str],
    pub(crate) sql: &'static str,
    pub(crate) expected_exit: Option<i32>,
    pub(crate) expected_output: &'static str,
}

/// How `sqlbabel convert --json` ended in a project folder.
pub(crate) struct ProjectOutcome {
    pub(crate) exit_code: Option<i32>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// A `sqlbabel run` in a project folder: its fixtures and `--expect`, and how it must end.
pub(crate) struct RunTestCase {
    pub(crate) description: &'static str,
    pub(crate) files: &'static [ProjectFile],
    pub(crate) sql: &'static str,
    /// The flags after `run query.sql`, such as `--fixture` and `--expect`.
    pub(crate) flags: &'static [&'static str],
    pub(crate) expected_exit: Option<i32>,
    /// The whole standard output: the result table, or nothing.
    pub(crate) expected_stdout: &'static str,
    pub(crate) expected_stderr_mention: &'static str,
}

/// A Parquet fixture DuckDB writes from `columns` and `rows`, and how `run` over it must end.
pub(crate) struct ParquetRunTestCase {
    pub(crate) description: &'static str,
    /// The Parquet file's column definitions, such as `id INTEGER`.
    pub(crate) columns: &'static str,
    /// Its rows as a SQL VALUES list.
    pub(crate) rows: &'static str,
    pub(crate) expected_exit: Option<i32>,
    pub(crate) expected_stdout: &'static str,
}

/// Two `verify --replay-cache` runs: the first's reuses, the second's replays (2 is two or more).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReplayCacheOutcome {
    pub(crate) first_reused: usize,
    pub(crate) second_replayed: usize,
    pub(crate) second_reused_any: bool,
    pub(crate) same_report: bool,
}

/// The second run's scope, and what changes in the evidence folder before it.
pub(crate) struct ReplayCacheTestCase {
    pub(crate) description: &'static str,
    pub(crate) second_scope: &'static str,
    pub(crate) between_runs: fn(&std::path::Path),
    pub(crate) expected_outcome: ReplayCacheOutcome,
}

pub(crate) struct SetQuantifierTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_same_as: &'static str,
    pub(crate) expected_unlike: &'static str,
}

/// A chain of `branches` copies of `branch` joined by one set operator, and how deep its output nests.
pub(crate) struct SetChainTestCase {
    pub(crate) description: &'static str,
    pub(crate) operator: &'static str,
    pub(crate) branch: &'static str,
    pub(crate) branches: usize,
    /// The deepest bracket nesting of the compact converted SQL, which must not grow with `branches`.
    pub(crate) expected_depth: i64,
}

/// An epoch count run on DuckDB: its typed value, or `Err(true)` where its guard raises.
pub(crate) struct EpochCountTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_value: Result<&'static str, bool>,
}

/// A Databricks statement whose length argument is near the longest string the JVM allocates, and the error DuckDB raises for it, if any.
pub(crate) struct JvmLimitTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_raise: Option<&'static str>,
}

/// A statement whose converted SQL returns one text value on DuckDB.
pub(crate) struct ChainValueTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_value: &'static str,
}

/// A set operator whose chains of `branch` must cost the same output for every branch added.
pub(crate) struct ChainGrowthTestCase {
    pub(crate) description: &'static str,
    pub(crate) operator: &'static str,
    pub(crate) branch: &'static str,
    /// The bytes of laid-out SQL each further branch adds, the same from 4 to 16 as from 16 to 64.
    pub(crate) expected_bytes_per_branch: usize,
}

/// A statement whose conversion must not depend on DuckDB's bind check.
pub(crate) struct BindCheckTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    /// Whether it converts, printing SQL on standard output.
    pub(crate) expected_converted: bool,
}

/// A simple CASE over a computed operand, with `branches` WHENs choosing `result`.
pub(crate) struct CaseSubjectTestCase {
    pub(crate) description: &'static str,
    pub(crate) branches: usize,
    /// One WHEN's result, `{i}` replaced by its position.
    pub(crate) result: &'static str,
    /// How many copies of the operand DuckDB parses, whatever the number of WHENs.
    pub(crate) expected_copies: usize,
}

/// A statement whose marked operand DuckDB must parse `expected_copies` times after conversion.
pub(crate) struct OperandCopiesTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_copies: usize,
}

/// A statement whose conversion DuckDB must parse with `pattern` appearing `expected_copies` times.
pub(crate) struct PatternCopiesTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) pattern: &'static str,
    pub(crate) expected_copies: usize,
}

/// Every multi-character uppercase mapping, each after `between`, upper-cased in one statement.
pub(crate) struct FullCaseMappingTestCase {
    pub(crate) description: &'static str,
    pub(crate) between: &'static str,
    pub(crate) expected_mappings: usize,
}

/// A statement and the exact compact SQL `convert` must print for it.
pub(crate) struct ConvertedSqlTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_sql: &'static str,
}

/// A differential check of JARO_WINKLER_SIMILARITY: generated pairs from `seed` scored once converted against the reference.
pub(crate) struct JaroDifferentialTestCase {
    pub(crate) description: &'static str,
    pub(crate) seed: u64,
    pub(crate) pairs: usize,
    pub(crate) expected_mismatches: usize,
}

/// A JARO_WINKLER_SIMILARITY pair the converted SQL raises for, and what its error mentions.
pub(crate) struct JaroRaiseTestCase {
    pub(crate) description: &'static str,
    pub(crate) left: &'static str,
    pub(crate) right: &'static str,
    pub(crate) expected_mention: &'static str,
}

/// SQL in a dialect other than Snowflake, the flags it converts with, and what its JSON report says relied on and allowed each known difference.
pub(crate) struct DialectReportTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) flags: &'static [&'static str],
    pub(crate) expected_assumptions: serde_json::Value,
    pub(crate) expected_allowed_by: serde_json::Value,
}

/// An aggregate choice, its allowed translation and the guard or refusal retained by default.
pub(crate) struct AggregateChoiceTestCase {
    pub(crate) description: &'static str,
    pub(crate) choice: &'static str,
    pub(crate) expression: &'static str,
    pub(crate) expected_sql: &'static str,
    pub(crate) expected_guard: Option<&'static str>,
    pub(crate) expected_values: &'static [&'static str],
}

/// DuckDB SQL converted to BigQuery and refused, with the code it is refused under and the help lines its diagnostic prints.
pub(crate) struct RefusalHelpTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_code: &'static str,
    pub(crate) expected_helps: &'static [&'static str],
}

pub(crate) struct CaseMappingTestCase {
    pub(crate) description: &'static str,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) policy_file: Option<&'static str>,
    pub(crate) expected_select: &'static str,
    pub(crate) expected_notes: usize,
}

/// A DuckDB JSON read converted with the arguments and the `sqlbabel.toml` beside it, and what the SQL and the notes show.
pub(crate) struct JsonNumberTestCase {
    pub(crate) description: &'static str,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) policy_file: Option<&'static str>,
    pub(crate) sql: &'static str,
    pub(crate) expected_select: &'static str,
    pub(crate) expected_notes: usize,
}

/// A Databricks floating-point function relying on `math_last_digits`, and the reference fdlibm, Java's StrictMath, gives for Databricks's result: `None` where Databricks returns NULL.
pub(crate) struct MathsUlpsTestCase {
    pub(crate) description: &'static str,
    pub(crate) call: &'static str,
    pub(crate) databricks: fn(f64, f64) -> Option<f64>,
    pub(crate) expected_outcome: MathsUlpsOutcome,
}

/// Whether every converted result over the edge-case inputs is within the divergence's ulps, and every result of a zero, an infinity or NaN the same bits as Databricks's.
#[derive(Debug, PartialEq)]
pub(crate) struct MathsUlpsOutcome {
    pub(crate) within_ulps: bool,
    pub(crate) specials_exact: bool,
}

pub(crate) struct MacroProofTestCase {
    pub(crate) description: &'static str,
    pub(crate) expected_unbound: Vec<&'static str>,
}

pub(crate) struct StepProofsTestCase {
    pub(crate) description: &'static str,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) expected_exit: Option<i32>,
    pub(crate) expected_mention: &'static str,
    pub(crate) expected_duckdb: Vec<String>,
}

pub(crate) struct ThroughDuckdbTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) target: &'static str,
    pub(crate) expected_stdout: &'static str,
    pub(crate) expected_mention: &'static str,
}

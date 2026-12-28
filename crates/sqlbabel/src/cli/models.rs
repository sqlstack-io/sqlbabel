//! Command-line arguments.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::builder::styling::Styles;
use clap::{Args, ColorChoice, Parser, Subcommand, ValueEnum};

use crate::analysis::models::RuleDialect;
use serde::{Deserialize, Serialize};
use sqlbabel_blocks::steps::models::StepSite;
use sqlbabel_diagnostics::diagnostics::models::Diagnostic;

use sqlbabel_convert::snowflake::analysis::models::ConversionChoices;
use sqlbabel_convert::snowflake::conversion::models::ConvertedFunction;
use sqlbabel_evidence::constants::{
    AUDIT_PENDING_DIR, AUDIT_RESULTS_DIR, CASES_DIR, PENDING_DIR, RESULTS_DIR,
};
use sqlbabel_evidence::coverage::constants::{DOMAINS_DIR, HAZARDS_FILE};
use sqlbabel_policy::known_differences::models::KnownDifference;
use sqlbabel_policy::policy::constants::EVIDENCE_FILE;
use sqlbabel_policy::policy::models::{DivergenceFailure, Policy};
use sqlbabel_semantics::snowflake::typing::types::Schema;
use sqlbabel_syntax::tokens::models::SourceLocation;

use crate::analysis::models::PythonSignature;
use crate::census::constants::DEFAULT_TEXT_LIMIT;
use crate::census::models::CursorType;
use crate::cli::_helpers::evidence::parse_call_depth;
use crate::cli::constants::EXIT_STATUS_HELP;

/// Snowflake-to-DuckDB SQL conversion that refuses to guess.
#[derive(Debug, Parser)]
#[command(name = "sqlbabel", version, after_help = EXIT_STATUS_HELP, styles = Styles::styled())]
pub struct Cli {
    /// The command to run.
    #[command(subcommand)]
    pub command: Command,
}

/// `sqlbabel` commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Count the constructs SQL files use and estimate how many files convert as rules are added.
    Census(CensusArguments),
    /// Write a pending case file for every case without a recorded result.
    Pending(PendingArguments),
    /// Write the results of pending Databricks cases from a Databricks recording journal.
    ImportDatabricks(ImportDatabricksArguments),
    /// Write the results of pending PostgreSQL cases from a PostgreSQL recording journal.
    ImportPostgres(ImportPostgresArguments),
    /// Write the results of pending SQLite cases from a SQLite recording journal.
    ImportSqlite(ImportSqliteArguments),
    /// Write the results of pending BigQuery cases from a BigQuery recording journal.
    ImportBigquery(ImportBigqueryArguments),
    /// Write the results of pending ClickHouse cases from a ClickHouse recording journal.
    ImportClickhouse(ImportClickHouseArguments),
    /// Replay every recorded case on DuckDB and compare with the recorded result.
    Verify(VerifyArguments),
    /// Sample recorded cases for re-recording, or compare re-recorded results with stored ones.
    Audit(AuditArguments),
    /// Map building blocks, typing functions and rules to the cases and files relying on them.
    Index(IndexArguments),
    /// Write every case, its conversion and its recorded result as sqllogictest-style text.
    Review(ReviewArguments),
    /// Convert a SQL project function's body into a DuckDB macro body, printed as JSON.
    Function(FunctionArguments),
    /// Convert SQL from `--dialect` to `--target`, by default from Snowflake to DuckDB.
    Convert(ConvertArguments),
    /// Convert a query and run it on DuckDB over small fixtures, optionally checking its rows.
    Run(RunArguments),
    /// Check that Snowflake SQL parses and holds nothing Snowflake rejects, without converting it.
    Check(CheckArguments),
    /// Replay converted SQL over a DuckDB inputs database and compare with recorded results.
    Compare(CompareArguments),
    /// Explain a diagnostic code such as `SBL0203`, a known difference such as `hash`, or a helper macro.
    Explain(ExplainArguments),
    /// Check that every registered step is proven or refused by name for every writer, from a pinned evidence checkout.
    StepProofs(StepProofsArguments),
}

/// Arguments of `sqlbabel explain`.
#[derive(Debug, Args)]
pub struct ExplainArguments {
    /// A code, its snake_case name or former `E_GUARD_*` name, a known difference, or a helper macro.
    #[arg(required_unless_present_any = ["differences", "codes"])]
    pub code: Option<String>,
    /// List every known difference, marked as `./sqlbabel.toml`, or the defaults without one, treat it.
    #[arg(long, conflicts_with_all = ["code", "codes"])]
    pub differences: bool,
    /// List every diagnostic code with its name and title.
    #[arg(long, conflicts_with = "code")]
    pub codes: bool,
}

/// Arguments of `sqlbabel step-proofs`.
#[derive(Debug, Args)]
pub struct StepProofsArguments {
    /// The evidence checkout holding `steps/<writer>/<step>/` proofs and each writer's `refusals.toml`, to check them.
    #[arg(long)]
    pub evidence: Option<PathBuf>,
    /// Instead of checking, prove a step for one writer: `prove` prepares the run, `seal` writes its receipt once the warehouse ran.
    #[command(subcommand)]
    pub action: Option<StepProofAction>,
}

/// The stages of proving a step with `sqlbabel step-proofs`.
#[derive(Debug, Subcommand)]
pub enum StepProofAction {
    /// Prepare a step's proof for one writer: its inputs, the writer's lowering and mutations, DuckDB's results and the warehouse queries to run.
    Prove(StepProveArguments),
    /// Write a step proof's receipt once the warehouse ran its queries; refuses a run that skipped DuckDB, the warehouse or a mutation.
    Seal(StepSealArguments),
    /// Prepare the proof of one type class of a typed step for one writer: one proof directory per member, each with generated inputs, guard rows and the writer's named mutations.
    ProveClass(StepProveClassArguments),
    /// Write each typed step's `sites.jsonl`: the operand types sites name that fall in a class with a proof directory; prints the classes the other sites need.
    Sites(StepSitesArguments),
}

/// Arguments of `sqlbabel step-proofs prove-class`.
#[derive(Debug, Args)]
pub struct StepProveClassArguments {
    /// The registered typed step id, such as `snowflake.divide`.
    #[arg(long)]
    pub step: String,
    /// The writer to prove it for, such as `databricks`.
    #[arg(long)]
    pub writer: String,
    /// The operand types of one tuple of the class, each `precision_scale`, joined by `-`: `38_2-10_0`.
    #[arg(long)]
    pub types: String,
    /// The step's proof directory, `steps/<writer>/<step>/`; the class's directory is written in it.
    #[arg(long)]
    pub out: PathBuf,
}

/// Arguments of `sqlbabel step-proofs sites`.
#[derive(Debug, Args)]
pub struct StepSitesArguments {
    /// The writer, such as `databricks`.
    #[arg(long)]
    pub writer: String,
    /// The typed steps sites compute, one a line as a conversion names them: `snowflake.divide(number(8,2),number(10,0))`.
    #[arg(long)]
    pub sites: PathBuf,
    /// The writer's proof directory, `steps/<writer>/`.
    #[arg(long)]
    pub out: PathBuf,
}

/// Arguments of `sqlbabel step-proofs prove`.
#[derive(Debug, Args)]
pub struct StepProveArguments {
    /// The registered step id, such as `snowflake.array_size`.
    #[arg(long)]
    pub step: String,
    /// The writer to prove it for, such as `clickhouse`.
    #[arg(long)]
    pub writer: String,
    /// The inputs, one JSON array a line holding each operand's value as text, or null; an aggregate step's window operand holds the row's group id, and each group gives one result.
    #[arg(long)]
    pub inputs: PathBuf,
    /// The mutations, a TOML file of `[[mutation]]` tables, each with a `name` and the mutated `lowering`.
    #[arg(long)]
    pub mutations: PathBuf,
    /// For a step with guards, its guard rows: one JSON object a line naming the `guard` the row fires, or null for a near miss that must give a value, and its operands' values as `row`. Each runs alone; for an aggregate step, whose window operand holds a group id, each runs with the guard rows of its group.
    #[arg(long)]
    pub guards: Option<PathBuf>,
    /// The proof directory to write, `steps/<writer>/<step>/` in the evidence.
    #[arg(long)]
    pub out: PathBuf,
}

/// One mutation of a writer's lowering, from `sqlbabel step-proofs prove --mutations`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MutationEntry {
    /// What it changes, unique among the mutations.
    pub name: String,
    /// The mutated lowering, `{name}` standing for each operand as in the writer's own.
    pub lowering: String,
}

/// The `sqlbabel step-proofs prove --mutations` file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MutationsFile {
    /// Each mutation, in order.
    pub mutation: Vec<MutationEntry>,
}

/// Arguments of `sqlbabel step-proofs seal`.
#[derive(Debug, Args)]
pub struct StepSealArguments {
    /// The proof directory `sqlbabel step-proofs prove` wrote, with the warehouse's results beside its queries.
    #[arg(long)]
    pub dir: PathBuf,
    /// The warehouse engine and version the queries ran on, such as `ClickHouse 26.1.12.23`.
    #[arg(long)]
    pub engine: String,
    /// Each session setting they ran under, as `name=value`.
    #[arg(long = "setting")]
    pub settings: Vec<String>,
}

/// Arguments of `sqlbabel compare`.
#[derive(Debug, Args)]
pub struct CompareArguments {
    /// A JSON list of comparisons; prints each one's outcome as JSON.
    #[arg(long)]
    pub manifest: PathBuf,
    /// The evidence policy whose comparator and session profile the comparisons use.
    #[arg(long, default_value = EVIDENCE_FILE)]
    pub evidence: PathBuf,
    /// The session profile whose DuckDB time zone each replay runs in.
    #[arg(long, default_value = "utc-v1")]
    pub session_profile: String,
}

/// Arguments of `sqlbabel check`.
#[derive(Debug, Args)]
pub struct CheckArguments {
    /// The SQL file; standard input when absent or `-`.
    pub path: Option<PathBuf>,
    /// The dialect the SQL is written in, whose own rules are checked.
    #[arg(long, value_enum, default_value_t = CheckDialect::Snowflake)]
    pub dialect: CheckDialect,
    /// How to print the report on standard output.
    #[command(flatten)]
    pub output: OutputArguments,
    /// How standard output and standard error are coloured.
    #[command(flatten)]
    pub colors: ColorArguments,
    /// How deep the SQL may nest.
    #[command(flatten)]
    pub parse: ParseArguments,
}

/// Arguments of `sqlbabel convert`.
#[derive(Clone, Debug, Args)]
pub struct ConvertArguments {
    /// Only a trusted reader export may supply SQL with calls placed by its step table.
    #[arg(skip)]
    pub placed_steps: bool,
    /// The SQL file; standard input when absent or `-`.
    pub path: Option<PathBuf>,
    /// The source dialect. Snowflake and DuckDB read project sources. Only Snowflake accepts a schema, overrides or a Python runtime.
    #[arg(long, value_enum, default_value_t = SourceDialect::Snowflake)]
    pub dialect: SourceDialect,
    /// The dialect to write. Conversions between other dialects go through DuckDB.
    #[arg(long, value_enum, default_value_t = TargetDialect::Duckdb)]
    pub target: TargetDialect,
    /// Declarations a caller passes in memory, as the Python API does, beside the project's.
    #[arg(skip)]
    pub schema: Option<Schema>,
    /// User overrides: a FUNCTION() file, or a directory of them, each with `replaces` and `dialect duckdb`.
    #[arg(long)]
    pub overrides: Option<PathBuf>,
    /// NAME=<sha256>: an override verified for the body with that hash, as `convert --json` reports.
    #[arg(long = "verified-override", value_name = "NAME=SHA256")]
    pub verified_overrides: Vec<String>,
    /// A session parameter of the caller's session, `NAME=VALUE`: a Snowflake one, or `TIMEZONE` for Databricks; repeatable.
    #[arg(long = "session", value_name = "NAME=VALUE")]
    pub session: Vec<String>,
    /// Snowflake: a local SQL file, Parquet file or Parquet glob (`@stage=data/*.parquet`), or one integer for `SELECT ?` or `SELECT :1` (`?=5` or `:1=5`). SQLite: `?1=5`, `:name='x'` or `@n=NULL`. Repeatable for stages and SQLite.
    #[arg(long = "bind", value_name = "STAGE=FILE|MARKER=LITERAL")]
    pub bindings: Vec<String>,
    /// Print each converted statement on one line instead of one clause per line, in `--json` too.
    #[arg(long)]
    pub compact: bool,
    /// Skip DuckDB's parse and bind of the converted SQL, for callers that run it and handle its errors.
    #[arg(long)]
    pub no_bind_check: bool,
    /// The SQL becomes a view's body: refuse what needs a temporary function, which a view cannot call; `--dialect duckdb --target bigquery` only.
    #[arg(long)]
    pub view: bool,
    /// Print a warning for each use of a known difference: where it is and what allows it.
    #[arg(long)]
    pub verbose: bool,
    /// How to print the report on standard output.
    #[command(flatten)]
    pub output: OutputArguments,
    /// How standard output and standard error are coloured.
    #[command(flatten)]
    pub colors: ColorArguments,
    /// The configuration conversion reads, and what the caller confirms.
    #[command(flatten)]
    pub conversion: PolicyArguments,
}

/// Arguments of `sqlbabel run`.
#[derive(Debug, Args)]
pub struct RunArguments {
    /// The SQL file holding one query; standard input when absent or `-`.
    pub path: Option<PathBuf>,
    /// TABLE=[rows] or TABLE=./file.csv (or .parquet): rows for a table the project declares; repeatable.
    #[arg(long = "fixture", value_name = "TABLE=ROWS")]
    pub fixtures: Vec<String>,
    /// The rows the result must hold, as a JSON list; exits 1 when it holds others.
    #[arg(long, value_name = "ROWS")]
    pub expect: Option<String>,
    /// User overrides: a FUNCTION() file, or a directory of them, each with `replaces` and `dialect duckdb`.
    #[arg(long)]
    pub overrides: Option<PathBuf>,
    /// NAME=<sha256>: an override verified for the body with that hash, as `convert --json` reports.
    #[arg(long = "verified-override", value_name = "NAME=SHA256")]
    pub verified_overrides: Vec<String>,
    /// A session parameter of the caller's session, `NAME=VALUE`: a Snowflake one, or `TIMEZONE` for Databricks; repeatable.
    #[arg(long = "session", value_name = "NAME=VALUE")]
    pub session: Vec<String>,
    /// The configuration conversion reads, and what the caller confirms.
    #[command(flatten)]
    pub conversion: PolicyArguments,
}

/// What `sqlbabel run` prints, and how it exits.
#[derive(Debug)]
pub(crate) struct RunPrinted {
    /// The exit status.
    pub(crate) exit: ExitCode,
    /// What conversion noticed, on standard error before the result.
    pub(crate) findings: String,
    /// The result table, on standard output.
    pub(crate) table: String,
    /// How the run ended, on standard error after the result.
    pub(crate) verdict: String,
}

/// Arguments of `sqlbabel function`.
#[derive(Debug, Args)]
pub struct FunctionArguments {
    /// The file holding the function's body (a scalar's expression or a table function's query), or `-` for standard input.
    pub body: PathBuf,
    /// The function's name, as the project's functions folder declares it.
    #[arg(long)]
    pub name: String,
    /// A session parameter of the caller's session, `NAME=VALUE`: a Snowflake one, or `TIMEZONE` for Databricks; repeatable.
    #[arg(long = "session", value_name = "NAME=VALUE")]
    pub session: Vec<String>,
    /// The configuration conversion reads, and what the caller confirms.
    #[command(flatten)]
    pub conversion: PolicyArguments,
}

/// Arguments of `sqlbabel review`.
#[derive(Debug, Args)]
pub struct ReviewArguments {
    /// Where evidence lives.
    #[command(flatten)]
    pub paths: EvidencePaths,
    /// The directory the review files are written to.
    #[arg(long, default_value = "review")]
    pub out: PathBuf,
}

/// Where evidence lives.
#[derive(Debug, Args)]
pub struct EvidencePaths {
    /// The evidence policy: how cases replay and compare, and the known differences.
    #[arg(long, default_value = EVIDENCE_FILE)]
    pub evidence: PathBuf,
    /// The authored case files.
    #[arg(long, default_value = CASES_DIR)]
    pub cases: PathBuf,
    /// The recorded results.
    #[arg(long, default_value = RESULTS_DIR)]
    pub results: PathBuf,
}

/// Arguments of `sqlbabel pending`.
#[derive(Debug, Args)]
pub struct PendingArguments {
    /// Where evidence lives.
    #[command(flatten)]
    pub paths: EvidencePaths,
    /// Where pending case files are written.
    #[arg(long, default_value = PENDING_DIR)]
    pub out: PathBuf,
    /// Also write every case's reference and hash, recorded or not, as JSON to this file.
    #[arg(long)]
    pub hashes: Option<PathBuf>,
}

/// Arguments of `sqlbabel import-databricks`.
#[derive(Debug, Args)]
pub struct ImportDatabricksArguments {
    /// A journal of statements and their answers, as the Databricks recording tool writes it.
    #[arg(long, required = true)]
    pub journal: Vec<PathBuf>,
    /// The pending case files the journal's statements answer.
    #[arg(long, default_value = PENDING_DIR)]
    pub pending: PathBuf,
    /// Where results are written; an existing result is never replaced.
    #[arg(long, default_value = RESULTS_DIR)]
    pub results: PathBuf,
    /// The Databricks SQL release the journal was recorded on, such as `2026.45`.
    #[arg(long)]
    pub warehouse_version: String,
}

/// Arguments of `sqlbabel import-postgres`.
#[derive(Debug, Args)]
pub struct ImportPostgresArguments {
    /// A journal of statements and their answers, as the PostgreSQL recording tool writes it.
    #[arg(long, required = true)]
    pub journal: Vec<PathBuf>,
    /// The pending case files the journal's statements answer.
    #[arg(long, default_value = PENDING_DIR)]
    pub pending: PathBuf,
    /// Where results are written; an existing result is never replaced.
    #[arg(long, default_value = RESULTS_DIR)]
    pub results: PathBuf,
    /// The PostgreSQL release the journal was recorded on, such as `18.6`.
    #[arg(long)]
    pub server_version: String,
}

/// Arguments of `sqlbabel import-sqlite`.
#[derive(Debug, Args)]
pub struct ImportSqliteArguments {
    /// A journal of statements and their answers, as the SQLite recording tool writes it.
    #[arg(long, required = true)]
    pub journal: Vec<PathBuf>,
    /// The pending case files the journal's statements answer.
    #[arg(long, default_value = PENDING_DIR)]
    pub pending: PathBuf,
    /// Where results are written; an existing result is never replaced.
    #[arg(long, default_value = RESULTS_DIR)]
    pub results: PathBuf,
    /// The SQLite release the journal was recorded on, such as `3.54.1`.
    #[arg(long)]
    pub engine_version: String,
}

/// Arguments of `sqlbabel import-clickhouse`.
#[derive(Debug, Args)]
pub struct ImportClickHouseArguments {
    /// A journal of statements and their answers, as the ClickHouse recording tool writes it.
    #[arg(long, required = true)]
    pub journal: Vec<PathBuf>,
    /// The pending case files the journal's statements answer.
    #[arg(long, default_value = PENDING_DIR)]
    pub pending: PathBuf,
    /// Where results are written; an existing result is never replaced.
    #[arg(long, default_value = RESULTS_DIR)]
    pub results: PathBuf,
    /// The ClickHouse release the journal was recorded on, such as `26.1.12.23`.
    #[arg(long)]
    pub server_version: String,
}

/// Arguments of `sqlbabel import-bigquery`.
#[derive(Debug, Args)]
pub struct ImportBigqueryArguments {
    /// A journal of statements and their answers, as the BigQuery recording tool writes it.
    #[arg(long, required = true)]
    pub journal: Vec<PathBuf>,
    /// The pending case files the journal's statements answer.
    #[arg(long, default_value = PENDING_DIR)]
    pub pending: PathBuf,
    /// Where results are written; an existing result is never replaced.
    #[arg(long, default_value = RESULTS_DIR)]
    pub results: PathBuf,
    /// The engine the journal was recorded on, as the session defaults name it, such as `BigQuery GoogleSQL (US)`.
    #[arg(long)]
    pub engine_version: String,
}

/// Arguments of `sqlbabel verify`.
#[derive(Debug, Args)]
pub struct VerifyArguments {
    /// Where evidence lives.
    #[command(flatten)]
    pub paths: EvidencePaths,
    /// How to print the report on standard output.
    #[command(flatten)]
    pub output: OutputArguments,
    /// Fail unless every equivalence and rule is relied on by at least one passed case.
    #[arg(long)]
    pub require_verified: bool,
    /// Fail unless every divergence the policy declares is relied on or expected by at least one recorded case; only a run over the whole cases root can show it.
    #[arg(long)]
    pub require_divergences: bool,
    /// Fail when DuckDB's error differs in kind from Snowflake's, or no rule used declares it.
    #[arg(long)]
    pub strict_errors: bool,
    /// Re-recorded results, read for the messages of errors stored without one.
    #[arg(long, default_value = AUDIT_RESULTS_DIR)]
    pub audit_results: PathBuf,
    /// A Python interpreter with the duckdb package, replaying cases that call Python functions.
    #[arg(long)]
    pub python: Option<PathBuf>,
    /// Write each case's translation outcome and constructs as JSON, for `syntax-coverage results`.
    #[arg(long)]
    pub translation_statements: Option<PathBuf>,
    /// Write the bytes of DuckDB SQL each converted case emits as JSON, for the size ratchet.
    #[arg(long)]
    pub sql_sizes: Option<PathBuf>,
    /// Reuse this file's judgements of unchanged cases, replay the rest, and rewrite the file.
    #[arg(long)]
    pub replay_cache: Option<PathBuf>,
    /// What else judgements depend on; a cache written under another scope is not reused.
    #[arg(long, default_value = "", requires = "replay_cache")]
    pub replay_scope: String,
    /// Where coverage is checked against.
    #[command(flatten)]
    pub coverage: CoverageArguments,
}

/// The coverage check `sqlbabel verify` reports: declared rule domains and the hazard catalogue.
#[derive(Debug, Args)]
pub struct CoverageArguments {
    /// The directory of declared rule domains.
    #[arg(long, default_value = DOMAINS_DIR)]
    pub domains: PathBuf,
    /// The hazard catalogue.
    #[arg(long, default_value = HAZARDS_FILE)]
    pub hazards: PathBuf,
    /// Write the coverage report as JSON to this file.
    #[arg(long)]
    pub coverage_json: Option<PathBuf>,
    /// Count pending cases that convert as passed, to plan a recording.
    #[arg(long, conflicts_with = "require_coverage")]
    pub coverage_projected: bool,
    /// Fail on any coverage gap; off while the generated hazard cases are recorded.
    #[arg(long)]
    pub require_coverage: bool,
}

/// Arguments of `sqlbabel audit`.
#[derive(Debug, Args)]
pub struct AuditArguments {
    /// Where evidence lives.
    #[command(flatten)]
    pub paths: EvidencePaths,
    /// The share of recorded cases to re-record, such as `10%`.
    #[arg(
        long,
        conflicts_with_all = ["compare", "errors"],
        required_unless_present_any = ["compare", "errors"]
    )]
    pub sample: Option<String>,
    /// Re-record every case whose stored outcome is a warehouse error, to keep its message.
    #[arg(long, conflicts_with = "compare")]
    pub errors: bool,
    /// The sampling seed; the current time when absent, and always printed.
    #[arg(long)]
    pub seed: Option<u64>,
    /// Where the sample's pending case files are written.
    #[arg(long, default_value = AUDIT_PENDING_DIR)]
    pub out: PathBuf,
    /// Compare the re-recorded results with the stored ones.
    #[arg(long)]
    pub compare: bool,
    /// Where the re-recorded results are.
    #[arg(long, default_value = AUDIT_RESULTS_DIR)]
    pub audit_results: PathBuf,
    /// A TOML list of `[[case]]` references, each with a reason and the columns whose values change between recordings; a listed case whose result is otherwise identical is exempt and never counts as matched, any other difference fails, and so does a listed case with no re-recording or a listed column its result lacks.
    #[arg(long, requires = "compare")]
    pub nondeterministic: Option<PathBuf>,
    /// How to print the report on standard output.
    #[command(flatten)]
    pub output: OutputArguments,
}

/// Arguments of `sqlbabel index`.
#[derive(Debug, Args)]
pub struct IndexArguments {
    /// Case directories (holding `.toml` case files) and SQL files or directories; default `cases`.
    pub paths: Vec<PathBuf>,
    /// How to print the report on standard output.
    #[command(flatten)]
    pub output: OutputArguments,
    /// Treat each converted SQL file as the relation its file name references, and convert again.
    #[arg(long)]
    pub chain_models: bool,
    /// The configuration conversion reads, and what the caller confirms.
    #[command(flatten)]
    pub conversion: PolicyArguments,
}

/// Arguments of `sqlbabel census`.
#[derive(Clone, Debug, Args)]
#[group(id = "report", multiple = true)]
pub struct CensusArguments {
    /// SQL files, or directories searched for `.sql` files: one query or compiled model per file.
    #[arg(required = true)]
    pub paths: Vec<PathBuf>,
    /// The dialect the SQL is written in.
    #[arg(long, default_value = "snowflake")]
    pub dialect: String,
    /// How to print the report on standard output.
    #[command(flatten)]
    pub output: OutputArguments,
    /// Print the coverage report instead, with file, model and relation names and the slowest files.
    #[arg(long, group = "report")]
    pub detailed: bool,
    /// Print the coverage report instead with counts and construct keys only, never SQL or names.
    #[arg(long, group = "report")]
    pub anonymous: bool,
    /// Constructs listed in the coverage report's text.
    #[arg(long, default_value_t = DEFAULT_TEXT_LIMIT)]
    pub limit: usize,
    /// Treat each converted file as the relation its file name references, and convert again.
    #[arg(long)]
    pub chain_models: bool,
    /// User overrides: a FUNCTION() file, or a directory of them, each with `replaces` and `dialect duckdb`.
    #[arg(long)]
    pub overrides: Option<PathBuf>,
    /// NAME=<sha256>: an override verified for the body with that hash, as `convert --json` reports.
    #[arg(long = "verified-override", value_name = "NAME=SHA256")]
    pub verified_overrides: Vec<String>,
    /// The project's cursor type: cursor intrinsics become a bound as SQLBuild renders one.
    #[arg(long, value_enum)]
    pub cursor_type: Option<CursorType>,
    /// Construct keys or `rule.<id>`s the detailed what-if counts treat as supported, comma-separated.
    #[arg(long, value_delimiter = ',', requires = "report")]
    pub assume_supported: Vec<String>,
    /// The configuration conversion reads, and what the caller confirms.
    #[command(flatten)]
    pub conversion: PolicyArguments,
}

/// The configuration conversion reads, and what the caller confirms.
#[derive(Clone, Debug, Args)]
pub struct PolicyArguments {
    /// The project folder: its `sqlbabel.toml` and its sources, functions and overrides; default here.
    #[arg(long, value_name = "FOLDER")]
    pub project: Option<PathBuf>,
    /// The configuration file; by default the project's `sqlbabel.toml`, or the defaults without one.
    #[arg(long, value_name = "FILE")]
    pub config: Option<PathBuf>,
    /// Use the defaults even where a configuration file exists.
    #[arg(long, conflicts_with = "config")]
    pub no_config: bool,
    /// Refuse every known difference, whatever `[allow]` says; a UTC session and declared offsets still count.
    #[arg(long)]
    pub strict: bool,
    /// Allow all known differences for this run, overriding the project's `[allow]`.
    #[arg(long, conflicts_with = "strict")]
    pub allow_differences: bool,
    /// First pass of a composed route: keep explicit vetoes but defer opt-ins.
    #[arg(skip)]
    pub defer_allowances: bool,
    /// Confirm a Python runtime registers the project's Python functions with SQLBabel's runtime.
    #[arg(long)]
    pub python_runtime: bool,
    /// Known differences a caller allows (`true`) or refuses (`false`) over the configuration's `[allow]`, as the Python API passes them.
    #[arg(skip)]
    pub allow: BTreeMap<String, bool>,
    /// Where the caller's allowances are written, for help and reports to name; the configuration file when absent.
    #[arg(skip)]
    pub allow_location: Option<String>,
    /// How deep the SQL may nest.
    #[command(flatten)]
    pub parse: ParseArguments,
}

/// How deep the SQL may nest.
#[derive(Clone, Debug, Default, Args)]
pub struct ParseArguments {
    /// Refuse function calls nested deeper than this; 256 by default, at most 512.
    #[arg(long, value_name = "DEPTH", value_parser = parse_call_depth)]
    pub max_call_depth: Option<usize>,
}

/// The SQL dialect `convert` reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceDialect {
    /// Snowflake SQL, with every option `convert` takes.
    #[default]
    Snowflake,
    /// Databricks SQL: partial support, refusing anything no recorded result proves.
    Databricks,
    /// ClickHouse SQL: a single query converted to DuckDB under the recorded UTC profile.
    Clickhouse,
    /// PostgreSQL: partial support, refusing anything no recorded result proves.
    Postgres,
    /// SQLite: partial support, refusing anything no recorded result proves.
    Sqlite,
    /// BigQuery GoogleSQL: partial support, refusing anything no recorded result proves.
    Bigquery,
    /// DuckDB SQL, converted with `--target bigquery`, `--target databricks` or `--target snowflake`: partial support, refusing anything no recorded result proves.
    Duckdb,
}

/// The dialect `convert` writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetDialect {
    /// DuckDB SQL.
    #[default]
    Duckdb,
    /// BigQuery GoogleSQL.
    Bigquery,
    /// ClickHouse SQL.
    Clickhouse,
    /// Databricks SQL.
    Databricks,
    /// Snowflake SQL.
    Snowflake,
}

/// The dialect `check` reads: Snowflake, PostgreSQL and SQLite have rules; the others are named so `check` can say it has none for them yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum CheckDialect {
    /// Snowflake SQL.
    #[default]
    Snowflake,
    /// PostgreSQL 18.
    Postgres,
    /// SQLite.
    Sqlite,
    /// Databricks SQL, which `check` has no rules for yet.
    Databricks,
    /// DuckDB SQL, which `check` has no rules for yet.
    Duckdb,
    /// ClickHouse SQL, which `check` has no rules for yet.
    Clickhouse,
    /// BigQuery SQL, which `check` has no rules for yet.
    Bigquery,
}

/// How a report is printed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    /// Text for people.
    #[default]
    Text,
    /// JSON for programs.
    Json,
}

/// The report format: `--format json`, or its short form `--json`.
#[derive(Clone, Debug, Args)]
pub struct OutputArguments {
    /// Print the report as text or as JSON.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,
    /// Print the report as JSON; the same as `--format json`.
    #[arg(long, conflicts_with = "format")]
    pub json: bool,
}

/// How standard output and standard error are coloured.
#[derive(Clone, Debug, Default, Args)]
pub struct ColorArguments {
    /// When to colour output: `auto` colours a terminal, honouring NO_COLOR and CLICOLOR_FORCE.
    #[arg(long, value_enum, value_name = "WHEN", default_value_t = ColorChoice::Auto)]
    pub color: ColorChoice,
}

impl OutputArguments {
    /// Whether the report is printed as JSON.
    pub fn json(&self) -> bool {
        self.json || self.format == OutputFormat::Json
    }
}

/// One call in a conversion through DuckDB, with its original diagnostics and locations.
#[derive(Clone, Debug, Serialize)]
pub struct ConversionStep {
    /// The dialects in conversion order.
    pub step: String,
    /// The result of running this conversion alone.
    pub report: ConvertReport,
}

/// What `convert --json` prints.
#[derive(Clone, Debug, Serialize)]
pub struct ConvertReport {
    /// The calls made for a cross-dialect conversion, stopping at the first refusal.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<ConversionStep>,
    /// Whether every statement converted.
    pub converted: bool,
    /// The session profile conversion ran under.
    pub profile: String,
    /// The target SQL, empty when refused.
    pub sql: String,
    /// Each refusal.
    pub refusals: Vec<ConvertRefusal>,
    /// Known divergences relied on, with the constructs relying on each.
    pub divergences: BTreeMap<String, Vec<String>>,
    /// Of those, the named assumptions.
    pub assumptions: Vec<String>,
    /// Each divergence relied on and its failure: `loud` raises, `value` can return another value.
    pub divergence_failures: BTreeMap<String, DivergenceFailure>,
    /// Each use of a known difference: the same reliances as `divergences`, placed and described.
    pub known_differences: Vec<KnownDifferenceUse>,
    /// What the session parameters changed about conversion, then why the defaults allow each difference.
    pub notes: Vec<String>,
    /// Of `notes`, those about the session, which the text output prints.
    #[serde(skip)]
    pub session_notes: Vec<String>,
    /// What the project leaves out, such as a source with an untyped column.
    pub warnings: Vec<String>,
    /// The Python functions the SQL calls, which the caller registers before running it.
    pub python_functions: Vec<PythonSignature>,
    /// Partitioned calls materialized by the Python runtime.
    pub python_table_functions:
        Vec<sqlbabel_convert::snowflake::conversion::models::PythonTableCall>,
    /// The helper macros, then the override macros, the SQL calls: run them first, in order.
    pub macros: Vec<String>,
    /// The temporary functions the SQL calls, each defined once: run them first, in the same script.
    pub setup: Vec<String>,
    /// Every user override loaded: its name, the function it replaces and its body's hash.
    pub overrides: Vec<OverrideListing>,
    /// The writer's underlying proof inputs, kept out of the public JSON report.
    #[serde(skip)]
    pub writer_provenance: sqlbabel_diagnostics::provenance::models::Provenance,
    /// Each converted statement's unformatted SQL and the step sites in it, for the writer of a conversion through DuckDB.
    #[serde(skip)]
    pub reader_sites: Vec<(String, Vec<StepSite>)>,
}

/// One use of a known difference, as `convert --json` reports it.
#[derive(Clone, Debug, Serialize)]
pub struct KnownDifferenceUse {
    /// The conversion step in a combined report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// The known difference, such as `hash`.
    pub name: String,
    /// Its title, such as "HASH gives a different value in DuckDB".
    pub title: String,
    /// How relying on it fails: "an error" or "a different value".
    pub fails_with: String,
    /// What allows it: the policy file, such as `sqlbabel.toml`, or `default`.
    pub allowed_by: String,
    /// Why the policy file allows it, from its `reason`; absent when allowed by default.
    pub reason: Option<String>,
    /// The construct key relying on it, such as `fn:HASH`.
    pub construct: String,
    /// The one-based line of the use, when placed.
    pub line: Option<usize>,
    /// The one-based column of the use, when placed.
    pub column: Option<usize>,
    /// Where the use is.
    #[serde(skip)]
    pub location: Option<SourceLocation>,
}

/// A user override loaded for conversion.
#[derive(Clone, Debug, Serialize)]
pub struct OverrideListing {
    /// The override's name.
    pub name: String,
    /// The function it replaces.
    pub replaces: String,
    /// The hash of its body.
    pub sha256: String,
}

/// One refusal as `convert --json` prints it: the original fields, then its diagnostic's.
#[derive(Clone, Debug, Serialize)]
pub struct ConvertRefusal {
    /// The refusal category, as reports name it.
    pub category: String,
    /// The refused construct, or `statement`.
    pub construct: String,
    /// The one-based line of the refusal, when placed.
    pub line: Option<usize>,
    /// The one-based column of the refusal, when placed.
    pub column: Option<usize>,
    /// Why it is refused.
    pub reason: String,
    /// The refusal's diagnostic, flattened into it.
    #[serde(flatten)]
    pub diagnostic: Option<Diagnostic>,
}

/// What `check --json` prints.
#[derive(Clone, Debug, Serialize)]
pub struct CheckReport {
    /// Whether the SQL holds no problem.
    pub ok: bool,
    /// Each problem found.
    pub diagnostics: Vec<Diagnostic>,
}

/// One `sqlbabel compare` entry: a recording and the DuckDB SQL replayed over an inputs database.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Comparison {
    /// Echoed in the outcome.
    pub(crate) id: String,
    /// The recorded result's sidecar, beside its `.arrow` file.
    pub(crate) recorded: PathBuf,
    /// The DuckDB database the SQL reads, attached read-only as `inputs`.
    pub(crate) database: PathBuf,
    /// The converted SQL file.
    pub(crate) sql: PathBuf,
    /// Whether the rows compare in order.
    pub(crate) ordered: bool,
}

/// What a command reads from the project once the caller's flags are applied.
#[derive(Debug)]
pub struct ProjectChoices {
    /// Stage defaults from `[bind]`, before command-line overrides.
    pub bindings: BTreeMap<String, String>,
    /// The project's sources and functions, with any schema the caller passes in memory.
    pub schema: Schema,
    /// `[project.session]`, each parameter a `--session` flag gives replaced by the flag's value.
    pub session: Vec<String>,
    /// `--overrides`, or the project's overrides folder.
    pub overrides: Option<PathBuf>,
    /// `[replace]`'s checked replacements as `NAME=SHA256`, which `--verified-override` adds to.
    pub verified_overrides: Vec<String>,
    /// The caller's flags with `[project]`'s `python_runtime` added.
    pub conversion: PolicyArguments,
    /// The flags and the configuration as conversion reads them.
    pub choices: ConversionChoices,
    /// What the project leaves out, such as a source with an untyped column.
    pub warnings: Vec<String>,
}

/// A converted body: the DuckDB macro, and the statements creating the helper macros it calls.
#[derive(Debug, Serialize)]
pub struct ConvertedBody {
    /// The macro's parameters and body, with provenance and raise locations.
    #[serde(flatten)]
    pub converted: ConvertedFunction,
    /// The helper macros the body calls, to create before the macro.
    pub macros: Vec<String>,
}

/// A refused body: the body as converted, with its references resolved, and why it was refused.
#[derive(Debug)]
pub struct RefusedBody {
    /// The body the diagnostics' spans point into.
    pub body: String,
    /// Why it was refused.
    pub diagnostics: Vec<Diagnostic>,
}

/// A session parameter a source dialect declares: its name, which values it reads, why it rejects another, and the assumption a value confirms.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DeclaredSetting {
    /// The parameter's name, upper case, such as `TIMEZONE`.
    pub(crate) name: &'static str,
    /// Whether the dialect and DuckDB read a value alike.
    pub(crate) valid: fn(&str) -> bool,
    /// Why a value it does not read is refused.
    pub(crate) rejected: &'static str,
    /// The assumption a valid value confirms.
    pub(crate) confirms: &'static str,
}

/// The known differences a caller refuses, and the assumptions its session confirms, for one conversion.
#[derive(Clone, Debug, Default)]
pub(crate) struct DialectChoices {
    /// Project settings from the same configuration as the allowances.
    pub(crate) project: sqlbabel_policy::config::models::ProjectConfig,
    /// Known differences a conversion may not rely on.
    pub(crate) refused: BTreeSet<String>,
    /// Assumptions the caller's session settings confirm.
    pub(crate) confirmed: BTreeSet<String>,
    /// What allows each known difference the caller allows or confirms: the configuration file, the allow option or a session setting.
    pub(crate) allowed: BTreeMap<String, String>,
}

/// What `convert` needs from a source dialect other than Snowflake: its name, profile and options error, its policy, its declared session parameters and its known differences in plain English.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DialectReporting {
    /// The dialect as `--dialect` names it.
    pub(crate) dialect: &'static str,
    /// The dialect's name as its vendor writes it, which refusal help names.
    pub(crate) title: &'static str,
    /// The dialect whose own rules refuse a statement before it is converted, where it has registered ones.
    pub(crate) rules: Option<RuleDialect>,
    /// The session profile its conversions run under.
    pub(crate) profile: &'static str,
    /// Why it exits 2 with a Snowflake project option.
    pub(crate) options_error: &'static str,
    /// Its compiled-in policy.
    pub(crate) policy: fn() -> &'static Policy,
    /// The session parameters it takes.
    pub(crate) declared: &'static [DeclaredSetting],
    /// The plain-English entry of one of its known differences, where it has one.
    pub(crate) entry: fn(&str) -> Option<&'static KnownDifference>,
}

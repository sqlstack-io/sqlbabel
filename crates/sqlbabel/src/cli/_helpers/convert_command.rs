//! `sqlbabel convert`, `check`, `explain` and `run`: DuckDB SQL for Snowflake SQL, its problems, its codes, and its rows.

use clap::ValueEnum;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

use sqlbabel_blocks::layout::main::layout_sql::layout_sql;
use sqlbabel_blocks::macros::main::explain_helper::explain_helper;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_blocks::steps::main::rewritten::rewritten;
use sqlbabel_blocks::steps::main::site_types::site_types;
use sqlbabel_blocks::steps::models::StepSite;
use sqlbabel_convert::snowflake::conversion::models::ConversionOptions;
use sqlbabel_diagnostics::diagnostics::constants::{
    CODES, DIALECT_FUNCTION_OPERAND_HELP, DIALECT_TYPE_CONDITION_HELP, FUNCTION_OPERAND_HELP,
    MISSING_RULE, SESSION_PARAMETERS, TYPE_CONDITION_HELP,
};
use sqlbabel_diagnostics::diagnostics::main::diagnose::diagnose;
use sqlbabel_diagnostics::diagnostics::main::explain_code::explain_code;
use sqlbabel_diagnostics::diagnostics::main::render_styled_diagnostics::render_styled_diagnostics;
use sqlbabel_diagnostics::diagnostics::main::unplaced_diagnostic::unplaced_diagnostic;
use sqlbabel_diagnostics::diagnostics::main::warning_at::warning_at;
use sqlbabel_diagnostics::diagnostics::models::{Diagnostic, Palette};
use sqlbabel_diagnostics::provenance::main::merge_provenance::merge_provenance;
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_format::FormatDialect;
use sqlbabel_parse::parse_native;
use sqlbabel_policy::config::constants::CONFIG_FILE_NAME;
use sqlbabel_policy::config::main::load_config::load_config;
use sqlbabel_policy::config::models::UserConfig;
use sqlbabel_policy::databricks::main::known_difference::known_difference as databricks_difference;
use sqlbabel_policy::duckdb::main::known_difference::known_difference as duckdb_difference;
use sqlbabel_policy::known_differences::constants::KNOWN_DIFFERENCES;
use sqlbabel_policy::known_differences::main::known_difference::known_difference as snowflake_difference;
use sqlbabel_policy::known_differences::models::KnownDifference;
use sqlbabel_policy::policy::constants::{PROJECT_UDF, SESSION_TIME_ZONE, TIMEZONE_PARAMETER};
use sqlbabel_policy::policy::main::evidence_policy::evidence_policy;
use sqlbabel_policy::policy::models::{DivergenceFailure, Policy};
use sqlbabel_policy::postgres::main::known_difference::known_difference as postgres_difference;
use sqlbabel_semantics::snowflake::typing::types::Schema;
use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::tokens::models::{SourceLines, SourceLocation};
use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::constants::{CATALOGUE_ATTRIBUTES, STAGE_SCHEMA};
use crate::analysis::main::check_dialect_source::check_dialect_source;
use crate::analysis::main::check_source::check_source;
use crate::analysis::main::dialect_rejections::dialect_rejections;
use crate::analysis::main::external_view::external_view;
use crate::analysis::main::local_script::local_script;
use crate::analysis::main::managed_script::managed_script;
use crate::analysis::main::namespace_script::namespace_script;
use crate::analysis::main::override_macros::override_macros;
use crate::analysis::main::python_functions::python_functions;
use crate::analysis::main::refused_construct::refused_construct;
use crate::analysis::main::routine_script::routine_script;
use crate::analysis::main::stage_script::stage_script;
use crate::analysis::main::with_helpers::with_helpers;
use crate::analysis::main::with_overrides::with_overrides;
use crate::analysis::models::{ExternalView, PipelineConverter, RuleDialect};
use crate::cli::_helpers::project::{
    dialect_choices, duckdb_sources, every_policy, project_choices, refused_uses,
    unconfirmed_assumptions,
};
use crate::cli::models::{
    CheckArguments, CheckDialect, CheckReport, ColorArguments, ConversionStep, ConvertArguments,
    ConvertRefusal, ConvertReport, DialectChoices, DialectReporting, ExplainArguments,
    KnownDifferenceUse, OutputArguments, OutputFormat, OverrideListing, RunArguments, RunPrinted,
    SourceDialect, TargetDialect,
};
use crate::run::main::run_query::run_query;
use crate::run::models::RunInputs;
use crate::terminal::main::highlight_sql::highlight_sql;
use sqlbabel_convert::snowflake::analysis::main::assumption_id::assumption_id;
use sqlbabel_convert::snowflake::analysis::models::{Analysis, ConversionChoices};
use sqlbabel_convert::snowflake::session::main::configured_options::configured_options;

use crate::cli::constants::{
    BIGQUERY_REPORTING, CLICKHOUSE_REPORTING, DATABRICKS_REPORTING, DUCKDB_CLICKHOUSE_REPORTING,
    DUCKDB_DATABRICKS_REPORTING, DUCKDB_REPORTING, DUCKDB_SNOWFLAKE_REPORTING, POSTGRES_REPORTING,
    SQLITE_REPORTING,
};
use crate::cli::main::convert_report::convert_report;
use sqlbabel_convert::bigquery::analysis::main::analyze::analyze as analyze_bigquery;
use sqlbabel_convert::bigquery::analysis::main::analyze_effect::analyze_effect as analyze_bigquery_effect;
use sqlbabel_convert::bigquery::conversion::constants::{
    ARRAY_AGG_ANY_ORDER, ESTIMATE, FLOAT_FORMAT, FLOAT_SUM_ANY_ORDER, GEOGRAPHY_AS_TEXT,
    LISTAGG_ANY_ORDER,
};
use sqlbabel_convert::bigquery::conversion::main::with_bigquery_options::with_bigquery_options;
use sqlbabel_convert::bigquery::conversion::models::BigqueryOptions;
use sqlbabel_convert::clickhouse::analysis::main::analyze::analyze as analyze_clickhouse;
use sqlbabel_convert::databricks::analysis::main::analyze::analyze as analyze_databricks;
use sqlbabel_convert::databricks::analysis::main::analyze_effect::analyze_effect as analyze_databricks_effect;
use sqlbabel_convert::databricks::zones::constants::ZONE_RULES_DIVERGENCE;
use sqlbabel_convert::databricks::zones::main::with_zone_rules::with_zone_rules;
use sqlbabel_convert::duckdb::analysis::main::analyze::analyze as analyze_duckdb;
use sqlbabel_convert::duckdb::analysis::main::analyze_effect::analyze_effect as analyze_duckdb_effect;
use sqlbabel_convert::duckdb::analysis::main::analyze_project::analyze_project;
use sqlbabel_convert::duckdb::analysis::main::closed_query::closed_query;
use sqlbabel_convert::duckdb::analysis::main::step_lowering::step_lowering;
use sqlbabel_convert::duckdb::conversion::constants::{
    BIT_AS_TEXT, CASE_MAPPING_DIVERGENCE, CASE_RAISE_DIVERGENCE, JSON_NUMBER_RAISE_DIVERGENCE,
    JSON_NUMBER_TEXT_DIVERGENCE, LIST_ANY_ORDER, LOWER_DIFFERENT_CHARACTERS, MAX_DECIMAL_PRECISION,
    MICROSECOND_RESULT, NUMERIC_RESULT_PRECISION, NUMERIC_SCALE, SAMPLE_DIFFERENT_ROWS,
    STATISTIC_ROUNDING, TIME_WITH_OFFSET_AS_TEXT, UNCOMPENSATED_SUM, UPPER_DIFFERENT_CHARACTERS,
    WIDE_INTEGER_AS_TEXT,
};
use sqlbabel_convert::duckdb::conversion::models::{DuckdbOptions, DuckdbType};
use sqlbabel_convert::postgres::analysis::main::analyze::analyze as analyze_postgres;
use sqlbabel_convert::postgres::analysis::main::analyze_effect::analyze_effect as analyze_postgres_effect;
use sqlbabel_convert::snowflake::analysis::main::with_divergence_help::with_divergence_help;
use sqlbabel_convert::sqlite::analysis::main::analyze::analyze as analyze_sqlite;
use sqlbabel_convert::sqlite::analysis::main::analyze_effect::analyze_effect as analyze_sqlite_effect;
use sqlbabel_convert::sqlite::analysis::main::analyze_inline::analyze_inline as analyze_sqlite_inline;
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_parse::bigquery::parse as parse_bigquery;
use sqlbabel_parse::bigquery::scan::main::scan::scan as scan_bigquery;
use sqlbabel_parse::bigquery::scan::models::TokenKind as BigqueryToken;
use sqlbabel_parse::databricks::parse::main::parse::parse as parse_databricks;
use sqlbabel_parse::databricks::scan::main::scan::scan as scan_databricks;
use sqlbabel_parse::databricks::scan::models::TokenKind as DatabricksToken;
use sqlbabel_parse::duckdb::parse as parse_duckdb;
use sqlbabel_parse::duckdb::scan::main::scan::scan as scan_duckdb;
use sqlbabel_parse::duckdb::scan::models::TokenKind as DuckdbToken;
use sqlbabel_parse::postgres::parse::main::parse::parse as parse_postgres;
use sqlbabel_parse::postgres::scan::main::scan::scan as scan_postgres;
use sqlbabel_parse::postgres::scan::models::TokenKind as PostgresToken;
use sqlbabel_parse::sqlite::parse::main::parse::parse as parse_sqlite;
use sqlbabel_parse::sqlite::scan::main::scan::scan as scan_sqlite;
use sqlbabel_parse::sqlite::scan::models::TokenKind as SqliteToken;
use sqlbabel_syntax::tokens::models::Dialect;
use sqlbabel_syntax::{Expression, Parsed};

/// What allows a known difference that the configuration does not allow, in `convert --json`.
const ALLOWED_BY_DEFAULT: &str = "default";
/// What allows `project_udf` when a Python runtime registers the project's functions.
const ALLOWED_BY_RUNTIME: &str = "python_runtime";
/// How `explain --differences` marks a known difference that can return a different value.
const VALUE_MARK: &str = "value";
/// How `explain --differences` marks one that raises an error wherever the results could differ.
const ERROR_MARK: &str = "error";
/// The path naming standard input.
const STDIN_PATH: &str = "-";
/// How diagnostics name standard input.
const STDIN_NAME: &str = "<stdin>";

/// DuckDB SQL and the rules used, or the first refusal.
type ScriptConversion = Result<(String, Provenance), Refusal>;
/// The query rules and the effect rules a script is converted by.
type ScriptConverters<'a> = (
    &'a dyn Fn(&str) -> ScriptConversion,
    &'a dyn Fn(&[String]) -> ScriptConversion,
);

/// How `convert` reads a script in one dialect: its statements as its scanner separates them and its parser reads them, its query rules and its effect rules.
struct ScriptRules {
    /// The text of each statement, between the separators the dialect's scanner reads.
    statements: fn(&str) -> Vec<String>,
    /// The statements of `sql` as the parser reads them whole, or the parser's message.
    parsed: fn(&str) -> Result<Parsed, String>,
    /// The DuckDB SQL of one query.
    query: fn(&str) -> ScriptConversion,
    /// The DuckDB SQL of statements run in order, each knowing what the ones before it defined.
    effects: fn(&[String]) -> ScriptConversion,
}

const DATABRICKS_SCRIPTS: ScriptRules = ScriptRules {
    statements: |sql| {
        separated(
            sql,
            scan_databricks(sql).iter().map(|token| {
                (
                    token.start,
                    token.end,
                    token.kind == DatabricksToken::Char(';'),
                )
            }),
        )
    },
    parsed: |sql| parse_databricks(sql).map_err(|error| error.message),
    query: |sql| analyze_databricks(sql).map(|converted| (converted.sql, converted.provenance)),
    effects: |statements| {
        analyze_databricks_effect((&[], statements), &[], false).map(|converted| {
            (
                effect_sql(converted.setup, converted.statements),
                converted.provenance,
            )
        })
    },
};

const BIGQUERY_SCRIPTS: ScriptRules = ScriptRules {
    statements: |sql| {
        separated(
            sql,
            scan_bigquery(sql).iter().map(|token| {
                (
                    token.start,
                    token.end,
                    token.kind == BigqueryToken::Char(';'),
                )
            }),
        )
    },
    parsed: |sql| parse_bigquery(sql).map_err(|error| error.message),
    query: |sql| analyze_bigquery(sql).map(|converted| (converted.sql, converted.provenance)),
    effects: |statements| {
        analyze_bigquery_effect((&[], statements), &[]).map(|converted| {
            (
                effect_sql(converted.setup, converted.statements),
                converted.provenance,
            )
        })
    },
};

const DUCKDB_SCRIPTS: ScriptRules = ScriptRules {
    statements: |sql| {
        separated(
            sql,
            scan_duckdb(sql)
                .iter()
                .map(|token| (token.start, token.end, token.kind == DuckdbToken::Char(';'))),
        )
    },
    parsed: |sql| parse_duckdb(sql).map_err(|error| error.message),
    query: |sql| {
        analyze_duckdb(sql, DuckdbOptions::default())
            .map(|converted| (converted.sql, converted.provenance))
    },
    effects: |statements| {
        analyze_duckdb_effect((&[], statements), &[], DuckdbOptions::default()).map(|converted| {
            (
                effect_sql(converted.setup, converted.statements),
                converted.provenance,
            )
        })
    },
};

const POSTGRES_SCRIPTS: ScriptRules = ScriptRules {
    statements: |sql| {
        separated(
            sql,
            scan_postgres(sql).iter().map(|token| {
                (
                    token.start,
                    token.end,
                    token.kind == PostgresToken::Char(';'),
                )
            }),
        )
    },
    parsed: |sql| parse_postgres(sql).map_err(|error| error.message),
    query: |sql| analyze_postgres(sql).map(|converted| (converted.sql, converted.provenance)),
    effects: |statements| {
        analyze_postgres_effect((&[], statements), &[]).map(|converted| {
            (
                effect_sql(converted.setup, converted.statements),
                converted.provenance,
            )
        })
    },
};

const SQLITE_SCRIPTS: ScriptRules = ScriptRules {
    statements: |sql| {
        separated(
            sql,
            scan_sqlite(sql).iter().map(|token| {
                (
                    token.start,
                    token.end,
                    token.kind == SqliteToken::Op("SEMI"),
                )
            }),
        )
    },
    parsed: |sql| parse_sqlite(sql).map_err(|error| error.message),
    query: |sql| analyze_sqlite(sql).map(|converted| (converted.sql, converted.provenance)),
    effects: |statements| {
        analyze_sqlite_effect((&[], statements), &[], &[]).map(|converted| {
            (
                effect_sql(converted.setup, converted.statements),
                converted.provenance,
            )
        })
    },
};

pub(crate) fn convert_command(
    arguments: &ConvertArguments,
    (stdout, stderr): (&mut dyn Write, &mut dyn Write),
    (sql_palette, palette): (&Palette, &Palette),
) -> ExitCode {
    let _ = writeln!(stderr, "sqlbabel convert: converting…");
    let report = match read_sql(arguments.path.as_deref())
        .and_then(|sql| convert_report(arguments, &sql).map(|report| (report, sql)))
    {
        Ok(report) => report,
        Err(error) => {
            let _ = writeln!(
                stderr,
                "sqlbabel convert: {}failed{}: {error}",
                palette.error, palette.reset
            );
            return ExitCode::from(2);
        }
    };
    let (report, sql) = report;
    let rendered = match arguments.output.json() {
        true => serde_json::to_string_pretty(&report).unwrap_or_default() + "\n",
        false if report.converted => highlight_sql(
            &(report
                .setup
                .iter()
                .chain(&report.macros)
                .map(|statement| format!("{statement};\n"))
                .collect::<String>()
                + &report.sql
                + "\n"),
            sql_palette,
        ),
        false => String::new(),
    };
    if stdout.write_all(rendered.as_bytes()).is_err() {
        return ExitCode::FAILURE;
    }
    let findings = conversion_findings(
        ("convert", arguments.verbose),
        &report,
        (&sql, arguments.path.as_deref()),
        palette,
    );
    let _ = stderr.write_all(findings.as_bytes());
    match report.converted {
        true => {
            let _ = writeln!(
                stderr,
                "sqlbabel convert: {}done, converted{}{}",
                palette.success,
                palette.reset,
                allowed_summary(&report)
            );
            ExitCode::SUCCESS
        }
        false => ExitCode::FAILURE,
    }
}

/// `sqlbabel run`: exit 0 when the query ran as expected, 1 refused or different, 2 when it cannot.
pub(crate) fn fixture_run_command(
    arguments: &RunArguments,
    (stdout, stderr): (&mut dyn Write, &mut dyn Write),
    palette: &Palette,
) -> ExitCode {
    let printed = run_printed(arguments, palette);
    let _ = stderr.write_all(printed.findings.as_bytes());
    if stdout.write_all(printed.table.as_bytes()).is_err() {
        return ExitCode::FAILURE;
    }
    let _ = stderr.write_all(printed.verdict.as_bytes());
    printed.exit
}

/// What `run` prints for `arguments`, and how it exits.
fn run_printed(arguments: &RunArguments, palette: &Palette) -> RunPrinted {
    let failed = |findings: String, error: String| RunPrinted {
        exit: ExitCode::from(2),
        findings,
        table: String::new(),
        verdict: format!("sqlbabel run: failed: {error}\n"),
    };
    let convert = ConvertArguments {
        placed_steps: false,
        path: arguments.path.clone(),
        dialect: SourceDialect::Snowflake,
        target: TargetDialect::Duckdb,
        schema: None,
        overrides: arguments.overrides.clone(),
        verified_overrides: arguments.verified_overrides.clone(),
        session: arguments.session.clone(),
        bindings: Vec::new(),
        compact: true,
        no_bind_check: false,
        view: false,
        verbose: false,
        output: OutputArguments {
            format: OutputFormat::Text,
            json: false,
        },
        colors: ColorArguments::default(),
        conversion: arguments.conversion.clone(),
    };
    let (sql, report) = match read_sql(arguments.path.as_deref())
        .and_then(|sql| convert_report(&convert, &sql).map(|report| (sql, report)))
    {
        Ok(converted) => converted,
        Err(error) => return failed(String::new(), error),
    };
    let findings = conversion_findings(
        ("run", false),
        &report,
        (&sql, arguments.path.as_deref()),
        palette,
    );
    if !report.converted {
        return RunPrinted {
            exit: ExitCode::FAILURE,
            findings,
            table: String::new(),
            verdict: String::new(),
        };
    }
    if !report.python_functions.is_empty() || !report.python_table_functions.is_empty() {
        let error = "the query calls Python functions, which run cannot execute".to_owned();
        return failed(findings, error);
    }
    let ran = project_choices(
        &arguments.conversion,
        (None, &arguments.session, arguments.overrides.as_deref()),
    )
    .and_then(|project| {
        run_query(&RunInputs {
            source: &sql,
            converted: &report.sql,
            macros: &report.macros,
            profile: &report.profile,
            schema: &project.schema,
            fixtures: &arguments.fixtures,
            expect: arguments.expect.as_deref(),
        })
    });
    let outcome = match ran {
        Ok(outcome) => outcome,
        Err(error) => return failed(findings, error),
    };
    let count = match outcome.rows {
        1 => "1 row".to_owned(),
        count => format!("{count} rows"),
    };
    let allowed = allowed_summary(&report);
    let (exit, verdict) = match outcome.differences {
        None => (
            ExitCode::SUCCESS,
            format!("sqlbabel run: done, {count}{allowed}\n"),
        ),
        Some(differences) if differences.is_empty() => (
            ExitCode::SUCCESS,
            format!("sqlbabel run: done, {count} as expected{allowed}\n"),
        ),
        Some(differences) => (
            ExitCode::FAILURE,
            differences.iter().fold(
                "sqlbabel run: the result differs from --expect\n".to_owned(),
                |text, difference| text + "  " + difference + "\n",
            ),
        ),
    };
    RunPrinted {
        exit,
        findings,
        table: outcome.table,
        verdict,
    }
}

/// What `command` noticed converting `sql`, each known difference used when `verbose`, and refusals.
fn conversion_findings(
    (command, verbose): (&str, bool),
    report: &ConvertReport,
    (sql, path): (&str, Option<&Path>),
    palette: &Palette,
) -> String {
    let mut text = String::new();
    for warning in &report.warnings {
        text.push_str(&format!("sqlbabel {command}: warning: {warning}\n"));
    }
    for note in &report.session_notes {
        text.push_str(&format!("sqlbabel {command}: note: {note}\n"));
    }
    let warnings: Vec<Diagnostic> = report
        .known_differences
        .iter()
        .filter(|used| verbose || used.name == sqlbabel_policy::policy::constants::HLL_ESTIMATE)
        .map(|used| difference_warning(used, sql))
        .collect();
    if !warnings.is_empty() {
        text.push_str(&render_styled_diagnostics(
            &warnings,
            sql,
            &source_name(path),
            palette,
        ));
    }
    let diagnostics: Vec<Diagnostic> = report
        .refusals
        .iter()
        .filter_map(|refusal| refusal.diagnostic.clone())
        .collect();
    if !diagnostics.is_empty() {
        text.push_str(&render_styled_diagnostics(
            &diagnostics,
            sql,
            &source_name(path),
            palette,
        ));
    }
    if !report.converted {
        let noun = match report.refusals.len() {
            1 => "refusal",
            _ => "refusals",
        };
        text.push_str(&format!(
            "sqlbabel {command}: {}refused, {} {noun}{}\n",
            palette.error,
            report.refusals.len(),
            palette.reset
        ));
    }
    text
}

/// The warning `--verbose` prints for one use of a known difference.
fn difference_warning(used: &KnownDifferenceUse, sql: &str) -> Diagnostic {
    let label = [
        snowflake_difference(&used.name),
        databricks_difference(&used.name),
        duckdb_difference(&used.name),
        (DUCKDB_DATABRICKS_REPORTING.entry)(&used.name),
        postgres_difference(&used.name),
    ]
    .into_iter()
    .flatten()
    .find(|entry| entry.title == used.title)
    .map_or("", |entry| entry.summary());
    let allowed = match (used.allowed_by.as_str(), &used.reason) {
        (ALLOWED_BY_DEFAULT, _) | (_, None) => format!("allowed by {}", used.allowed_by),
        (file, Some(reason)) => format!("allowed by {file}: {reason}"),
    };
    let title = match &used.step {
        Some(step) => format!("{step}: {}", used.title),
        None => used.title.clone(),
    };
    warning_at(sql, used.location, (title, label.to_owned(), vec![allowed]))
}

/// The known differences a converted report allows, as the end of its summary line.
fn allowed_summary(report: &ConvertReport) -> String {
    let names: BTreeSet<&str> = report
        .known_differences
        .iter()
        .map(|used| used.name.as_str())
        .collect();
    let listed = names.iter().copied().collect::<Vec<&str>>().join(", ");
    match names.len() {
        0 => String::new(),
        1 => format!(" (1 known difference allowed: {listed} — sqlbabel explain {listed})"),
        count => {
            format!(" ({count} known differences allowed: {listed} — sqlbabel explain <name>)")
        }
    }
}

/// The SQL from the file, or from standard input when there is none or it is `-`.
fn read_sql(path: Option<&Path>) -> Result<String, String> {
    match path {
        Some(path) if path.as_os_str() != STDIN_PATH => std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display())),
        _ => {
            let mut sql = String::new();
            std::io::stdin()
                .read_to_string(&mut sql)
                .map_err(|error| format!("cannot read standard input: {error}"))?;
            Ok(sql)
        }
    }
}

/// How diagnostics name the input at `path`.
fn source_name(path: Option<&Path>) -> String {
    match path {
        Some(path) if path.as_os_str() != STDIN_PATH => path.display().to_string(),
        _ => STDIN_NAME.to_owned(),
    }
}

/// `sqlbabel check`: exit 0 when the SQL holds no problem, 1 with diagnostics, 2 without SQL.
pub(crate) fn explain_command(
    arguments: &ExplainArguments,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    let explained = match (arguments.differences, arguments.codes, &arguments.code) {
        (true, _, _) => known_differences(Path::new(CONFIG_FILE_NAME)),
        (false, true, _) => Ok(codes()),
        (false, false, Some(key)) => explain_key(key).ok_or_else(|| {
            format!(
                "no diagnostic code, name, former name, known difference or helper macro is `{key}`"
            )
        }),
        (false, false, None) => Err("name a code, a known difference or a helper macro".into()),
    };
    match explained {
        Ok(text) => {
            let _ = write!(stdout, "{text}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel explain: {error}");
            ExitCode::from(2)
        }
    }
}

fn explain_key(key: &str) -> Option<String> {
    explain_code(key)
        .or_else(|| explain_difference(key))
        .or_else(|| explain_helper(key))
}

/// A known difference's title, what differs, its details, when it is fine or wrong, and how it fails: each warehouse's entry where both policies name it.
fn explain_difference(name: &str) -> Option<String> {
    let texts: Vec<String> = [
        snowflake_difference(name),
        databricks_difference(name),
        duckdb_difference(name),
        (DUCKDB_DATABRICKS_REPORTING.entry)(name),
        postgres_difference(name),
    ]
        .into_iter()
        .flatten()
        .map(|entry| {
            let details = entry
                .details
                .map_or(String::new(), |details| format!("{details}\n\n"));
            format!(
                "{name}: {title}\n\n{differs}\n\n{details}fine when: {fine}\nwrong when: {wrong}\nfails with: {fails}\n",
                name = entry.name,
                title = entry.title,
                differs = entry.differs,
                fine = entry.fine_when,
                wrong = entry.wrong_when,
                fails = entry.fails_with(),
            )
        })
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

/// Every known difference, marked allowed by the configuration at `config_path`, by default, or refused.
fn known_differences(config_path: &Path) -> Result<String, String> {
    let config_file = Some(config_path).filter(|path| path.is_file());
    let config = match config_file {
        Some(path) => load_config(path, &every_policy()).map_err(|error| error.to_string())?,
        None => UserConfig::default(),
    };
    let choices = ConversionChoices {
        config_file: config_file.map(|path| path.display().to_string()),
        allow: config.allow,
        python_runtime: config.project.python_runtime,
        ..ConversionChoices::default()
    };
    let options = configured_options(&choices);
    let rules = match config_file {
        Some(_) => format!("as the defaults and ./{CONFIG_FILE_NAME} treat them"),
        None => format!("as the defaults treat them, with no ./{CONFIG_FILE_NAME}"),
    };
    let statuses: Vec<String> = KNOWN_DIFFERENCES
        .iter()
        .map(|entry| {
            match (
                options.divergences.contains_key(entry.name),
                allowed_by(&choices, entry.name),
            ) {
                (false, _) => "refused".to_owned(),
                (true, by) if by != ALLOWED_BY_DEFAULT => format!("allowed by {by}"),
                (true, _) => "allowed by default".to_owned(),
            }
        })
        .collect();
    let name_width = KNOWN_DIFFERENCES
        .iter()
        .map(|entry| entry.name.len())
        .max()
        .unwrap_or(0);
    let status_width = statuses.iter().map(String::len).max().unwrap_or(0);
    let lines: String = KNOWN_DIFFERENCES
        .iter()
        .zip(&statuses)
        .map(|(entry, status)| {
            let mark = match evidence_policy()
                .divergences
                .get(entry.name)
                .is_some_and(|divergence| divergence.failure == DivergenceFailure::Value)
            {
                true => VALUE_MARK,
                false => ERROR_MARK,
            };
            format!(
                "  {name:<name_width$}  {status:<status_width$}  {mark:<5}  {title}\n",
                name = entry.name,
                title = entry.title,
            )
        })
        .collect();
    Ok(format!(
        "Known differences between Snowflake and the converted SQL, {rules}:\n\n{lines}\n\
         `{VALUE_MARK}` marks a difference that can return a different value with no error, and \
         `{ERROR_MARK}` one that raises an error instead.\n\
         `sqlbabel explain <name>` describes one.\n"
    ))
}

/// Every diagnostic code with its name and title.
fn codes() -> String {
    let name_width = CODES
        .iter()
        .map(|entry| entry.name.len())
        .max()
        .unwrap_or(0);
    let lines: String = CODES
        .iter()
        .map(|entry| {
            format!(
                "  {code}  {name:<name_width$}  {title}\n",
                code = entry.code,
                name = entry.name,
                title = entry.title,
            )
        })
        .collect();
    format!("Diagnostic codes:\n\n{lines}\n`sqlbabel explain <code>` describes one.\n")
}

/// Report the first parse failure or the point where the parser stopped reading the batch.
fn check_sqlserver_source(sql: &str) -> Result<Vec<Diagnostic>, String> {
    let lines = SourceLines::new(sql);
    let failure = match parse_native(sql, Dialect::SqlServer) {
        Err(failure) => failure,
        Ok(parsed) => {
            if parsed.statements.is_empty() {
                return Err("the input holds no SQL statement".to_owned());
            }
            let Some(gap) = parsed.gaps.first() else {
                return Ok(Vec::new());
            };
            let character_offset = sql
                .char_indices()
                .take_while(|(offset, _)| *offset < gap.start)
                .count();
            ParseFailure {
                message: format!(
                    "SQLBabel cannot check this SQL Server syntax: {}",
                    gap.construct
                ),
                location: Some(lines.location(character_offset, character_offset)),
            }
        }
    };
    Ok(diagnose(&[refuse_unparsed(&failure, &lines)], sql))
}

pub(crate) fn check_command(
    arguments: &CheckArguments,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    palette: &Palette,
) -> ExitCode {
    let _ = writeln!(stderr, "sqlbabel check: checking…");
    let path = arguments.path.as_deref();
    let checked = |sql: &str| match arguments.dialect {
        CheckDialect::Snowflake => check_source(sql, arguments.parse.max_call_depth),
        CheckDialect::Postgres => check_dialect_source(sql, RuleDialect::Postgres),
        CheckDialect::Sqlite => check_dialect_source(sql, RuleDialect::Sqlite),
        CheckDialect::Sqlserver => check_sqlserver_source(sql),
        CheckDialect::Databricks
        | CheckDialect::Duckdb
        | CheckDialect::Clickhouse
        | CheckDialect::Bigquery => Err(format!(
            "check has no rules for {} yet; it checks snowflake, postgres, sqlite and sqlserver (syntax only)",
            arguments
                .dialect
                .to_possible_value()
                .map_or_else(String::new, |value| value.get_name().to_owned())
        )),
    };
    let (sql, diagnostics) =
        match read_sql(path).and_then(|sql| checked(&sql).map(|found| (sql, found))) {
            Ok(checked) => checked,
            Err(error) => {
                let _ = writeln!(
                    stderr,
                    "sqlbabel check: {}failed{}: {error}",
                    palette.error, palette.reset
                );
                return ExitCode::from(2);
            }
        };
    let report = CheckReport {
        ok: diagnostics.is_empty(),
        diagnostics,
    };
    if arguments.output.json() {
        let json = serde_json::to_string_pretty(&report).unwrap_or_default() + "\n";
        if stdout.write_all(json.as_bytes()).is_err() {
            return ExitCode::FAILURE;
        }
    }
    let rendered =
        render_styled_diagnostics(&report.diagnostics, &sql, &source_name(path), palette);
    let _ = write!(stderr, "{rendered}");
    match report.diagnostics.len() {
        0 => {
            let _ = writeln!(
                stderr,
                "sqlbabel check: {}done, no problems{}",
                palette.success, palette.reset
            );
            ExitCode::SUCCESS
        }
        count => {
            let noun = match count {
                1 => "problem",
                _ => "problems",
            };
            let _ = writeln!(
                stderr,
                "sqlbabel check: {}found {count} {noun}{}",
                palette.error, palette.reset
            );
            ExitCode::FAILURE
        }
    }
}

/// The report when the session parameters match no recorded profile.
pub(crate) fn refused_session(reason: String) -> ConvertReport {
    ConvertReport {
        refusals: vec![ConvertRefusal {
            category: "session parameters".to_owned(),
            construct: "statement".to_owned(),
            line: None,
            column: None,
            diagnostic: unplaced_diagnostic(SESSION_PARAMETERS, reason.clone()),
            reason,
        }],
        ..empty_report()
    }
}

/// A report converting nothing and refusing nothing, which the other reports fill in.
fn empty_report() -> ConvertReport {
    ConvertReport {
        steps: Vec::new(),
        converted: false,
        profile: String::new(),
        sql: String::new(),
        refusals: Vec::new(),
        divergences: BTreeMap::new(),
        assumptions: Vec::new(),
        divergence_failures: BTreeMap::new(),
        known_differences: Vec::new(),
        notes: Vec::new(),
        session_notes: Vec::new(),
        warnings: Vec::new(),
        python_functions: Vec::new(),
        python_table_functions: Vec::new(),
        macros: Vec::new(),
        setup: Vec::new(),
        overrides: Vec::new(),
        writer_provenance: Provenance::default(),
        reader_sites: Vec::new(),
    }
}

/// The session's options with the user overrides applied.
pub(crate) fn chosen_options(
    arguments: &ConvertArguments,
    options: ConversionOptions,
) -> Result<ConversionOptions, String> {
    with_overrides(
        ConversionOptions {
            skip_bind_check: arguments.no_bind_check,
            ..options
        },
        (
            arguments.overrides.as_deref(),
            &arguments.verified_overrides,
        ),
    )
}

/// The report of a finished analysis of `sql`, its SQL and helper macros laid out over lines unless `compact`.
pub(crate) fn analysis_report(
    analysis: &Analysis,
    (sql, compact): (&str, bool),
    (schema, options): (&Schema, &ConversionOptions),
    (choices, parameters, profile): (&ConversionChoices, &BTreeMap<String, String>, String),
) -> Result<ConvertReport, String> {
    if analysis.parsed
        && analysis.statements > 1
        && let Some(statements) = stage_script(sql, analysis.statements)
    {
        let notice = format!(
            "Run the whole script in a fresh file-backed DuckDB database. It creates the {STAGE_SCHEMA} schema with one persistent table per stage (for example, @inbox uses {STAGE_SCHEMA}.stage_inbox). Stop on the first error."
        );
        return Ok(ConvertReport {
            converted: true,
            profile,
            sql: statements.join(";\n"),
            notes: vec![notice.clone()],
            session_notes: vec![notice],
            ..empty_report()
        });
    }
    let script = (analysis.parsed && analysis.statements > 1)
        .then(|| {
            local_script(sql, analysis.statements)
                .or_else(|| {
                    routine_script(
                        sql,
                        analysis.statements,
                        options.quoted_identifiers_ignore_case,
                    )
                })
                .map(|sql| (sql, Vec::new()))
                .or_else(|| {
                    managed_script(
                        sql,
                        analysis.statements,
                        options.quoted_identifiers_ignore_case,
                    )
                })
        })
        .flatten()
        .or_else(|| namespace_script(sql, options).map(|sql| (sql, Vec::new())));
    if let Some((statements, notes)) = script {
        let mut report = ConvertReport {
            converted: true,
            profile,
            sql: statements.join(";\n"),
            session_notes: notes.clone(),
            notes,
            ..empty_report()
        };
        if PipelineConverter::catalogue_difference(sql) {
            let name = CATALOGUE_ATTRIBUTES;
            let Some(rule) = options.divergences.get(name) else {
                let reason = format!(
                    "SHOW requires the refused known difference {name}: DuckDB reports its own object attributes"
                );
                return Ok(ConvertReport {
                    profile: report.profile,
                    refusals: vec![ConvertRefusal {
                        category: "known difference".to_owned(),
                        construct: "node:show".to_owned(),
                        line: None,
                        column: None,
                        diagnostic: unplaced_diagnostic(MISSING_RULE, reason.clone()),
                        reason,
                    }],
                    ..empty_report()
                });
            };
            report
                .divergences
                .insert(name.to_owned(), rule.constructs.clone());
            report
                .divergence_failures
                .insert(name.to_owned(), evidence_policy().divergences[name].failure);
            report.known_differences.push(difference_use(
                snowflake_difference(name),
                (name, "node:show", None),
                (allowed_by(choices, name), None),
            ));
            report.notes.push(rule.reason.clone());
        }
        return Ok(report);
    }
    if analysis.statements > 1
        && let Some(reason) = PipelineConverter::unsupported_show(sql)
    {
        return Ok(ConvertReport {
            profile,
            refusals: vec![ConvertRefusal {
                category: "missing rule".to_owned(),
                construct: "node:show".to_owned(),
                line: None,
                column: None,
                diagnostic: unplaced_diagnostic(MISSING_RULE, reason.clone()),
                reason,
            }],
            ..empty_report()
        });
    }
    let evidence = evidence_policy();
    let converted = analysis.parsed && analysis.refusals.is_empty();
    let provenance = merge_provenance(analysis.conversions.iter().map(|done| &done.provenance));
    let assumptions: Vec<String> = provenance
        .divergences
        .keys()
        .filter(|id| {
            evidence
                .divergences
                .get(assumption_id(id))
                .is_some_and(|divergence| divergence.assumption)
        })
        .cloned()
        .collect();
    let divergence_failures = divergence_failures(&provenance.divergences, evidence);
    let session_notes: Vec<String> = parameters
        .get(TIMEZONE_PARAMETER)
        .filter(|zone| *zone != SESSION_TIME_ZONE)
        .map(|zone| {
            format!(
                "the session time zone is {zone}, not UTC, so statements that depend on it are \
                 refused"
            )
        })
        .into_iter()
        .collect();
    let notes: Vec<String> = session_notes
        .iter()
        .cloned()
        .chain(
            provenance
                .divergences
                .keys()
                .filter(|id| allowed_by(choices, assumption_id(id)) == ALLOWED_BY_DEFAULT)
                .filter_map(|id| options.divergences.get(id.as_str()))
                .map(|divergence| divergence.reason.clone()),
        )
        .collect();
    let converted_sql = match converted {
        true => analysis
            .conversions
            .iter()
            .map(|done| match compact {
                true => done.sql.clone(),
                false => layout_sql(&done.sql, FormatDialect::DuckDB),
            })
            .collect::<Vec<String>>()
            .join(";\n"),
        false => String::new(),
    };
    let macros: Vec<String> = with_helpers(
        override_macros(&provenance.divergences, options),
        &converted_sql,
    )
    .into_iter()
    .map(|statement| match compact {
        true => statement,
        false => layout_sql(&statement, FormatDialect::DuckDB),
    })
    .collect();
    Ok(ConvertReport {
        steps: Vec::new(),
        converted,
        profile,
        known_differences: known_difference_uses(analysis, choices),
        notes,
        session_notes,
        warnings: Vec::new(),
        sql: converted_sql,
        refusals: analysis
            .refusals
            .iter()
            .zip(with_divergence_help(
                &analysis.refusals,
                diagnose(&analysis.refusals, sql),
                (choices, parameters),
            ))
            .map(convert_refusal)
            .collect(),
        python_functions: python_functions(&provenance.divergences, schema)?,
        python_table_functions: analysis
            .conversions
            .iter()
            .flat_map(|done| done.python_table_functions.iter().cloned())
            .collect(),
        macros,
        setup: Vec::new(),
        overrides: override_listings(options),
        writer_provenance: Provenance::default(),
        reader_sites: match converted {
            true => analysis
                .conversions
                .iter()
                .map(|done| (done.sql.clone(), done.step_sites.clone()))
                .collect(),
            false => Vec::new(),
        },
        divergences: listed(provenance.divergences),
        assumptions,
        divergence_failures,
    })
}

/// Every use of a known difference in the converted statements, each once, with who allowed it and why.
fn known_difference_uses(
    analysis: &Analysis,
    choices: &ConversionChoices,
) -> Vec<KnownDifferenceUse> {
    let mut uses: Vec<KnownDifferenceUse> = Vec::new();
    for used in analysis
        .conversions
        .iter()
        .flat_map(|done| &done.divergence_uses)
    {
        let name = assumption_id(&used.id);
        let allowed_by = allowed_by(choices, name);
        let reason = evidence_policy()
            .divergences
            .get(name)
            .filter(|_| allowed_by != ALLOWED_BY_DEFAULT)
            .map(|divergence| divergence.reason.clone());
        let listed = difference_use(
            snowflake_difference(name),
            (name, &used.construct, used.location),
            (allowed_by, reason),
        );
        if !uses.iter().any(|seen| {
            (&seen.name, &seen.construct, seen.location)
                == (&listed.name, &listed.construct, listed.location)
        }) {
            uses.push(listed);
        }
    }
    uses
}

/// One use of the known difference `name`, described by its warehouse's `entry`, at `construct`, allowed by `allowed_by` for `reason`.
fn difference_use(
    entry: Option<&'static KnownDifference>,
    (name, construct, location): (&str, &str, Option<SourceLocation>),
    (allowed_by, reason): (String, Option<String>),
) -> KnownDifferenceUse {
    KnownDifferenceUse {
        step: None,
        name: name.to_owned(),
        title: entry.map_or_else(|| name.to_owned(), |entry| entry.title.to_owned()),
        fails_with: entry.map_or("", |entry| entry.fails_with()).to_owned(),
        reason,
        allowed_by,
        construct: construct.to_owned(),
        line: location.map(|location| location.line),
        column: location.map(|location| location.column),
        location,
    }
}

/// The report of Databricks `sql`: converted by the Databricks rules or refused, reading a region name by DuckDB's zone rules only where the caller allows `zone_rules`; the Snowflake project options do not apply.
pub(crate) fn databricks_report(
    arguments: &ConvertArguments,
    sql: &str,
) -> Result<ConvertReport, String> {
    let choices = dialect_choices(
        &arguments.conversion,
        &arguments.session,
        (
            DATABRICKS_REPORTING.dialect,
            (DATABRICKS_REPORTING.policy)(),
            DATABRICKS_REPORTING.declared,
        ),
    )?;
    let zone_rules = !choices.refused.contains(ZONE_RULES_DIVERGENCE);
    dialect_report(arguments, sql, &DATABRICKS_REPORTING, || {
        Ok(with_zone_rules(zone_rules, || {
            script_conversion(sql, &DATABRICKS_SCRIPTS)
        }))
    })
}

/// Use the same single-statement analyzer and DuckDB binding check as ClickHouse replay.
pub(crate) fn clickhouse_report(
    arguments: &ConvertArguments,
    sql: &str,
) -> Result<ConvertReport, String> {
    dialect_report(arguments, sql, &CLICKHOUSE_REPORTING, || {
        Ok(analyze_clickhouse(sql).map(|converted| (converted.sql, converted.provenance)))
    })
}

/// The report of BigQuery `sql`: converted by the BigQuery rules or refused; the Snowflake project options do not apply.
pub(crate) fn bigquery_report(
    arguments: &ConvertArguments,
    sql: &str,
) -> Result<ConvertReport, String> {
    let choices = dialect_choices(
        &arguments.conversion,
        &arguments.session,
        (
            BIGQUERY_REPORTING.dialect,
            (BIGQUERY_REPORTING.policy)(),
            BIGQUERY_REPORTING.declared,
        ),
    )?;
    let options = BigqueryOptions {
        float_format: !choices.refused.contains(FLOAT_FORMAT),
        float_sum_any_order: !choices.refused.contains(FLOAT_SUM_ANY_ORDER),
        array_agg_any_order: !choices.refused.contains(ARRAY_AGG_ANY_ORDER),
        listagg_any_order: !choices.refused.contains(LISTAGG_ANY_ORDER),
        estimate: !choices.refused.contains(ESTIMATE),
        geography_as_text: !choices.refused.contains(GEOGRAPHY_AS_TEXT),
    };
    dialect_report(arguments, sql, &BIGQUERY_REPORTING, || {
        Ok(with_bigquery_options(options, || {
            script_conversion(sql, &BIGQUERY_SCRIPTS)
        }))
    })
}

/// The report of DuckDB `sql` for its selected target: converted by the DuckDB rules or refused; the Snowflake project options do not apply.
pub(crate) fn duckdb_report(
    arguments: &ConvertArguments,
    sql: &str,
) -> Result<ConvertReport, String> {
    writer_report(arguments, sql, arguments.placed_steps)
}

/// The report of DuckDB `sql`, whose step calls the writer lowers when `steps` says a reader's site table placed them.
fn writer_report(
    arguments: &ConvertArguments,
    sql: &str,
    steps: bool,
) -> Result<ConvertReport, String> {
    let (target, reporting) = match arguments.target {
        TargetDialect::Databricks => (Dialect::Databricks, &DUCKDB_DATABRICKS_REPORTING),
        TargetDialect::Clickhouse => (Dialect::ClickHouse, &DUCKDB_CLICKHOUSE_REPORTING),
        TargetDialect::Snowflake => (Dialect::Snowflake, &DUCKDB_SNOWFLAKE_REPORTING),
        _ => (Dialect::BigQuery, &DUCKDB_REPORTING),
    };
    let choices = dialect_choices(
        &arguments.conversion,
        &arguments.session,
        (reporting.dialect, (reporting.policy)(), reporting.declared),
    )?;
    let (tables, warnings) = duckdb_sources(&arguments.conversion, &choices)?;
    if target != Dialect::BigQuery {
        let mut report = dialect_report(arguments, sql, reporting, || {
            Ok(analyze_project(
                sql,
                &tables,
                (
                    target,
                    DuckdbOptions {
                        steps,
                        ..DuckdbOptions::default()
                    },
                ),
            )
            .map(|converted| (converted.sql, converted.provenance)))
        })?;
        report.warnings.extend(warnings);
        return Ok(report);
    }
    let options = DuckdbOptions {
        list_any_order: !choices.refused.contains(LIST_ANY_ORDER),
        listagg_any_order: !choices.refused.contains(LISTAGG_ANY_ORDER),
        array_agg_any_order: !choices.refused.contains(ARRAY_AGG_ANY_ORDER),
        float_sum_any_order: !choices.refused.contains(FLOAT_SUM_ANY_ORDER),
        uncompensated_sum: !choices.refused.contains(UNCOMPENSATED_SUM),
        statistic_rounding: !choices.refused.contains(STATISTIC_ROUNDING),
        bit_as_text: !choices.refused.contains(BIT_AS_TEXT),
        sample_different_rows: !choices.refused.contains(SAMPLE_DIFFERENT_ROWS),
        numeric_result_precision: !choices.refused.contains(NUMERIC_RESULT_PRECISION),
        microsecond_result: !choices.refused.contains(MICROSECOND_RESULT),
        wide_integer_as_text: !choices.refused.contains(WIDE_INTEGER_AS_TEXT),
        time_with_offset_as_text: !choices.refused.contains(TIME_WITH_OFFSET_AS_TEXT),
        case_mapping: !choices.refused.contains(CASE_MAPPING_DIVERGENCE),
        json_number_text: !choices.refused.contains(JSON_NUMBER_TEXT_DIVERGENCE),
        view: arguments.view,
        steps,
    };
    let setup = RefCell::new(Vec::new());
    let result_warning = RefCell::new(None);
    let mut report = dialect_report(arguments, sql, &DUCKDB_REPORTING, || {
        let query = |sql: &str| {
            analyze_project(sql, &tables, (Dialect::BigQuery, options)).map(|converted| {
                setup.replace(converted.setup);
                result_warning.replace(converted.warning);
                (converted.sql, converted.provenance)
            })
        };
        let effects = |statements: &[String]| {
            if let [input, read] = statements
                && let Some(result) = closed_query(input, read, (Dialect::BigQuery, options))
            {
                let mut metric = result?;
                if let [(_, DuckdbType::Decimal { precision, scale })] = metric.columns.as_slice()
                    && (*precision, *scale) != (MAX_DECIMAL_PRECISION, NUMERIC_SCALE)
                {
                    metric
                        .provenance
                        .divergences
                        .entry(NUMERIC_RESULT_PRECISION.to_owned())
                        .or_default()
                        .insert("select".to_owned());
                    metric
                        .provenance
                        .column_divergences
                        .entry(NUMERIC_RESULT_PRECISION.to_owned())
                        .or_default()
                        .insert(0);
                }
                setup.replace(metric.setup);
                result_warning.replace(metric.warning);
                return Ok((metric.sql, metric.provenance));
            }
            (DUCKDB_SCRIPTS.effects)(statements)
        };
        Ok(converted_script(sql, &DUCKDB_SCRIPTS, (&query, &effects)))
    })?;
    if report.converted {
        report.setup = setup.into_inner();
        report.warnings.extend(result_warning.into_inner());
    }
    report.warnings.extend(warnings);
    Ok(with_json_number_note(with_case_note(report), options))
}

/// `report` with one note, once per run, when it writes JSON numbers as DuckDB prints them, naming the setting that keeps them as stored.
fn with_json_number_note(mut report: ConvertReport, options: DuckdbOptions) -> ConvertReport {
    if options.json_number_text
        || !report
            .divergences
            .contains_key(JSON_NUMBER_RAISE_DIVERGENCE)
    {
        return report;
    }
    let note = "JSON numbers are written as DuckDB prints them, such as 2.50 as 2.5, raising on a number whose shortest form has 16 significant digits\nhelp: set json_number_text = true under [allow] in sqlbabel.toml to keep each number as stored; `sqlbabel explain json_number_text` says what changes".to_owned();
    report.notes.push(note.clone());
    report.session_notes.push(note);
    report
}

/// `report` with one note, once per run, when its lower or upper raises on the rare characters DuckDB and BigQuery map differently.
fn with_case_note(mut report: ConvertReport) -> ConvertReport {
    let Some(constructs) = report.divergences.get(CASE_RAISE_DIVERGENCE) else {
        return report;
    };
    let mapped = |names: [&str; 2]| {
        constructs
            .iter()
            .any(|construct| names.contains(&construct.as_str()))
    };
    let counts: Vec<String> = [
        (
            mapped(["lower", "lcase"]),
            LOWER_DIFFERENT_CHARACTERS,
            "lowercase",
        ),
        (
            mapped(["upper", "ucase"]),
            UPPER_DIFFERENT_CHARACTERS,
            "uppercase",
        ),
    ]
    .into_iter()
    .filter(|(used, _, _)| *used)
    .map(|(_, count, case)| {
        format!("{count} rare characters DuckDB and BigQuery {case} differently")
    })
    .collect();
    let note = format!(
        "lower and upper raise on text holding one of the {}\nhelp: set case_mapping = true under [allow] in sqlbabel.toml for plain LOWER and UPPER; `sqlbabel explain case_mapping` lists the characters",
        counts.join(" or the ")
    );
    report.notes.push(note.clone());
    report.session_notes.push(note);
    report
}

/// The report of PostgreSQL `sql`: converted by the PostgreSQL rules or refused; the Snowflake project options do not apply.
pub(crate) fn postgres_report(
    arguments: &ConvertArguments,
    sql: &str,
) -> Result<ConvertReport, String> {
    dialect_report(arguments, sql, &POSTGRES_REPORTING, || {
        Ok(script_conversion(sql, &POSTGRES_SCRIPTS))
    })
}

/// The report of SQLite `sql`: converted by the SQLite rules with each `--bind` value written in place of its marker, or refused; the Snowflake project options do not apply.
pub(crate) fn sqlite_report(
    arguments: &ConvertArguments,
    sql: &str,
) -> Result<ConvertReport, String> {
    dialect_report(arguments, sql, &SQLITE_REPORTING, || {
        let bindings = arguments
            .bindings
            .iter()
            .map(|binding| match binding.split_once('=') {
                Some((marker, value)) => Ok((marker.to_owned(), value.to_owned())),
                None => Err(format!("--bind {binding} is no MARKER=LITERAL")),
            })
            .collect::<Result<Vec<(String, String)>, String>>()?;
        let query = |sql: &str| {
            analyze_sqlite_inline(sql, &bindings)
                .map(|converted| (converted.sql, converted.provenance))
        };
        let effects = |statements: &[String]| {
            analyze_sqlite_effect((&[], statements), &[], &bindings).map(|converted| {
                (
                    effect_sql(converted.setup, converted.statements),
                    converted.provenance,
                )
            })
        };
        Ok(converted_script(sql, &SQLITE_SCRIPTS, (&query, &effects)))
    })
}

/// The report of `sql` in a source dialect other than Snowflake, as `convert` reads it: the caller's `[allow]`, `--strict` and declared `--session` parameters decide which known differences the conversion may rely on, and each one it relies on is listed with the policy's reason.
fn dialect_report(
    arguments: &ConvertArguments,
    sql: &str,
    reporting: &DialectReporting,
    convert: impl FnOnce() -> Result<ScriptConversion, String>,
) -> Result<ConvertReport, String> {
    let snowflake_options = arguments.schema.is_some()
        || (arguments.conversion.project.is_some() && arguments.dialect != SourceDialect::Duckdb)
        || arguments.conversion.python_runtime
        || arguments.overrides.is_some()
        || !arguments.verified_overrides.is_empty();
    if snowflake_options {
        return Err(reporting.options_error.to_owned());
    }
    if let Some(dialect) = reporting.rules
        && let Ok(rejections) = dialect_rejections(sql, dialect)
        && !rejections.is_empty()
    {
        return Ok(ConvertReport {
            profile: reporting.profile.to_owned(),
            refusals: rejections
                .iter()
                .zip(retitled(diagnose(&rejections, sql), reporting.title))
                .map(convert_refusal)
                .collect(),
            ..empty_report()
        });
    }
    let policy = (reporting.policy)();
    let choices = dialect_choices(
        &arguments.conversion,
        &arguments.session,
        (reporting.dialect, policy, reporting.declared),
    )?;
    let (converted_sql, writer_provenance, refusals) = gated(convert()?, &choices);
    let divergences = writer_provenance.divergences.clone();
    let warnings = unconfirmed_assumptions(&choices, &divergences, (policy, reporting.declared));
    let mut known_differences: Vec<KnownDifferenceUse> = Vec::new();
    for (name, constructs) in &divergences {
        for construct in constructs {
            known_differences.push(difference_use(
                (reporting.entry)(name),
                (name, construct, None),
                (
                    choices
                        .allowed
                        .get(name)
                        .map_or_else(|| ALLOWED_BY_DEFAULT.to_owned(), Clone::clone),
                    None,
                ),
            ));
        }
    }
    let notes: Vec<String> = divergences
        .keys()
        .filter_map(|name| policy.divergences.get(name))
        .map(|divergence| divergence.reason.clone())
        .collect();
    let assumptions: Vec<String> = divergences
        .keys()
        .filter(|name| {
            policy
                .divergences
                .get(*name)
                .is_some_and(|divergence| divergence.assumption)
        })
        .cloned()
        .collect();
    let macros = with_helpers(Vec::new(), &converted_sql);
    Ok(ConvertReport {
        converted: refusals.is_empty(),
        profile: reporting.profile.to_owned(),
        assumptions,
        macros,
        sql: converted_sql,
        divergence_failures: divergence_failures(&divergences, policy),
        divergences: listed(divergences),
        writer_provenance,
        known_differences,
        notes,
        warnings,
        refusals: refusals
            .iter()
            .zip(retitled(diagnose(&refusals, sql), reporting.title))
            .map(convert_refusal)
            .collect(),
        ..empty_report()
    })
}

/// `diagnostics` of a source dialect other than Snowflake, whose type-condition help names that dialect's types rather than declared Snowflake columns or Snowflake casts, as it reads no project sources.
fn retitled(mut diagnostics: Vec<Diagnostic>, title: &str) -> Vec<Diagnostic> {
    for diagnostic in &mut diagnostics {
        diagnostic.help = match diagnostic.help.as_deref() {
            Some(TYPE_CONDITION_HELP) => Some(format!(
                "cast the values to the {title} {DIALECT_TYPE_CONDITION_HELP}"
            )),
            Some(FUNCTION_OPERAND_HELP) => Some(DIALECT_FUNCTION_OPERAND_HELP.to_owned()),
            _ => diagnostic.help.take(),
        };
    }
    diagnostics
}

/// The converted SQL and the known differences it relies on, or the refusals: the conversion's own, else one for each use of a known difference `choices` refuses.
fn gated(
    conversion: ScriptConversion,
    choices: &DialectChoices,
) -> (String, Provenance, Vec<Refusal>) {
    match conversion {
        Ok((sql, provenance)) => match refused_uses(choices, &provenance.divergences) {
            refusals if refusals.is_empty() => (sql, provenance, refusals),
            refusals => (String::new(), Provenance::default(), refusals),
        },
        Err(refusal) => (String::new(), Provenance::default(), vec![refusal]),
    }
}

/// `sql` as DuckDB SQL: one statement by the query rules, or, where those refuse a statement that is no query, and for a script of several statements, by the effect rules with one catalog across the statements. Only input the parser reads whole, into the statements the separators split, takes the effect rules; any other input is refused by the query rules as before.
fn script_conversion(sql: &str, rules: &ScriptRules) -> ScriptConversion {
    converted_script(sql, rules, (&rules.query, &rules.effects))
}

/// `sql` as DuckDB SQL as [`script_conversion`] converts it, by the dialect's separators and parser in `rules` and the `query` and `effects` rules given.
fn converted_script(
    sql: &str,
    rules: &ScriptRules,
    (query, effects): ScriptConverters<'_>,
) -> ScriptConversion {
    let parsed = match (rules.parsed)(sql) {
        Ok(parsed) if parsed.gaps.is_empty() => parsed,
        Ok(_) | Err(_) => return query(sql),
    };
    let statements = (rules.statements)(sql);
    if statements.len() > 1 && parsed.statements.len() == statements.len() {
        return effects(&statements);
    }
    match query(sql) {
        Err(_) if statements.len() == 1 && one_effect(&parsed) => effects(&statements),
        converted => converted,
    }
}

/// The text of each statement of `sql` from its `tokens`, each a byte range and whether it separates statements; a statement holds at least one other token.
fn separated(sql: &str, tokens: impl Iterator<Item = (usize, usize, bool)>) -> Vec<String> {
    let mut statements: Vec<String> = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    for (start, end, separator) in tokens {
        match (separator, open) {
            (true, Some((first, last))) => {
                statements.push(sql[first..last].to_owned());
                open = None;
            }
            (true, None) => {}
            (false, Some((first, _))) => open = Some((first, end)),
            (false, None) => open = Some((start, end)),
        }
    }
    if let Some((first, last)) = open {
        statements.push(sql[first..last].to_owned());
    }
    statements
}

/// Whether a script parsed into one statement that is no query.
fn one_effect(parsed: &Parsed) -> bool {
    matches!(parsed.statements.as_slice(), [statement] if !matches!(
        statement,
        Expression::Select(_)
            | Expression::Union(_)
            | Expression::Intersect(_)
            | Expression::Except(_)
            | Expression::Subquery(_)
            | Expression::Values(_)
            | Expression::PipeOperator(_)
            | Expression::With(_)
    ))
}

/// The DuckDB statements of a script the effect rules converted, in the order they run.
fn effect_sql(setup: Vec<String>, statements: Vec<String>) -> String {
    setup
        .into_iter()
        .chain(statements)
        .collect::<Vec<_>>()
        .join(";\n")
}

/// A refusal as `convert` reports it, with its diagnostic.
fn convert_refusal((refusal, diagnostic): (&Refusal, Diagnostic)) -> ConvertRefusal {
    ConvertRefusal {
        diagnostic: Some(diagnostic),
        category: refusal.category.label().to_owned(),
        construct: refused_construct(refusal),
        line: refusal.location.map(|location| location.line),
        column: refusal.location.map(|location| location.column),
        reason: refusal.reason.clone(),
    }
}

/// What allows the known difference `name`: the configuration file, the Python runtime, or the defaults.
fn allowed_by(choices: &ConversionChoices, name: &str) -> String {
    use sqlbabel_policy::config::constants::ALLOW_ALL;
    let key = if choices.allow.contains_key(name) || name == PROJECT_UDF {
        name
    } else {
        ALLOW_ALL
    };
    let allowances = choices
        .allow_location
        .as_ref()
        .filter(|_| !choices.file_choices.contains(key))
        .or(choices.config_file.as_ref());
    match (allowances, choices.allow.get(key)) {
        (Some(place), Some(true)) => place.clone(),
        _ if name == PROJECT_UDF && choices.python_runtime => ALLOWED_BY_RUNTIME.to_owned(),
        _ => ALLOWED_BY_DEFAULT.to_owned(),
    }
}

/// Each relied-on divergence's failure, as the evidence declares it.
fn divergence_failures(
    divergences: &BTreeMap<String, BTreeSet<String>>,
    policy: &Policy,
) -> BTreeMap<String, DivergenceFailure> {
    let mut failures: BTreeMap<String, DivergenceFailure> = BTreeMap::new();
    for id in divergences.keys() {
        if let Some(divergence) = policy.divergences.get(assumption_id(id)) {
            failures.insert(id.clone(), divergence.failure);
        }
    }
    failures
}

/// Each divergence with its constructs listed.
fn listed(divergences: BTreeMap<String, BTreeSet<String>>) -> BTreeMap<String, Vec<String>> {
    let mut listed: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, constructs) in divergences {
        listed.insert(id, constructs.into_iter().collect());
    }
    listed
}

/// Every user override loaded, as the report lists it.
fn override_listings(options: &ConversionOptions) -> Vec<OverrideListing> {
    options
        .overrides
        .iter()
        .map(|(replaces, replacement)| OverrideListing {
            name: replacement.name.clone(),
            replaces: replaces.clone(),
            sha256: replacement.sha256.clone(),
        })
        .collect()
}

/// Limit local stage reads to complete supported declarations.
pub(crate) fn apply_external_view(
    sql: &str,
    options: (&BTreeMap<String, String>, &[String]),
    mut report: ConvertReport,
    parsed: bool,
) -> Result<ConvertReport, String> {
    let projected = external_view(sql, options)?;
    if !parsed || report.converted {
        return Ok(report);
    }
    if let Some(ExternalView::BoundFile(view, warning)) = projected {
        report.sql = view;
        report.converted = true;
        report.refusals.clear();
        report.warnings.push(warning);
    } else if let Some(reason) = projected {
        for refusal in &mut report.refusals {
            if let Some(diagnostic) = &mut refusal.diagnostic {
                if matches!(reason, ExternalView::DeltaManualPartition) {
                    refusal.reason = "Snowflake rejected USER_SPECIFIED partitions on a Delta external table in the trial".to_owned();
                    diagnostic.message = "SQLBabel can't convert Delta external tables with USER_SPECIFIED partitions".to_owned();
                    diagnostic.label.clone_from(&refusal.reason);
                    diagnostic.help = Some("Disabling AUTO_REFRESH and REFRESH_ON_CREATE did not resolve the refusal. A local Parquet binding cannot verify Delta partition membership.".to_owned());
                } else {
                    diagnostic.help = Some("use --bind @stage=file for supported Parquet views; manual partitions also need the matching ADD PARTITION".to_owned());
                }
            }
        }
    }
    Ok(report)
}

/// A single driver argument is a value, never an SQL fragment or a stage path.
pub(crate) fn integer_binding<'a>(
    sql: &'a str,
    bindings: &'a [String],
) -> Result<(std::borrow::Cow<'a, str>, &'a [String]), String> {
    let [binding] = bindings else {
        return Ok((sql.into(), bindings));
    };
    let Some((marker @ ("?" | ":1"), value)) = binding.split_once('=') else {
        return Ok((sql.into(), bindings));
    };
    let sql = sql.trim();
    let statement = sql.strip_suffix(';').unwrap_or(sql).trim_end();
    if !statement.eq_ignore_ascii_case(&format!("SELECT {marker}")) {
        return Err(format!(
            "--bind {marker} requires SELECT {marker} with no other statements"
        ));
    }
    let Ok(number) = value.parse::<i32>() else {
        return Err(format!("--bind {marker} needs a signed 32-bit integer"));
    };
    Ok((format!("SELECT {number} AS \"{marker}\"").into(), &[]))
}
fn dialect_name(dialect: impl ValueEnum) -> String {
    dialect
        .to_possible_value()
        .map_or_else(String::new, |value| value.get_name().to_owned())
}

/// Compose the reports, keeping locations in the generated SQL local to the writer step.
pub(crate) fn through_duckdb(
    arguments: &ConvertArguments,
    sql: &str,
) -> Result<ConvertReport, String> {
    let source = dialect_name(arguments.dialect);
    let target = dialect_name(arguments.target);
    if source == target {
        return Err("--target must differ from --dialect".to_owned());
    }
    let reader = ConversionStep {
        step: format!("{source} -> duckdb"),
        report: convert_report(
            &ConvertArguments {
                target: TargetDialect::Duckdb,
                ..arguments.clone()
            },
            sql,
        )?,
    };
    let mut result = if reader.report.converted {
        let writer = ConversionStep {
            step: format!("duckdb -> {target}"),
            report: write_intermediate(arguments, &reader.report)?,
        };
        ConvertReport {
            converted: writer.report.converted,
            profile: writer.report.profile.clone(),
            sql: writer.report.sql.clone(),
            setup: writer.report.setup.clone(),
            macros: writer.report.macros.clone(),
            steps: vec![reader, writer],
            ..empty_report()
        }
    } else {
        ConvertReport {
            profile: reader.report.profile.clone(),
            steps: vec![reader],
            ..empty_report()
        }
    };
    for (index, step) in result.steps.iter().enumerate() {
        let report = &step.report;
        let label = |text: &String| format!("{}: {text}", step.step);
        result.warnings.extend(report.warnings.iter().map(label));
        result.notes.extend(report.notes.iter().map(label));
        result
            .session_notes
            .extend(report.session_notes.iter().map(label));
        result
            .assumptions
            .extend(report.assumptions.iter().map(label));
        for (name, uses) in &report.divergences {
            result.divergences.insert(label(name), uses.clone());
        }
        for (name, failure) in &report.divergence_failures {
            result.divergence_failures.insert(label(name), *failure);
        }
        for mut used in report.known_differences.clone() {
            used.step = Some(step.step.clone());
            if index != 0 {
                used.location = None;
                used.line = None;
                used.column = None;
            }
            result.known_differences.push(used);
        }
        for mut refusal in report.refusals.clone() {
            refusal.reason = label(&refusal.reason);
            if let Some(diagnostic) = &mut refusal.diagnostic {
                diagnostic.message = label(&diagnostic.message);
                if index != 0 {
                    diagnostic.span = None;
                    refusal.line = None;
                    refusal.column = None;
                }
            }
            result.refusals.push(refusal);
        }
    }
    Ok(result)
}

/// The writer report of the reader's DuckDB program: the program with its placed step calls lowered when that converts, else the program without them when that converts, else the stepped program's refusals.
fn write_intermediate(
    arguments: &ConvertArguments,
    reader: &ConvertReport,
) -> Result<ConvertReport, String> {
    if !reader.python_functions.is_empty() || !reader.python_table_functions.is_empty() {
        let reason = "the DuckDB program requires a Python runtime".to_owned();
        return Ok(ConvertReport {
            refusals: vec![ConvertRefusal {
                category: "missing rule".to_owned(),
                construct: "statement".to_owned(),
                line: None,
                column: None,
                diagnostic: unplaced_diagnostic(MISSING_RULE, reason.clone()),
                reason,
            }],
            ..empty_report()
        });
    }
    let mut writer = arguments.clone();
    writer.dialect = SourceDialect::Duckdb;
    writer.bindings.clear();
    writer.session.clear();
    writer.overrides = None;
    writer.verified_overrides.clear();
    writer.schema = None;
    writer.conversion.python_runtime = false;
    let target = dialect_name(arguments.target);
    let lowered = reader
        .reader_sites
        .iter()
        .map(|(sql, sites)| {
            rewritten(sql, sites, |site| {
                step_lowering(&target, &site.step, &site_types(&site_families(site))).is_some()
            })
        })
        .collect::<Vec<_>>()
        .join(";\n");
    let unchanged = reader
        .reader_sites
        .iter()
        .map(|(sql, _)| sql.as_str())
        .collect::<Vec<_>>()
        .join(";\n");
    let program = |query: &str, macros: &[String]| {
        reader
            .setup
            .iter()
            .chain(macros)
            .map(String::as_str)
            .chain([query])
            .collect::<Vec<_>>()
            .join(";\n")
    };
    let plain = || writer_report(&writer, &program(&reader.sql, &reader.macros), false);
    if lowered == unchanged {
        return plain();
    }
    let mut stepped = writer_report(&writer, &program(&lowered, &reader.macros), true)?;
    if !stepped.converted && !reader.macros.is_empty() && reader.overrides.is_empty() {
        let remaining = helper_statements(&[&lowered]);
        if remaining != reader.macros {
            stepped = writer_report(&writer, &program(&lowered, &remaining), true)?;
        }
    }
    if stepped.converted {
        return Ok(stepped);
    }
    let unstepped = plain()?;
    Ok(if unstepped.converted {
        unstepped
    } else {
        stepped
    })
}

/// The family of each operand of `site`, in order.
fn site_families(site: &StepSite) -> Vec<String> {
    site.operands
        .iter()
        .map(|operand| operand.family.clone())
        .collect()
}

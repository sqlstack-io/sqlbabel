//! `convert_report`: what `sqlbabel convert` reports for some SQL, for the command line and Python.

use sqlbabel_convert::snowflake::catalogue::main::builtin_catalogue::builtin_catalogue;
use sqlbabel_convert::snowflake::conversion::constants::{
    ARRAY_AGG_ANY_ORDER, FLOAT_SUM_ANY_ORDER, LISTAGG_ANY_ORDER, NOT_IN_CONSTANT_SET,
    NOT_IN_NULLABLE,
};

use crate::cli::_helpers::convert_command::{
    analysis_report, apply_external_view, bigquery_report, chosen_options, clickhouse_report,
    databricks_report, duckdb_report, integer_binding, postgres_report, refused_session,
    sqlite_report, through_duckdb,
};
use crate::cli::_helpers::project::project_choices;
use crate::cli::constants::{
    BIND_DIALECT_ERROR, CLICKHOUSE_TARGET_ERROR, TARGET_ERROR, VIEW_DIALECT_ERROR,
};
use crate::cli::models::{ConvertArguments, ConvertReport, SourceDialect, TargetDialect};
use sqlbabel_convert::snowflake::analysis::main::analyze::analyze;
use sqlbabel_convert::snowflake::session::main::parse_session::parse_session;
use sqlbabel_convert::snowflake::session::main::session_conversion_options::session_conversion_options;

/// The report `convert` prints for `sql` under `arguments`, or why it cannot be made (exit 2); a BigQuery source converter added here must refuse `DataType::Range` with a named code.
pub fn convert_report(arguments: &ConvertArguments, sql: &str) -> Result<ConvertReport, String> {
    if !arguments.bindings.is_empty()
        && !matches!(
            arguments.dialect,
            SourceDialect::Sqlite | SourceDialect::Snowflake
        )
    {
        return Err(BIND_DIALECT_ERROR.to_owned());
    }
    if arguments.view
        && (arguments.dialect != SourceDialect::Duckdb
            || arguments.target != TargetDialect::Bigquery)
    {
        return Err(VIEW_DIALECT_ERROR.to_owned());
    }
    if arguments.dialect == SourceDialect::Duckdb && arguments.target == TargetDialect::Duckdb {
        return Err(TARGET_ERROR.to_owned());
    }
    if arguments.dialect != SourceDialect::Duckdb && arguments.target != TargetDialect::Duckdb {
        if arguments.dialect == SourceDialect::Clickhouse {
            return Err(CLICKHOUSE_TARGET_ERROR.to_owned());
        }
        let policy = &arguments.conversion;
        if arguments.dialect == SourceDialect::Snowflake
            && !policy.strict
            && (policy.allow_differences
                || policy.allow.values().any(|enabled| *enabled)
                || !policy.no_config)
        {
            let mut preferred = arguments.clone();
            preferred.conversion.defer_allowances = true;
            let report = through_duckdb(&preferred, sql)?;
            if report.converted {
                return Ok(report);
            }
        }
        return through_duckdb(arguments, sql);
    }
    match arguments.dialect {
        SourceDialect::Bigquery => bigquery_report(arguments, sql),
        SourceDialect::Clickhouse => clickhouse_report(arguments, sql),
        SourceDialect::Duckdb => duckdb_report(arguments, sql),
        SourceDialect::Databricks => databricks_report(arguments, sql),
        SourceDialect::Postgres => postgres_report(arguments, sql),
        SourceDialect::Sqlite => sqlite_report(arguments, sql),
        SourceDialect::Snowflake => snowflake_report(arguments, sql),
    }
}

/// The report for Snowflake `sql`, under the project's choices and the session's parameters.
fn snowflake_report(arguments: &ConvertArguments, sql: &str) -> Result<ConvertReport, String> {
    let project = project_choices(
        &arguments.conversion,
        (
            arguments.schema.as_ref(),
            &arguments.session,
            arguments.overrides.as_deref(),
        ),
    )?;
    let (schema, warnings, choices) = (project.schema, project.warnings, project.choices);
    let mut verified_overrides = project.verified_overrides;
    verified_overrides.extend_from_slice(&arguments.verified_overrides);
    let arguments = &ConvertArguments {
        session: project.session,
        overrides: project.overrides,
        verified_overrides,
        conversion: project.conversion,
        ..arguments.clone()
    };
    let parameters = parse_session(&arguments.session)?;
    let (options, profile) = match session_conversion_options(&choices, &parameters) {
        Ok(matched) => matched,
        Err(reason) => {
            return Ok(ConvertReport {
                warnings,
                ..refused_session(reason)
            });
        }
    };
    let options = chosen_options(arguments, options)?;
    let (bound, stages) = integer_binding(sql, &arguments.bindings)?;
    let sql = &*bound;
    let catalogue = builtin_catalogue();
    let analysis = analyze(sql, &catalogue, (&schema, &options));
    if analysis.parsed && analysis.statements == 0 {
        return Err("the input holds no SQL statement".to_owned());
    }
    let report = analysis_report(
        &analysis,
        (sql, arguments.compact),
        (&schema, &options),
        (&choices, &parameters, profile),
    )?;
    with_warnings(
        (sql, analysis.parsed),
        (&project.bindings, stages),
        report,
        warnings,
    )
}

/// Warn once per opt-in even when several expressions use it.
fn with_warnings(
    (sql, parsed): (&str, bool),
    bindings: (&std::collections::BTreeMap<String, String>, &[String]),
    report: ConvertReport,
    mut warnings: Vec<String>,
) -> Result<ConvertReport, String> {
    for name in [
        FLOAT_SUM_ANY_ORDER,
        ARRAY_AGG_ANY_ORDER,
        LISTAGG_ANY_ORDER,
        NOT_IN_CONSTANT_SET,
        NOT_IN_NULLABLE,
    ] {
        if let Some(reason) = report
            .known_differences
            .iter()
            .find(|used| used.name == name)
            .and_then(|used| used.reason.as_deref())
        {
            warnings.push(format!("{name}: {reason}"));
        }
    }
    apply_external_view(sql, bindings, ConvertReport { warnings, ..report }, parsed)
}

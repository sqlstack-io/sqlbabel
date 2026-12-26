use clap::Parser;
use sqlbabel_parse::sqlserver::parse::main::parse::parse;

use crate::analysis::main::check_dialect_source::check_dialect_source;
use crate::analysis::main::check_source::check_source;
use crate::analysis::models::RuleDialect;
use crate::cli::main::convert_report::convert_report;
use crate::cli::models::{Cli, Command, ConvertArguments, SourceDialect, TargetDialect};

pub(crate) fn arguments() -> ConvertArguments {
    let Command::Convert(options) = Cli::parse_from(["sqlbabel", "convert", "--no-config"]).command
    else {
        unreachable!()
    };
    options
}

/// Generate valid and malformed statements, varying both quoting and byte alignment.
pub(crate) fn unicode_failures(value: &str) -> Vec<String> {
    let mut options = arguments();
    let mut failures = Vec::new();
    for sql in [
        format!("SELECT '{value}' AS s"),
        format!("SELECT 1 AS \"{value}\""),
        format!("SELECT 1 AS café{value}"),
        format!("SELECT /* {value} */ (SELECT 1) + 2 AS n"),
        format!("SELECT ARRAY_SIZE((SELECT PARSE_JSON('[\"{value}\"]'))) AS n"),
        format!("SELECT {value}lambda x: x"),
        format!("SELECT '{value}"),
    ] {
        // Transact-SQL has only a parser. Either a tree or a parse error is valid.
        let _ = parse(&sql);
        for result in [
            check_source(&sql, None),
            check_dialect_source(&sql, RuleDialect::Postgres),
            check_dialect_source(&sql, RuleDialect::Sqlite),
        ] {
            failures.extend(result.err().map(|error| format!("{sql}: {error}")));
        }
        for (source, target) in [
            (SourceDialect::Snowflake, TargetDialect::Duckdb),
            (SourceDialect::Postgres, TargetDialect::Duckdb),
            (SourceDialect::Sqlite, TargetDialect::Duckdb),
            (SourceDialect::Bigquery, TargetDialect::Duckdb),
            (SourceDialect::Databricks, TargetDialect::Duckdb),
            (SourceDialect::Clickhouse, TargetDialect::Duckdb),
            (SourceDialect::Duckdb, TargetDialect::Bigquery),
            (SourceDialect::Duckdb, TargetDialect::Databricks),
            (SourceDialect::Duckdb, TargetDialect::Clickhouse),
            (SourceDialect::Duckdb, TargetDialect::Snowflake),
        ] {
            options.dialect = source;
            options.target = target;
            let valid = convert_report(&options, &sql).is_ok_and(|r| {
                r.converted == r.refusals.is_empty() && (!r.converted || !r.sql.is_empty())
            });
            failures.extend((!valid).then(|| format!("{source:?} to {target:?}: {sql}")));
        }
    }
    failures
}

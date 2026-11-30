//! The current parser and the Git tree it was built from.

use std::process::Command;

use sqlbabel_syntax::guard::main::is_guard_error::is_guard_error;
use sqlbabel_syntax::{CallMode, Dialect, Expression, ExpressionWalk, ParseOptions, Parsed};

use crate::check::models::{LocalFailure, LocalVerdict};
use crate::formats::constants::{CLICKHOUSE_DEPTH_EXCEEDED, SNOWFLAKE_DIALECT};
use crate::formats::main::content_sha256::content_sha256;
use crate::formats::main::current_dialect::current_dialect;
use crate::formats::models::LocalParser;

/// An accepted parse; opaque when `gapped` or a Command or Raw node appears anywhere.
fn accepted(statements: &[Expression], gapped: bool) -> LocalVerdict {
    LocalVerdict::Accepted {
        opaque: gapped
            || statements.iter().any(|statement| {
                statement
                    .contains(|node| matches!(node, Expression::Command(_) | Expression::Raw(_)))
            }),
        tree_sha256: Some(match serde_json::to_string(&statements) {
            Ok(tree) => content_sha256(tree.as_bytes()),
            Err(error) => content_sha256(format!("unserialisable tree: {error}").as_bytes()),
        }),
    }
}

/// SQLBabel's Snowflake verdict; a Command or Raw node anywhere makes the parse opaque.
fn snowflake_verdict(sql: &str) -> LocalVerdict {
    match sqlbabel_syntax_snowflake::parse_statements_with(
        sql,
        Dialect::Snowflake,
        &ParseOptions::default(),
        CallMode::Faithful,
    ) {
        Ok(statements) => accepted(&statements, false),
        Err(error) => LocalVerdict::refused(is_guard_error(&error)),
    }
}

/// A native parser's strict verdict: a gap makes it opaque, a `guard` refusal fails, any other rejects.
fn native_verdict(parsed: Result<Parsed, bool>) -> LocalVerdict {
    match parsed {
        Ok(parsed) => accepted(&parsed.statements, !parsed.gaps.is_empty()),
        Err(guard) => LocalVerdict::refused(guard),
    }
}

/// SQLBabel's strict PostgreSQL verdict.
pub(crate) fn postgres_verdict(sql: &str) -> LocalVerdict {
    native_verdict(
        sqlbabel_syntax_postgres::parse_strict(sql)
            .map_err(|failure| failure.parse_error().is_some_and(|error| error.guard)),
    )
}

/// SQLBabel's strict BigQuery GoogleSQL verdict.
fn bigquery_verdict(sql: &str) -> LocalVerdict {
    native_verdict(
        sqlbabel_syntax_bigquery::parse_strict(sql)
            .map_err(|failure| failure.parse_error().is_some_and(|error| error.guard)),
    )
}

/// SQLBabel's strict DuckDB verdict.
fn duckdb_verdict(sql: &str) -> LocalVerdict {
    native_verdict(
        sqlbabel_syntax_duckdb::parse_strict(sql)
            .map_err(|failure| failure.parse_error().is_some_and(|error| error.guard)),
    )
}

/// SQLBabel's strict Databricks SQL verdict.
fn databricks_verdict(sql: &str) -> LocalVerdict {
    native_verdict(
        sqlbabel_syntax_databricks::parse_strict(sql)
            .map_err(|failure| failure.parse_error().is_some_and(|error| error.guard)),
    )
}

/// SQLBabel's strict SQL Server T-SQL verdict: its depth guard's gap fails it, and any other gap makes it opaque.
fn sqlserver_verdict(sql: &str) -> LocalVerdict {
    match sqlbabel_syntax_sqlserver::parse_strict(sql) {
        Ok(parsed)
            if parsed
                .gaps
                .iter()
                .any(|gap| gap.construct == sqlbabel_syntax_sqlserver::NESTING_DEPTH_GAP) =>
        {
            LocalVerdict::Failed {
                failure: LocalFailure::Guard,
            }
        }
        Ok(parsed) => accepted(&parsed.statements, !parsed.gaps.is_empty()),
        Err(_) => LocalVerdict::Rejected,
    }
}

/// SQLBabel's strict SQLite verdict.
fn sqlite_verdict(sql: &str) -> LocalVerdict {
    native_verdict(
        sqlbabel_syntax_sqlite::parse_strict(sql)
            .map_err(|failure| failure.parse_error().is_some_and(|error| error.guard)),
    )
}

/// SQLBabel's strict ClickHouse verdict: its depth checks fail it, any other refusal rejects.
fn clickhouse_verdict(sql: &str) -> LocalVerdict {
    native_verdict(
        sqlbabel_syntax_clickhouse::parse_strict(sql)
            .map_err(|error| error.message == CLICKHOUSE_DEPTH_EXCEEDED),
    )
}

/// The verdict of each dialect's local parser, or none when the dialect has no parser yet.
pub(crate) fn local_verdict(parser: LocalParser) -> Option<fn(&str) -> LocalVerdict> {
    match parser {
        LocalParser::Snowflake => Some(snowflake_verdict),
        LocalParser::Postgres => Some(postgres_verdict),
        LocalParser::BigQuery => Some(bigquery_verdict),
        LocalParser::DuckDb => Some(duckdb_verdict),
        LocalParser::Databricks => Some(databricks_verdict),
        LocalParser::SqlServer => Some(sqlserver_verdict),
        LocalParser::Sqlite => Some(sqlite_verdict),
        LocalParser::ClickHouse => Some(clickhouse_verdict),
        LocalParser::None => None,
    }
}

/// A native parser's statements when it accepts the text with no gap.
fn gap_free<E>(parsed: Result<Parsed, E>) -> Option<Vec<Expression>> {
    match parsed {
        Ok(parsed) if parsed.gaps.is_empty() => Some(parsed.statements),
        Ok(_) | Err(_) => None,
    }
}

/// A text's statements when the parser accepts it, or none.
pub(crate) type Statements = fn(&str) -> Option<Vec<Expression>>;

/// Each dialect's local parser as the statements it accepts, or none when the dialect has none.
pub(crate) fn local_statements(parser: LocalParser) -> Option<Statements> {
    match parser {
        LocalParser::Snowflake => {
            Some(|sql| {
                match sqlbabel_syntax_snowflake::parse_statements_with(
                    sql,
                    Dialect::Snowflake,
                    &ParseOptions::default(),
                    CallMode::Faithful,
                ) {
                    Ok(statements) if !statements.is_empty() => Some(statements),
                    Ok(_) | Err(_) => None,
                }
            })
        }
        LocalParser::Postgres => Some(|sql| gap_free(sqlbabel_syntax_postgres::parse_strict(sql))),
        LocalParser::BigQuery => Some(|sql| gap_free(sqlbabel_syntax_bigquery::parse_strict(sql))),
        LocalParser::DuckDb => Some(|sql| gap_free(sqlbabel_syntax_duckdb::parse_strict(sql))),
        LocalParser::Databricks => {
            Some(|sql| gap_free(sqlbabel_syntax_databricks::parse_strict(sql)))
        }
        LocalParser::SqlServer => Some(|sql| match sqlbabel_syntax_sqlserver::parse_strict(sql) {
            Ok(parsed) if parsed.gaps.is_empty() => Some(parsed.statements),
            Ok(_) | Err(_) => None,
        }),
        LocalParser::Sqlite => Some(|sql| gap_free(sqlbabel_syntax_sqlite::parse_strict(sql))),
        LocalParser::ClickHouse => {
            Some(|sql| gap_free(sqlbabel_syntax_clickhouse::parse_strict(sql)))
        }
        LocalParser::None => None,
    }
}

/// A text's token byte ranges as a dialect's lexer reads them.
pub(crate) type TokenRanges = fn(&str) -> Vec<(usize, usize)>;

/// Each dialect's lexer token ranges, or none when the screen splits that dialect's text on spaces alone.
pub(crate) fn local_tokens(parser: LocalParser) -> Option<TokenRanges> {
    match parser {
        LocalParser::Databricks => Some(|sql| {
            sqlbabel_syntax_databricks::scan::main::scan::scan(sql)
                .into_iter()
                .filter(|token| {
                    !matches!(
                        token.kind,
                        sqlbabel_syntax_databricks::scan::models::TokenKind::Fault(_)
                    )
                })
                .map(|token| (token.start, token.end))
                .collect()
        }),
        _ => None,
    }
}

/// Runs git; its exit code, and its trimmed stdout, or why it could not run.
pub(crate) fn git(arguments: &[&str]) -> Result<(i32, String), String> {
    match Command::new("git").args(arguments).output() {
        Ok(output) => Ok((
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        )),
        Err(error) => Err(format!("git {}: {error}", arguments.join(" "))),
    }
}

/// Git's stdout, or a problem naming the failed command.
fn git_output(arguments: &[&str]) -> Result<String, String> {
    match git(arguments)? {
        (0, stdout) => Ok(stdout),
        (code, _) => Err(format!("git {} exited {code}", arguments.join(" "))),
    }
}

/// The parser path's committed tree, none if uncommitted or absent outside Snowflake, or a failure.
pub(crate) fn parser_tree() -> Result<Option<String>, String> {
    let dialect = current_dialect();
    let parser_path: &str = &dialect.parser_path;
    let status: String = git_output(&["status", "--porcelain", "--", parser_path])?;
    let head_path: String = format!("HEAD:{parser_path}");
    if dialect.name != SNOWFLAKE_DIALECT && git(&["cat-file", "-e", &head_path])?.0 != 0 {
        return Ok(None);
    }
    let tree: String = git_output(&["rev-parse", &head_path])?;
    Ok(status.is_empty().then_some(tree))
}

/// The full id of `commit`, when the catalogue in the working tree under `root` equals its own.
pub(crate) fn frozen_catalogue(commit: &str, root: &str) -> Result<String, String> {
    let full: String = git_output(&["rev-parse", "--verify", &format!("{commit}^{{commit}}")])?;
    let paths: [String; 3] = [
        format!("{root}/catalogue"),
        format!("{root}/sources.toml"),
        format!("{root}/aliases.toml"),
    ];
    let mut arguments: Vec<&str> = vec!["diff", "--quiet", &full, "--"];
    arguments.extend(paths.iter().map(String::as_str));
    match git(&arguments)? {
        (0, _) => Ok(full),
        (1, _) => Err(format!(
            "the catalogue under {root} differs from commit {full}"
        )),
        (code, _) => Err(format!("git diff exited {code}")),
    }
}

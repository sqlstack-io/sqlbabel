use clap::{Parser, ValueEnum};
use fastrand::Rng;
use sqlbabel_parse::sqlserver::parse::main::parse::parse;

use crate::analysis::main::check_dialect_source::check_dialect_source;
use crate::analysis::main::check_source::check_source;
use crate::analysis::models::RuleDialect;
use crate::census::main::resolve_references::resolve_references;
use crate::cli::main::convert_report::convert_report;
use crate::cli::models::{Cli, Command, ConvertArguments, SourceDialect, TargetDialect};

pub(crate) fn arguments() -> ConvertArguments {
    let Command::Convert(options) = Cli::parse_from(["sqlbabel", "convert", "--no-config"]).command
    else {
        unreachable!()
    };
    options
}

/// Run the same initial seeds on pull requests and in the longer scheduled check.
pub(crate) fn unicode_failures(first: u64) -> Vec<String> {
    let count = std::env::var("SQLBABEL_UNICODE_SEEDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(2)
        .clamp(1, 32);
    (first..first + count)
        .flat_map(generated_failures)
        .collect()
}

/// Each seed exercises every splice context, including four fixed-width byte probes.
fn generated_failures(seed: u64) -> Vec<String> {
    let mut rng = Rng::with_seed(seed);
    let options = arguments();
    let mut failures = Vec::new();
    for value in [
        rng.char('à'..='ö').to_string(),
        rng.char('😀'..='🙏').to_string(),
        rng.char('\u{e002}'..='\u{f8ff}').to_string(),
        format!("\u{e000}{:016x}s{}\u{e001}", rng.u64(..), rng.u8(..)),
        "\u{e000}".to_owned(),
    ] {
        let name: String = (0..rng.usize(1..=12)).map(|_| rng.alphabetic()).collect();
        let tail: String = (0..4).map(|_| rng.alphabetic()).collect();
        let mut spliced = name.clone();
        spliced.insert_str(rng.usize(0..=name.len()), &value);
        let mut expr = rng.u16(..).to_string();
        for _ in 0..rng.usize(1..=4) {
            let op = ["+", "-", "*"][rng.usize(0..3)];
            expr = format!("({expr} {op} {})", rng.u8(..));
        }
        let hour = rng.u8(0..24);
        let sign = ['+', '-'][rng.usize(0..2)];
        for sql in [
            format!("SELECT '{spliced}' AS s"),
            format!("SELECT {expr} AS \"{spliced}\""),
            format!("SELECT {expr} AS {spliced}"),
            format!("SELECT /* {spliced} */ (SELECT {expr}) AS n"),
            format!("SELECT {expr} {value} FROM {name}"),
            format!("SELECT ARRAY_SIZE((SELECT PARSE_JSON('[\"{spliced}\"]'))) AS n"),
            format!("SELECT '{spliced}"),
            format!(
                "SELECT DATETIME(TIMESTAMP '2016-07-30 {hour:02}:00:00+00', '{sign}{value}') AS r"
            ),
            format!("SELECT '2020-01-01 {hour:02}:00:00 {sign}{value}'::TIMESTAMP_TZ AS d"),
            format!("SELECT * FROM {name} TABLESAMPLE ({name}{value})"),
            format!("SELECT {name}{value}{tail}(__table_fn(\"{name}\")({expr}))"),
        ] {
            failures.extend(
                std::panic::catch_unwind(|| verdicts(&options, &sql))
                    .unwrap_or_else(|_| vec![format!("panic: {sql}")])
                    .into_iter()
                    .map(|failure| format!("seed {seed}: {failure}")),
            );
        }
    }
    failures
}

/// Transact-SQL only parses. The other readers parse during conversion, directly or via DuckDB.
fn verdicts(options: &ConvertArguments, sql: &str) -> Vec<String> {
    let _ = parse(sql);
    let _ = resolve_references(sql);
    let mut failures = Vec::new();
    for result in [
        check_source(sql, None),
        check_dialect_source(sql, RuleDialect::Postgres),
        check_dialect_source(sql, RuleDialect::Sqlite),
    ] {
        failures.extend(result.err().map(|error| format!("{sql}: {error}")));
    }
    let mut options = options.clone();
    for &source in SourceDialect::value_variants() {
        for &target in TargetDialect::value_variants().iter().filter(|&&target| {
            source.to_possible_value().as_ref().map(|v| v.get_name())
                != target.to_possible_value().as_ref().map(|v| v.get_name())
                && (source != SourceDialect::Clickhouse || target == TargetDialect::Duckdb)
        }) {
            options.dialect = source;
            options.target = target;
            let valid = convert_report(&options, sql).is_ok_and(|r| {
                r.converted == r.refusals.is_empty() && (!r.converted || !r.sql.is_empty())
            });
            failures.extend((!valid).then(|| format!("{source:?} to {target:?}: {sql}")));
        }
    }
    failures
}

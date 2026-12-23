//! `sqlbabel pending`, and `sqlbabel import-bigquery`, `import-clickhouse`, `import-databricks`, `import-postgres` and `import-sqlite`, which record pending cases from a journal.

use std::io::Write;
use std::process::ExitCode;

use sqlbabel_evidence::bigquery::journal::main::import_bigquery_journal::import_bigquery_journal;
use sqlbabel_evidence::clickhouse::journal::main::import_clickhouse_journal::import_clickhouse_journal;
use sqlbabel_evidence::databricks::journal::main::import_databricks_journal::import_databricks_journal;
use sqlbabel_evidence::pending::main::write_pending::write_pending;
use sqlbabel_evidence::pending::models::PendingSummary;
use sqlbabel_evidence::postgres::journal::main::import_postgres_journal::import_postgres_journal;
use sqlbabel_evidence::replay::main::engine_version::engine_version;
use sqlbabel_evidence::reverse::main::write_reverse_pending::write_reverse_pending;
use sqlbabel_evidence::sqlite::journal::main::import_sqlite_journal::import_sqlite_journal;
use sqlbabel_policy::policy::models::EvidenceDialect;

use crate::analysis::models::PipelineConverter;

use crate::cli::_helpers::evidence::{load_evidence, reverse_target};
use crate::cli::models::{
    ImportBigqueryArguments, ImportClickHouseArguments, ImportDatabricksArguments,
    ImportPostgresArguments, ImportSqliteArguments, PendingArguments,
};

pub(crate) fn pending_command(arguments: &PendingArguments, stderr: &mut dyn Write) -> ExitCode {
    let _ = writeln!(stderr, "sqlbabel pending: loading the policy and cases…");
    match pending(arguments) {
        Ok((cases, summary)) => {
            let _ = writeln!(
                stderr,
                "sqlbabel pending: done, {} pending case files in {} ({cases} cases, {} already recorded, {} stale files removed)",
                summary.written,
                arguments.out.display(),
                summary.recorded,
                summary.removed
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel pending: failed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn pending(arguments: &PendingArguments) -> Result<(usize, PendingSummary), String> {
    let evidence = load_evidence(&arguments.paths)?;
    let version = engine_version().map_err(|error| error.to_string())?;
    let summary = match evidence.policy.source_dialect {
        EvidenceDialect::Duckdb => write_reverse_pending(
            &evidence.cases,
            (
                reverse_target(evidence.policy.duckdb_target),
                &PipelineConverter {
                    duckdb_target: evidence.policy.duckdb_target,
                    ..Default::default()
                },
            ),
            (&arguments.paths.results, &arguments.out),
            &version,
        ),
        _ => write_pending(
            &evidence.cases,
            &arguments.paths.results,
            &arguments.out,
            &version,
        ),
    }
    .map_err(|error| error.to_string())?;
    if let Some(path) = &arguments.hashes {
        let mut hashes: Vec<serde_json::Value> = evidence
            .cases
            .iter()
            .map(|case| serde_json::json!({"case_reference": case.reference, "case_hash": case.hash}))
            .collect();
        hashes.sort_by_key(|entry| entry["case_reference"].as_str().map(str::to_owned));
        let text = serde_json::to_string_pretty(&hashes).map_err(|error| error.to_string())?;
        std::fs::write(path, text + "\n")
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok((evidence.cases.len(), summary))
}

pub(crate) fn import_databricks_command(
    arguments: &ImportDatabricksArguments,
    stderr: &mut dyn Write,
) -> ExitCode {
    let _ = writeln!(
        stderr,
        "sqlbabel import-databricks: reading {} journals and the pending cases…",
        arguments.journal.len()
    );
    let summary = match import_databricks_journal(
        &arguments.journal,
        (&arguments.pending, &arguments.results),
        &arguments.warehouse_version,
    ) {
        Ok(summary) => summary,
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel import-databricks: failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    for (reference, reason) in &summary.not_recordable {
        let _ = writeln!(
            stderr,
            "sqlbabel import-databricks: left pending {reference}: {reason}"
        );
    }
    let _ = writeln!(
        stderr,
        "sqlbabel import-databricks: done, {} results with rows, {} with an error and {} effect receipts \
         written to {}; {} already recorded, {} left pending, {} statements answer no pending case",
        summary.rows,
        summary.errors,
        summary.effects,
        arguments.results.display(),
        summary.already_recorded,
        summary.not_recordable.len(),
        summary.unmatched
    );
    ExitCode::SUCCESS
}

pub(crate) fn import_postgres_command(
    arguments: &ImportPostgresArguments,
    stderr: &mut dyn Write,
) -> ExitCode {
    let _ = writeln!(
        stderr,
        "sqlbabel import-postgres: reading {} journals and the pending cases…",
        arguments.journal.len()
    );
    let summary = match import_postgres_journal(
        &arguments.journal,
        (&arguments.pending, &arguments.results),
        &arguments.server_version,
    ) {
        Ok(summary) => summary,
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel import-postgres: failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    for (reference, reason) in &summary.not_recordable {
        let _ = writeln!(
            stderr,
            "sqlbabel import-postgres: left pending {reference}: {reason}"
        );
    }
    let _ = writeln!(
        stderr,
        "sqlbabel import-postgres: done, {} results with rows, {} with an error and {} effect receipts \
         written to {}; {} already recorded, {} left pending, {} statements answer no pending case",
        summary.rows,
        summary.errors,
        summary.effects,
        arguments.results.display(),
        summary.already_recorded,
        summary.not_recordable.len(),
        summary.unmatched
    );
    ExitCode::SUCCESS
}

pub(crate) fn import_sqlite_command(
    arguments: &ImportSqliteArguments,
    stderr: &mut dyn Write,
) -> ExitCode {
    let _ = writeln!(
        stderr,
        "sqlbabel import-sqlite: reading {} journals and the pending cases…",
        arguments.journal.len()
    );
    let summary = match import_sqlite_journal(
        &arguments.journal,
        (&arguments.pending, &arguments.results),
        &arguments.engine_version,
    ) {
        Ok(summary) => summary,
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel import-sqlite: failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    for (reference, reason) in &summary.not_recordable {
        let _ = writeln!(
            stderr,
            "sqlbabel import-sqlite: left pending {reference}: {reason}"
        );
    }
    let _ = writeln!(
        stderr,
        "sqlbabel import-sqlite: done, {} results with rows, {} with an error and {} effect receipts \
         written to {}; {} already recorded, {} left pending, {} statements answer no pending case",
        summary.rows,
        summary.errors,
        summary.effects,
        arguments.results.display(),
        summary.already_recorded,
        summary.not_recordable.len(),
        summary.unmatched
    );
    ExitCode::SUCCESS
}

/// `sqlbabel import-bigquery`: writes the results of the pending BigQuery cases the journals answer.
pub(crate) fn import_bigquery_command(
    arguments: &ImportBigqueryArguments,
    stderr: &mut dyn Write,
) -> ExitCode {
    let _ = writeln!(
        stderr,
        "sqlbabel import-bigquery: reading {} journals and the pending cases…",
        arguments.journal.len()
    );
    let summary = match import_bigquery_journal(
        &arguments.journal,
        (&arguments.pending, &arguments.results),
        &arguments.engine_version,
    ) {
        Ok(summary) => summary,
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel import-bigquery: failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    for (reference, reason) in &summary.not_recordable {
        let _ = writeln!(
            stderr,
            "sqlbabel import-bigquery: left pending {reference}: {reason}"
        );
    }
    let _ = writeln!(
        stderr,
        "sqlbabel import-bigquery: done, {} results with rows and {} with an error written to {}; \
         {} already recorded, {} left pending, {} statements answer no pending case",
        summary.rows,
        summary.errors,
        arguments.results.display(),
        summary.already_recorded,
        summary.not_recordable.len(),
        summary.unmatched
    );
    if summary.effects > 0 {
        let _ = writeln!(
            stderr,
            "sqlbabel import-bigquery: {} effect receipts written",
            summary.effects
        );
    }
    ExitCode::SUCCESS
}

/// `sqlbabel import-clickhouse`: writes the results of the pending ClickHouse cases the journals answer.
pub(crate) fn import_clickhouse_command(
    arguments: &ImportClickHouseArguments,
    stderr: &mut dyn Write,
) -> ExitCode {
    let _ = writeln!(
        stderr,
        "sqlbabel import-clickhouse: reading {} journals and the pending cases…",
        arguments.journal.len()
    );
    let summary = match import_clickhouse_journal(
        &arguments.journal,
        (&arguments.pending, &arguments.results),
        &arguments.server_version,
    ) {
        Ok(summary) => summary,
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel import-clickhouse: failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    for (reference, reason) in &summary.not_recordable {
        let _ = writeln!(
            stderr,
            "sqlbabel import-clickhouse: left pending {reference}: {reason}"
        );
    }
    let _ = writeln!(
        stderr,
        "sqlbabel import-clickhouse: done, {} results with rows, {} with an error and {} effect receipts \
         written to {}; {} already recorded, {} left pending, {} statements answer no pending case",
        summary.rows,
        summary.errors,
        summary.effects,
        arguments.results.display(),
        summary.already_recorded,
        summary.not_recordable.len(),
        summary.unmatched
    );
    ExitCode::SUCCESS
}

//! `sqlbabel audit`: `--sample` writes pending files for re-recording; `--compare` checks them.

use std::collections::BTreeMap;
use std::io::Write;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use sqlbabel_evidence::audit::main::compare_audit::compare_audit;
use sqlbabel_evidence::audit::main::exempt_nondeterministic::exempt_nondeterministic;
use sqlbabel_evidence::audit::main::sample_cases::sample_cases;
use sqlbabel_evidence::audit::models::{AuditEntry, AuditOutcome};
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::pending::main::write_pending::write_pending;
use sqlbabel_evidence::replay::main::engine_version::engine_version;
use sqlbabel_evidence::results::main::load_result::load_result;
use sqlbabel_evidence::results::models::RecordedOutcome;
use sqlbabel_policy::policy::models::{DuckdbTarget, EvidenceDialect};

use crate::analysis::models::PipelineConverter;
use crate::cli::_helpers::evidence::{load_evidence, parse_percent, reverse_target};
use crate::cli::models::AuditArguments;

pub(crate) fn audit_sample_command(
    arguments: &AuditArguments,
    sample: &str,
    stderr: &mut dyn Write,
) -> ExitCode {
    let percent = match parse_percent(sample) {
        Ok(percent) => percent,
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel audit: {error}");
            return ExitCode::from(2);
        }
    };
    let seed = arguments.seed.unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs())
    });
    let _ = writeln!(stderr, "sqlbabel audit: sampling recorded cases…");
    match sample_pending(arguments, percent, seed) {
        Ok((sampled, written)) => {
            let _ = writeln!(
                stderr,
                "sqlbabel audit: done, sampled {sampled} recorded cases with seed {seed}; {written} pending case files in {}",
                arguments.out.display()
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel audit: failed: {error}");
            ExitCode::FAILURE
        }
    }
}

pub(crate) fn audit_compare_command(
    arguments: &AuditArguments,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    let _ = writeln!(
        stderr,
        "sqlbabel audit: comparing re-recorded results with stored ones…"
    );
    let entries = match compare(arguments) {
        Ok(entries) => entries,
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel audit: failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    let rendered = if arguments.output.json() {
        serde_json::to_string_pretty(&entries).unwrap_or_default() + "\n"
    } else {
        render(&entries)
    };
    let _ = stdout.write_all(rendered.as_bytes());
    let problems = entries
        .iter()
        .filter(|entry| {
            !matches!(
                entry.outcome,
                AuditOutcome::Matched | AuditOutcome::Exempt { .. }
            )
        })
        .count();
    let matched = entries
        .iter()
        .filter(|entry| entry.outcome == AuditOutcome::Matched)
        .count();
    let exempt = entries
        .iter()
        .filter(|entry| matches!(entry.outcome, AuditOutcome::Exempt { .. }))
        .count();
    let _ = writeln!(
        stderr,
        "sqlbabel audit: {}, {} re-recorded cases: {matched} matched, {exempt} exempt as nondeterministic, {problems} differ or are invalid",
        if problems == 0 { "done" } else { "FAILED" },
        entries.len()
    );
    if problems == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

pub(crate) fn audit_errors_command(arguments: &AuditArguments, stderr: &mut dyn Write) -> ExitCode {
    let _ = writeln!(
        stderr,
        "sqlbabel audit: selecting cases recorded as warehouse errors…"
    );
    match error_pending(arguments) {
        Ok((chosen, written)) => {
            let _ = writeln!(
                stderr,
                "sqlbabel audit: done, {chosen} error cases; {written} pending case files in {}",
                arguments.out.display()
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel audit: failed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn error_pending(arguments: &AuditArguments) -> Result<(usize, usize), String> {
    let evidence = load_evidence(&arguments.paths)?;
    let mut chosen: Vec<LoadedCase> = Vec::new();
    for case in &evidence.cases {
        let stored =
            load_result(&arguments.paths.results, &case.hash).map_err(|error| error.to_string())?;
        if stored.is_some_and(|stored| stored.metadata.outcome == RecordedOutcome::Error) {
            chosen.push(case.clone());
        }
    }
    let version = engine_version().map_err(|error| error.to_string())?;
    let summary = write_pending(&chosen, &arguments.audit_results, &arguments.out, &version)
        .map_err(|error| error.to_string())?;
    Ok((chosen.len(), summary.written))
}

fn sample_pending(
    arguments: &AuditArguments,
    percent: f64,
    seed: u64,
) -> Result<(usize, usize), String> {
    let evidence = load_evidence(&arguments.paths)?;
    let chosen: Vec<LoadedCase> =
        sample_cases(&evidence.cases, &arguments.paths.results, percent, seed)
            .into_iter()
            .cloned()
            .collect();
    let version = engine_version().map_err(|error| error.to_string())?;
    let summary = write_pending(&chosen, &arguments.audit_results, &arguments.out, &version)
        .map_err(|error| error.to_string())?;
    Ok((chosen.len(), summary.written))
}

fn compare(arguments: &AuditArguments) -> Result<Vec<AuditEntry>, String> {
    let evidence = load_evidence(&arguments.paths)?;
    let mut unordered: BTreeMap<String, EvidenceDialect> = BTreeMap::new();
    let target = evidence.policy.duckdb_target;
    if evidence.policy.source_dialect == EvidenceDialect::Duckdb
        && matches!(target, DuckdbTarget::Databricks | DuckdbTarget::ClickHouse)
    {
        let converter = PipelineConverter {
            duckdb_target: target,
            ..Default::default()
        };
        for case in &evidence.cases {
            if let Some(pending) = reverse_target(target).effect_pending(case, &converter, "") {
                unordered.insert(pending.case_hash, reverse_target(target).dialect());
            }
        }
    }
    let entries = compare_audit(
        &evidence.cases,
        &arguments.paths.results,
        &arguments.audit_results,
        &unordered,
    )
    .map_err(|error| error.to_string())?;
    match &arguments.nondeterministic {
        Some(path) => exempt_nondeterministic(
            entries,
            &evidence.cases,
            (&arguments.paths.results, &arguments.audit_results),
            path,
        )
        .map_err(|error| error.to_string()),
        None => Ok(entries),
    }
}

fn render(entries: &[AuditEntry]) -> String {
    let mut rendered = String::new();
    for entry in entries {
        let outcome = match &entry.outcome {
            AuditOutcome::Matched => "matched".to_owned(),
            AuditOutcome::Differed { detail } => format!("DIFFERED: {detail}"),
            AuditOutcome::Exempt { reason, detail } => format!("exempt ({reason}): {detail}"),
            AuditOutcome::Invalid { detail } => format!("INVALID: {detail}"),
        };
        rendered.push_str(&format!(
            "{}  {outcome}  (warehouse {} then {})\n",
            entry.reference.as_deref().unwrap_or(&entry.hash),
            entry.stored_warehouse_version.as_deref().unwrap_or("?"),
            entry.fresh_warehouse_version.as_deref().unwrap_or("?")
        ));
    }
    rendered
}

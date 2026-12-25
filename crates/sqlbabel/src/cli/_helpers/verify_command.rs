//! `sqlbabel verify` and `sqlbabel compare`.

use sqlbabel_blocks::steps::constants::STEP_WRITERS;
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_blocks::steps::main::block_lowering::block_lowering;
use sqlbabel_blocks::steps::models::{OperandType, Step};
use sqlbabel_convert::duckdb::analysis::main::step_lowering::step_lowering;
use sqlbabel_convert::duckdb::analysis::main::step_script::step_script;
use sqlbabel_convert::duckdb::conversion::models::StepInputs;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_evidence::steps::constants::{
    DUCKDB_LOWERING_FILE, GUARDS_FILE, INPUTS_FILE, LOWERING_FILE,
};
use sqlbabel_evidence::steps::main::guard_outcome::guard_outcome;
use sqlbabel_evidence::steps::main::sealed::sealed;
use sqlbabel_evidence::steps::main::step_problems::{CurrentSteps, step_problems};
use sqlbabel_evidence::steps::models::{ClassMember, GuardRow, ProofRun, StepLowering};
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use rayon::iter::{IntoParallelRefIterator, ParallelIterator};
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_compare::comparison::models::RowOrder;
use sqlbabel_convert::snowflake::catalogue::constants::RULES;
use sqlbabel_convert::snowflake::conversion::models::ConversionOptions;
use sqlbabel_evidence::cases::main::missing_listed::missing_listed;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::constants::{SESSION_DEFAULTS_FILE, SESSION_DEFAULTS_NAME};
use sqlbabel_evidence::coverage::constants::COVERAGE_GAPS_LISTED;
use sqlbabel_evidence::coverage::main::check_coverage::check_coverage;
use sqlbabel_evidence::coverage::main::load_domains::load_domains;
use sqlbabel_evidence::coverage::main::load_hazards::load_hazards;
use sqlbabel_evidence::coverage::models::CoverageReport;
use sqlbabel_evidence::replay::main::replay_on_engine::replay_on_engine;
use sqlbabel_evidence::replay::models::ReplaySettings;
use sqlbabel_evidence::results::main::load_recording::load_recording;
use sqlbabel_evidence::results::main::load_session_defaults::load_session_defaults;
use sqlbabel_evidence::reverse::main::verify_reverse_cases::verify_reverse_cases;
use sqlbabel_evidence::verify::main::judge_recording::judge_recording;
use sqlbabel_evidence::verify::main::load_replay_cache::load_replay_cache;
use sqlbabel_evidence::verify::main::save_replay_cache::save_replay_cache;
use sqlbabel_evidence::verify::main::verify_cases::verify_cases;
use sqlbabel_evidence::verify::models::RecordingMatch;
use sqlbabel_evidence::verify::models::{
    CaseVerdict, Conversion, ErrorCheck, ReplayCache, Verdict, VerifyInputs, VerifyReport,
};
use sqlbabel_evidence::verify::types::CaseConverter;
use sqlbabel_policy::policy::constants::{HASH_DIVERGENCE, PROJECT_UDF};
use sqlbabel_policy::policy::main::load_policy::load_policy;
use sqlbabel_policy::policy::models::{EvidenceDialect, Policy};

use crate::analysis::main::builtin_claims::builtin_claims;
use crate::analysis::main::builtin_failure_modes::builtin_failure_modes;
use crate::analysis::main::check_equivalence_cases::check_equivalence_cases;
use crate::analysis::models::PipelineConverter;
use crate::cli::_helpers::evidence::{Evidence, load_evidence, reverse_target};
use crate::cli::_helpers::typed_steps::{current_classes, proved_class, written_sites};
use crate::cli::constants::{STEP_RUN_FILE, STEP_WRITER_QUERY_FILE};
use crate::cli::models::{
    CompareArguments, Comparison, CoverageArguments, EvidencePaths, MutationsFile, StepProofAction,
    StepProofsArguments, StepProveArguments, StepSealArguments, VerifyArguments,
};
use crate::statements::main::write_sql_sizes::write_sql_sizes;
use crate::statements::main::write_translation_statements::write_translation_statements;
use sqlbabel_convert::snowflake::analysis::main::confirm_assumption::confirm_assumption;
use sqlbabel_convert::snowflake::session::main::conversion_options::conversion_options;

/// The search path over read-only inputs: their tables, then the helper macros kept in memory.
const HELPERS_BESIDE_INPUTS: &str = "SET search_path = 'inputs.main,memory.sqlbabel'";

pub(crate) fn verify_command(
    arguments: &VerifyArguments,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    let _ = writeln!(
        stderr,
        "sqlbabel verify: loading cases and replaying recorded ones on DuckDB…"
    );
    let (evidence, report) = match verify(arguments) {
        Ok((evidence, report, reuse)) => {
            if let Some(reuse) = reuse {
                let _ = writeln!(stderr, "sqlbabel verify: {reuse}");
            }
            (evidence, report)
        }
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel verify: failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    let coverage = coverage(&arguments.coverage, &evidence, &report);
    let rendered = if arguments.output.json() {
        serde_json::to_string_pretty(&report).unwrap_or_default() + "\n"
    } else {
        render(&report, recording_engine(&evidence.policy))
            + &coverage.as_ref().map(render_coverage).unwrap_or_default()
    };
    let _ = stdout.write_all(rendered.as_bytes());
    let failed = count(&report, |verdict| matches!(verdict, Verdict::Failed { .. }));
    let unverified = report
        .claims
        .iter()
        .filter(|claim| claim.passed_cases == 0)
        .count();
    let error_findings = report
        .cases
        .iter()
        .filter(|case| case.error_check.as_ref().is_some_and(is_finding))
        .count();
    let coverage_blocked = arguments.coverage.require_coverage
        && !arguments.coverage.coverage_projected
        && match &coverage {
            Ok(coverage) => coverage.totals.has_gaps(),
            Err(_) => true,
        };
    for line in report_coverage(&arguments.coverage, coverage.as_ref()) {
        let _ = writeln!(stderr, "sqlbabel verify: {line}");
    }
    let unwritten = match &arguments.translation_statements {
        Some(path) => {
            let converter = python_converter(&evidence.policy, arguments.python.as_deref());
            match write_translation_statements(
                path,
                (&evidence.cases, &arguments.paths.results),
                &report,
                &converter,
            ) {
                Ok(count) => {
                    let _ = writeln!(
                        stderr,
                        "sqlbabel verify: wrote {count} statements to {}",
                        path.display()
                    );
                    false
                }
                Err(error) => {
                    let _ = writeln!(stderr, "sqlbabel verify: translation statements: {error}");
                    true
                }
            }
        }
        None => false,
    };
    let unwritten = unwritten
        || match &arguments.sql_sizes {
            Some(path) => {
                let converter = python_converter(&evidence.policy, arguments.python.as_deref());
                match write_sql_sizes(path, &evidence.cases, &converter) {
                    Ok(count) => {
                        let _ = writeln!(
                            stderr,
                            "sqlbabel verify: wrote the SQL sizes of {count} cases to {}",
                            path.display()
                        );
                        false
                    }
                    Err(error) => {
                        let _ = writeln!(stderr, "sqlbabel verify: SQL sizes: {error}");
                        true
                    }
                }
            }
            None => false,
        };
    let unreached = unreached_divergences(&evidence, &report);
    let blocked = unwritten
        || failed > 0
        || (arguments.require_divergences && !unreached.is_empty())
        || !report.unexercised_families.is_empty()
        || (arguments.require_verified && (unverified > 0 || report.unproven_sessions > 0))
        || (arguments.strict_errors && error_findings > 0)
        || coverage_blocked;
    let _ = writeln!(
        stderr,
        "sqlbabel verify: error checks: {} agree, {} divergence raises, {error_findings} findings{}",
        count_checks(&report, |check| matches!(check, ErrorCheck::Agrees { .. })),
        count_checks(&report, |check| matches!(
            check,
            ErrorCheck::DivergenceRaise { .. }
        )),
        if arguments.strict_errors {
            ""
        } else {
            " (reported only; --strict-errors fails on them)"
        },
    );
    if !evidence.policy.expected_divergences.is_empty() {
        let _ = writeln!(
            stderr,
            "sqlbabel verify: the policy declares {} divergences; {} cases expect one through its expected_divergences",
            evidence.policy.divergences.len(),
            evidence.policy.expected_divergences.len()
        );
        for (case, divergence) in &evidence.policy.expected_divergences {
            let _ = writeln!(stderr, "sqlbabel verify:   {case} expects {divergence}");
        }
    }
    let _ = writeln!(
        stderr,
        "sqlbabel verify: {}, {} cases: {} passed, {} diverged as expected, {} refused, {} typed, \
         {} pending, {} unproven, {failed} failed; {} of {} equivalences and rules verified",
        if blocked { "FAILED" } else { "done" },
        report.cases.len(),
        count(&report, |verdict| matches!(
            verdict,
            Verdict::Passed | Verdict::WithinEstimate
        )),
        count(&report, |verdict| matches!(
            verdict,
            Verdict::Diverged { .. }
        )),
        count(&report, |verdict| matches!(
            verdict,
            Verdict::Refused { .. }
        )),
        count(&report, |verdict| *verdict == Verdict::Typed),
        count(&report, |verdict| *verdict == Verdict::Pending),
        count(&report, |verdict| matches!(
            verdict,
            Verdict::Unproven { .. }
        )),
        report.claims.len() - unverified,
        report.claims.len(),
    );
    if !report.unexercised_families.is_empty() {
        let _ = writeln!(
            stderr,
            "sqlbabel verify: no passed case checks the per-family float limits {}; each needs a \
             recorded case of its family",
            report.unexercised_families.join(", "),
        );
    }
    if report.unproven_sessions > 0 {
        let _ = writeln!(
            stderr,
            "sqlbabel verify: {} results were recorded before session parameters were pinned, \
             and no account defaults vouch for them; run `sqlbabel-record --session-defaults \
             {SESSION_DEFAULTS_FILE}`{}",
            report.unproven_sessions,
            if arguments.require_verified {
                ""
            } else {
                " (reported only; --require-verified fails on them)"
            },
        );
    }
    if !unreached.is_empty() {
        let _ = writeln!(
            stderr,
            "sqlbabel verify: no recorded case relies on or expects the {} divergences {}{}",
            evidence.policy.source_dialect.name(),
            unreached.join(", "),
            if arguments.require_divergences {
                ""
            } else {
                " (reported only; --require-divergences fails on them)"
            },
        );
    }
    if !blocked {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The divergences the policy declares that no recorded case's provenance names and no recorded case expects; one relied on per name, as `project_udf:<NAME>`, counts under its name before the colon.
fn unreached_divergences<'a>(evidence: &'a Evidence, report: &VerifyReport) -> Vec<&'a str> {
    let expected: BTreeMap<&str, &str> = evidence
        .cases
        .iter()
        .filter_map(|case| {
            Some((
                case.reference.as_str(),
                case.expected_divergence.as_deref()?,
            ))
        })
        .collect();
    let reached: BTreeSet<&str> = report
        .cases
        .iter()
        .filter(|case| case.verdict != Verdict::Pending)
        .flat_map(|case| {
            let mut names: Vec<&str> = relied_divergences(case);
            names.extend(expected.get(case.reference.as_str()).copied());
            names
        })
        .collect();
    evidence
        .policy
        .divergences
        .keys()
        .map(String::as_str)
        .filter(|divergence| !reached.contains(divergence))
        .collect()
}

/// The divergence names a case's provenance relies on, a `<name>:<detail>` key under its name.
fn relied_divergences(case: &CaseVerdict) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    if let Some(provenance) = &case.provenance {
        for key in provenance.divergences.keys() {
            names.push(key.split_once(':').map_or(key.as_str(), |(name, _)| name));
        }
    }
    names
}

/// The evidence and report, and when a replay cache was used, how many judgements it reused.
fn verify(arguments: &VerifyArguments) -> Result<(Evidence, VerifyReport, Option<String>), String> {
    let Some(path) = &arguments.replay_cache else {
        let (evidence, report) = run_verification(
            &arguments.paths,
            (Some(&arguments.audit_results), None),
            arguments.python.as_deref(),
        )?;
        return Ok((evidence, report, None));
    };
    let cache =
        load_replay_cache(path, &arguments.replay_scope).map_err(|error| error.to_string())?;
    let (evidence, report) = run_verification(
        &arguments.paths,
        (Some(&arguments.audit_results), Some(&cache)),
        arguments.python.as_deref(),
    )?;
    let made = save_replay_cache(path, &cache).map_err(|error| error.to_string())?;
    let reused = cache
        .made
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .keys()
        .filter(|key| cache.known.contains_key(*key))
        .count();
    let reuse = format!(
        "reused {reused} of {made} judgements from {}, replaying the rest",
        path.display()
    );
    Ok((evidence, report, Some(reuse)))
}

/// The coverage report, or why it could not be made.
fn coverage(
    arguments: &CoverageArguments,
    evidence: &Evidence,
    report: &VerifyReport,
) -> Result<CoverageReport, String> {
    let domains = load_domains(&arguments.domains).map_err(|error| error.to_string())?;
    let catalogue = load_hazards(&arguments.hazards).map_err(|error| error.to_string())?;
    let rules: Vec<&str> = RULES.iter().map(|rule| rule.id).collect();
    let (verdicts, projected_refusals) = match arguments.coverage_projected {
        true => projected(evidence, report),
        false => (report.cases.clone(), Vec::new()),
    };
    Ok(CoverageReport {
        projected_refusals,
        ..check_coverage(&rules, (&domains, &catalogue), (&evidence.cases, &verdicts))
    })
}

/// The verdicts with pending cases that convert counted as passed, and the pending cases refused.
fn projected(evidence: &Evidence, report: &VerifyReport) -> (Vec<CaseVerdict>, Vec<String>) {
    let converter = PipelineConverter {
        duckdb_target: evidence.policy.duckdb_target,
        options: verified_options(&evidence.policy),
        python: None,
    };
    let cases: BTreeMap<&str, &LoadedCase> = evidence
        .cases
        .iter()
        .map(|case| (case.reference.as_str(), case))
        .collect();
    let mut refused: Vec<String> = Vec::new();
    let mut verdicts: Vec<CaseVerdict> = Vec::new();
    for verdict in &report.cases {
        let converted = match (&verdict.verdict, cases.get(verdict.reference.as_str())) {
            (Verdict::Pending, Some(case)) => match converter.convert(case) {
                Conversion::Converted { provenance, .. } => CaseVerdict {
                    verdict: Verdict::Passed,
                    provenance: Some(*provenance),
                    ..verdict.clone()
                },
                Conversion::Refused { reasons, .. } => {
                    refused.push(format!(
                        "{}: {}",
                        verdict.reference,
                        reasons.first().map_or("", String::as_str)
                    ));
                    verdict.clone()
                }
            },
            _ => verdict.clone(),
        };
        verdicts.push(converted);
    }
    (verdicts, refused)
}

/// The coverage totals to print, after writing the JSON report when asked.
fn report_coverage(
    arguments: &CoverageArguments,
    coverage: Result<&CoverageReport, &String>,
) -> Vec<String> {
    let projected = match arguments.coverage_projected {
        true => ", projected: pending cases that convert counted as passed",
        false => "",
    };
    let mode = match arguments.require_coverage {
        true => "",
        false => " (reported only; --require-coverage fails on them)",
    };
    let coverage = match coverage {
        Ok(coverage) => coverage,
        Err(error) => return vec![format!("coverage not checked: {error}{mode}")],
    };
    let totals = &coverage.totals;
    let mut lines = vec![format!(
        "coverage (hazard catalogue v{}{projected}): {} of {} rules declare a domain, {} \
         undeclarable; {} of {} combinations without a passing case, {} shapes accepted outside a \
         declared domain; {} of {} hazards without a passing case, {} unrecordable{mode}",
        coverage.catalogue_version,
        totals.rules - totals.undeclared_rules,
        totals.rules,
        totals.undeclarable_rules,
        totals.shape_gaps,
        totals.combinations,
        totals.undeclared_shapes,
        totals.hazard_gaps,
        totals.hazards,
        totals.unrecordable_hazards,
    )];
    if arguments.coverage_projected {
        lines.push(format!(
            "projected coverage: {} pending cases are refused and would cover nothing",
            coverage.projected_refusals.len()
        ));
    }
    if let Some(path) = &arguments.coverage_json {
        let text = serde_json::to_string_pretty(coverage).unwrap_or_default() + "\n";
        if let Err(error) = std::fs::write(path, text) {
            lines.push(format!("cannot write the coverage report: {error}"));
        }
    }
    lines
}

/// One line per rule with a gap, and the first of each kind of gap.
fn render_coverage(coverage: &CoverageReport) -> String {
    let mut lines: Vec<String> = Vec::new();
    for rule in &coverage.rules {
        let status = match (rule.declared, &rule.undeclarable) {
            (false, _) => "no declared domain".to_owned(),
            (true, Some(reason)) => format!("domain cannot be stated: {reason}"),
            (true, None) => format!(
                "{} of {} combinations and {} of {} hazards without a passing case, {} shapes \
                 outside the domain",
                rule.shape_gaps.len(),
                rule.combinations,
                rule.hazard_gaps.len(),
                rule.hazards,
                rule.undeclared_shapes.len()
            ),
        };
        let gaps = rule.shape_gaps.len() + rule.hazard_gaps.len() + rule.undeclared_shapes.len();
        if rule.declared && rule.undeclarable.is_none() && gaps == 0 {
            continue;
        }
        lines.push(format!("coverage: {}: {status}", rule.rule));
        let listed = [
            ("accepted outside the domain:", &rule.undeclared_shapes),
            ("combination", &rule.shape_gaps),
            ("hazard", &rule.hazard_gaps),
        ];
        for (label, gaps) in listed {
            for gap in gaps.iter().take(COVERAGE_GAPS_LISTED) {
                lines.push(format!("coverage:   {label} {gap}"));
            }
            if gaps.len() > COVERAGE_GAPS_LISTED {
                let more = gaps.len() - COVERAGE_GAPS_LISTED;
                lines.push(format!("coverage:   … {more} more (see --coverage-json)"));
            }
        }
    }
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// Loads the evidence and verifies every case with the production converter.
pub(crate) fn run_verification(
    paths: &EvidencePaths,
    (audit_results, replay_cache): (Option<&Path>, Option<&ReplayCache>),
    python: Option<&Path>,
) -> Result<(Evidence, VerifyReport), String> {
    let evidence = load_evidence(paths)?;
    let missing = missing_listed(&evidence.policy, &evidence.cases);
    if !missing.is_empty() {
        return Err(missing.join("; "));
    }
    let problems = match evidence.policy.source_dialect.is_snowflake() {
        true => check_equivalence_cases(&evidence.cases),
        false => Vec::new(),
    };
    if !problems.is_empty() {
        return Err(problems.join("; "));
    }
    let claims = builtin_claims();
    let failure_modes = builtin_failure_modes();
    let defaults_path = paths.results.parent().map_or_else(
        || Path::new(SESSION_DEFAULTS_FILE).to_owned(),
        |evidence| evidence.join(SESSION_DEFAULTS_NAME),
    );
    let session_defaults =
        load_session_defaults(&defaults_path).map_err(|error| error.to_string())?;
    let converter = python_converter(&evidence.policy, python);
    let inputs = VerifyInputs {
        cases: &evidence.cases,
        results: &paths.results,
        policy: &evidence.policy,
        converter: &converter,
        claims: &claims,
        failure_modes: &failure_modes,
        audit_results,
        session_defaults: session_defaults.as_ref(),
        replay_cache,
    };
    let report = match evidence.policy.source_dialect {
        EvidenceDialect::Duckdb => {
            verify_reverse_cases(reverse_target(evidence.policy.duckdb_target), inputs)
        }
        _ => verify_cases(inputs),
    }
    .map_err(|error| error.to_string())?;
    Ok((evidence, report))
}

fn count(report: &VerifyReport, predicate: impl Fn(&Verdict) -> bool) -> usize {
    report
        .cases
        .iter()
        .filter(|case| predicate(&case.verdict))
        .count()
}

fn count_checks(report: &VerifyReport, predicate: impl Fn(&ErrorCheck) -> bool) -> usize {
    report
        .cases
        .iter()
        .filter_map(|case| case.error_check.as_ref())
        .filter(|check| predicate(check))
        .count()
}

/// Whether an error check is a finding: anything but agreement or a divergence's raise.
fn is_finding(check: &ErrorCheck) -> bool {
    !matches!(
        check,
        ErrorCheck::Agrees { .. } | ErrorCheck::DivergenceRaise { .. }
    )
}

/// The engine that supplied the recorded side of the comparison.
pub(crate) fn recording_engine(policy: &Policy) -> &'static str {
    match policy.source_dialect {
        EvidenceDialect::Duckdb => reverse_target(policy.duckdb_target).dialect().title(),
        other => other.title(),
    }
}

/// The verify line's note on an error check, naming `dialect`, the engine that recorded the case.
pub(crate) fn error_note(check: &ErrorCheck, dialect: &str) -> String {
    match check {
        ErrorCheck::Agrees { .. } | ErrorCheck::DivergenceRaise { .. } => String::new(),
        ErrorCheck::UnknownSnowflakeError { errno, sqlstate } => format!(
            "; error check: {dialect} error {} (SQLSTATE {}) is not in the taxonomy",
            errno.unwrap_or_default(),
            sqlstate.as_deref().unwrap_or("unknown")
        ),
        ErrorCheck::ErrnoMismatch { recorded, tagged } => format!(
            "; error check: DuckDB raised Snowflake error {tagged}, but {recorded} is recorded"
        ),
        ErrorCheck::KindMismatch {
            snowflake,
            duckdb,
            error,
        } => format!(
            "; error check: {dialect} raised {snowflake}, DuckDB {}: {error}",
            duckdb.map_or_else(
                || "an error of no known kind".to_owned(),
                |kind| kind.to_string()
            )
        ),
        ErrorCheck::Undeclared {
            errno: Some(errno),
            sqlstate,
        } => format!(
            "; error check: no rule used declares Snowflake error {errno} (SQLSTATE {sqlstate})"
        ),
        ErrorCheck::Undeclared {
            errno: None,
            sqlstate,
        } => format!("; error check: no rule used declares the error (SQLSTATE {sqlstate})"),
    }
}

fn render(report: &VerifyReport, dialect: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for case in &report.cases {
        let detail = match &case.verdict {
            Verdict::Pending => "pending: no recorded result yet".to_owned(),
            Verdict::Passed => "passed".to_owned(),
            Verdict::WithinEstimate => "passed within the estimate's bound".to_owned(),
            Verdict::Refused { reasons, .. } => format!(
                "refused: {} reasons, first: {}",
                reasons.len(),
                reasons.first().map_or("", String::as_str)
            ),
            Verdict::Diverged {
                divergence,
                error,
                matched,
                ..
            } => {
                format!("diverged as expected ({divergence}, {matched}): DuckDB raised {error}")
            }
            Verdict::Typed => "typed: column types recorded for analysis".to_owned(),
            Verdict::Unproven { reason } => format!("unproven: {reason}"),
            Verdict::Failed { reason } => format!("FAILED: {reason}"),
        };
        let warnings: String = case
            .provenance
            .iter()
            .flat_map(|provenance| &provenance.divergences)
            .map(|(divergence, constructs)| {
                let constructs: Vec<&str> = constructs.iter().map(String::as_str).collect();
                format!(
                    "; warning: known difference {divergence} at {}",
                    constructs.join(", ")
                )
            })
            .collect();
        let note = match (
            case.error_check
                .as_ref()
                .map(|check| error_note(check, dialect)),
            &case.snowflake_message,
        ) {
            (Some(note), Some(message)) if !note.is_empty() => {
                format!("{note}; {dialect} said: {message}")
            }
            (note, _) => note.unwrap_or_default(),
        };
        lines.push(format!("{}  {detail}{warnings}{note}", case.reference));
    }
    for claim in report.claims.iter().filter(|claim| claim.passed_cases == 0) {
        lines.push(format!(
            "unverified: {:?} has no passed case yet",
            claim.claim
        ));
    }
    for hash in &report.unreferenced_results {
        lines.push(format!(
            "note: result {hash} is no longer named by any case"
        ));
    }
    lines.join("\n") + "\n"
}

/// `policy`'s default mode with HASH allowed: its recorded cases check the opt-in conversion.
fn verified_options(policy: &Policy) -> ConversionOptions {
    confirm_assumption(conversion_options(policy, false), policy, HASH_DIVERGENCE)
}

/// The converter `verified_options` gives, relying on `project_udf` when Python replays cases.
pub(crate) fn python_converter(policy: &Policy, python: Option<&Path>) -> PipelineConverter {
    let options = verified_options(policy);
    PipelineConverter {
        duckdb_target: policy.duckdb_target,
        options: match python {
            Some(_) => confirm_assumption(options, policy, PROJECT_UDF),
            None => options,
        },
        python: python.map(Path::to_path_buf),
    }
}

/// `sqlbabel compare`: each manifest entry's converted SQL replayed and judged on DuckDB.
pub(crate) fn compare_command(
    arguments: &CompareArguments,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    match compare(arguments) {
        Ok(outcomes) => {
            let _ = writeln!(stdout, "{}", serde_json::Value::Array(outcomes));
            ExitCode::SUCCESS
        }
        Err(error) => {
            let _ = writeln!(stderr, "sqlbabel compare: failed: {error}");
            ExitCode::from(2)
        }
    }
}

fn compare(arguments: &CompareArguments) -> Result<Vec<serde_json::Value>, String> {
    let policy = load_policy(&arguments.evidence).map_err(|error| error.to_string())?;
    let profile = policy
        .session_profiles
        .get(&arguments.session_profile)
        .ok_or_else(|| {
            format!(
                "the policy has no session profile `{}`",
                arguments.session_profile
            )
        })?;
    let settings = ReplaySettings {
        time_zone: profile.duckdb_time_zone.clone(),
        null_order: policy.comparator.null_order.duckdb_setting().to_owned(),
    };
    let text = std::fs::read_to_string(&arguments.manifest).map_err(|error| error.to_string())?;
    let comparisons: Vec<Comparison> =
        serde_json::from_str(&text).map_err(|error| error.to_string())?;
    Ok(comparisons
        .par_iter()
        .map(|comparison| {
            let (outcome, detail) = judged(comparison, &policy, &settings);
            serde_json::json!({"id": comparison.id, "outcome": outcome, "detail": detail})
        })
        .collect())
}

/// The outcome of one comparison and what lies behind it.
fn judged(
    comparison: &Comparison,
    policy: &Policy,
    settings: &ReplaySettings,
) -> (&'static str, String) {
    let recorded = match load_recording(&comparison.recorded) {
        Ok(recorded) => recorded,
        Err(error) => return ("unreadable", error.to_string()),
    };
    let sql = match std::fs::read_to_string(&comparison.sql) {
        Ok(sql) => sql,
        Err(error) => {
            return (
                "unreadable",
                format!("{}: {error}", comparison.sql.display()),
            );
        }
    };
    let database = comparison
        .database
        .display()
        .to_string()
        .replace('\'', "''");
    let attach = format!("ATTACH '{database}' AS inputs (READ_ONLY); USE inputs;");
    let helpers = helper_statements(&[&sql]);
    let setup: Vec<String> = match helpers.is_empty() {
        true => vec![attach],
        false => helpers
            .into_iter()
            .chain([attach, HELPERS_BESIDE_INPUTS.to_owned()])
            .collect(),
    };
    let replayed = match replay_on_engine((&setup, &sql), None, settings) {
        Ok(replayed) => replayed,
        Err(error) => return ("duckdb_error", error),
    };
    let order = match comparison.ordered {
        true => RowOrder::Ordered,
        false => RowOrder::Bag,
    };
    match judge_recording(&recorded, &replayed, order, &policy.comparator) {
        Ok(RecordingMatch::Matches) => ("matches", String::new()),
        Ok(RecordingMatch::MatchesAtMicroseconds) => ("matches_at_microseconds", String::new()),
        Ok(RecordingMatch::Differs(mismatch)) => {
            ("differs", format!("{:?}: {mismatch}", mismatch.kind))
        }
        Err(error) => ("differs", error),
    }
}

/// `sqlbabel step-proofs`: checks the evidence, exiting 0 when every registered step is proven or refused for every writer and 1 with the problems; or runs one stage of proving a step, exiting 1 with why it could not.
pub(crate) fn step_proofs_command(
    arguments: &StepProofsArguments,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    let outcome: Result<String, Vec<String>> = match (&arguments.action, &arguments.evidence) {
        (Some(StepProofAction::Prove(prove)), _) => prepared(prove).map(|version| {
            format!(
                "DuckDB {version} ran {}; run {STEP_WRITER_QUERY_FILE} and each mutation-<k>.run.sql on {}, then sqlbabel step-proofs seal",
                prove.step, prove.writer
            )
        }).map_err(|error| vec![error]),
        (Some(StepProofAction::Seal(seal)), _) => sealed_run(seal)
            .map(|hash| format!("sealed receipt {hash}"))
            .map_err(|error| vec![error]),
        (Some(StepProofAction::ProveClass(prove)), _) => {
            proved_class(prove).map_err(|error| vec![error])
        }
        (Some(StepProofAction::Sites(sites)), _) => {
            written_sites(sites).map_err(|error| vec![error])
        }
        (None, evidence) => checked_steps(evidence.as_deref()),
    };
    match outcome {
        Ok(done) => {
            let _ = writeln!(stdout, "sqlbabel step-proofs: {done}");
            ExitCode::SUCCESS
        }
        Err(problems) => {
            for problem in &problems {
                let _ = writeln!(stderr, "sqlbabel step-proofs: {problem}");
            }
            ExitCode::from(1)
        }
    }
}

/// Whether every registered step is proven or refused for every writer in the evidence checkout `evidence`.
fn checked_steps(evidence: Option<&Path>) -> Result<String, Vec<String>> {
    let evidence = evidence.ok_or_else(|| vec!["name --evidence".to_owned()])?;
    let ids: Vec<&str> = all_steps().iter().map(|step| step.id).collect();
    let current = CurrentSteps {
        lowering: current_lowering,
        classes: current_classes,
    };
    let problems: Vec<String> = step_problems(evidence, (&ids, STEP_WRITERS), &current);
    if !problems.is_empty() {
        return Err(problems);
    }
    Ok(format!(
        "{} steps proven or refused for {} writers",
        ids.len(),
        STEP_WRITERS.len()
    ))
}

/// What a proof of step `id` for `writer` must have proven now: the writer's lowering and settings and the step's DuckDB lowering; `None` when the writer has no lowering of it.
fn current_lowering(writer: &str, id: &str) -> Option<StepLowering> {
    let (lowering, settings) = step_lowering(writer, id, &[])?;
    let guards: BTreeMap<String, String> = all_steps()
        .iter()
        .find(|step| step.id == id)?
        .guards
        .iter()
        .map(|guard| (guard.name.to_owned(), guard.raises.to_owned()))
        .collect();
    Some(StepLowering {
        writer: lowering,
        settings,
        duckdb: block_lowering(id, &[])?,
        guards,
    })
}

/// Writes the proof directory and returns the DuckDB version that ran the step.
fn prepared(arguments: &StepProveArguments) -> Result<String, String> {
    let step: &Step = all_steps()
        .iter()
        .find(|step| step.id == arguments.step)
        .ok_or_else(|| format!("no step {} is registered", arguments.step))?;
    let mutations: MutationsFile =
        toml::from_str(&read_text(&arguments.mutations)?).map_err(|error| error.to_string())?;
    let guards = match (&arguments.guards, step.guards.is_empty()) {
        (Some(path), false) => read_text(path)?,
        (None, true) => String::new(),
        (None, false) => {
            return Err(format!(
                "{} has guards; name their rows with --guards",
                step.id
            ));
        }
        (Some(_), true) => return Err(format!("{} has no guards to prove", step.id)),
    };
    written(
        &ProofPlan {
            step,
            writer: &arguments.writer,
            types: Vec::new(),
            inputs: read_text(&arguments.inputs)?,
            mutations: mutations
                .mutation
                .into_iter()
                .map(|m| (m.name, m.lowering))
                .collect(),
            guards,
            class: None,
        },
        &arguments.out,
    )
}

/// What one proof of a step for a writer runs: of a step of fixed types, or of one member of a typed step's type class.
pub(crate) struct ProofPlan<'a> {
    /// The step.
    pub(crate) step: &'a Step,
    /// The writer.
    pub(crate) writer: &'a str,
    /// The member's operand types; empty for a step of fixed types.
    pub(crate) types: Vec<SnowflakeType>,
    /// The inputs file's text, one JSON array a line.
    pub(crate) inputs: String,
    /// Each mutation's name and lowering, in order.
    pub(crate) mutations: Vec<(String, String)>,
    /// The guard rows file's text; empty for a step without guards.
    pub(crate) guards: String,
    /// The class member the proof runs, for a typed step.
    pub(crate) class: Option<ClassMember>,
}

/// Writes the proof directory `out` of `plan` and returns the DuckDB version that ran the step.
pub(crate) fn written(plan: &ProofPlan<'_>, out: &Path) -> Result<String, String> {
    let step = plan.step;
    let (lowering, settings) = step_lowering(plan.writer, step.id, &plan.types)
        .ok_or_else(|| format!("{} has no lowering of {}", plan.writer, step.id))?;
    let rows = input_rows(&plan.inputs, step.operands.len())?;
    let operands: Vec<(&str, String)> = match plan.types.is_empty() {
        true => step
            .operands
            .iter()
            .map(|operand| Ok((operand.name, family(operand.ty)?)))
            .collect::<Result<_, String>>()?,
        false => step
            .operands
            .iter()
            .zip(&plan.types)
            .map(|(operand, ty)| (operand.name, number_family(*ty)))
            .collect(),
    };
    let named: Vec<(&str, &str)> = operands.iter().map(|(n, f)| (*n, f.as_str())).collect();
    let messages: Vec<&str> = step.guards.iter().map(|guard| guard.raises).collect();
    let guard_rows = guard_rows(&plan.guards, step)?;
    if guard_rows.is_empty() != step.guards.is_empty() {
        return Err(format!(
            "{} needs guard rows exactly when it has guards",
            step.id
        ));
    }
    std::fs::create_dir_all(out).map_err(|error| error.to_string())?;
    write_text(out, INPUTS_FILE, &plan.inputs)?;
    write_text(out, LOWERING_FILE, &lowering)?;
    write_text(
        out,
        DUCKDB_LOWERING_FILE,
        &block_lowering(step.id, &plan.types)
            .ok_or_else(|| format!("no step {} is registered for these types", step.id))?,
    )?;
    if !guard_rows.is_empty() {
        write_text(out, GUARDS_FILE, &plan.guards)?;
    }
    let mut runs: Vec<(String, &str)> = vec![("writer".to_owned(), lowering.as_str())];
    for (k, (_, mutation)) in plan.mutations.iter().enumerate() {
        write_text(out, &format!("mutation-{k}.sql"), mutation)?;
        runs.push((format!("mutation-{k}"), mutation.as_str()));
    }
    let script = |lowering: &str, rows: &[Vec<Option<String>>]| {
        step_script(
            plan.writer,
            (lowering, &settings),
            &StepInputs {
                operands: &named,
                rows,
                guards: &messages,
            },
        )
    };
    for (stem, lowering) in &runs {
        write_text(out, &format!("{stem}.run.sql"), &script(lowering, &rows)?)?;
        for (i, guard_row) in guard_rows.iter().enumerate() {
            let query = script(lowering, std::slice::from_ref(&guard_row.row))?;
            write_text(out, &format!("{stem}.guard-{i}.run.sql"), &query)?;
        }
    }
    let typed = (step, plan.types.as_slice());
    let (version, results) = duckdb_results(typed, &named, &rows)?;
    write_text(out, &format!("duckdb-{version}.jsonl"), &results)?;
    let guards: BTreeMap<String, String> = step
        .guards
        .iter()
        .map(|guard| (guard.name.to_owned(), guard.raises.to_owned()))
        .collect();
    if !guard_rows.is_empty() {
        let mut outcomes = String::new();
        for guard_row in &guard_rows {
            let result = duckdb_values(typed, &named, std::slice::from_ref(&guard_row.row))
                .map(|(_, values)| values.into_iter().next().flatten());
            let outcome = guard_outcome(result.as_ref().map_err(String::as_str).cloned(), &guards);
            outcomes += &serde_json::to_string(&outcome).map_err(|error| error.to_string())?;
            outcomes.push('\n');
        }
        write_text(out, &format!("duckdb-{version}.guards.jsonl"), &outcomes)?;
    }
    let run = ProofRun {
        step: step.id.to_owned(),
        writer: plan.writer.to_owned(),
        duckdb: vec![version.clone()],
        mutations: plan
            .mutations
            .iter()
            .map(|(name, _)| name.clone())
            .collect(),
        engine: String::new(),
        settings,
        guards,
        class: plan.class.clone(),
    };
    let text = serde_json::to_string_pretty(&run).map_err(|error| error.to_string())?;
    write_text(out, STEP_RUN_FILE, &(text + "\n"))?;
    Ok(version)
}

/// The family of a NUMBER operand of `ty`, `number(p,s)`, as a typed step's site names it.
fn number_family(ty: SnowflakeType) -> String {
    match ty {
        SnowflakeType::Number { precision, scale } => format!("number({precision},{scale})"),
        other => other.to_string(),
    }
}

/// The guard rows in `text`, each naming one of `step`'s guards or none, with one value per operand.
fn guard_rows(text: &str, step: &Step) -> Result<Vec<GuardRow>, String> {
    let rows: Vec<GuardRow> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).map_err(|error| format!("{GUARDS_FILE}: {error}")))
        .collect::<Result<_, String>>()?;
    for row in &rows {
        if row.row.len() != step.operands.len()
            || row
                .guard
                .as_ref()
                .is_some_and(|name| !step.guards.iter().any(|guard| guard.name == name))
        {
            return Err(format!(
                "{GUARDS_FILE}: each row needs {} values and a guard of {} or null",
                step.operands.len(),
                step.id
            ));
        }
    }
    Ok(rows)
}

/// Seals the run in the proof directory and returns the receipt's hash.
fn sealed_run(arguments: &StepSealArguments) -> Result<String, String> {
    let run: ProofRun = serde_json::from_str(&read_text(&arguments.dir.join(STEP_RUN_FILE))?)
        .map_err(|error| format!("{STEP_RUN_FILE}: {error}"))?;
    let mut settings: BTreeMap<String, String> = run.settings.clone();
    for setting in &arguments.settings {
        let (name, value) = setting
            .split_once('=')
            .ok_or_else(|| format!("setting `{setting}` is not name=value"))?;
        settings.insert(name.to_owned(), value.to_owned());
    }
    let run = ProofRun {
        engine: arguments.engine.clone(),
        settings,
        ..run
    };
    Ok(sealed(&arguments.dir, &run)?.receipt_sha256)
}

/// The family an operand's inputs hold; list operands take no inputs yet.
fn family(ty: OperandType) -> Result<String, String> {
    match ty {
        OperandType::Scalar(family) => Ok(family.to_owned()),
        OperandType::List(family) => Err(format!("no prover takes list<{family}> inputs yet")),
    }
}

/// Each input row's values, `operands` per row, each a value's text or `None` for NULL.
fn input_rows(text: &str, operands: usize) -> Result<Vec<Vec<Option<String>>>, String> {
    let rows: Vec<Vec<Option<String>>> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).map_err(|error| format!("{INPUTS_FILE}: {error}")))
        .collect::<Result<_, String>>()?;
    if rows.is_empty() || rows.iter().any(|row| row.len() != operands) {
        return Err(format!(
            "{INPUTS_FILE} needs at least one row of {operands} values"
        ));
    }
    Ok(rows)
}

/// A DuckDB literal of an operand value of `family` as the reader holds it.
fn duckdb_literal(family: &str, value: Option<&str>) -> Result<String, String> {
    let Some(value) = value else {
        return Ok("NULL".to_owned());
    };
    let quoted = format!("'{}'", value.replace('\'', "''"));
    if let Some(number) = family
        .strip_prefix("number(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return Ok(format!("CAST({quoted} AS DECIMAL({number}))"));
    }
    match family {
        "variant" => Ok(format!("CAST({quoted} AS JSON)")),
        other => Err(format!(
            "DuckDB takes no step operand of family {other} yet"
        )),
    }
}

/// The linked DuckDB's version and its results of the step's DuckDB lowering over `rows`, as text, one JSON array a line in row order.
fn duckdb_results(
    step: (&Step, &[SnowflakeType]),
    operands: &[(&str, &str)],
    rows: &[Vec<Option<String>>],
) -> Result<(String, String), String> {
    let (version, results) = duckdb_values(step, operands, rows)?;
    let mut lines = String::new();
    for value in &results {
        lines += &serde_json::to_string(&[value]).map_err(|error| error.to_string())?;
        lines.push('\n');
    }
    Ok((version, lines))
}

/// The linked DuckDB's version and each row's result of the step's DuckDB lowering over `rows`, or the error DuckDB raised. A typed step's NUMBER result is written as the warehouses write it, `0.5` where DuckDB writes `.5`.
fn duckdb_values(
    (step, types): (&Step, &[SnowflakeType]),
    operands: &[(&str, &str)],
    rows: &[Vec<Option<String>>],
) -> Result<(String, Vec<Option<String>>), String> {
    let columns: Vec<String> = (0..operands.len()).map(|k| format!("c{k}")).collect();
    let lowered = (step.lowering)(&columns, types, &ProvenanceLog::default())?;
    let mut values: Vec<String> = Vec::with_capacity(rows.len());
    for (ordinal, row) in rows.iter().enumerate() {
        let mut cells: Vec<String> = vec![ordinal.to_string()];
        for (value, (_, family)) in row.iter().zip(operands) {
            cells.push(duckdb_literal(family, value.as_deref())?);
        }
        values.push(format!("({})", cells.join(", ")));
    }
    let text = match types.is_empty() {
        true => format!("CAST({lowered} AS VARCHAR)"),
        false => format!("regexp_replace(CAST({lowered} AS VARCHAR), '^(-?)[.]', '\\10.')"),
    };
    let query = format!(
        "SELECT {text} FROM (VALUES {}) AS t(ordinal, {}) ORDER BY ordinal",
        values.join(", "),
        columns.join(", ")
    );
    let db = duckdb::Connection::open_in_memory().map_err(|error| error.to_string())?;
    let version: String = db
        .query_row("SELECT version()", [], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    let mut statement = db.prepare(&query).map_err(|error| error.to_string())?;
    let results: Vec<Option<String>> = statement
        .query_map([], |row| row.get(0))
        .map_err(|error| error.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|error| error.to_string())?;
    Ok((version.trim_start_matches('v').to_owned(), results))
}

fn read_text(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn write_text(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    std::fs::write(dir.join(name), text).map_err(|error| format!("{name}: {error}"))
}

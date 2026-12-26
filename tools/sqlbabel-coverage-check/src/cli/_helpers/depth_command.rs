//! `depth-probe`: every native parser's deep-nesting failures against the allowlist.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use serde::de::DeserializeOwned;
use serde_json::json;

use crate::cli::_helpers::commands::worker_command;
use crate::cli::_helpers::output::{print, say};
use crate::cli::_helpers::worker::Worker;
use crate::depth::constants::{
    ANALYSIS_BOUND, ANALYSIS_LADDER, DEPTH_LADDER, PROBE_BOUND, PROBE_STACK_BYTES, PROBED_PARSERS,
};
use crate::depth::main::compare_allocations::compare_allocations;
use crate::depth::main::compare_allowlist::compare_allowlist;
use crate::depth::main::probe_construct::probe_construct;
use crate::depth::main::probed_analyses::probed_analyses;
use crate::depth::main::probed_constructs::probed_constructs;
use crate::depth::models::{AllocationBudget, Allowlist, Construct, ConstructResult, DepthReport};
use crate::formats::models::LocalParser;

fn read_toml<T: DeserializeOwned>(path: &Path) -> Result<T, ExitCode> {
    std::fs::read_to_string(path)
        .map_err(|error| error.to_string())
        .and_then(|text| toml::from_str(&text).map_err(|error| error.to_string()))
        .map_err(|problem| {
            say(&format!("FAILED, {}: {problem}", path.display()));
            ExitCode::FAILURE
        })
}

/// Every construct of every probed parser on `jobs` threads, analysed ones in the counting analysis worker.
fn probe_all(binaries: (&Path, &Path), jobs: usize) -> Vec<ConstructResult> {
    let mut tasks: Vec<(LocalParser, Construct, bool)> = Vec::new();
    for parser in PROBED_PARSERS {
        for construct in probed_constructs(parser) {
            tasks.push((parser, construct, false));
        }
        for construct in probed_analyses(parser) {
            tasks.push((parser, construct, true));
        }
    }
    let next: AtomicUsize = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<ConstructResult>>> = Mutex::new(vec![None; tasks.len()]);
    std::thread::scope(|scope| {
        for _ in 0..jobs.max(1) {
            scope.spawn(|| {
                loop {
                    let index: usize = next.fetch_add(1, Ordering::SeqCst);
                    let Some(&(parser, construct, analyse)) = tasks.get(index) else {
                        break;
                    };
                    let mut worker: Worker = Worker::new(
                        worker_command(
                            if analyse { binaries.1 } else { binaries.0 }.to_path_buf(),
                            parser,
                            (Some(PROBE_STACK_BYTES), analyse),
                        ),
                        if analyse { ANALYSIS_BOUND } else { PROBE_BOUND },
                    );
                    let mut peak: Option<u64> = None;
                    let mut result: ConstructResult = probe_construct(
                        (
                            parser,
                            if analyse {
                                &ANALYSIS_LADDER
                            } else {
                                &DEPTH_LADDER
                            },
                        ),
                        &construct,
                        &mut |sql| {
                            let verdict = worker.verdict(sql);
                            peak = peak.max(worker.allocated());
                            verdict
                        },
                    );
                    result.allocated = peak;
                    if let Ok(mut all) = results.lock()
                        && let Some(slot) = all.get_mut(index)
                    {
                        *slot = Some(result);
                    }
                }
            });
        }
    });
    results
        .into_inner()
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .collect()
}

fn result_line(result: &ConstructResult) -> String {
    let outcome: String = match result.failed_at {
        Some((depth, failure)) => format!("{failure:?} at depth {depth}").to_lowercase(),
        None => "clean at every depth".to_owned(),
    };
    let peak: String = result
        .allocated
        .map_or_else(String::new, |bytes| format!(", at most {bytes} bytes"));
    format!("{}: {outcome}{peak}", key(result))
}

/// `parser construct`, as the report and the allocation record name a result.
fn key(result: &ConstructResult) -> String {
    format!(
        "{} {}",
        format!("{:?}", result.parser).to_lowercase(),
        result.construct
    )
}

/// The peaks just measured, recorded in place of the old ones under the file's own comment.
fn record(
    path: &Path,
    budget: &AllocationBudget,
    peaks: &BTreeMap<String, u64>,
) -> Result<(), ExitCode> {
    let fail = |error: std::io::Error| {
        say(&format!("FAILED, {}: {error}", path.display()));
        ExitCode::FAILURE
    };
    let header: String = std::fs::read_to_string(path)
        .map_err(fail)?
        .lines()
        .take_while(|line| line.starts_with('#') || line.is_empty())
        .map(|line| format!("{line}\n"))
        .collect();
    let lines: String = peaks
        .iter()
        .map(|(name, bytes)| format!("\"{name}\" = {bytes}\n"))
        .collect();
    let body: String = format!(
        "profile = \"{}\"\nmargin_bytes = {}\n\n[peaks]\n{lines}",
        budget.profile, budget.margin_bytes
    );
    std::fs::write(path, format!("{header}{body}")).map_err(fail)?;
    say(&format!("recorded the peaks in {}", path.display()));
    Ok(())
}

/// The probe against the allowlist and, in their profile, the recorded peaks; `update` records the peaks instead.
pub(crate) fn depth_probe(
    profile: &str,
    (allowlist, allocations): (&Path, &Path),
    jobs: usize,
    (json, update): (bool, bool),
) -> Result<ExitCode, ExitCode> {
    let known: Allowlist = read_toml(allowlist)?;
    let budget: AllocationBudget = read_toml(allocations)?;
    let binary: PathBuf = std::env::current_exe().map_err(|problem| {
        say(&format!(
            "FAILED, cannot find this binary for the parse worker: {problem}"
        ));
        ExitCode::FAILURE
    })?;
    let counting: PathBuf =
        binary.with_file_name(format!("analysis-worker{}", std::env::consts::EXE_SUFFIX));
    if !counting.is_file() {
        say(&format!(
            "FAILED, no analysis worker at {}; build the analysis-worker binary with this one",
            counting.display()
        ));
        return Err(ExitCode::FAILURE);
    }
    let started: Instant = Instant::now();
    let results: Vec<ConstructResult> = probe_all((&binary, &counting), jobs);
    let mut report: DepthReport = compare_allowlist(&results, &known, profile);
    let expected: usize = PROBED_PARSERS
        .iter()
        .map(|&parser| probed_constructs(parser).len() + probed_analyses(parser).len())
        .sum();
    if results.len() != expected {
        report.problems.push(format!(
            "{} of {expected} constructs gave no result; a probe thread failed",
            expected - results.len().min(expected)
        ));
    }
    let peaks: BTreeMap<String, u64> = results
        .iter()
        .filter_map(|result| Some((key(result), result.allocated?)))
        .collect();
    match (update, budget.profile == profile) {
        (true, true) => record(allocations, &budget, &peaks)?,
        (true, false) => {
            say(&format!(
                "FAILED, the peaks are recorded in profile {}, not {profile}; record them in that profile",
                budget.profile
            ));
            return Err(ExitCode::FAILURE);
        }
        (false, true) => report.allocations = compare_allocations(&budget, &peaks),
        (false, false) => say(&format!(
            "allocations not checked: they are recorded in profile {}",
            budget.profile
        )),
    }
    let failing: usize = results
        .iter()
        .filter(|result| result.failed_at.is_some())
        .count();
    let mut text: Vec<String> = results.iter().map(result_line).collect();
    text.extend(
        report
            .unlisted
            .iter()
            .map(|line| format!("UNLISTED {line}")),
    );
    text.extend(report.stale.iter().map(|line| format!("STALE {line}")));
    text.extend(report.problems.iter().map(|line| format!("PROBLEM {line}")));
    text.extend(
        report
            .allocations
            .iter()
            .map(|line| format!("ALLOCATION {line}")),
    );
    print(
        json,
        &json!({ "profile": profile, "results": results, "report": report }),
        &text,
    );
    say(&format!(
        "probed {} constructs in profile {profile} in {:.1} s: {failing} fail, {} unlisted, {} stale, {} problems, {} allocations",
        results.len(),
        started.elapsed().as_secs_f64(),
        report.unlisted.len(),
        report.stale.len(),
        report.problems.len(),
        report.allocations.len()
    ));
    match report == DepthReport::default() {
        true => Ok(ExitCode::SUCCESS),
        false => Err(ExitCode::FAILURE),
    }
}

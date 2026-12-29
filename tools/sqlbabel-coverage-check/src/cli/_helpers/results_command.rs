//! `syntax-coverage results`: the result-matching measure, checked against its baseline.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::cli::_helpers::output::{print, say};
use crate::cli::models::Common;
use crate::formats::constants::SNOWFLAKE_DIALECT;
use crate::formats::main::current_dialect::current_dialect;
use crate::formats::main::load_coverage::load_coverage;
use crate::results::constants::{
    BASELINE_FILE, DATABRICKS_TARGET, PROBLEMS_PRINTED, UNFITTED_CASES_FILE, UNFITTED_HEADER,
    WORK_PRINTED,
};
use crate::results::main::diff_results::diff_results;
use crate::results::main::effect_receipt_problems::effect_receipt_problems;
use crate::results::main::link_signoff_problems::link_signoff_problems;
use crate::results::main::load_results_files::load_results_files;
use crate::results::main::load_tolerance::load_tolerance;
use crate::results::main::measure_results::measure_results;
use crate::results::main::microsecond_receipt_problems::microsecond_receipt_problems;
use crate::results::main::results_baseline::results_baseline;
use crate::results::main::unfitted_cases::unfitted_cases;
use crate::results::models::{
    Classification, FormTally, ResultState, ResultsBaseline, ResultsDiff, ResultsFiles,
    ResultsReport, StatementsFile,
};
use crate::translation::constants::TRANSLATION_DIR;

/// Percentages print with one decimal place.
const PER_MILLE: usize = 1000;
/// Tenths of a percent in one percent.
const TENTHS: usize = 10;

/// Prints each problem, up to a bound, and fails.
fn fail(problems: &[String]) -> ExitCode {
    for problem in problems.iter().take(PROBLEMS_PRINTED) {
        say(problem);
    }
    if problems.len() > PROBLEMS_PRINTED {
        say(&format!("… {} more", problems.len() - PROBLEMS_PRINTED));
    }
    say(&format!("FAILED, {} problems", problems.len()));
    ExitCode::FAILURE
}

/// `part` of `whole` as a percentage with one decimal, rounded half up.
fn percent(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "no base".to_owned();
    }
    let tenths = (part * PER_MILLE + whole / 2) / whole;
    format!("{}.{}%", tenths / TENTHS, tenths % TENTHS)
}

/// The clause naming forms matching once signed-off declared refusals are set aside, empty when none do; `converting` says some of them convert refuses.
fn declared_clause(count: usize, converting: bool) -> String {
    let refusing = match converting {
        true => " or convert refuses",
        false => "",
    };
    match count {
        0 => String::new(),
        count => format!(
            ", {count} more matching apart from signed-off declared refusals, where DuckDB raises{refusing}"
        ),
    }
}

/// The count matching only within an estimate's documented bound, said only where there is one.
fn estimate_clause(count: usize) -> String {
    match count {
        0 => String::new(),
        count => format!(
            ", {count} more where the source's estimate differs from the exact value within its documented bound"
        ),
    }
}

fn opt_in_clause(count: usize) -> String {
    match count {
        0 => String::new(),
        count => format!(", {count} more with other known differences allowed"),
    }
}

fn tally_line(name: &str, tally: &FormTally, converting: bool) -> String {
    let line = format!(
        "{name}: {} of {} translatable forms match ({}), {} more whose floats' last digits may differ; \
         {} syntax only, {} refused, {} with unmet obligations, {} with none declared, {} differ, {} \
         unmeasured; {} of {} catalogued forms not translatable",
        tally.matching,
        tally.translatable,
        percent(tally.matching, tally.translatable),
        tally.matching_within_ulps,
        tally.syntax_only,
        tally.refused,
        tally.unmet_obligations,
        tally.no_obligations,
        tally.differs,
        tally.unmeasured,
        tally.not_translatable,
        tally.catalogued,
    );
    line + &opt_in_clause(tally.matching_with_opt_in)
        + &estimate_clause(tally.matching_within_estimate)
        + &declared_clause(tally.matching_with_declared_refusals, converting)
}

/// Pending effects and signed divergences are not conversion refusals.
fn assessed_forms(report: &ResultsReport, files: &ResultsFiles) -> FormTally {
    let mut assessed = report.forms.clone();
    let Some(limits) = &files.review.limits else {
        return assessed;
    };
    for form in &report.form_results {
        if form.state == ResultState::Unmeasured
            && form.statements == 0
            && matches!(
                form.classification,
                Some(Classification::DocumentedLimit { .. })
            )
            && form
                .unmet_obligations
                .iter()
                .all(|id| limits.contains_key(id))
        {
            assessed.unmeasured -= 1;
            assessed.refused += 1;
        }
    }
    assessed
}

fn report_lines(report: &ResultsReport) -> Vec<String> {
    let statements = &report.statements;
    let converting = !report.declared_convert_refusals.is_empty();
    let mut lines: Vec<String> = vec![
        format!(
            "Forms over an inline fixture: matching rows are compared with source recordings. \
             Recorded statement counts do not split out declared tables.\n\
             forms: {} of {} translatable catalogue forms translate with results matching \
             the recordings ({}), and {} more whose floats' last digits may differ; {} \
             syntax only, {} refused, {} differ, {} unmeasured",
            report.forms.matching,
            report.forms.translatable,
            percent(report.forms.matching, report.forms.translatable),
            report.forms.matching_within_ulps,
            report.forms.syntax_only,
            report.forms.refused,
            report.forms.differs,
            report.forms.unmeasured,
        ) + &opt_in_clause(report.forms.matching_with_opt_in)
            + &estimate_clause(report.forms.matching_within_estimate)
            + &declared_clause(report.forms.matching_with_declared_refusals, converting),
        format!(
            "statements (our recorded statements, not a sample of real-world SQL): {} of \
             {} return rows matching the recordings ({}), {} more whose floats' last digits may differ; \
             {} more raise the same kind of error, or are refused by both sides ({}); {} link to no form; \
             {} are refused at a setup statement, which leaves their own statements unproven",
            statements.matching_rows,
            statements.recorded,
            percent(statements.matching_rows, statements.recorded),
            statements.matching_within_ulps,
            statements.matching_errors,
            percent(statements.matching_errors, statements.recorded),
            statements.unlinked,
            statements.refused_in_setup,
        ) + &opt_in_clause(statements.matching_with_opt_in)
            + &estimate_clause(statements.matching_within_estimate),
        format!(
            "statements by outcome: {}",
            statements
                .by_outcome
                .iter()
                .map(|(outcome, count)| format!("{outcome:?} {count}"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        format!(
            "obligations: {} declared, {} met ({} only by a rejection both engines share), {} unmet, {} held, \
             {} unmeasured; a form matches only when every required obligation is met; {} recorded \
             translation cases cite none",
            report.obligations.declared,
            report.obligations.met,
            report.obligations.proved_by_rejection,
            report.obligations.unmet,
            report.obligations.held,
            report.obligations.unmeasured,
            report.uncited_cases.len(),
        ),
        tally_line("total", &report.forms, converting),
    ];
    if let Some(assessed) = &report.assessed_forms {
        lines.push(format!(
            "assessed forms including named refusals: {} refused, {} unmeasured (strict counts unchanged)",
            assessed.refused, assessed.unmeasured
        ));
    }
    for form in &report.form_results {
        match &form.classification {
            Some(Classification::DocumentedLimit { evidence }) => {
                for (reference, reason) in evidence {
                    lines.push(format!(
                        "documented limit: {}: {reference}: {reason}",
                        form.id
                    ));
                }
            }
            Some(Classification::Unclassified) => lines.push(format!("unclassified: {}", form.id)),
            None => {}
        }
    }
    if !report.uncredited_cases.is_empty() {
        lines[0].push_str(&format!(
            "; {} recorded cases uncredited, counting neither for nor against a form",
            report.uncredited_cases.len()
        ));
        lines[3].push_str(&format!(
            "; {} uncredited, each with a credited stand-in",
            report.obligations.uncredited
        ));
        lines.extend(
            report
                .uncredited_cases
                .iter()
                .map(|(case, reason)| format!("uncredited: {case} ({})", reason.name())),
        );
    }
    if converting {
        lines.push(format!(
            "declared refusals: {} statements raise their signed group's divergence in DuckDB, {} \
             are refused by convert as their signed group declares; strict matching counts neither",
            report.declared_refusals.len(),
            report.declared_convert_refusals.len()
        ));
    }
    if !report.credited_rejections.is_empty() {
        lines.push(format!(
            "credited rejections: {} statements count as matching rejections because signed \
             declared convert-refusal groups list every valid case of their file refused on their \
             construct: {}",
            report.credited_rejections.len(),
            report
                .credited_rejections
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !report.no_overload_citations.is_empty() {
        lines.push(format!(
            "no-overload citations: {} citations reach their forms through {} groups of one \
             recorded no-matching-function error each: {}",
            report
                .no_overload_citations
                .values()
                .map(Vec::len)
                .sum::<usize>(),
            report.no_overload_citations.len(),
            report
                .no_overload_citations
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    lines.extend(
        report
            .families
            .iter()
            .map(|(name, tally)| tally_line(name, tally, converting)),
    );
    lines.push(format!("signed off: {}", report.signed_off.join(", ")));
    lines.push(format!("not signed off: {}", report.unsigned.join(", ")));
    lines.push(format!(
        "ambiguous calls: {} calls in {} statements fit two forms of their name and credit neither{}",
        report.ambiguous_calls.values().map(BTreeSet::len).sum::<usize>(),
        report.ambiguous_calls.len(),
        match report.ambiguous_calls.is_empty() {
            true => String::new(),
            false => format!(
                ": {}",
                report
                    .ambiguous_calls
                    .values()
                    .flatten()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    ));
    let unfitted: BTreeMap<&String, usize> =
        report
            .unfitted_calls
            .values()
            .flatten()
            .fold(BTreeMap::new(), |mut counts, call| {
                *counts.entry(call).or_default() += 1;
                counts
            });
    lines.push(format!(
        "calls fitting no form: {} calls in {} statements fit no form their name links and credit none{}",
        unfitted.values().sum::<usize>(),
        report.unfitted_calls.len(),
        match unfitted.is_empty() {
            true => String::new(),
            false => format!(
                ": {}",
                unfitted
                    .iter()
                    .map(|(call, count)| format!("{call} ×{count}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    ));
    lines.push(format!(
        "capture queue: {} function, expression and query forms need a recorded statement with \
         values, {} statements need a recorded result",
        report.capture_forms.len(),
        report.capture_statements.len()
    ));
    lines.push(format!(
        "effect receipt gap: {} DDL, DML, session and utility forms need a recorded receipt of a \
         statement's effect",
        report.effect_receipt_forms.len()
    ));

    lines.extend(report.worklist.iter().take(WORK_PRINTED).map(|item| {
        format!(
            "  {} {}: {} forms, {} statements, such as {}",
            item.kind,
            item.subject,
            item.forms,
            item.statements,
            item.examples.join(", ")
        )
    }));
    lines
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

/// The diff's lines: every regression, every declared refusal, every inert corrected form, then the first changes.
fn diff_lines(label: &str, diff: &ResultsDiff) -> Vec<String> {
    let mut lines: Vec<String> = diff
        .regressions
        .iter()
        .map(|line| format!("{label}: REGRESSION {line}"))
        .collect();
    lines.extend(
        diff.declared
            .iter()
            .map(|line| format!("{label}: DECLARED {line}")),
    );
    lines.extend(
        diff.inert
            .iter()
            .map(|line| format!("{label}: INERT {line}")),
    );
    lines.extend(
        diff.changes
            .iter()
            .take(PROBLEMS_PRINTED)
            .map(|line| format!("{label}: {line}")),
    );
    if diff.changes.len() > PROBLEMS_PRINTED {
        lines.push(format!(
            "{label}: … {} more changes",
            diff.changes.len() - PROBLEMS_PRINTED
        ));
    }
    lines
}

/// The problems of `head` against the target's baseline: its regressions.
fn against_target(
    path: &Path,
    head: &ResultsBaseline,
    moved: &BTreeMap<String, String>,
) -> Result<Vec<String>, String> {
    let target: ResultsBaseline = read_json(path)?;
    let diff = diff_results(&target, head, moved);
    for line in diff_lines("against the target", &diff) {
        say(&line);
    }
    say(&format!(
        "against the target: {} regressions, {} declared refusals, {} other changes",
        diff.regressions.len(),
        diff.declared.len(),
        diff.changes.len()
    ));
    Ok(match diff.regressions.is_empty() {
        true => Vec::new(),
        false => vec![format!(
            "{} regressions against the target's baseline",
            diff.regressions.len()
        )],
    })
}

/// The translation files beside `root`: `translation` for Snowflake, `translation-<dialect>` for another dialect.
fn translation_directory(root: &Path) -> PathBuf {
    let dialect = current_dialect();
    let name = match dialect.name == SNOWFLAKE_DIALECT {
        true => TRANSLATION_DIR.to_owned(),
        false => format!("{TRANSLATION_DIR}-{}", dialect.name),
    };
    root.parent().unwrap_or(Path::new(".")).join(name)
}

/// The measure of `statements`, judged under `policy`, over the cases under `cases`, or without them the files alone.
pub(crate) fn results(
    (statements, policy, cases): (Option<&Path>, Option<&Path>, &Path),
    ((write_baseline, write_unfitted), [report_path, route_links, against]): (
        (bool, bool),
        [Option<&Path>; 3],
    ),
    common: &Common,
) -> Result<ExitCode, ExitCode> {
    say(&format!(
        "loading {}, its evidence {}, the cases {}{}",
        common.root.display(),
        common.evidence.as_deref().unwrap_or(&common.root).display(),
        cases.display(),
        statements.map_or(String::new(), |path| format!(" and {}", path.display()))
    ));
    let coverage = load_coverage(&common.root, common.evidence.as_deref())
        .map_err(|problems| fail(&problems))?;
    let mut directory = translation_directory(&common.root);
    let tolerance = policy
        .map(load_tolerance)
        .transpose()
        .map_err(|problems| fail(&problems))?;
    let mut suite = cases.parent().unwrap_or(cases).to_path_buf();
    if let Some(target) = tolerance
        .as_ref()
        .and_then(|policy| policy.target_directory)
    {
        directory.push(target);
        suite.push(target);
    }
    let mut files =
        load_results_files((&directory, cases), &coverage).map_err(|problems| fail(&problems))?;
    let signoffs: Vec<String> = link_signoff_problems(&coverage, &files);
    let Some(statements) = statements else {
        if !signoffs.is_empty() {
            return Err(fail(&signoffs));
        }
        say(&format!(
            "done: the translation files and the {} obligations' cited cases check out",
            files.obligations.len()
        ));
        return Ok(ExitCode::SUCCESS);
    };
    let Some(policy) = tolerance else {
        return Err(fail(&["a measure of statements needs --policy".to_owned()]));
    };
    files.tolerance = policy.constructs;
    files.estimates = policy.estimates;
    files.policy_sha256 = policy.digest;
    let recorded: StatementsFile = read_json(statements).map_err(|problem| fail(&[problem]))?;
    let mut unbound = microsecond_receipt_problems(&recorded.statements, &suite);
    unbound.extend(effect_receipt_problems(&recorded.statements, &suite));
    if !unbound.is_empty() {
        return Err(fail(&unbound));
    }
    if write_unfitted {
        files.unfitted = unfitted_cases(&coverage, &files, &recorded);
        let path = directory.join(UNFITTED_CASES_FILE);
        std::fs::write(&path, unfitted_text(&files.unfitted))
            .map_err(|error| fail(&[format!("{}: {error}", path.display())]))?;
        say(&format!("wrote {}", path.display()));
    }
    let mut report =
        measure_results(&coverage, &files, &recorded).map_err(|problems| fail(&problems))?;
    if policy.target_directory == Some(DATABRICKS_TARGET) {
        report.assessed_forms = Some(assessed_forms(&report, &files));
    }
    if let Some(path) = route_links {
        let data = serde_json::json!({
            "version": 1,
            "policy_sha256": files.policy_sha256,
            "form_links_sha256": files.links_sha256,
            "forms": report.case_forms,
            "statements": recorded.statements,
            "credited_rejections": report.credited_rejections,
            "declared_convert_refusals": report.declared_convert_refusals,
            "obligations": files.obligations,
            "states": report.obligation_states,
            "catalogue": report.form_results,
        });
        std::fs::write(path, data.to_string())
            .map_err(|error| fail(&[format!("{}: {error}", path.display())]))?;
    }
    if let Some(path) = report_path {
        let text = serde_json::to_string_pretty(&report).unwrap_or_default() + "\n";
        std::fs::write(path, text)
            .map_err(|error| fail(&[format!("{}: {error}", path.display())]))?;
    }
    print(common.json, &report, &report_lines(&report));
    let head: ResultsBaseline = results_baseline(&report);
    let mut problems: Vec<String> = match against {
        Some(path) => {
            against_target(path, &head, &files.moved).map_err(|problem| fail(&[problem]))?
        }
        None => Vec::new(),
    };
    problems.extend(signoffs);
    for form in &report.form_results {
        if matches!(form.classification, Some(Classification::Unclassified)) {
            problems.push(format!("{}: unclassified translation limit", form.id));
        }
    }
    let baseline_path = directory.join(BASELINE_FILE);
    if write_baseline {
        let text = serde_json::to_string_pretty(&head).unwrap_or_default() + "\n";
        std::fs::write(&baseline_path, text)
            .map_err(|error| fail(&[format!("{}: {error}", baseline_path.display())]))?;
        say(&format!("wrote {}", baseline_path.display()));
    } else {
        let base: ResultsBaseline =
            read_json(&baseline_path).map_err(|problem| fail(&[problem]))?;
        let diff = diff_results(&base, &head, &files.moved);
        for line in diff_lines("against the committed baseline", &diff) {
            say(&line);
        }
        let entries = diff.regressions.len() + diff.declared.len() + diff.changes.len();
        if entries > 0 {
            problems.push(format!(
                "the measure differs from {} in {entries} entries; re-record it with --write-baseline",
                baseline_path.display(),
            ));
        }
    }
    match problems.is_empty() {
        true => {
            say("done: the baseline holds the measure, and nothing regressed");
            Ok(ExitCode::SUCCESS)
        }
        false => Err(fail(&problems)),
    }
}

/// `unfitted-cases.toml` listing `unfitted`, each `<form> <case>`, under its header.
fn unfitted_text(unfitted: &BTreeSet<String>) -> String {
    let quoted = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
    let mut text = UNFITTED_HEADER.to_owned();
    for (form, case) in unfitted.iter().filter_map(|key| key.split_once(' ')) {
        text.push_str(&format!(
            "\n[[case]]\nform = {}\ncase = {}\n",
            quoted(form),
            quoted(case)
        ));
    }
    text
}

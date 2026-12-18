//! The per-family obligation files, read fail-closed, and each obligation's state.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::results::_helpers::files::signed_raising;
use crate::results::_helpers::links::{FunctionIndex, link_statement, misfits};
use crate::results::_helpers::no_overload::{
    no_overload_problems, reaching_group, statements_by_case,
};
use crate::results::_helpers::uncredited::uncredited_cases;
use crate::results::constants::{
    BOUNDARY_SUBKINDS, CAST_PREFIX, OBLIGATION_CASES_PREFIX, OBLIGATION_FILE_EXTENSION,
    OBLIGATIONS_DIR, RELATIVE_PATH_PARTS, RETIRED_OBLIGATIONS_FILE, TRANSLATION_CASES,
    UNFITTED_CASES_FILE, UNREACHED_CITATIONS_FILE,
};
use crate::results::models::{
    CaseFileHeader, CitedForms, Expects, FormLink, LinksFile, ObligationKind, ObligationState,
    ObligationsFile, RecordedCall, RecordedStatement, ResultsFiles, RetiredFile, StatementOutcome,
    TranslationObligation, UncreditedReason,
};
use crate::results::types::ObligationStates;

/// Every obligation under `directory/obligations`, its cited cases under `cases`, and retired ids.
pub(crate) fn load_obligations(
    (directory, cases): (&Path, &Path),
    catalogued: &BTreeMap<&str, &str>,
) -> Result<(Vec<TranslationObligation>, BTreeSet<String>), Vec<String>> {
    let folder = directory.join(OBLIGATIONS_DIR);
    let entries = std::fs::read_dir(&folder)
        .map_err(|error| vec![format!("{}: {error}", folder.display())])?;
    let mut paths: Vec<std::path::PathBuf> = Vec::new();
    for entry in entries {
        paths.push(
            entry
                .map_err(|error| vec![format!("{}: {error}", folder.display())])?
                .path(),
        );
    }
    paths.sort();
    let families: BTreeSet<&str> = catalogued.values().copied().collect();
    let mut problems: Vec<String> = Vec::new();
    let mut obligations: Vec<TranslationObligation> = Vec::new();
    for path in paths {
        let label = path.display().to_string();
        let family = match (path.extension(), path.file_stem()) {
            (Some(extension), Some(stem)) if extension == OBLIGATION_FILE_EXTENSION => {
                stem.to_string_lossy()
            }
            _ => {
                problems.push(format!("{label}: not a <family>.toml obligation file"));
                continue;
            }
        };
        if !families.contains(family.as_ref()) {
            problems.push(format!("{label}: {family} is not a catalogue family"));
            continue;
        }
        let parsed = std::fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|text| {
                toml::from_str::<ObligationsFile>(&text).map_err(|error| error.to_string())
            });
        match parsed {
            Ok(file) => {
                for obligation in file.obligations {
                    problems.extend(
                        obligation_problems(&obligation, (&family, catalogued))
                            .into_iter()
                            .map(|problem| format!("obligation {}: {problem}", obligation.id)),
                    );
                    obligations.push(obligation);
                }
            }
            Err(error) => problems.push(format!("{label}: {error}")),
        }
    }
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    for obligation in &obligations {
        if !ids.insert(&obligation.id) {
            problems.push(format!("obligation {}: declared twice", obligation.id));
        }
    }
    let (retired, retired_problems) = load_retired(directory, &ids);
    problems.extend(retired_problems);
    match cases.is_dir() {
        true => problems.extend(construct_problems(cases, &obligations)),
        false => problems.push(format!(
            "{}: the recorded translation cases are not there; pass their root with --cases",
            cases.display()
        )),
    }
    match problems.is_empty() {
        true => Ok((obligations, retired)),
        false => Err(problems),
    }
}

/// Every cited case outside, or missing under, `cases`, the `cases/` prefix stripped, or of another form.
fn construct_problems(cases: &Path, obligations: &[TranslationObligation]) -> Vec<String> {
    let mut constructs: BTreeMap<&str, Result<String, String>> = BTreeMap::new();
    let mut problems: Vec<String> = Vec::new();
    for obligation in obligations {
        for case in &obligation.cases {
            let file = case.split_once('#').map_or(case.as_str(), |(file, _)| file);
            let path = file.strip_prefix(OBLIGATION_CASES_PREFIX).unwrap_or(file);
            if path
                .split('/')
                .any(|part| part.is_empty() || RELATIVE_PATH_PARTS.contains(&part))
            {
                problems.push(format!(
                    "obligation {}: cites {case}, whose path has an empty, . or .. part",
                    obligation.id
                ));
                continue;
            }
            let construct = constructs
                .entry(file)
                .or_insert_with(|| case_construct(&cases.join(path)));
            match construct {
                Ok(construct) if *construct == obligation.form => {}
                Ok(construct) => problems.push(format!(
                    "obligation {}: cites {case}, a case of {construct}",
                    obligation.id
                )),
                Err(problem) => problems.push(format!("obligation {}: {problem}", obligation.id)),
            }
        }
    }
    problems
}

/// The `construct` a case file names, or why it cannot be read.
fn case_construct(path: &Path) -> Result<String, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    toml::from_str::<CaseFileHeader>(&text)
        .map(|header| header.construct)
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// The form each case file under `cases/translation` names, by its path relative to `cases`; empty without the directory, or every problem reading a file.
pub(crate) fn case_forms(cases: &Path) -> Result<BTreeMap<String, String>, Vec<String>> {
    let mut forms: BTreeMap<String, String> = BTreeMap::new();
    let mut problems: Vec<String> = Vec::new();
    let mut pending: Vec<std::path::PathBuf> = vec![cases.join(TRANSLATION_CASES)];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                pending.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension == OBLIGATION_FILE_EXTENSION)
            {
                match (case_construct(&path), path.strip_prefix(cases)) {
                    (Ok(form), Ok(relative)) => {
                        forms.insert(relative.to_string_lossy().into_owned(), form);
                    }
                    (Err(problem), _) => problems.push(problem),
                    (_, Err(error)) => problems.push(format!("{}: {error}", path.display())),
                }
            }
        }
    }
    match problems.is_empty() {
        true => Ok(forms),
        false => Err(problems),
    }
}

/// The retired ids, and every problem with them: reuse, a blank reason, an unresolved replacement.
fn load_retired(directory: &Path, live: &BTreeSet<&str>) -> (BTreeSet<String>, Vec<String>) {
    let path = directory.join(RETIRED_OBLIGATIONS_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (BTreeSet::new(), Vec::new());
        }
        Err(error) => {
            return (
                BTreeSet::new(),
                vec![format!("{}: {error}", path.display())],
            );
        }
    };
    let file: RetiredFile = match toml::from_str(&text) {
        Ok(file) => file,
        Err(error) => {
            return (
                BTreeSet::new(),
                vec![format!("{}: {error}", path.display())],
            );
        }
    };
    let mut problems: Vec<String> = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for retired in &file.retired {
        let id = retired.id.as_str();
        if !seen.insert(id) {
            problems.push(format!("retired obligation {id}: retired twice"));
        }
        if live.contains(id) {
            problems.push(format!(
                "retired obligation {id}: the id is reused in obligations/"
            ));
        }
        if retired.reason.trim().is_empty() || retired.form.trim().is_empty() {
            problems.push(format!(
                "retired obligation {id}: needs its form and a reason"
            ));
        }
        for replacement in &retired.replaced_by {
            if !live.contains(replacement.as_str()) {
                problems.push(format!(
                    "retired obligation {id}: replaced_by {replacement} is not a live obligation"
                ));
            }
        }
    }
    let ids: BTreeSet<String> = file.retired.into_iter().map(|retired| retired.id).collect();
    (ids, problems)
}

/// Whether `text` holds something other than whitespace.
fn written(text: Option<&String>) -> bool {
    text.is_some_and(|text| !text.trim().is_empty())
}

/// Every problem with one obligation in the file of `family`.
fn obligation_problems(
    obligation: &TranslationObligation,
    (family, catalogued): (&str, &BTreeMap<&str, &str>),
) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    match catalogued.get(obligation.form.as_str()) {
        None => problems.push(format!(
            "{} is not a catalogued form still in its source; retarget or remove the obligation",
            obligation.form
        )),
        Some(owner) if *owner != family => problems.push(format!(
            "{} belongs to {owner}, not {family}",
            obligation.form
        )),
        Some(_) => {}
    }
    let number = obligation
        .id
        .strip_prefix(obligation.form.as_str())
        .and_then(|rest| rest.strip_prefix(".t"));
    if !number
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
    {
        problems.push(format!("the id is not {}.t<digits>", obligation.form));
    }
    let boundary = obligation.kind == ObligationKind::Boundary;
    match (&obligation.subkind, boundary) {
        (Some(subkind), true) if BOUNDARY_SUBKINDS.contains(&subkind.as_str()) => {}
        (Some(subkind), true) => problems.push(format!("subkind {subkind} is not a boundary kind")),
        (None, true) => problems.push("a boundary obligation needs a subkind".to_owned()),
        (Some(_), false) => problems.push("only a boundary obligation has a subkind".to_owned()),
        (None, false) => {}
    }
    if obligation.kind == ObligationKind::ErrorParity && obligation.expected() != Expects::Rejection
    {
        problems.push("an error_parity obligation expects a rejection".to_owned());
    }
    let prefix = format!("{OBLIGATION_CASES_PREFIX}{TRANSLATION_CASES}{family}/");
    let mut cited: BTreeSet<&str> = BTreeSet::new();
    for case in &obligation.cases {
        if !case.starts_with(&prefix) || !case.contains(".toml#") {
            problems.push(format!("case {case} is not {prefix}<file>.toml#<id>"));
        }
        if !cited.insert(case) {
            problems.push(format!("cites {case} twice"));
        }
    }
    let empty = obligation.cases.is_empty();
    let (held, reason) = (obligation.held.as_ref(), obligation.reason.as_ref());
    let shape = match (obligation.required, empty) {
        (true, false) if held.is_none() && reason.is_none() => None,
        (true, false) => Some("a required obligation with cases has neither held nor reason"),
        (true, true) if reason.is_some() => {
            Some("a required obligation has no reason; held says why it has no case")
        }
        (true, true) if !written(held) => {
            Some("a required obligation with no cases needs a non-empty held reason")
        }
        (true, true) => None,
        (false, _) if held.is_some() => Some("held is for required obligations"),
        (false, false) => Some("an obligation that is not required cites no cases"),
        (false, true) if !written(reason) => {
            Some("an obligation that is not required needs a non-empty reason")
        }
        (false, true) => None,
    };
    problems.extend(shape.map(str::to_owned));
    problems
}

/// Each obligation's state, judged on its credited cases, uncredited when it has none; a cited case no statement records is a problem. A type obligation citing a case that matches only an error (the source and DuckDB raised the same kind of error, taken as raising on the case's values) is met only when a cited case that counts for it also returns rows, unless its form is in `raising`, documented to raise and signed off; cases the source refused to compile meet it without rows when none of its cases matches only an error. A case matching only within ULPs that `charged` charges to other forms counts neither for nor against the obligation, which is met only by the cases that count. An obligation whose every credited case is in `refused`, a statement of a signed-off declared convert-refusal or declared divergence group, is a declared refusal, never met; one citing other cases too judges each, so a refused case leaves it unmet. Beside the states, each declared refusal's credited cases.
pub(crate) fn obligation_states(
    files: &ResultsFiles,
    statements: &[RecordedStatement],
    (charged, refused): (&BTreeMap<&str, BTreeSet<String>>, &BTreeSet<&str>),
) -> Result<ObligationStates, Vec<String>> {
    let (obligations, links, unreached) = (&files.obligations, &files.links, &files.unreached);
    let raising = &signed_raising(files);
    let outcomes: BTreeMap<&str, _> = statements
        .iter()
        .map(|statement| (statement.reference.as_str(), statement.outcome))
        .collect();
    let mut problems: Vec<String> = Vec::new();
    let mut states: BTreeMap<String, ObligationState> = BTreeMap::new();
    let mut declared_cases: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let uncredited = uncredited_cases(links);
    for obligation in obligations {
        let references: Vec<&str> = obligation
            .cases
            .iter()
            .map(|case| case.strip_prefix(OBLIGATION_CASES_PREFIX).unwrap_or(case))
            .collect();
        let credited: Vec<&str> = references
            .iter()
            .copied()
            .filter(|reference| !uncredited.contains_key(reference))
            .collect();
        let neutral = |reference: &str| {
            charged
                .get(reference)
                .is_some_and(|forms| !forms.contains(&obligation.form))
        };
        let declared =
            !credited.is_empty() && credited.iter().all(|reference| refused.contains(reference));
        let mut met = declared || credited.iter().any(|reference| !neutral(reference));
        for (case, reference) in obligation.cases.iter().zip(&references) {
            if !credited.contains(reference) || declared {
                continue;
            }
            match outcomes.get(reference) {
                Some(outcome) => {
                    met &= (outcome.matches()
                        || *outcome == StatementOutcome::MatchingWithOptIn
                        || *outcome == StatementOutcome::MatchingWithinEstimate)
                        && shows(obligation.expected(), *outcome);
                }
                None => problems.push(format!(
                    "obligation {}: no recorded statement is the case {case}",
                    obligation.id
                )),
            }
        }
        met &= !obligation
            .cases
            .iter()
            .any(|case| unreached.contains(&format!("{} {case}", obligation.id)));
        if obligation.kind == ObligationKind::TypeCombination
            && !declared
            && !raising.contains(obligation.form.as_str())
        {
            let outcome = |reference: &&str| outcomes.get(reference).copied();
            let errs = credited
                .iter()
                .any(|reference| outcome(reference) == Some(StatementOutcome::MatchingError));
            let rows = credited.iter().any(|reference| {
                !neutral(reference)
                    && matches!(
                        outcome(reference),
                        Some(
                            StatementOutcome::Matching
                                | StatementOutcome::MatchingWithinUlps
                                | StatementOutcome::MatchingWithOptIn
                                | StatementOutcome::MatchingWithinEstimate
                        )
                    )
            });
            met &= !errs || rows;
        }
        let all_uncredited = credited.is_empty() && !references.is_empty();
        let state = match (obligation.required, obligation.held.is_some(), met) {
            (false, _, _) => ObligationState::Unmeasured,
            (true, true, _) => ObligationState::Held,
            (true, false, _) if all_uncredited => ObligationState::Uncredited,
            (true, false, true) if declared => ObligationState::DeclaredRefusal,
            (true, false, true) => ObligationState::Met,
            (true, false, false) => ObligationState::Unmet,
        };
        if state == ObligationState::DeclaredRefusal {
            declared_cases.insert(
                obligation.id.clone(),
                credited
                    .iter()
                    .map(|reference| (*reference).to_owned())
                    .collect(),
            );
        }
        states.insert(obligation.id.clone(), state);
    }
    match problems.is_empty() {
        true => Ok((states, declared_cases)),
        false => Err(problems),
    }
}

/// Whether a matching `outcome` is what `expects` asks of a cited case.
fn shows(expects: Expects, outcome: StatementOutcome) -> bool {
    use StatementOutcome::{
        Matching, MatchingError, MatchingRejection, MatchingWithOptIn, MatchingWithinEstimate,
        MatchingWithinUlps,
    };
    match expects {
        Expects::Either => true,
        Expects::Rows => matches!(
            outcome,
            Matching | MatchingWithOptIn | MatchingWithinUlps | MatchingWithinEstimate
        ),
        Expects::Rejection => matches!(outcome, MatchingError | MatchingRejection),
    }
}

/// How many met obligations only cases both engines rejected prove: each credited case with a recorded outcome is a matching rejection.
pub(crate) fn proved_by_rejection(
    files: &ResultsFiles,
    statements: &[RecordedStatement],
    states: &BTreeMap<String, ObligationState>,
) -> usize {
    let outcomes: BTreeMap<&str, StatementOutcome> = statements
        .iter()
        .map(|statement| (statement.reference.as_str(), statement.outcome))
        .collect();
    let uncredited = uncredited_cases(&files.links);
    files
        .obligations
        .iter()
        .filter(|obligation| states.get(&obligation.id) == Some(&ObligationState::Met))
        .filter(|obligation| only_rejections(&cited_outcomes(obligation, &uncredited, &outcomes)))
        .count()
}

/// The recorded outcomes of an obligation's credited cited cases.
fn cited_outcomes(
    obligation: &TranslationObligation,
    uncredited: &BTreeMap<&str, UncreditedReason>,
    outcomes: &BTreeMap<&str, StatementOutcome>,
) -> Vec<StatementOutcome> {
    obligation
        .cases
        .iter()
        .map(|case| case.strip_prefix(OBLIGATION_CASES_PREFIX).unwrap_or(case))
        .filter(|reference| !uncredited.contains_key(reference))
        .filter_map(|reference| outcomes.get(reference).copied())
        .collect()
}

/// Whether there is a recorded outcome and every one is a rejection both engines share.
fn only_rejections(recorded: &[StatementOutcome]) -> bool {
    !recorded.is_empty()
        && recorded
            .iter()
            .all(|outcome| *outcome == StatementOutcome::MatchingRejection)
}

/// The forms a recorded statement reaches through links of its own: those its constructs and calls link to, those its refusal names, those its case's setup statements link to, and, through links of type keys alone, the forms other than functions the types of the input columns it references link to.
fn reached_forms(
    statement: &RecordedStatement,
    functions: &FunctionIndex,
    links: &LinksFile,
) -> BTreeSet<String> {
    let linked = link_statement(statement, functions, links);
    let setup = RecordedStatement {
        constructs: statement.setup_constructs.clone(),
        refused: Vec::new(),
        ..statement.clone()
    };
    let call_forms: BTreeSet<&str> = functions
        .forms
        .values()
        .flatten()
        .map(|(id, _)| id.as_str())
        .collect();
    let mut forms = linked.forms;
    forms.extend(linked.refused_forms);
    if !setup.constructs.is_empty() {
        forms.extend(link_statement(&setup, functions, links).forms);
    }
    for keys in &statement.column_types {
        for link in links.links.iter().filter(|link| is_type_link(link, keys)) {
            forms.extend(
                link.forms
                    .iter()
                    .filter(|form| !call_forms.contains(form.as_str()))
                    .cloned(),
            );
        }
    }
    forms
}

/// Whether `link` is a type link a column of type `keys` reaches: it names a cast key and only keys of the type.
fn is_type_link(link: &FormLink, keys: &[String]) -> bool {
    link.constructs
        .iter()
        .any(|key| key.starts_with(CAST_PREFIX))
        && link.constructs.iter().all(|key| keys.contains(key))
}

/// Each citation, as `<obligation> <case>`, whose case has no recorded statement reaching the obligation's form through links of its own (see `reached_forms`). Citing the form is not reaching it. A form `[[cited_forms]]` lists, which no key tells apart, is reached when a statement of the case holds every shared key its group names.
fn unreached_citations(
    obligations: &[TranslationObligation],
    statements: &[RecordedStatement],
    (functions, links): (&FunctionIndex, &LinksFile),
) -> Vec<String> {
    let mut reached: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for statement in statements {
        reached
            .entry(statement.reference.as_str())
            .or_default()
            .extend(reached_forms(statement, functions, links));
    }
    let shared = shared_keys(statements);
    let by_case = statements_by_case(statements);
    citations(obligations)
        .into_iter()
        .filter(|(obligation, case)| {
            let reference = case.strip_prefix(OBLIGATION_CASES_PREFIX).unwrap_or(case);
            let by_key = by_shared_key(links, &shared, (&obligation.form, reference));
            let by_error = reaching_group(links, &by_case, (obligation, reference)).is_some();
            !by_key
                && !by_error
                && reached
                    .get(reference)
                    .is_some_and(|forms| !forms.contains(&obligation.form))
        })
        .map(|(obligation, case)| format!("{} {case}", obligation.id))
        .collect()
}

/// The cases no statement of which reaches the form their file names, and whose parsed calls of a name linking that form fit none of its argument counts, each as `<form> <case>` with the case as an obligation cites it. A case whose engine recorded an error is left out: a call no overload fits is what an error case may test.
pub(crate) fn misfit_cases(
    statements: &[RecordedStatement],
    (functions, links): (&FunctionIndex, &LinksFile),
    case_forms: &BTreeMap<String, String>,
) -> BTreeSet<String> {
    let mut unfitted: BTreeSet<String> = BTreeSet::new();
    for (reference, cases) in statements_by_case(statements) {
        let file = reference
            .split_once('#')
            .map_or(reference, |(file, _)| file);
        let Some(form) = case_forms.get(file) else {
            continue;
        };
        let errored = cases
            .iter()
            .any(|statement| statement.error_sqlstate.is_some());
        let reached = cases
            .iter()
            .any(|statement| reached_forms(statement, functions, links).contains(form));
        let calls: Vec<RecordedCall> = cases
            .iter()
            .flat_map(|statement| statement.calls.iter().cloned())
            .collect();
        if !errored && !reached && misfits(form, &calls, functions) {
            unfitted.insert(format!("{form} {OBLIGATION_CASES_PREFIX}{reference}"));
        }
    }
    unfitted
}

/// The citations no statement of their case reaches, or a problem for each `files` does not list and each it lists that now reaches, for each unfitted case it does not list and each it lists that is not, and for each wrong `[[no_overload]]` group; with the citations reaching through `[[cited_forms]]` keys, split as `cited_form_citations` splits them: unreached, distinct, setup-wide.
pub(crate) fn cited_cases(
    files: &ResultsFiles,
    statements: &[RecordedStatement],
    functions: &FunctionIndex,
) -> Result<[Vec<String>; 3], Vec<String>> {
    let groups = no_overload_problems(&files.links, statements, functions);
    if !groups.is_empty() {
        return Err(groups);
    }
    let unreached = unreached_citations(&files.obligations, statements, (functions, &files.links));
    let mut problems: Vec<String> = unreached_problems(&unreached, &files.unreached);
    let unfitted = misfit_cases(statements, (functions, &files.links), &files.case_forms);
    problems.extend(unfitted_problems(&unfitted, &files.unfitted));
    if !problems.is_empty() {
        return Err(problems);
    }
    let (distinct, setup_wide) = cited_form_citations(&files.obligations, statements, &files.links);
    Ok([unreached, distinct, setup_wide])
}

/// A case the measure finds unfitted that `listed` lacks, or a listed one it does not find: each a problem.
fn unfitted_problems(found: &BTreeSet<String>, listed: &BTreeSet<String>) -> Vec<String> {
    let added = found.difference(listed).map(|case| {
        format!("unfitted case {case}: its calls fit none of its form's argument counts; re-record {UNFITTED_CASES_FILE} with --write-unfitted")
    });
    let stale = listed.difference(found).map(|case| {
        format!("unfitted case {case}: the measure does not find it unfitted; re-record {UNFITTED_CASES_FILE} with --write-unfitted")
    });
    added.chain(stale).collect()
}

/// An unreached citation `listed` lacks, or a listed one now reaching its form: each a problem.
fn unreached_problems(unreached: &[String], listed: &BTreeSet<String>) -> Vec<String> {
    let found: BTreeSet<&String> = unreached.iter().collect();
    let added = unreached
        .iter()
        .filter(|citation| !listed.contains(*citation))
        .map(|citation| {
            format!("citation {citation}: no statement of the case reaches its obligation's form; fix the case or list it in {UNREACHED_CITATIONS_FILE}")
        });
    let stale = listed
        .iter()
        .filter(|citation| !found.contains(citation))
        .map(|citation| {
            format!("citation {citation} now reaches its obligation's form; remove it from {UNREACHED_CITATIONS_FILE}")
        });
    added.chain(stale).collect()
}

/// The citations reaching their form only through its `[[cited_forms]]` group's shared keys, as `<obligation> <case>`: those whose group names a key some effect case's setup lacks, then those whose every key every effect case's setup holds, which tell the group's forms apart from no other effect case's.
fn cited_form_citations(
    obligations: &[TranslationObligation],
    statements: &[RecordedStatement],
    links: &LinksFile,
) -> (Vec<String>, Vec<String>) {
    let shared = shared_keys(statements);
    let mut setups = statements
        .iter()
        .filter(|statement| statement.effect.is_some())
        .map(|statement| {
            statement
                .setup_constructs
                .iter()
                .map(String::as_str)
                .collect::<BTreeSet<&str>>()
        });
    let first = setups.next().unwrap_or_default();
    let every_setup: BTreeSet<&str> = setups.fold(first, |held, keys| &held & &keys);
    let (mut distinct, mut setup_wide): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    for (obligation, case) in citations(obligations) {
        let reference = case.strip_prefix(OBLIGATION_CASES_PREFIX).unwrap_or(case);
        if !by_shared_key(links, &shared, (&obligation.form, reference)) {
            continue;
        }
        let citation = format!("{} {case}", obligation.id);
        let held = shared.get(reference).map(Vec::as_slice).unwrap_or_default();
        let wide = cited_form_keys(links, &obligation.form)
            .filter(|keys| any_holds_all(held, keys))
            .all(|keys| holds_all(&every_setup, keys));
        match wide {
            true => setup_wide.push(citation),
            false => distinct.push(citation),
        }
    }
    (distinct, setup_wide)
}

/// Every obligation with each case it cites.
fn citations(obligations: &[TranslationObligation]) -> Vec<(&TranslationObligation, &String)> {
    let mut pairs: Vec<(&TranslationObligation, &String)> = Vec::new();
    for obligation in obligations {
        for case in &obligation.cases {
            pairs.push((obligation, case));
        }
    }
    pairs
}

/// Whether one statement of `reference` holds every shared key of one `[[cited_forms]]` group listing `form`; false when no group lists it.
fn by_shared_key(
    links: &LinksFile,
    shared: &BTreeMap<&str, Vec<BTreeSet<&str>>>,
    (form, reference): (&str, &str),
) -> bool {
    let Some(held) = shared.get(reference) else {
        return false;
    };
    cited_form_keys(links, form).any(|keys| any_holds_all(held, keys))
}

/// Whether one of the key sets `held` holds every key of `keys`.
fn any_holds_all(held: &[BTreeSet<&str>], keys: &[String]) -> bool {
    held.iter().any(|held| holds_all(held, keys))
}

/// Whether `held` holds every key of `keys`.
fn holds_all(held: &BTreeSet<&str>, keys: &[String]) -> bool {
    keys.iter().all(|key| held.contains(key.as_str()))
}

/// The shared keys of each `[[cited_forms]]` group listing `form`.
fn cited_form_keys<'a>(links: &'a LinksFile, form: &'a str) -> impl Iterator<Item = &'a [String]> {
    links
        .cited_forms
        .iter()
        .filter(move |group| lists_form(group, form))
        .map(|group| group.constructs.as_slice())
}

/// Whether `group` lists `form`.
fn lists_form(group: &CitedForms, form: &str) -> bool {
    group.forms.iter().any(|listed| listed == form)
}

/// For each case, the key sets its statements hold: each statement's own keys with its setup's and its referenced columns' type keys.
fn shared_keys(statements: &[RecordedStatement]) -> BTreeMap<&str, Vec<BTreeSet<&str>>> {
    let mut held: BTreeMap<&str, Vec<BTreeSet<&str>>> = BTreeMap::new();
    for statement in statements {
        let keys: BTreeSet<&str> = statement
            .constructs
            .iter()
            .chain(&statement.setup_constructs)
            .chain(statement.column_types.iter().flatten())
            .map(String::as_str)
            .collect();
        held.entry(statement.reference.as_str())
            .or_default()
            .push(keys);
    }
    held
}

/// The recorded translation cases no obligation cites, by reference.
pub(crate) fn uncited_cases(
    obligations: &[TranslationObligation],
    statements: &[RecordedStatement],
) -> Vec<String> {
    let cited: BTreeSet<&str> = obligations
        .iter()
        .flat_map(|obligation| &obligation.cases)
        .map(|case| case.strip_prefix(OBLIGATION_CASES_PREFIX).unwrap_or(case))
        .collect();
    statements
        .iter()
        .map(|statement| statement.reference.as_str())
        .filter(|reference| reference.starts_with(TRANSLATION_CASES) && !cited.contains(reference))
        .map(str::to_owned)
        .collect()
}

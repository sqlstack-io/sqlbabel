//! The link, list and review files, read and checked against the catalogue.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::de::DeserializeOwned;
use sqlbabel_semantics::duckdb::profile::main::duckdb_builtin_function::duckdb_builtin_function;

use crate::formats::constants::SHA256_LENGTH;
use crate::formats::constants::SNOWFLAKE_DIALECT;
use crate::formats::main::content_sha256::content_sha256;
use crate::formats::main::is_utc_timestamp::is_utc_timestamp;
use crate::results::_helpers::obligations::{case_forms, load_obligations};
use crate::results::_helpers::uncredited::cover_problems;
use crate::results::constants::{
    ARGUMENT_TYPES_FILE, CAST_KEYWORD, CAST_OPEN, CAST_PREFIX, CLICKHOUSE_TARGET,
    CONVERT_REFUSAL_HASH_PREFIX, CORRECTED_FORM_SUBJECT, CORRECTED_FORMS_FILE, DATABRICKS_TARGET,
    DECLARED_CONVERT_REFUSAL_SUBJECT, DECLARED_REFUSAL_SUBJECT, DECLARED_REFUSALS_FILE,
    DISTINCT_COLUMNS, DISTINCT_EXEMPTION_SUBJECT, DISTINCT_EXEMPTIONS_FILE, FORM_LINKS_SUBJECT,
    FUNCTION_LINKS_SUBJECT, FUNCTIONS_FAMILY, LINK_SUBJECTS, LINKS_FILE, MOVED_STATEMENTS_FILE,
    NOT_TRANSLATABLE_FILE, NOT_TRANSLATABLE_SUBJECT, NULL_CELL, RAISING_FORM_SUBJECT,
    RAISING_FORMS_FILE, RESULTS_REVIEW_FILE, RETIRED_STATEMENT_SUBJECT, RETIRED_STATEMENTS_FILE,
    RULE_CHANGE_SUBJECT, RULE_CHANGES_FILE, TYPE_NAME_PUNCTUATION, TYPE_SUFFIX,
    UNFITTED_CASES_FILE, UNREACHED_CITATIONS_FILE, UNSIGNED_SIGNOFFS_FILE,
};
use crate::results::models::{
    ArgumentTypesFile, CaseRows, CaseRowsFile, CorrectedForm, CorrectedFormsFile,
    DeclaredConvertRefusal, DeclaredRefusal, DeclaredRefusalsFile, DistinctExemption,
    DistinctExemptionsFile, LimitControl, LinksFile, MovedStatementsFile, NotTranslatableFile,
    NotTranslatableGroup, RaisingForm, RaisingFormsFile, ResultsFiles, ResultsReviewFile,
    RetiredStatement, RetiredStatementsFile, RuleChange, RuleChangesFile, TranslationObligation,
    UnfittedCasesFile, UnreachedCitationsFile, UnsignedSignoffsFile,
};

/// The sign-off scopes: every link read, or a sample of generated ones.
const SCOPES: [&str; 2] = ["full", "sample"];

/// A file's text, empty when absent, or the problem reading it.
fn read_text(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn parse<T: DeserializeOwned>(path: &Path, text: &str) -> Result<T, String> {
    toml::from_str(text).map_err(|error| format!("{}: {error}", path.display()))
}

/// A construct key: a kind, a colon and a name, without whitespace.
fn is_construct(key: &str) -> bool {
    key.split_once(':').is_some_and(|(kind, name)| {
        !kind.is_empty() && !name.is_empty() && !key.chars().any(char::is_whitespace)
    })
}

/// A lower-case slug of letters, digits and hyphens.
fn is_slug(id: &str) -> bool {
    !id.is_empty()
        && id.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
}

/// Every problem with the links: malformed keys, unknown forms, a construct both linked and not, a form in shell and other links, a cited form also linked by key or in a group without constructs, or an empty, unknown, key-linked or cited `[[within]]` form.
fn check_links(links: &LinksFile, catalogued: &BTreeSet<&str>) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    let mut linked: BTreeSet<&str> = BTreeSet::new();
    for link in &links.links {
        let name = link.constructs.join(" + ");
        if link.constructs.is_empty() || link.forms.is_empty() {
            problems.push(format!("link {name}: needs constructs and forms"));
        }
        for construct in &link.constructs {
            if !is_construct(construct) {
                problems.push(format!("link {name}: {construct} is not a construct key"));
            }
            linked.insert(construct);
        }
        for form in &link.forms {
            if !catalogued.contains(form.as_str()) {
                problems.push(format!("link {name}: {form} is not a catalogued form"));
            }
        }
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for no_form in &links.no_forms {
        if no_form.reason.trim().is_empty() {
            problems.push(format!(
                "no_form {}: needs a reason",
                no_form.constructs.join(", ")
            ));
        }
        for construct in &no_form.constructs {
            if !is_construct(construct) {
                problems.push(format!("no_form: {construct} is not a construct key"));
            }
            if linked.contains(construct.as_str()) {
                problems.push(format!("no_form: {construct} also links to forms"));
            }
            if !seen.insert(construct) {
                problems.push(format!("no_form: {construct} listed twice"));
            }
        }
    }
    let shells = shell_forms(links);
    for link in links.links.iter().filter(|link| !link.shell) {
        for form in link
            .forms
            .iter()
            .filter(|form| shells.contains(form.as_str()))
        {
            problems.push(format!(
                "link {}: {form} is a shell form in another link; a form's links are all shells or none",
                link.constructs.join(" + ")
            ));
        }
    }
    let keyed: BTreeSet<&str> = links
        .links
        .iter()
        .flat_map(|link| link.forms.iter().map(String::as_str))
        .collect();
    let citations = cited_forms(links);
    let mut typed: BTreeSet<&str> = BTreeSet::new();
    for within in &links.within {
        let name = within
            .constructs
            .iter()
            .chain(&within.column_types)
            .map(String::as_str)
            .collect::<Vec<&str>>()
            .join(" + ");
        if (within.constructs.is_empty() && within.column_types.is_empty())
            || within.forms.is_empty()
        {
            problems.push(format!("within {name}: needs constructs and forms"));
        }
        for construct in within.constructs.iter().filter(|key| !is_construct(key)) {
            problems.push(format!("within {name}: {construct} is not a construct key"));
        }
        for key in within
            .column_types
            .iter()
            .filter(|key| !key.starts_with(CAST_PREFIX) || !is_construct(key))
        {
            problems.push(format!("within {name}: {key} is not a type key"));
        }
        if !within.other_argument_types.is_empty() && within.column_types.is_empty() {
            problems.push(format!(
                "within {name}: other argument types need column types"
            ));
        }
        for form in &within.forms {
            if !catalogued.contains(form.as_str()) {
                problems.push(format!("within {name}: {form} is not a catalogued form"));
            }
            if !within.column_types.is_empty() && !typed.insert(form.as_str()) {
                problems.push(format!(
                    "within {name}: {form} is in another entry with column types"
                ));
            }
            if keyed.contains(form.as_str()) || citations.contains(form.as_str()) {
                problems.push(format!(
                    "within {name}: {form} also links by construct or citation"
                ));
            }
        }
    }
    for group in &links.cited_forms {
        let mut cited: BTreeSet<&str> = BTreeSet::new();
        if group.reason.trim().is_empty() || group.forms.is_empty() {
            problems.push("cited_forms: needs forms and a reason".to_owned());
        }
        if group.constructs.is_empty() {
            problems.push(format!(
                "cited_forms {}: needs constructs",
                group.forms.join(", ")
            ));
        }
        for construct in group.constructs.iter().filter(|key| !is_construct(key)) {
            problems.push(format!("cited_forms: {construct} is not a construct key"));
        }
        for form in &group.forms {
            if !catalogued.contains(form.as_str()) {
                problems.push(format!("cited_forms: {form} is not a catalogued form"));
            }
            if keyed.contains(form.as_str()) {
                problems.push(format!("cited_forms: {form} also links by construct"));
            }
            if !cited.insert(form) {
                problems.push(format!("cited_forms: {form} listed twice in one group"));
            }
        }
    }
    problems
}

/// Every problem with the list: ids, reasons, unknown forms, or a form in two groups.
fn check_list(list: &NotTranslatableFile, catalogued: &BTreeSet<&str>) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    let mut listed: BTreeMap<&str, &str> = BTreeMap::new();
    for group in &list.groups {
        if !is_slug(&group.id) || !ids.insert(&group.id) {
            problems.push(format!(
                "not-translatable {}: needs a distinct lower-case slug id",
                group.id
            ));
        }
        if group.reason.trim().is_empty() || group.forms.is_empty() {
            problems.push(format!(
                "not-translatable {}: needs a reason and forms",
                group.id
            ));
        }
        for form in &group.forms {
            if !catalogued.contains(form.as_str()) {
                problems.push(format!(
                    "not-translatable {}: {form} is not a catalogued form",
                    group.id
                ));
            }
            if let Some(other) = listed.insert(form, &group.id) {
                problems.push(format!(
                    "not-translatable {}: {form} is also in {other}",
                    group.id
                ));
            }
        }
        for name in group
            .duckdb_absent
            .iter()
            .filter(|name| duckdb_builtin_function(name))
        {
            problems.push(format!(
                "not-translatable {}: the pinned DuckDB now has {name}; review the reason again",
                group.id
            ));
        }
    }
    problems
}

/// Every problem with the declared refusals: ids, divergences, reasons, or a statement in two groups or twice.
fn check_declared(declared: &DeclaredRefusalsFile) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    let mut listed: BTreeMap<&str, &str> = BTreeMap::new();
    for group in &declared.groups {
        if !is_slug(&group.id) || !ids.insert(&group.id) {
            problems.push(format!(
                "declared-refusal {}: needs a distinct lower-case slug id",
                group.id
            ));
        }
        if group.divergence.trim().is_empty()
            || group.reason.trim().is_empty()
            || group.statements.is_empty()
        {
            problems.push(format!(
                "declared-refusal {}: needs a divergence, a reason and statements",
                group.id
            ));
        }
        for statement in &group.statements {
            if let Some(other) = listed.insert(statement, &group.id) {
                problems.push(format!(
                    "declared-refusal {}: {statement} is also in {other}",
                    group.id
                ));
            }
        }
    }
    for group in &declared.refused {
        if !is_slug(&group.id) || !ids.insert(&group.id) {
            problems.push(format!(
                "declared convert refusal {}: needs a distinct lower-case slug id",
                group.id
            ));
        }
        if group.refusal.trim().is_empty()
            || group.construct.trim().is_empty()
            || group.reason.trim().is_empty()
            || group.receipts.is_empty()
            || group.statements.is_empty()
        {
            problems.push(format!(
                "declared convert refusal {}: needs a refusal code, a construct, a reason, receipts and statements",
                group.id
            ));
        }
        for statement in &group.statements {
            if let Some(other) = listed.insert(statement, &group.id) {
                problems.push(format!(
                    "declared convert refusal {}: {statement} is also in {other}",
                    group.id
                ));
            }
        }
    }
    problems
}

/// Every sign-off with a malformed time or scope.
fn check_review(review: &ResultsReviewFile) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    for signoff in &review.signoffs {
        if !is_utc_timestamp(&signoff.reviewed_utc) {
            problems.push(format!(
                "signoff {}: reviewed_utc is not UTC",
                signoff.subject
            ));
        }
        if !SCOPES.contains(&signoff.scope.as_str()) {
            problems.push(format!(
                "signoff {}: scope is full or sample",
                signoff.subject
            ));
        }
    }
    problems
}

/// The forms `argument-types.toml` under `directory` lists with their first argument's type families, empty without the file, or every problem: a form that is no catalogued function, one listed twice, or one with no family.
fn load_argument_types(
    directory: &Path,
    families: &BTreeMap<&str, &str>,
) -> Result<BTreeMap<String, BTreeSet<String>>, Vec<String>> {
    let path = directory.join(ARGUMENT_TYPES_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(vec![format!("{}: {error}", path.display())]),
    };
    let file: ArgumentTypesFile = parse(&path, &text).map_err(|problem| vec![problem])?;
    let mut problems: Vec<String> = Vec::new();
    let mut forms: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for form in file.forms {
        if families.get(form.id.as_str()) != Some(&FUNCTIONS_FAMILY) {
            problems.push(format!(
                "argument types: {} is no catalogued function form",
                form.id
            ));
        }
        if form.first.is_empty() || form.first.iter().any(|family| family.trim().is_empty()) {
            problems.push(format!(
                "argument types: {} needs its first argument's families",
                form.id
            ));
        }
        if forms
            .insert(form.id.clone(), form.first.into_iter().collect())
            .is_some()
        {
            problems.push(format!("argument types: {} is listed twice", form.id));
        }
    }
    match problems.is_empty() {
        true => Ok(forms),
        false => Err(problems),
    }
}

/// The files under `directory`, cases under `cases`, or every problem; ids must be catalogued.
pub(crate) fn load_files(
    (directory, cases): (&Path, &Path),
    families: &BTreeMap<&str, &str>,
) -> Result<ResultsFiles, Vec<String>> {
    let catalogued: &BTreeSet<&str> = &families.keys().copied().collect();
    let shared = directory
        .parent()
        .filter(|_| {
            directory.ends_with(DATABRICKS_TARGET)
                || directory.ends_with(SNOWFLAKE_DIALECT)
                || directory.ends_with(CLICKHOUSE_TARGET)
        })
        .unwrap_or(directory);
    let read = |name: &str| {
        let path = if name == LINKS_FILE {
            shared
        } else {
            directory
        }
        .join(name);
        read_text(&path).map(|text| (path, text))
    };
    let (
        (links_path, links_text),
        (list_path, list_text),
        (declared_path, declared_text),
        (review_path, review_text),
    ) = match (
        read(LINKS_FILE),
        read(NOT_TRANSLATABLE_FILE),
        read(DECLARED_REFUSALS_FILE),
        read(RESULTS_REVIEW_FILE),
    ) {
        (Ok(links), Ok(list), Ok(declared), Ok(review)) => (links, list, declared, review),
        (links, list, declared, review) => {
            return Err([links.err(), list.err(), declared.err(), review.err()]
                .into_iter()
                .flatten()
                .collect());
        }
    };
    let links: LinksFile = parse(&links_path, &links_text).map_err(|problem| vec![problem])?;
    let not_translatable: NotTranslatableFile =
        parse(&list_path, &list_text).map_err(|problem| vec![problem])?;
    let declared_refusals: DeclaredRefusalsFile =
        parse(&declared_path, &declared_text).map_err(|problem| vec![problem])?;
    let mut review: ResultsReviewFile =
        parse(&review_path, &review_text).map_err(|problem| vec![problem])?;
    if shared != directory {
        let path = shared.join(RESULTS_REVIEW_FILE);
        let text = read_text(&path).map_err(|problem| vec![problem])?;
        let source: ResultsReviewFile = parse(&path, &text).map_err(|problem| vec![problem])?;
        review
            .signoffs
            .extend(source.signoffs.into_iter().filter(|entry| {
                LINK_SUBJECTS.contains(&entry.subject.as_str())
                    || entry.subject.starts_with(RETIRED_STATEMENT_SUBJECT)
            }));
    } else if review
        .limits
        .iter()
        .flat_map(|limits| limits.values())
        .any(|limit| limit.syntax_case.is_some())
    {
        return Err(vec![
            "syntax refusal controls require a target-specific replay".to_owned(),
        ]);
    }
    let problems: Vec<String> = [
        check_links(&links, catalogued),
        check_list(&not_translatable, catalogued),
        check_declared(&declared_refusals),
        check_review(&review),
    ]
    .concat();
    if !problems.is_empty() {
        return Err(problems);
    }
    let argument_types = load_argument_types(
        if directory.ends_with(SNOWFLAKE_DIALECT) || directory.ends_with(CLICKHOUSE_TARGET) {
            shared
        } else {
            directory
        },
        families,
    )?;
    let (obligations, retired) = load_obligations((shared, cases), families)?;
    let unreached = load_unreached(directory, &obligations)?;
    let unfitted = load_unfitted(directory)?;
    let case_forms = case_forms(cases)?;
    let moved = load_moved(directory)?;
    let corrected_forms = load_corrected(directory)?;
    let retired_statements = load_retired_statements(shared)?;
    let unsigned_signoffs = load_unsigned(directory)?;
    let raising = load_raising(directory, catalogued)?;
    let rule_changes = load_rule_changes(directory)?;
    let undistinct = undistinct_forms(cases, &case_forms)?;
    let exemptions_path = directory.join(DISTINCT_EXEMPTIONS_FILE);
    let distinct_exemptions: DistinctExemptionsFile = parse(
        &exemptions_path,
        &read_text(&exemptions_path).map_err(|problem| vec![problem])?,
    )
    .map_err(|problem| vec![problem])?;
    let exemption_problems = check_exemptions(&distinct_exemptions, catalogued, &undistinct);
    if !exemption_problems.is_empty() {
        return Err(exemption_problems);
    }
    let mut uncited: Vec<String> = uncited_forms(&links, &obligations);
    uncited.extend(cover_problems(&links, &obligations));
    if !uncited.is_empty() {
        return Err(uncited);
    }
    Ok(ResultsFiles {
        links,
        not_translatable,
        declared_refusals,
        review,
        links_sha256: content_sha256(links_text.as_bytes()),
        obligations,
        retired,
        argument_types,
        tolerance: BTreeSet::new(),
        estimates: BTreeSet::new(),
        policy_sha256: String::new(),
        unreached,
        unfitted,
        case_forms,
        moved,
        corrected_forms,
        retired_statements,
        unsigned_signoffs,
        raising,
        rule_changes,
        distinct_exemptions,
        undistinct,
    })
}

/// The entries `rule-changes.toml` under `directory` lists, empty without the file, or every problem: an id listed twice, or one without both SHA-256s and its reason.
fn load_rule_changes(directory: &Path) -> Result<Vec<RuleChange>, Vec<String>> {
    let path = directory.join(RULE_CHANGES_FILE);
    let text = read_text(&path).map_err(|problem| vec![problem])?;
    let file: RuleChangesFile = parse(&path, &text).map_err(|problem| vec![problem])?;
    let mut problems: Vec<String> = Vec::new();
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    for entry in &file.entries {
        let written = [
            &entry.id,
            &entry.base_sha256,
            &entry.head_sha256,
            &entry.reason,
        ];
        if written.iter().any(|field| field.trim().is_empty()) {
            problems.push(format!(
                "rule changes: {:?} needs its id, both SHA-256s and a reason",
                entry.id
            ));
        } else if !ids.insert(entry.id.as_str()) {
            problems.push(format!("rule changes: {} is listed twice", entry.id));
        }
    }
    match problems.is_empty() {
        true => Ok(file.entries),
        false => Err(problems),
    }
}

/// The SHA-256 a rule change's sign-off binds: its id, both baselines' SHA-256s, its three counts, then its reason, each on its own line.
pub(crate) fn rule_change_sha256(entry: &RuleChange) -> String {
    let text = format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n{}",
        entry.id,
        entry.base_sha256,
        entry.head_sha256,
        entry.obligations,
        entry.forms,
        entry.declared_forms,
        entry.reason
    );
    content_sha256(text.as_bytes())
}

/// The forms `raising-forms.toml` under `directory` lists, empty without the file, or every problem: a form not catalogued, listed twice, or without its source and the page's sentence saying it raises.
fn load_raising(
    directory: &Path,
    catalogued: &BTreeSet<&str>,
) -> Result<Vec<RaisingForm>, Vec<String>> {
    let path = directory.join(RAISING_FORMS_FILE);
    let text = read_text(&path).map_err(|problem| vec![problem])?;
    let file: RaisingFormsFile = parse(&path, &text).map_err(|problem| vec![problem])?;
    let mut problems: Vec<String> = Vec::new();
    let mut listed: BTreeSet<&str> = BTreeSet::new();
    for form in &file.forms {
        let id = form.id.as_str();
        if !catalogued.contains(id) {
            problems.push(format!("raising forms: {id} is not a catalogued form"));
        } else if form.source.trim().is_empty() || form.quote.trim().is_empty() {
            problems.push(format!(
                "raising forms: {id} needs its source and the sentence saying it raises"
            ));
        } else if !listed.insert(id) {
            problems.push(format!("raising forms: {id} is listed twice"));
        }
    }
    match problems.is_empty() {
        true => Ok(file.forms),
        false => Err(problems),
    }
}

/// The link subjects `unsigned-signoffs.toml` under `directory` lists, empty without the file, or every problem: an entry naming no link subject, listed twice, or without its reason and the work that removes it.
fn load_unsigned(directory: &Path) -> Result<BTreeSet<String>, Vec<String>> {
    let path = directory.join(UNSIGNED_SIGNOFFS_FILE);
    let text = read_text(&path).map_err(|problem| vec![problem])?;
    let file: UnsignedSignoffsFile = parse(&path, &text).map_err(|problem| vec![problem])?;
    let mut problems: Vec<String> = Vec::new();
    let mut listed: BTreeSet<String> = BTreeSet::new();
    for entry in file.entries {
        let subject = entry.subject;
        if !LINK_SUBJECTS.contains(&subject.as_str()) {
            problems.push(format!(
                "unsigned sign-offs: {subject} is not a link subject"
            ));
        } else if entry.reason.trim().is_empty() || entry.removed_by.trim().is_empty() {
            problems.push(format!(
                "unsigned sign-offs: {subject} needs a reason and the work that removes it"
            ));
        } else if !listed.insert(subject.clone()) {
            problems.push(format!("unsigned sign-offs: {subject} is listed twice"));
        }
    }
    match problems.is_empty() {
        true => Ok(listed),
        false => Err(problems),
    }
}

/// The entries `corrected-forms.toml` under `directory` lists, empty without the file, or the problem parsing it.
fn load_corrected(directory: &Path) -> Result<Vec<CorrectedForm>, Vec<String>> {
    let path = directory.join(CORRECTED_FORMS_FILE);
    let text = read_text(&path).map_err(|problem| vec![problem])?;
    let file: CorrectedFormsFile = parse(&path, &text).map_err(|problem| vec![problem])?;
    Ok(file.entries)
}

/// The entries `retired-statements.toml` under `directory` lists, empty without the file, or every problem: a key listed twice, or one without its reason.
fn load_retired_statements(directory: &Path) -> Result<Vec<RetiredStatement>, Vec<String>> {
    let path = directory.join(RETIRED_STATEMENTS_FILE);
    let text = read_text(&path).map_err(|problem| vec![problem])?;
    let file: RetiredStatementsFile = parse(&path, &text).map_err(|problem| vec![problem])?;
    let mut problems: Vec<String> = Vec::new();
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    for entry in &file.entries {
        if entry.key.trim().is_empty() || entry.reason.trim().is_empty() {
            problems.push(format!(
                "retired statements: {:?} needs its key and a reason",
                entry.key
            ));
        } else if !keys.insert(entry.key.as_str()) {
            problems.push(format!("retired statements: {} is listed twice", entry.key));
        }
    }
    match problems.is_empty() {
        true => Ok(file.entries),
        false => Err(problems),
    }
}

/// The SHA-256 a `retired-statement:<key>` sign-off binds: the key and its reason.
pub(crate) fn retired_statement_sha256(entry: &RetiredStatement) -> String {
    content_sha256(format!("{}\n{}", entry.key, entry.reason).as_bytes())
}

/// The statement keys `moved-statements.toml` under `directory` lists, from old to new, empty without the file, or every problem: a key listed twice.
fn load_moved(directory: &Path) -> Result<BTreeMap<String, String>, Vec<String>> {
    let path = directory.join(MOVED_STATEMENTS_FILE);
    let text = read_text(&path).map_err(|problem| vec![problem])?;
    let file: MovedStatementsFile = parse(&path, &text).map_err(|problem| vec![problem])?;
    let mut problems: Vec<String> = Vec::new();
    let mut moved: BTreeMap<String, String> = BTreeMap::new();
    let mut targets: BTreeSet<String> = BTreeSet::new();
    for entry in file.moves {
        if !targets.insert(entry.to.clone()) {
            problems.push(format!("moved statements: {} is a new key twice", entry.to));
        }
        if let Some(earlier) = moved.insert(entry.from.clone(), entry.to) {
            problems.push(format!(
                "moved statements: {} moves twice, once to {earlier}",
                entry.from
            ));
        }
    }
    match problems.is_empty() {
        true => Ok(moved),
        false => Err(problems),
    }
}

/// The cases `unfitted-cases.toml` under `directory` lists, as `<form> <case>`, empty without the file, or every problem: an entry listed twice.
fn load_unfitted(directory: &Path) -> Result<BTreeSet<String>, Vec<String>> {
    let path = directory.join(UNFITTED_CASES_FILE);
    let text = read_text(&path).map_err(|problem| vec![problem])?;
    let file: UnfittedCasesFile = parse(&path, &text).map_err(|problem| vec![problem])?;
    let mut problems: Vec<String> = Vec::new();
    let mut listed: BTreeSet<String> = BTreeSet::new();
    for entry in file.cases {
        let key = format!("{} {}", entry.form, entry.case);
        if !listed.insert(key.clone()) {
            problems.push(format!("unfitted cases: {key} is listed twice"));
        }
    }
    match problems.is_empty() {
        true => Ok(listed),
        false => Err(problems),
    }
}

/// The citations `unreached-citations.toml` under `directory` lists, empty without the file, or every problem: an entry listed twice or naming no citation an obligation makes.
fn load_unreached(
    directory: &Path,
    obligations: &[TranslationObligation],
) -> Result<BTreeSet<String>, Vec<String>> {
    let path = directory.join(UNREACHED_CITATIONS_FILE);
    let text = read_text(&path).map_err(|problem| vec![problem])?;
    let file: UnreachedCitationsFile = parse(&path, &text).map_err(|problem| vec![problem])?;
    let mut cited: BTreeSet<String> = BTreeSet::new();
    for obligation in obligations {
        cited.extend(
            obligation
                .cases
                .iter()
                .map(|case| format!("{} {case}", obligation.id)),
        );
    }
    let mut problems: Vec<String> = Vec::new();
    let mut listed: BTreeSet<String> = BTreeSet::new();
    for citation in file.citations {
        let key = format!("{} {}", citation.obligation, citation.case);
        if !cited.contains(&key) {
            problems.push(format!(
                "unreached citations: {key} is no citation an obligation makes"
            ));
        } else if !listed.insert(key.clone()) {
            problems.push(format!("unreached citations: {key} is listed twice"));
        }
    }
    match problems.is_empty() {
        true => Ok(listed),
        false => Err(problems),
    }
}

/// The forms `[[cited_forms]]` lists.
pub(crate) fn cited_forms(links: &LinksFile) -> BTreeSet<&str> {
    links
        .cited_forms
        .iter()
        .flat_map(|group| group.forms.iter().map(String::as_str))
        .collect()
}

/// The forms of `[[link]]` entries marked `shell`.
pub(crate) fn shell_forms(links: &LinksFile) -> BTreeSet<&str> {
    links
        .links
        .iter()
        .filter(|link| link.shell)
        .flat_map(|link| link.forms.iter().map(String::as_str))
        .collect()
}

/// A problem for each cited or shell form that no required obligation of its own cites a case for, as only those cases credit it.
fn uncited_forms(links: &LinksFile, obligations: &[TranslationObligation]) -> Vec<String> {
    let citing: BTreeSet<&str> = obligations
        .iter()
        .filter(|obligation| obligation.required && !obligation.cases.is_empty())
        .map(|obligation| obligation.form.as_str())
        .collect();
    let cited = cited_forms(links)
        .into_iter()
        .filter(|form| !citing.contains(form))
        .map(|form| format!("cited_forms: {form} has no required obligation citing a case"));
    let shells = shell_forms(links)
        .into_iter()
        .filter(|form| !citing.contains(form))
        .map(|form| format!("shell link: {form} has no required obligation citing a case"));
    cited.chain(shells).collect()
}

/// The SHA-256 a group's sign-off binds: its reason, then each form on its own line.
pub(crate) fn group_sha256(group: &NotTranslatableGroup) -> String {
    let mut text: String = group.reason.clone();
    for form in &group.forms {
        text.push('\n');
        text.push_str(form);
    }
    for name in &group.duckdb_absent {
        text.push_str("\nduckdb_absent:");
        text.push_str(name);
    }
    content_sha256(text.as_bytes())
}

/// The SHA-256 a declared-refusal group's sign-off binds: its divergence, its reason, then each statement on its own line.
pub(crate) fn declared_sha256(group: &DeclaredRefusal) -> String {
    let mut text: String = format!("{}\n{}", group.divergence, group.reason);
    for statement in &group.statements {
        text.push('\n');
        text.push_str(statement);
    }
    content_sha256(text.as_bytes())
}

/// The SHA-256 a declared convert-refusal group's sign-off binds: its code and construct, its reason, then each receipt and each statement on its own line.
pub(crate) fn convert_refusal_sha256(group: &DeclaredConvertRefusal) -> String {
    let mut text: String = format!(
        "{CONVERT_REFUSAL_HASH_PREFIX}{}\n{}\n{}",
        group.refusal, group.construct, group.reason
    );
    for receipt in &group.receipts {
        text.push_str("\nreceipt ");
        text.push_str(receipt);
    }
    for statement in &group.statements {
        text.push('\n');
        text.push_str(statement);
    }
    content_sha256(text.as_bytes())
}

/// The SHA-256 a raising form's sign-off binds: its form, its source, then the quoted sentence, each on its own line.
pub(crate) fn raising_sha256(entry: &RaisingForm) -> String {
    content_sha256(format!("{}\n{}\n{}", entry.id, entry.source, entry.quote).as_bytes())
}

/// The forms of `raising-forms.toml` a reviewer signed off at their current entries; an unsigned entry exempts nothing.
pub(crate) fn signed_raising(files: &ResultsFiles) -> BTreeSet<&str> {
    files
        .raising
        .iter()
        .filter(|entry| {
            let subject = format!("{RAISING_FORM_SUBJECT}{}", entry.id);
            signed(&files.review, &subject, &raising_sha256(entry))
        })
        .map(|entry| entry.id.as_str())
        .collect()
}

/// The SHA-256 a corrected form's sign-off binds: its form, its base and head states, then its reason, each on its own line.
pub(crate) fn corrected_sha256(entry: &CorrectedForm) -> String {
    let text = format!(
        "{}\n{:?}\n{:?}\n{}",
        entry.form, entry.base, entry.head, entry.reason
    );
    content_sha256(text.as_bytes())
}

/// Whether a reviewer signed off `subject` at `sha256`.
pub(crate) fn signed(review: &ResultsReviewFile, subject: &str, sha256: &str) -> bool {
    review
        .signoffs
        .iter()
        .any(|signoff| signoff.subject == subject && signoff.sha256 == sha256)
}

/// A problem for each link subject not signed off at its current SHA-256 that `unsigned-signoffs.toml` does not list, and for each listed one that is signed off at it.
pub(crate) fn link_signoff_problems(
    files: &ResultsFiles,
    function_links_sha256: &str,
) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    for (subject, sha256) in [
        (FORM_LINKS_SUBJECT, files.links_sha256.as_str()),
        (FUNCTION_LINKS_SUBJECT, function_links_sha256),
    ] {
        let current = signed(&files.review, subject, sha256);
        let listed = files.unsigned_signoffs.contains(subject);
        let stale = files
            .review
            .signoffs
            .iter()
            .any(|signoff| signoff.subject == subject);
        match (current, listed) {
            (true, true) => problems.push(format!(
                "unsigned sign-offs: {subject} is signed off at its current SHA-256 {sha256}; delete its entry"
            )),
            (false, false) if stale => problems.push(format!(
                "sign-off: {subject} is signed off at another SHA-256, not its current {sha256}; review it again"
            )),
            (false, false) => problems.push(format!(
                "sign-off: {subject} is not signed off at its current SHA-256 {sha256}"
            )),
            _ => {}
        }
    }
    problems
}

/// Each sign-off subject, signed or not: the two link indexes, every list group, every declared-refusal group, every corrected form, every raising form, every rule change and every retired statement.
pub(crate) fn subjects(files: &ResultsFiles, function_links_sha256: &str) -> Vec<(String, bool)> {
    let mut subjects: Vec<(String, bool)> = vec![
        (
            FORM_LINKS_SUBJECT.to_owned(),
            signed(&files.review, FORM_LINKS_SUBJECT, &files.links_sha256),
        ),
        (
            FUNCTION_LINKS_SUBJECT.to_owned(),
            signed(&files.review, FUNCTION_LINKS_SUBJECT, function_links_sha256),
        ),
    ];
    for group in &files.not_translatable.groups {
        let subject = format!("{NOT_TRANSLATABLE_SUBJECT}{}", group.id);
        let current = signed(&files.review, &subject, &group_sha256(group));
        subjects.push((subject, current));
    }
    for group in &files.declared_refusals.groups {
        let subject = format!("{DECLARED_REFUSAL_SUBJECT}{}", group.id);
        let current = signed(&files.review, &subject, &declared_sha256(group));
        subjects.push((subject, current));
    }
    for group in &files.declared_refusals.refused {
        let subject = format!("{DECLARED_CONVERT_REFUSAL_SUBJECT}{}", group.id);
        let current = signed(&files.review, &subject, &convert_refusal_sha256(group));
        subjects.push((subject, current));
    }
    for entry in &files.corrected_forms {
        let subject = format!("{CORRECTED_FORM_SUBJECT}{}", entry.form);
        let current = signed(&files.review, &subject, &corrected_sha256(entry));
        subjects.push((subject, current));
    }
    for entry in &files.raising {
        let subject = format!("{RAISING_FORM_SUBJECT}{}", entry.id);
        let current = signed(&files.review, &subject, &raising_sha256(entry));
        subjects.push((subject, current));
    }
    for entry in &files.rule_changes {
        let subject = format!("{RULE_CHANGE_SUBJECT}{}", entry.id);
        let current = signed(&files.review, &subject, &rule_change_sha256(entry));
        subjects.push((subject, current));
    }
    for entry in &files.retired_statements {
        let subject = format!("{RETIRED_STATEMENT_SUBJECT}{}", entry.key);
        let current = signed(&files.review, &subject, &retired_statement_sha256(entry));
        subjects.push((subject, current));
    }
    for group in &files.distinct_exemptions.groups {
        let subject = exemption_subject(group);
        let current = signed(&files.review, &subject, &exemption_sha256(group));
        subjects.push((subject, current));
    }
    subjects
}

/// The forms, by the case files under `cases` that `case_forms` maps to them, with a case of two or more input columns and rows, and no row of any case giving two different non-NULL values; or every problem reading a file.
pub(crate) fn undistinct_forms(
    cases: &Path,
    case_forms: &BTreeMap<String, String>,
) -> Result<BTreeSet<String>, Vec<String>> {
    let mut multi: BTreeSet<&str> = BTreeSet::new();
    let mut distinct: BTreeSet<&str> = BTreeSet::new();
    let mut problems: Vec<String> = Vec::new();
    for (relative, form) in case_forms {
        let path = cases.join(relative);
        let parsed = std::fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|text| {
                toml::from_str::<CaseRowsFile>(&text).map_err(|error| error.to_string())
            });
        let file = match parsed {
            Ok(file) => file,
            Err(error) => {
                problems.push(format!("{}: {error}", path.display()));
                continue;
            }
        };
        for case in file.case.iter().filter(|case| multi_column(case)) {
            multi.insert(form);
            if case.rows.iter().any(|row| distinct_row(row)) {
                distinct.insert(form);
            }
        }
    }
    match problems.is_empty() {
        true => Ok(multi
            .difference(&distinct)
            .map(|form| (*form).to_owned())
            .collect()),
        false => Err(problems),
    }
}

/// Whether a case has enough input columns, and rows, to pass two different arguments.
fn multi_column(case: &CaseRows) -> bool {
    case.columns.len() >= DISTINCT_COLUMNS && !case.rows.is_empty()
}

/// Whether a row holds two different non-NULL values.
fn distinct_row(row: &[toml::Value]) -> bool {
    let values: BTreeSet<String> = row
        .iter()
        .map(|cell| match cell {
            toml::Value::String(text) => cell_value(text),
            other => format!("{other:?}"),
        })
        .filter(|text| !text.eq_ignore_ascii_case(NULL_CELL))
        .collect();
    values.len() >= DISTINCT_COLUMNS
}

/// A cell as the value it writes: `CAST(x AS T)` and `x::T` read as `x`, and a decimal number by its value, so `1` and `1.0` are one value.
fn cell_value(cell: &str) -> String {
    let mut text = cell.trim();
    loop {
        let cast = text
            .get(..CAST_OPEN.len())
            .filter(|open| open.eq_ignore_ascii_case(CAST_OPEN))
            .and_then(|_| text[CAST_OPEN.len()..].strip_suffix(')'))
            .and_then(|inner| {
                inner
                    .to_ascii_uppercase()
                    .rfind(CAST_KEYWORD)
                    .map(|index| &inner[..index])
            });
        let suffixed = text
            .rsplit_once(TYPE_SUFFIX)
            .filter(|(_, type_name)| is_type_name(type_name));
        match (cast, suffixed) {
            (Some(value), _) | (None, Some((value, _))) => text = value.trim(),
            (None, None) => break,
        }
    }
    decimal_value(text).unwrap_or_else(|| text.to_owned())
}

/// Whether `text` can name a type after `::`: letters, digits and the punctuation of a type's parameters.
fn is_type_name(text: &str) -> bool {
    !text.is_empty()
        && text.chars().all(|character| {
            character.is_ascii_alphanumeric() || TYPE_NAME_PUNCTUATION.contains(character)
        })
}

/// A decimal number without leading or trailing zeros, such as `-1.5` for `-01.50`; `None` for anything else.
fn decimal_value(text: &str) -> Option<String> {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text.strip_prefix('+').unwrap_or(text)),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let numeric = !(whole.is_empty() && fraction.is_empty())
        && whole
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte.is_ascii_digit());
    if !numeric {
        return None;
    }
    let (whole, fraction) = (
        whole.trim_start_matches('0'),
        fraction.trim_end_matches('0'),
    );
    let sign = match whole.is_empty() && fraction.is_empty() {
        true => "",
        false => sign,
    };
    Some(format!("{sign}{whole}.{fraction}"))
}

/// Every problem with the exemptions: ids, reasons, unknown forms, a form listed twice, or one that needs no exemption because a case of it gives distinct values or it has no multi-column case.
pub(crate) fn check_exemptions(
    exemptions: &DistinctExemptionsFile,
    catalogued: &BTreeSet<&str>,
    undistinct: &BTreeSet<String>,
) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    let mut listed: BTreeSet<&str> = BTreeSet::new();
    for group in &exemptions.groups {
        if !is_slug(&group.id) || !ids.insert(&group.id) {
            problems.push(format!(
                "distinct-argument exemption {}: needs a distinct lower-case slug id",
                group.id
            ));
        }
        if group.reason.trim().is_empty() || group.forms.is_empty() {
            problems.push(format!(
                "distinct-argument exemption {}: needs a reason and forms",
                group.id
            ));
        }
        for form in &group.forms {
            if !catalogued.contains(form.as_str()) {
                problems.push(format!(
                    "distinct-argument exemption {}: {form} is not a catalogued form",
                    group.id
                ));
            }
            if !listed.insert(form) {
                problems.push(format!(
                    "distinct-argument exemption {}: {form} is listed twice",
                    group.id
                ));
            }
            if !undistinct.contains(form) {
                problems.push(format!(
                    "distinct-argument exemption {}: {form} needs none, as no multi-column case of it repeats one value in every row",
                    group.id
                ));
            }
        }
    }
    problems
}

/// The SHA-256 an exemption group's sign-off binds: its reason, then each form on its own line.
pub(crate) fn exemption_sha256(group: &DistinctExemption) -> String {
    let mut text: String = group.reason.clone();
    for form in &group.forms {
        text.push('\n');
        text.push_str(form);
    }
    content_sha256(text.as_bytes())
}

/// The sign-off subject of an exemption group.
pub(crate) fn exemption_subject(group: &DistinctExemption) -> String {
    format!("{DISTINCT_EXEMPTION_SUBJECT}{}", group.id)
}

/// The forms of every signed-off exemption group.
pub(crate) fn exempt_forms<'a>(
    exemptions: &'a DistinctExemptionsFile,
    review: &ResultsReviewFile,
) -> BTreeSet<&'a str> {
    exemptions
        .groups
        .iter()
        .filter(|group| signed(review, &exemption_subject(group), &exemption_sha256(group)))
        .flat_map(|group| group.forms.iter().map(String::as_str))
        .collect()
}

/// A syntax obligation needs a separate observation. Its syntax receipt alone is insufficient.
pub(crate) fn load_control(cases: &Path, id: &str, hash: &str) -> Result<LimitControl, String> {
    let is_sha256 =
        |text: &str| text.len() == SHA256_LENGTH && text.bytes().all(|b| b.is_ascii_hexdigit());
    if !is_sha256(hash) {
        return Err(format!("{id}: invalid control hash"));
    }
    let path = cases
        .with_file_name("receipts")
        .join("limits")
        .join(format!("{hash}.json"));
    let bytes =
        std::fs::read(&path).map_err(|error| format!("{id}: {}: {error}", path.display()))?;
    let receipt: LimitControl =
        serde_json::from_slice(&bytes).map_err(|error| format!("{id}: {error}"))?;
    let control = &receipt.control;
    let nonempty = |key: &str| {
        control[key]
            .as_str()
            .is_some_and(|value| !value.trim().is_empty())
    };
    let rows = control["rows"]
        .as_array()
        .is_some_and(|rows| !rows.is_empty());
    let observed = if control["job_id_sha256"].as_str().is_some_and(is_sha256) {
        nonempty("recorded_at") && (rows || nonempty("error") || nonempty("observation"))
    } else {
        nonempty("version") && rows
    };
    if content_sha256(&bytes) != hash
        || id.rsplit_once('.').map(|pair| pair.0) != Some(receipt.form.as_str())
        || receipt.sql.trim().is_empty()
        || receipt.construct.trim().is_empty()
        || !receipt.code.starts_with("SBL")
        || !receipt.documentation.starts_with("https://")
        || !observed
    {
        return Err(format!(
            "{id}: mismatched or incomplete source control {hash}"
        ));
    }
    Ok(receipt)
}

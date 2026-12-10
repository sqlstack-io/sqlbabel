//! Statements linked to forms, each form's result, and the report built from them.

use std::collections::{BTreeMap, BTreeSet};

use crate::formats::models::SyntaxCoverage;
use crate::results::_helpers::files::{
    cited_forms, convert_refusal_sha256, declared_sha256, exempt_forms, group_sha256, shell_forms,
    signed, subjects,
};
use crate::results::_helpers::forms::{family_tallies, form_result, statement_tally};
use crate::results::_helpers::links::{FunctionIndex, arity_findings, link_statement};
use crate::results::_helpers::no_overload::no_overload_citations;
use crate::results::_helpers::obligations::{
    obligation_states, proved_by_rejection, uncited_cases,
};
use crate::results::_helpers::uncredited::uncredited_cases;
use crate::results::_helpers::worklist::worklist;
use crate::results::constants::{
    DECLARED_CONVERT_REFUSAL_SUBJECT, DECLARED_REFUSAL_SUBJECT, DISTINCT_ARGUMENTS_SUFFIX,
    DIVERGENCE_CODE_PREFIX, NOT_TRANSLATABLE_SUBJECT, OBLIGATION_CASES_PREFIX, QUERY_FAMILIES,
};
use crate::results::models::{
    FormResult, ObligationKind, ObligationState, ObligationTally, RecordedStatement, ResultState,
    ResultsFiles, ResultsReport, StatementOutcome, TranslationObligation,
};
use crate::translation::main::catalogued_forms::catalogued_forms;

/// Each statement reference and the forms it counts for.
pub(crate) type Links<'a> = BTreeMap<&'a str, BTreeSet<String>>;

/// The forms of every current not-translatable sign-off.
fn listed_forms(files: &ResultsFiles) -> BTreeSet<&str> {
    let mut listed: BTreeSet<&str> = BTreeSet::new();
    for group in &files.not_translatable.groups {
        let subject = format!("{NOT_TRANSLATABLE_SUBJECT}{}", group.id);
        if signed(&files.review, &subject, &group_sha256(group)) {
            listed.extend(group.forms.iter().map(String::as_str));
        }
    }
    listed
}

/// The statements of every signed-off declared-refusal group, each of which must have raised its group's divergence where the source returned rows; or a problem for each that did not.
pub(crate) fn accepted_statements<'a>(
    files: &'a ResultsFiles,
    statements: &[RecordedStatement],
) -> Result<BTreeSet<&'a str>, Vec<String>> {
    let outcomes: BTreeMap<&str, &RecordedStatement> = statements
        .iter()
        .map(|statement| (statement.reference.as_str(), statement))
        .collect();
    let mut accepted: BTreeSet<&str> = BTreeSet::new();
    let mut problems: Vec<String> = Vec::new();
    for group in &files.declared_refusals.groups {
        let subject = format!("{DECLARED_REFUSAL_SUBJECT}{}", group.id);
        if !signed(&files.review, &subject, &declared_sha256(group)) {
            continue;
        }
        let code = format!("{DIVERGENCE_CODE_PREFIX}{}", group.divergence);
        for reference in &group.statements {
            let raised = outcomes.get(reference.as_str()).is_some_and(|statement| {
                statement.outcome == StatementOutcome::DeclaredDivergence
                    && statement.codes == [code.clone()]
            });
            match raised {
                true => {
                    accepted.insert(reference);
                }
                false => problems.push(format!(
                    "declared-refusal {}: {reference} is no recorded statement whose {} guard alone raised",
                    group.id, group.divergence
                )),
            }
        }
    }
    match problems.is_empty() {
        true => Ok(accepted),
        false => Err(problems),
    }
}

/// Each statement of a signed-off declared-refusal group scoped by `forms`, with those forms; or a problem for each listed form, signed or not, that is not catalogued or that none of its group's statements links.
fn scoped_statements<'a>(
    coverage: &SyntaxCoverage,
    files: &'a ResultsFiles,
    links: &Links,
) -> Result<BTreeMap<&'a str, BTreeSet<&'a str>>, Vec<String>> {
    let catalogued = catalogued_forms(coverage, None);
    let mut scoped: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut problems: Vec<String> = Vec::new();
    for group in files
        .declared_refusals
        .groups
        .iter()
        .filter(|group| !group.forms.is_empty())
    {
        for form in &group.forms {
            let linked = group.statements.iter().any(|statement| {
                links
                    .get(statement.as_str())
                    .is_some_and(|forms| forms.contains(form))
            });
            match (catalogued.contains_key(form.as_str()), linked) {
                (false, _) => problems.push(format!(
                    "declared-refusal {}: {form} is not a catalogued form",
                    group.id
                )),
                (true, false) => problems.push(format!(
                    "declared-refusal {}: none of its statements links {form}",
                    group.id
                )),
                (true, true) => {}
            }
        }
        let subject = format!("{DECLARED_REFUSAL_SUBJECT}{}", group.id);
        if signed(&files.review, &subject, &declared_sha256(group)) {
            for statement in &group.statements {
                scoped
                    .entry(statement)
                    .or_default()
                    .extend(group.forms.iter().map(String::as_str));
            }
        }
    }
    match problems.is_empty() {
        true => Ok(scoped),
        false => Err(problems),
    }
}

/// The forms each scoped declared-refusal statement is set aside for, and each obligation's state judged with that scope.
pub(crate) fn scoped_obligation_states<'a>(
    coverage: &SyntaxCoverage,
    files: &'a ResultsFiles,
    (statements, links): (&[RecordedStatement], &Links),
    (charged, set_aside): (&BTreeMap<&str, BTreeSet<String>>, &BTreeSet<&str>),
) -> Result<
    (
        BTreeMap<&'a str, BTreeSet<&'a str>>,
        BTreeMap<String, ObligationState>,
    ),
    Vec<String>,
> {
    let scoped = scoped_statements(coverage, files, links)?;
    let states = obligation_states(files, statements, (charged, set_aside, &scoped))?;
    Ok((scoped, states))
}

/// The statements of every signed-off declared convert-refusal group, each of which convert must have refused with exactly its group's code and construct where the source's result is recorded, beside receipts each with a recorded source result; or a problem for each that is not.
pub(crate) fn convert_refused_statements<'a>(
    files: &'a ResultsFiles,
    statements: &[RecordedStatement],
) -> Result<BTreeSet<&'a str>, Vec<String>> {
    let outcomes: BTreeMap<&str, &RecordedStatement> = statements
        .iter()
        .map(|statement| (statement.reference.as_str(), statement))
        .collect();
    let mut refused: BTreeSet<&str> = BTreeSet::new();
    let mut problems: Vec<String> = Vec::new();
    for group in &files.declared_refusals.refused {
        let subject = format!("{DECLARED_CONVERT_REFUSAL_SUBJECT}{}", group.id);
        if !signed(&files.review, &subject, &convert_refusal_sha256(group)) {
            continue;
        }
        for receipt in &group.receipts {
            let recorded = outcomes
                .get(receipt.as_str())
                .is_some_and(|statement| statement.outcome.recorded());
            if !recorded {
                problems.push(format!(
                    "declared convert refusal {}: receipt {receipt} is no statement with a recorded source result",
                    group.id
                ));
            }
        }
        for reference in &group.statements {
            let exact = outcomes.get(reference.as_str()).is_some_and(|statement| {
                statement.outcome == StatementOutcome::Refused
                    && statement.codes == [group.refusal.clone()]
                    && statement.refused == [group.construct.clone()]
            });
            match exact {
                true => {
                    refused.insert(reference);
                }
                false => problems.push(format!(
                    "declared convert refusal {}: {reference} is no recorded statement convert refused with {} on {} alone",
                    group.id, group.refusal, group.construct
                )),
            }
        }
    }
    match problems.is_empty() {
        true => Ok(refused),
        false => Err(problems),
    }
}

/// `statements` with each rejection verify kept refused only for valid cases of its file credited back as a matching rejection where every one of those cases is in `refused`, the statements of signed declared convert-refusal groups, and the references credited.
pub(crate) fn credit_rejections(
    statements: &[RecordedStatement],
    refused: &BTreeSet<&str>,
) -> (Vec<RecordedStatement>, BTreeSet<String>) {
    let by_reference: BTreeMap<&str, &RecordedStatement> = statements
        .iter()
        .map(|statement| (statement.reference.as_str(), statement))
        .collect();
    let mut credited: BTreeSet<String> = BTreeSet::new();
    let statements: Vec<RecordedStatement> = statements
        .iter()
        .map(|statement| {
            let mut statement = statement.clone();
            if creditable(&statement, refused, &by_reference) {
                statement.outcome = StatementOutcome::MatchingRejection;
                credited.insert(statement.reference.clone());
            }
            statement
        })
        .collect();
    (statements, credited)
}

/// Whether `statement` is a rejection verify kept refused only for valid cases of its file, each of them in `refused`.
fn creditable(
    statement: &RecordedStatement,
    refused: &BTreeSet<&str>,
    by_reference: &BTreeMap<&str, &RecordedStatement>,
) -> bool {
    statement.outcome == StatementOutcome::Refused
        && !statement.rejection_siblings.is_empty()
        && !refused.contains(statement.reference.as_str())
        && statement
            .rejection_siblings
            .iter()
            .all(|sibling| blocking_sibling(statement, sibling, refused, by_reference))
}

/// Whether `sibling` is a recorded valid case of `rejection`'s file, refused on one of the rejection's keys and in `refused`.
fn blocking_sibling(
    rejection: &RecordedStatement,
    sibling: &str,
    refused: &BTreeSet<&str>,
    by_reference: &BTreeMap<&str, &RecordedStatement>,
) -> bool {
    let Some(recorded) = by_reference.get(sibling) else {
        return false;
    };
    refused.contains(sibling)
        && case_file(sibling) == case_file(&rejection.reference)
        && recorded
            .refused
            .iter()
            .any(|key| rejection.refused.contains(key))
}

/// The case file of a statement reference, the part before `#`.
fn case_file(reference: &str) -> &str {
    reference
        .split_once('#')
        .map_or(reference, |(file, _)| file)
}

/// The problem naming an unmapped construct and the statements using it.
fn unmapped(construct: &str, references: &[&str]) -> String {
    format!(
        "unmapped construct {construct} in {} statements, such as {}: link it to forms or list it \
         under no_form",
        references.len(),
        references.first().copied().unwrap_or_default()
    )
}

/// The cited and shell forms of the links file by each statement reference their required obligations cite.
fn cited_cases(files: &ResultsFiles) -> BTreeMap<&str, BTreeSet<String>> {
    let mut forms: BTreeSet<&str> = cited_forms(&files.links);
    forms.extend(shell_forms(&files.links));
    let mut cases: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for obligation in &files.obligations {
        if !obligation.required || !forms.contains(obligation.form.as_str()) {
            continue;
        }
        for case in &obligation.cases {
            let reference = case.strip_prefix(OBLIGATION_CASES_PREFIX).unwrap_or(case);
            cases
                .entry(reference)
                .or_default()
                .insert(obligation.form.clone());
        }
    }
    cases
}

/// The forms declaring an effect obligation, which only effect statements count for.
fn effect_forms(files: &ResultsFiles) -> BTreeSet<&str> {
    files
        .obligations
        .iter()
        .filter(|obligation| obligation.kind == ObligationKind::Effect)
        .map(|obligation| obligation.form.as_str())
        .collect()
}

/// The forms each statement counts for: an uncredited one none, a refused one only for the forms its refusal names, a refused or differing one also for its shells when no other form it names takes it, any other for its forms other than shells, and a cited case also for the cited and shell forms its obligations name unless its refusal names other forms; a statement `charged` names counts only for the forms charged to it; and an unproven one whose receipt records an environment fault only for the function forms its calls name, when they name any.
pub(crate) fn link_all<'a>(
    statements: &'a [RecordedStatement],
    (functions, charged): (&FunctionIndex, &BTreeMap<&str, BTreeSet<String>>),
    files: &ResultsFiles,
) -> Result<Links<'a>, Vec<String>> {
    let cited = cited_cases(files);
    let shells = shell_forms(&files.links);
    let effect_forms = effect_forms(files);
    let uncredited = uncredited_cases(&files.links);
    let mut links: Links = BTreeMap::new();
    let mut unaccounted: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for statement in statements {
        let linked = link_statement(statement, functions, &files.links);
        for construct in linked.unaccounted {
            unaccounted
                .entry(construct)
                .or_default()
                .push(&statement.reference);
        }
        let refused = statement.outcome.refused();
        let pending = !statement.outcome.recorded();
        let mut forms = match (refused, statement.outcome) {
            _ if pending => linked.forms.union(&linked.refused_forms).cloned().collect(),
            (true, _) => linked.refused_forms,
            (false, StatementOutcome::Differs) => linked.carried,
            (false, _) => linked.credited,
        };
        let counts =
            |form: &String| statement.effect.is_some() || !effect_forms.contains(form.as_str());
        if (refused || statement.outcome == StatementOutcome::Differs) && !forms.iter().any(counts)
        {
            forms.extend(
                linked
                    .forms
                    .iter()
                    .filter(|form| shells.contains(form.as_str()))
                    .cloned(),
            );
        }
        if uncredited.contains_key(statement.reference.as_str()) {
            forms.clear();
        } else if !refused || linked.whole_refusal {
            forms.extend(
                cited
                    .get(statement.reference.as_str())
                    .into_iter()
                    .flatten()
                    .cloned(),
            );
        }
        if let Some(charged) = charged.get(statement.reference.as_str()) {
            forms.retain(|form| charged.contains(form));
        }
        if statement.outcome == StatementOutcome::Unproven
            && statement.environment_fault.is_some()
            && !linked.called.is_empty()
        {
            forms.retain(|form| linked.called.contains(form));
        }
        if links.insert(&statement.reference, forms).is_some() {
            return Err(vec![format!(
                "statement {} listed twice",
                statement.reference
            )]);
        }
    }
    let problems: Vec<String> = unaccounted
        .iter()
        .map(|(construct, references)| unmapped(construct, references))
        .collect();
    match problems.is_empty() {
        true => Ok(links),
        false => Err(problems),
    }
}

/// Every catalogued form's result, or each signed-off not-translatable form a statement matches.
pub(crate) fn form_results(
    coverage: &SyntaxCoverage,
    files: &ResultsFiles,
    (statements, links, accepted): (&[RecordedStatement], &Links, &BTreeSet<&str>),
    (states, scoped): (
        &BTreeMap<String, ObligationState>,
        &BTreeMap<&str, BTreeSet<&str>>,
    ),
) -> Result<Vec<FormResult>, Vec<String>> {
    let mut unmet: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut declared: BTreeSet<&str> = BTreeSet::new();
    let mut refusing: BTreeSet<&str> = BTreeSet::new();
    let effect_forms = effect_forms(files);
    for obligation in files
        .obligations
        .iter()
        .filter(|obligation| obligation.required)
    {
        declared.insert(obligation.form.as_str());
        if states.get(&obligation.id) == Some(&ObligationState::DeclaredRefusal) {
            refusing.insert(obligation.form.as_str());
            continue;
        }
        if !matches!(
            states.get(&obligation.id),
            Some(ObligationState::Met | ObligationState::Uncredited)
        ) {
            unmet
                .entry(obligation.form.as_str())
                .or_default()
                .push(obligation.id.clone());
        }
    }
    let exempt = exempt_forms(&files.distinct_exemptions, &files.review);
    for form in files
        .undistinct
        .iter()
        .filter(|form| !exempt.contains(form.as_str()))
    {
        unmet
            .entry(form.as_str())
            .or_default()
            .push(format!("{form}{DISTINCT_ARGUMENTS_SUFFIX}"));
    }
    let mut linked: BTreeMap<&str, Vec<&RecordedStatement>> = BTreeMap::new();
    for statement in statements {
        let forms = links.get(statement.reference.as_str());
        for form in forms.into_iter().flatten() {
            linked.entry(form).or_default().push(statement);
        }
    }
    let listed = listed_forms(files);
    let mut problems: Vec<String> = Vec::new();
    let mut results: Vec<FormResult> = Vec::new();
    for (id, family) in catalogued_forms(coverage, None) {
        let effect_form = effect_forms.contains(id);
        let statements: Vec<&RecordedStatement> = linked
            .get(id)
            .into_iter()
            .flatten()
            .copied()
            .filter(|statement| !effect_form || statement.effect.is_some())
            .filter(|statement| {
                scoped
                    .get(statement.reference.as_str())
                    .is_none_or(|forms| forms.contains(id))
            })
            .collect();
        let statements: &[&RecordedStatement] = &statements;
        let is_listed = listed.contains(id);
        let matching = statements
            .iter()
            .find(|statement| statement.outcome.matches());
        if let Some(matching) = matching.filter(|_| is_listed) {
            problems.push(format!(
                "{id} is listed as not translatable, but {} translates with matching results",
                matching.reference
            ));
        }
        let unmet_here = unmet.get(id).cloned().unwrap_or_default();
        results.push(form_result(
            (id, family),
            is_listed,
            (statements, accepted),
            (unmet_here, declared.contains(id), refusing.contains(id)),
        ));
    }
    match problems.is_empty() {
        true => Ok(results),
        false => Err(problems),
    }
}

/// Forms with no matching, refused or pending statement: the capture queue, and the effect-receipt gap.
fn needing_forms(forms: &[FormResult]) -> (Vec<String>, Vec<String>) {
    let rank = |family: &str| QUERY_FAMILIES.iter().position(|name| *name == family);
    let mut needing: Vec<&FormResult> = forms
        .iter()
        .filter(|form| {
            matches!(
                form.state,
                ResultState::Unmeasured | ResultState::SyntaxOnly
            )
        })
        .collect();
    needing.sort_by_key(|form| (rank(&form.family), form.id.as_str()));
    let (queue, effect): (Vec<&FormResult>, Vec<&FormResult>) = needing
        .into_iter()
        .partition(|form| rank(&form.family).is_some());
    let ids = |forms: Vec<&FormResult>| forms.into_iter().map(|form| form.id.clone()).collect();
    (ids(queue), ids(effect))
}

/// The references of `statements` that pass `keep`.
fn references(
    statements: &[RecordedStatement],
    keep: impl Fn(&RecordedStatement) -> bool,
) -> Vec<String> {
    statements
        .iter()
        .filter(|statement| keep(statement))
        .map(|statement| statement.reference.clone())
        .collect()
}

/// The report over the linked statements and the forms' results.
pub(crate) fn assemble(
    files: &ResultsFiles,
    functions: FunctionIndex,
    (statements, links): (&[RecordedStatement], &Links),
    (form_results, obligation_states, accepted): (
        Vec<FormResult>,
        BTreeMap<String, ObligationState>,
        BTreeSet<&str>,
    ),
) -> ResultsReport {
    let mut obligations = ObligationTally::default();
    for state in obligation_states.values() {
        obligations.declared += 1;
        *match state {
            ObligationState::Met => &mut obligations.met,
            ObligationState::Unmet => &mut obligations.unmet,
            ObligationState::Held => &mut obligations.held,
            ObligationState::Unmeasured => &mut obligations.unmeasured,
            ObligationState::Uncredited => &mut obligations.uncredited,
            ObligationState::DeclaredRefusal => &mut obligations.declared_refusal,
        } += 1;
    }
    obligations.proved_by_rejection = proved_by_rejection(files, statements, &obligation_states);
    let uncredited = uncredited_cases(&files.links);
    let with_forms: BTreeSet<&str> = links
        .iter()
        .filter(|(reference, forms)| !forms.is_empty() || uncredited.contains_key(*reference))
        .map(|(reference, _)| *reference)
        .collect();
    let subjects: Vec<(String, bool)> = subjects(files, &functions.sha256);
    let named = |current: bool| -> Vec<String> {
        subjects
            .iter()
            .filter(|(_, signed)| *signed == current)
            .map(|(subject, _)| subject.clone())
            .collect()
    };
    let (mut forms, families) = family_tallies(&form_results);
    forms.uncredited_cases = uncredited.len();
    let (capture_forms, effect_receipt_forms) = needing_forms(&form_results);
    let mut ambiguous: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut unfitted: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for statement in statements {
        let (two, none) = arity_findings(statement, &functions, &files.links);
        for (found, calls) in [(&mut ambiguous, two), (&mut unfitted, none)] {
            if !calls.is_empty() {
                found.insert(statement.reference.clone(), calls);
            }
        }
    }
    ResultsReport {
        forms,
        families,
        statements: statement_tally(statements, &with_forms),
        signed_off: named(true),
        unsigned: named(false),
        not_translatable: files.not_translatable.groups.clone(),
        worklist: worklist(statements, links, &form_results),
        capture_forms,
        effect_receipt_forms,
        capture_statements: references(statements, |statement| {
            statement.outcome == StatementOutcome::UnrecordedTranslates
        }),
        unlinked_statements: references(statements, |statement| {
            statement.outcome.recorded() && !with_forms.contains(statement.reference.as_str())
        }),
        function_links_sha256: functions.sha256,
        policy_sha256: files.policy_sha256.clone(),
        statement_outcomes: statements
            .iter()
            .map(|statement| (statement.reference.clone(), statement.outcome))
            .collect(),
        form_results,
        obligations,
        held: reasons(&files.obligations, |obligation| obligation.held.as_ref()),
        unmeasured: reasons(&files.obligations, |obligation| {
            obligation.reason.as_ref().filter(|_| !obligation.required)
        }),
        uncited_cases: uncited_cases(&files.obligations, statements),
        retired_obligations: files.retired.clone(),
        declared_refusals: accepted.into_iter().map(str::to_owned).collect(),
        declared_convert_refusals: BTreeSet::new(),
        credited_rejections: BTreeSet::new(),
        unreached_citations: Vec::new(),
        cited_form_citations: Vec::new(),
        setup_key_citations: Vec::new(),
        no_overload_citations: no_overload_citations(&files.obligations, statements, &files.links),
        corrected_forms: files.corrected_forms.clone(),
        rule_changes: files.rule_changes.clone(),
        retired_statements: files.retired_statements.clone(),
        unsigned_signoffs: files.unsigned_signoffs.iter().cloned().collect(),
        ambiguous_calls: ambiguous,
        unfitted_calls: unfitted,
        obligation_states,
        uncredited_cases: uncredited
            .into_iter()
            .map(|(case, reason)| (case.to_owned(), reason))
            .collect(),
    }
}

/// Each obligation `pick` gives a reason for, by id.
fn reasons(
    obligations: &[TranslationObligation],
    pick: fn(&TranslationObligation) -> Option<&String>,
) -> BTreeMap<String, String> {
    obligations
        .iter()
        .filter_map(|obligation| reason(obligation, pick))
        .collect()
}

/// The obligation's id and the reason `pick` gives, if any.
fn reason(
    obligation: &TranslationObligation,
    pick: fn(&TranslationObligation) -> Option<&String>,
) -> Option<(String, String)> {
    pick(obligation).map(|why| (obligation.id.clone(), why.clone()))
}

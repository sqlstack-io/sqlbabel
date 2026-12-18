use std::collections::BTreeMap;

use crate::check::tests::helpers::sha256;
use crate::results::main::diff_results::diff_results;
use crate::results::models::{
    CorrectedForm, ObligationState, ResultState, ResultsBaseline, RuleChange, StatementOutcome,
};
use crate::results::tests::helpers::{
    COUNT_IF_CASE, DIVERGED, DIVERGENCE, baseline, convert_refused, convert_refused_baseline,
    convert_refused_diff, convert_refused_signoff, declared, declared_diff, declared_signoff,
    form_state_diff,
};
use crate::results::tests::test_types::{
    BothRulesDiffTestCase, ConvertRefusalDiffTestCase, CorrectedFormDiffTestCase,
    DeclaredDiffTestCase, DeclaredFormTestCase, DeclaredListingTestCase,
    DeclaredObligationDiffTestCase, DiffTestCase, FormStateDiffTestCase, MeasuredSide,
    MovedStatementTestCase, NotTranslatableDiffTestCase, RetiredStatementDiffTestCase,
    RuleChangeDiffTestCase, UnreachedListTestCase,
};

#[test]
fn given_a_changed_statement_when_diffing_then_only_drops_from_matching_and_new_differs_regress() {
    let test_cases = [
        DiffTestCase {
            description: "a new opt-in must not replace an exact result",
            base: Some(StatementOutcome::Matching),
            head: Some(StatementOutcome::MatchingWithOptIn),
            expected_regression: true,
        },
        DiffTestCase {
            description: "losing a previously measured opt-in is also a regression",
            base: Some(StatementOutcome::MatchingWithOptIn),
            head: Some(StatementOutcome::Refused),
            expected_regression: true,
        },
        DiffTestCase {
            description: "matching to refused",
            base: Some(StatementOutcome::Matching),
            head: Some(StatementOutcome::Refused),
            expected_regression: true,
        },
        DiffTestCase {
            description: "a matching error to syntax only",
            base: Some(StatementOutcome::MatchingError),
            head: Some(StatementOutcome::ShapeOnly),
            expected_regression: true,
        },
        DiffTestCase {
            description: "a matching statement removed",
            base: Some(StatementOutcome::Matching),
            head: None,
            expected_regression: true,
        },
        DiffTestCase {
            description: "refused to differs",
            base: Some(StatementOutcome::Refused),
            head: Some(StatementOutcome::Differs),
            expected_regression: true,
        },
        DiffTestCase {
            description: "matching to a matching error stays matching",
            base: Some(StatementOutcome::Matching),
            head: Some(StatementOutcome::MatchingError),
            expected_regression: false,
        },
        DiffTestCase {
            description: "exact rows to rows only within a float tolerance",
            base: Some(StatementOutcome::Matching),
            head: Some(StatementOutcome::MatchingWithinUlps),
            expected_regression: true,
        },
        DiffTestCase {
            description: "rows within a float tolerance to exact rows improves",
            base: Some(StatementOutcome::MatchingWithinUlps),
            head: Some(StatementOutcome::Matching),
            expected_regression: false,
        },
        DiffTestCase {
            description: "refused to matching improves",
            base: Some(StatementOutcome::Refused),
            head: Some(StatementOutcome::Matching),
            expected_regression: false,
        },
        DiffTestCase {
            description: "a new refused statement",
            base: None,
            head: Some(StatementOutcome::Refused),
            expected_regression: false,
        },
    ];
    for test_case in test_cases {
        let diff = diff_results(
            &baseline(test_case.base),
            &baseline(test_case.head),
            &BTreeMap::new(),
        );

        assert_eq!(
            !diff.regressions.is_empty(),
            test_case.expected_regression,
            "{}",
            test_case.description
        );
        assert_eq!(
            diff.regressions.len() + diff.changes.len(),
            1,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_form_matching_with_declared_refusals_when_diffing_then_only_exact_matching_enters_it_and_leaving_it_for_anything_but_matching_regresses()
 {
    let test_cases = [
        FormStateDiffTestCase {
            description: "matching to matching only with signed declared refusals",
            base: ResultState::Matching,
            head: ResultState::MatchingWithDeclaredRefusals,
            expected_regression: false,
        },
        FormStateDiffTestCase {
            description: "exact rows within a float tolerance to matching only with declared refusals",
            base: ResultState::MatchingWithinUlps,
            head: ResultState::MatchingWithDeclaredRefusals,
            expected_regression: true,
        },
        FormStateDiffTestCase {
            description: "declared refusals no longer signed off",
            base: ResultState::MatchingWithDeclaredRefusals,
            head: ResultState::Refused,
            expected_regression: true,
        },
        FormStateDiffTestCase {
            description: "declared refusals that now match",
            base: ResultState::MatchingWithDeclaredRefusals,
            head: ResultState::Matching,
            expected_regression: false,
        },
        FormStateDiffTestCase {
            description: "exact apart from declared refusals to within ULPs",
            base: ResultState::MatchingWithDeclaredRefusals,
            head: ResultState::MatchingWithinUlps,
            expected_regression: true,
        },
        FormStateDiffTestCase {
            description: "a refused form whose raises are signed off",
            base: ResultState::Refused,
            head: ResultState::MatchingWithDeclaredRefusals,
            expected_regression: false,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            form_state_diff(test_case.base, test_case.head),
            (test_case.expected_regression, 1),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_statement_leaving_matching_when_diffing_then_only_its_signed_groups_exact_raise_is_declared()
 {
    let code = || vec![format!("divergence:{DIVERGENCE}")];
    let raised = || (StatementOutcome::DeclaredDivergence, code());
    let test_cases = [
        DeclaredDiffTestCase {
            description: "a signed group lists it and it raises exactly that divergence",
            head: raised(),
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: declared_signoff(DIVERGENCE, &[DIVERGED]),
            expected_declared: true,
        },
        DeclaredDiffTestCase {
            description: "no group lists the raise",
            head: raised(),
            declared: String::new(),
            review: String::new(),
            expected_declared: false,
        },
        DeclaredDiffTestCase {
            description: "the group lists it but no reviewer signed",
            head: raised(),
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: String::new(),
            expected_declared: false,
        },
        DeclaredDiffTestCase {
            description: "the sign-off is of other group content, so it no longer verifies",
            head: raised(),
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: declared_signoff("another_divergence", &[DIVERGED]),
            expected_declared: false,
        },
        DeclaredDiffTestCase {
            description: "an unlisted refusal at convert time",
            head: (StatementOutcome::Refused, Vec::new()),
            declared: String::new(),
            review: String::new(),
            expected_declared: false,
        },
    ];
    for test_case in test_cases {
        let diff = declared_diff(
            Some(StatementOutcome::Matching),
            test_case.head,
            (&test_case.declared, &test_case.review),
        )
        .expect(test_case.description);
        let statement = |lines: &[String]| {
            lines
                .iter()
                .filter(|line| line.starts_with(&format!("statement {DIVERGED}:")))
                .count()
        };

        assert_eq!(
            (statement(&diff.declared), statement(&diff.regressions)),
            match test_case.expected_declared {
                true => (1, 0),
                false => (0, 1),
            },
            "{}: {diff:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_statement_leaving_matching_for_a_convert_refusal_when_diffing_then_only_its_signed_groups_exact_refusal_with_a_recorded_receipt_is_declared_with_its_obligation()
 {
    use StatementOutcome::{Differs, Matching, Refused};
    const CODE: &str = "SBL0003";
    const KEY: &str = "fn:COUNT_IF";
    const RECEIPT: &str = "translation/functions/count-if.toml#t070";
    const OTHER: &str = "translation/functions/count-if.toml#t071";
    let declared = convert_refused((CODE, KEY), &[RECEIPT], &[DIVERGED]);
    let review = convert_refused_signoff((CODE, KEY), &[RECEIPT], &[DIVERGED]);
    let refused = |code: &'static str, construct: &'static str| {
        vec![
            (DIVERGED, Refused, code, construct),
            (RECEIPT, Matching, "", ""),
        ]
    };
    let test_cases = [
        ConvertRefusalDiffTestCase {
            description: "a signed group lists it and convert refused it with exactly the group's code and construct",
            cited: &[DIVERGED],
            head: refused(CODE, KEY),
            declared: declared.clone(),
            review: review.clone(),
            expected_counts: Some((1, 0, 0)),
            expected_problem: "",
        },
        ConvertRefusalDiffTestCase {
            description: "the group lists it but no reviewer signed",
            cited: &[DIVERGED],
            head: refused(CODE, KEY),
            declared: declared.clone(),
            review: String::new(),
            expected_counts: Some((0, 1, 3)),
            expected_problem: "",
        },
        ConvertRefusalDiffTestCase {
            description: "no group lists the refusal",
            cited: &[DIVERGED],
            head: refused(CODE, KEY),
            declared: String::new(),
            review: String::new(),
            expected_counts: Some((0, 1, 3)),
            expected_problem: "",
        },
        ConvertRefusalDiffTestCase {
            description: "the sign-off is of other group content, so it no longer verifies",
            cited: &[DIVERGED],
            head: refused(CODE, KEY),
            declared: declared.clone(),
            review: convert_refused_signoff(("SBL0002", KEY), &[RECEIPT], &[DIVERGED]),
            expected_counts: Some((0, 1, 3)),
            expected_problem: "",
        },
        ConvertRefusalDiffTestCase {
            description: "convert refused it with another code than the signed group's",
            cited: &[DIVERGED],
            head: refused("SBL0002", KEY),
            declared: declared.clone(),
            review: review.clone(),
            expected_counts: None,
            expected_problem: "convert refused with SBL0003 on fn:COUNT_IF alone",
        },
        ConvertRefusalDiffTestCase {
            description: "convert refused it on another construct than the signed group's",
            cited: &[DIVERGED],
            head: refused(CODE, "fn:IFF"),
            declared: declared.clone(),
            review: review.clone(),
            expected_counts: None,
            expected_problem: "convert refused with SBL0003 on fn:COUNT_IF alone",
        },
        ConvertRefusalDiffTestCase {
            description: "a listed statement that matched now differs",
            cited: &[DIVERGED],
            head: vec![(DIVERGED, Differs, "", ""), (RECEIPT, Matching, "", "")],
            declared: declared.clone(),
            review: review.clone(),
            expected_counts: None,
            expected_problem: "convert refused with SBL0003 on fn:COUNT_IF alone",
        },
        ConvertRefusalDiffTestCase {
            description: "an unlisted statement that matched now differs, beside a signed group",
            cited: &[DIVERGED],
            head: vec![(DIVERGED, Differs, "", ""), (RECEIPT, Refused, CODE, KEY)],
            declared: convert_refused((CODE, KEY), &[COUNT_IF_CASE], &[RECEIPT]),
            review: convert_refused_signoff((CODE, KEY), &[COUNT_IF_CASE], &[RECEIPT]),
            expected_counts: Some((0, 1, 3)),
            expected_problem: "",
        },
        ConvertRefusalDiffTestCase {
            description: "the obligation also cites a refused case outside any signed group, so it lands unmet and regresses",
            cited: &[DIVERGED, OTHER],
            head: vec![
                (DIVERGED, Refused, CODE, KEY),
                (OTHER, Refused, CODE, KEY),
                (RECEIPT, Matching, "", ""),
            ],
            declared: declared.clone(),
            review: review.clone(),
            expected_counts: Some((1, 0, 3)),
            expected_problem: "",
        },
        ConvertRefusalDiffTestCase {
            description: "the group's receipt is not recorded",
            cited: &[DIVERGED],
            head: vec![(DIVERGED, Refused, CODE, KEY)],
            declared: declared.clone(),
            review: review.clone(),
            expected_counts: None,
            expected_problem: "is no statement with a recorded source result",
        },
    ];
    for test_case in test_cases {
        let diff = convert_refused_diff(
            &test_case.head,
            test_case.cited,
            (&test_case.declared, &test_case.review),
        );
        let statement = |lines: &[String]| {
            lines
                .iter()
                .filter(|line| line.starts_with(&format!("statement {DIVERGED}:")))
                .count()
        };

        let filed = diff.as_ref().map(|diff| {
            (
                statement(&diff.declared),
                statement(&diff.regressions),
                diff.regressions.len(),
            )
        });
        assert_eq!(
            filed.as_ref().ok().copied(),
            test_case.expected_counts,
            "{}: {diff:?}",
            test_case.description
        );
        assert!(
            diff.err()
                .unwrap_or_default()
                .contains(test_case.expected_problem),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_met_obligation_becoming_a_declared_refusal_when_diffing_then_only_one_whose_cases_left_matching_for_their_signed_group_in_the_change_is_excused()
 {
    use StatementOutcome::{Matching, Refused};
    const CODE: &str = "SBL0003";
    const KEY: &str = "fn:COUNT_IF";
    const RECEIPT: &str = "translation/functions/count-if.toml#t070";
    const MOVED: &str = "translation/functions/count-if.toml#t071";
    let refused = (Refused, CODE, KEY);
    let matching = (Matching, "", "");
    let statements = |diverged: (StatementOutcome, &'static str, &'static str),
                      moved: (StatementOutcome, &'static str, &'static str)| {
        vec![
            (DIVERGED, diverged.0, diverged.1, diverged.2),
            (MOVED, moved.0, moved.1, moved.2),
            (RECEIPT, Matching, "", ""),
        ]
    };
    let signed = |listed: &[&str]| {
        (
            convert_refused((CODE, KEY), &[RECEIPT], listed),
            convert_refused_signoff((CODE, KEY), &[RECEIPT], listed),
        )
    };
    let unsigned = || (String::new(), String::new());
    let test_cases = [
        DeclaredObligationDiffTestCase {
            description: "its cited case left matching for its signed group in this change",
            base: (statements(matching, matching), &[DIVERGED], unsigned()),
            head: (
                statements(refused, matching),
                &[DIVERGED],
                signed(&[DIVERGED]),
            ),
            expected_regresses: false,
        },
        DeclaredObligationDiffTestCase {
            description: "it was moved from a matching case to one its signed group already refused, and no statement changed",
            base: (
                statements(refused, matching),
                &[COUNT_IF_CASE],
                signed(&[DIVERGED]),
            ),
            head: (
                statements(refused, matching),
                &[DIVERGED],
                signed(&[DIVERGED]),
            ),
            expected_regresses: true,
        },
        DeclaredObligationDiffTestCase {
            description: "it cites a case that left matching for its signed group beside one the group already refused",
            base: (statements(refused, matching), &[MOVED], signed(&[DIVERGED])),
            head: (
                statements(refused, refused),
                &[MOVED, DIVERGED],
                signed(&[DIVERGED, MOVED]),
            ),
            expected_regresses: true,
        },
        DeclaredObligationDiffTestCase {
            description: "both its cited cases left matching for their signed group in this change",
            base: (
                statements(matching, matching),
                &[MOVED, DIVERGED],
                unsigned(),
            ),
            head: (
                statements(refused, refused),
                &[MOVED, DIVERGED],
                signed(&[DIVERGED, MOVED]),
            ),
            expected_regresses: false,
        },
    ];
    for test_case in test_cases {
        let measured = |(statements, cited, files): &MeasuredSide| {
            convert_refused_baseline(statements, cited, (&files.0, &files.1))
                .expect(test_case.description)
        };

        let diff = diff_results(
            &measured(&test_case.base),
            &measured(&test_case.head),
            &BTreeMap::new(),
        );

        let obligation = diff
            .regressions
            .iter()
            .any(|line| line.starts_with("obligation sf.functions.count-if.t001:"));
        assert_eq!(
            obligation, test_case.expected_regresses,
            "{}: {diff:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_head_listing_a_statement_as_declared_when_diffing_then_only_its_raise_is_filed_as_declared()
 {
    let test_cases = [
        DeclaredListingTestCase {
            description: "it raised its declared divergence",
            head: StatementOutcome::DeclaredDivergence,
            expected_counts: (0, 1),
        },
        DeclaredListingTestCase {
            description: "it was refused at convert time instead",
            head: StatementOutcome::Refused,
            expected_counts: (1, 0),
        },
    ];
    for test_case in test_cases {
        let head = ResultsBaseline {
            declared_refusals: ["f.toml#c".to_owned()].into(),
            ..baseline(Some(test_case.head))
        };

        let diff = diff_results(
            &baseline(Some(StatementOutcome::Matching)),
            &head,
            &BTreeMap::new(),
        );

        assert_eq!(
            (diff.regressions.len(), diff.declared.len()),
            test_case.expected_counts,
            "{}: {diff:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_matching_form_whose_statement_raises_a_declared_divergence_when_diffing_then_only_a_signed_group_naming_it_keeps_the_form_from_regressing()
 {
    let code = || vec![format!("divergence:{DIVERGENCE}")];
    let raised = || (StatementOutcome::DeclaredDivergence, code());
    let test_cases = [
        DeclaredFormTestCase {
            description: "a new statement raising its signed group's divergence",
            base: None,
            head: raised(),
            files: (
                declared(DIVERGENCE, &[DIVERGED]),
                declared_signoff(DIVERGENCE, &[DIVERGED]),
            ),
            expected_form_regressions: Ok(0),
        },
        DeclaredFormTestCase {
            description: "a matching statement leaving for its signed group's divergence",
            base: Some(StatementOutcome::Matching),
            head: raised(),
            files: (
                declared(DIVERGENCE, &[DIVERGED]),
                declared_signoff(DIVERGENCE, &[DIVERGED]),
            ),
            expected_form_regressions: Ok(0),
        },
        DeclaredFormTestCase {
            description: "a new raise in a group no reviewer signed",
            base: None,
            head: raised(),
            files: (declared(DIVERGENCE, &[DIVERGED]), String::new()),
            expected_form_regressions: Ok(1),
        },
        DeclaredFormTestCase {
            description: "a new raise no group lists",
            base: None,
            head: raised(),
            files: (String::new(), String::new()),
            expected_form_regressions: Ok(1),
        },
        DeclaredFormTestCase {
            description: "a signed group naming another divergence than the one raised",
            base: None,
            head: raised(),
            files: (
                declared("another_divergence", &[DIVERGED]),
                declared_signoff("another_divergence", &[DIVERGED]),
            ),
            expected_form_regressions: Err(()),
        },
    ];
    for test_case in test_cases {
        let form_regressions = declared_diff(
            test_case.base,
            test_case.head,
            (&test_case.files.0, &test_case.files.1),
        )
        .map(|diff| {
            diff.regressions
                .iter()
                .filter(|line| line.starts_with("form "))
                .count()
        })
        .map_err(|_| ());

        assert_eq!(
            form_regressions, test_case.expected_form_regressions,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_listed_unreached_citations_when_diffing_then_the_list_may_only_shrink() {
    let listed = |entries: Option<&[&str]>| ResultsBaseline {
        unreached_citations: entries
            .map(|entries| entries.iter().map(|entry| (*entry).to_owned()).collect()),
        ..ResultsBaseline::default()
    };
    let test_cases = [
        UnreachedListTestCase {
            description: "an entry added since the target regresses",
            base: listed(Some(&["o.t001 a"])),
            head: listed(Some(&["o.t001 a", "o.t002 b"])),
            expected_counts: (1, 0),
        },
        UnreachedListTestCase {
            description: "an entry dropped since the target is a change, never a regression",
            base: listed(Some(&["o.t001 a", "o.t002 b"])),
            head: listed(Some(&["o.t001 a"])),
            expected_counts: (0, 1),
        },
        UnreachedListTestCase {
            description: "a target that predates the list allows the first one",
            base: listed(None),
            head: listed(Some(&["o.t001 a"])),
            expected_counts: (0, 0),
        },
    ];
    for test_case in test_cases {
        let diff = diff_results(&test_case.base, &test_case.head, &BTreeMap::new());
        assert_eq!(
            (diff.regressions.len(), diff.changes.len()),
            test_case.expected_counts,
            "{}: {diff:?}",
            test_case.description
        );
    }
}

#[test]
fn given_listed_unsigned_signoffs_when_diffing_then_the_list_may_only_shrink() {
    let listed = |entries: Option<&[&str]>| ResultsBaseline {
        unsigned_signoffs: entries
            .map(|entries| entries.iter().map(|entry| (*entry).to_owned()).collect()),
        ..ResultsBaseline::default()
    };
    let test_cases = [
        UnreachedListTestCase {
            description: "adding an entry since the target regresses",
            base: listed(Some(&["form-links"])),
            head: listed(Some(&["form-links", "function-links"])),
            expected_counts: (1, 0),
        },
        UnreachedListTestCase {
            description: "an entry dropped since the target is a change, never a regression",
            base: listed(Some(&["form-links", "function-links"])),
            head: listed(Some(&["form-links"])),
            expected_counts: (0, 1),
        },
        UnreachedListTestCase {
            description: "a target that predates the list allows the first one",
            base: listed(None),
            head: listed(Some(&["form-links"])),
            expected_counts: (0, 0),
        },
    ];
    for test_case in test_cases {
        let diff = diff_results(&test_case.base, &test_case.head, &BTreeMap::new());
        assert_eq!(
            (diff.regressions.len(), diff.changes.len()),
            test_case.expected_counts,
            "{}: {diff:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_form_leaving_matching_when_diffing_then_only_a_listed_unreached_citation_of_its_own_excuses_it()
 {
    let state =
        |form_state: ResultState, met: ObligationState, listed: Option<&str>| ResultsBaseline {
            forms: [("f.a".to_owned(), form_state)].into(),
            obligations: [("f.a.t001".to_owned(), met)].into(),
            unreached_citations: listed.map(|citation| [citation.to_owned()].into()),
            ..ResultsBaseline::default()
        };
    let test_cases = [
        UnreachedListTestCase {
            description: "the form and its obligation go unmet for a citation the head lists: two changes",
            base: state(ResultState::Matching, ObligationState::Met, None),
            head: state(
                ResultState::UnmetObligations,
                ObligationState::Unmet,
                Some("f.a.t001 cases/a.toml#h001"),
            ),
            expected_counts: (0, 2),
        },
        UnreachedListTestCase {
            description: "the same drop without the listing regresses the form and its obligation",
            base: state(ResultState::Matching, ObligationState::Met, None),
            head: state(
                ResultState::UnmetObligations,
                ObligationState::Unmet,
                Some(""),
            ),
            expected_counts: (2, 0),
        },
        UnreachedListTestCase {
            description: "an obligation added unmet beside a listed citation is its own change, and the form's drop regresses",
            base: state(ResultState::Matching, ObligationState::Met, None),
            head: ResultsBaseline {
                obligations: [
                    ("f.a.t001".to_owned(), ObligationState::Unmet),
                    ("f.a.t002".to_owned(), ObligationState::Unmet),
                ]
                .into(),
                ..state(
                    ResultState::UnmetObligations,
                    ObligationState::Unmet,
                    Some("f.a.t001 cases/a.toml#h001"),
                )
            },
            expected_counts: (1, 2),
        },
        UnreachedListTestCase {
            description: "a listed citation of another form excuses nothing",
            base: state(ResultState::Matching, ObligationState::Met, None),
            head: state(
                ResultState::UnmetObligations,
                ObligationState::Unmet,
                Some("f.ab.t001 cases/a.toml#h001"),
            ),
            expected_counts: (2, 0),
        },
    ];
    for test_case in test_cases {
        let diff = diff_results(&test_case.base, &test_case.head, &BTreeMap::new());
        assert_eq!(
            (diff.regressions.len(), diff.changes.len()),
            test_case.expected_counts,
            "{}: {diff:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_listed_move_when_diffing_then_it_reads_the_new_key_as_the_old_only_when_every_rule_holds()
 {
    use StatementOutcome::{Matching, Refused};
    let test_cases = [
        MovedStatementTestCase {
            description: "the old key gone, the new one recorded with its outcome: one change",
            base: &[("old#t001", Matching)],
            head: &[("new#t001", Matching)],
            expected_counts: (0, 1),
            expected_reason: "",
        },
        MovedStatementTestCase {
            description: "the head still records the old key",
            base: &[("old#t001", Matching)],
            head: &[("old#t001", Matching), ("new#t001", Matching)],
            expected_counts: (1, 1),
            expected_reason: "the head still records the old key",
        },
        MovedStatementTestCase {
            description: "the head does not record the new key, so the old one's drop regresses too",
            base: &[("old#t001", Matching)],
            head: &[],
            expected_counts: (2, 0),
            expected_reason: "the head does not record the new key",
        },
        MovedStatementTestCase {
            description: "the head records the new key refused",
            base: &[("old#t001", Matching)],
            head: &[("new#t001", Refused)],
            expected_counts: (2, 1),
            expected_reason: "the head records the new key with another outcome",
        },
        MovedStatementTestCase {
            description: "the base already records the new key",
            base: &[("old#t001", Matching), ("new#t001", Matching)],
            head: &[("new#t001", Matching)],
            expected_counts: (2, 0),
            expected_reason: "the base already records the new key",
        },
        MovedStatementTestCase {
            description: "a base without the old key, such as one re-recorded, leaves the entry inert",
            base: &[("new#t001", Matching)],
            head: &[("new#t001", Matching)],
            expected_counts: (0, 0),
            expected_reason: "",
        },
    ];
    let moved = BTreeMap::from([("old#t001".to_owned(), "new#t001".to_owned())]);
    let statements = |listed: &[(&str, StatementOutcome)]| ResultsBaseline {
        statements: listed
            .iter()
            .map(|(key, outcome)| ((*key).to_owned(), *outcome))
            .collect(),
        ..ResultsBaseline::default()
    };
    for test_case in test_cases {
        let diff = diff_results(
            &statements(test_case.base),
            &statements(test_case.head),
            &moved,
        );
        assert_eq!(
            (diff.regressions.len(), diff.changes.len()),
            test_case.expected_counts,
            "{}: {diff:?}",
            test_case.description
        );
        assert!(
            diff.regressions
                .concat()
                .contains(test_case.expected_reason),
            "{}: {diff:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_signed_corrected_form_when_diffing_then_it_excuses_only_its_exact_move_to_a_fail_closed_state_and_reports_it_inert_once_the_base_moved()
 {
    use ResultState::{
        Differs, Matching, MatchingWithinUlps, NotTranslatable, Refused, Unmeasured,
        UnmetObligations,
    };
    let test_cases = [
        CorrectedFormDiffTestCase {
            description: "the listed move from matching to refused: one change",
            base_state: Matching,
            head_state: Refused,
            listed: (Matching, Refused),
            expected_counts: (0, 1, 0),
        },
        CorrectedFormDiffTestCase {
            description: "the listed move from matching to not translatable: one change",
            base_state: Matching,
            head_state: NotTranslatable,
            listed: (Matching, NotTranslatable),
            expected_counts: (0, 1, 0),
        },
        CorrectedFormDiffTestCase {
            description: "the listed move from matching to unmet obligations, a case of the form now refused: one change",
            base_state: Matching,
            head_state: UnmetObligations,
            listed: (Matching, UnmetObligations),
            expected_counts: (0, 1, 0),
        },
        CorrectedFormDiffTestCase {
            description: "the base records another state than the listed one: inert, and the drop regresses",
            base_state: MatchingWithinUlps,
            head_state: Refused,
            listed: (Matching, Refused),
            expected_counts: (1, 0, 1),
        },
        CorrectedFormDiffTestCase {
            description: "the head records another state than the listed one: the drop regresses and the entry fails",
            base_state: Matching,
            head_state: UnmetObligations,
            listed: (Matching, Refused),
            expected_counts: (2, 0, 0),
        },
        CorrectedFormDiffTestCase {
            description: "a listed head that differs is never excused",
            base_state: Matching,
            head_state: Differs,
            listed: (Matching, Differs),
            expected_counts: (1, 0, 0),
        },
        CorrectedFormDiffTestCase {
            description: "a listed head that is unmeasured is never excused",
            base_state: Matching,
            head_state: Unmeasured,
            listed: (Matching, Unmeasured),
            expected_counts: (1, 0, 0),
        },
        CorrectedFormDiffTestCase {
            description: "against a baseline already re-recorded: inert, nothing else",
            base_state: Refused,
            head_state: Refused,
            listed: (Matching, Refused),
            expected_counts: (0, 0, 1),
        },
        CorrectedFormDiffTestCase {
            description: "an inert entry whose form now matches fails, so a later fall back is never excused",
            base_state: Refused,
            head_state: Matching,
            listed: (Matching, Refused),
            expected_counts: (1, 1, 1),
        },
    ];
    for test_case in test_cases {
        let (listed_base, listed_head) = test_case.listed;
        let base = ResultsBaseline {
            forms: [("f.a".to_owned(), test_case.base_state)].into(),
            ..ResultsBaseline::default()
        };
        let head = ResultsBaseline {
            forms: [("f.a".to_owned(), test_case.head_state)].into(),
            corrected_forms: vec![CorrectedForm {
                form: "f.a".to_owned(),
                base: listed_base,
                head: listed_head,
                reason: "over-credited".to_owned(),
            }],
            ..ResultsBaseline::default()
        };

        let diff = diff_results(&base, &head, &BTreeMap::new());

        assert_eq!(
            (diff.regressions.len(), diff.changes.len(), diff.inert.len()),
            test_case.expected_counts,
            "{}: {diff:?}",
            test_case.description
        );
    }
}

#[test]
fn given_not_translatable_listings_when_diffing_then_only_a_new_one_excuses_a_drop_and_each_difference_is_a_change()
 {
    let test_cases = [
        NotTranslatableDiffTestCase {
            description: "a group signed at the head newly lists it: its move and its listing",
            base_state: ResultState::Matching,
            base_group: None,
            head_state: ResultState::NotTranslatable,
            head_group: Some("hosted"),
            expected_counts: (0, 2),
        },
        NotTranslatableDiffTestCase {
            description: "no signed group lists it at the head, as when its group is unsigned",
            base_state: ResultState::Matching,
            base_group: None,
            head_state: ResultState::NotTranslatable,
            head_group: None,
            expected_counts: (1, 0),
        },
        NotTranslatableDiffTestCase {
            description: "the group already listed it at the base",
            base_state: ResultState::Matching,
            base_group: Some("hosted"),
            head_state: ResultState::NotTranslatable,
            head_group: Some("hosted"),
            expected_counts: (1, 0),
        },
        NotTranslatableDiffTestCase {
            description: "a newly listed form leaving matching for refused",
            base_state: ResultState::Matching,
            base_group: None,
            head_state: ResultState::Refused,
            head_group: Some("hosted"),
            expected_counts: (1, 1),
        },
        NotTranslatableDiffTestCase {
            description: "a newly listed form that matched only within a float tolerance",
            base_state: ResultState::MatchingWithinUlps,
            base_group: None,
            head_state: ResultState::NotTranslatable,
            head_group: Some("hosted"),
            expected_counts: (1, 1),
        },
        NotTranslatableDiffTestCase {
            description: "a base that does not record the listing of an unchanged form",
            base_state: ResultState::NotTranslatable,
            base_group: None,
            head_state: ResultState::NotTranslatable,
            head_group: Some("hosted"),
            expected_counts: (0, 1),
        },
        NotTranslatableDiffTestCase {
            description: "an unchanged form whose listing moved to another group",
            base_state: ResultState::NotTranslatable,
            base_group: Some("hosted"),
            head_state: ResultState::NotTranslatable,
            head_group: Some("session"),
            expected_counts: (0, 1),
        },
    ];
    let measured = |state: ResultState, group: Option<&str>| ResultsBaseline {
        forms: [("f.a".to_owned(), state)].into(),
        not_translatable: group
            .map(|group| ("f.a".to_owned(), group.to_owned()))
            .into_iter()
            .collect(),
        ..ResultsBaseline::default()
    };
    for test_case in test_cases {
        let diff = diff_results(
            &measured(test_case.base_state, test_case.base_group),
            &measured(test_case.head_state, test_case.head_group),
            &BTreeMap::new(),
        );
        assert_eq!(
            (diff.regressions.len(), diff.changes.len()),
            test_case.expected_counts,
            "{}: {diff:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_new_not_translatable_listing_and_a_signed_corrected_form_in_one_diff_when_diffing_then_each_excuses_its_own_form_once()
 {
    use ResultState::{Matching, NotTranslatable, Refused};
    let test_cases = [
        BothRulesDiffTestCase {
            description: "both rules hold: one change per form, the form under both once, and one per new listing",
            listed_at_base: None,
            expected_counts: (0, 5, 0),
        },
        BothRulesDiffTestCase {
            description: "the group already listed f.listed at the base: only it regresses",
            listed_at_base: Some("hosted"),
            expected_counts: (1, 3, 0),
        },
    ];
    let corrected = |form: &str, head: ResultState| CorrectedForm {
        form: form.to_owned(),
        base: Matching,
        head,
        reason: "over-credited".to_owned(),
    };
    for test_case in test_cases {
        let base = ResultsBaseline {
            forms: [
                ("f.both".to_owned(), Matching),
                ("f.corrected".to_owned(), Matching),
                ("f.listed".to_owned(), Matching),
            ]
            .into(),
            not_translatable: test_case
                .listed_at_base
                .map(|group| ("f.listed".to_owned(), group.to_owned()))
                .into_iter()
                .collect(),
            ..ResultsBaseline::default()
        };
        let head = ResultsBaseline {
            forms: [
                ("f.both".to_owned(), NotTranslatable),
                ("f.corrected".to_owned(), Refused),
                ("f.listed".to_owned(), NotTranslatable),
            ]
            .into(),
            not_translatable: [
                ("f.both".to_owned(), "hosted".to_owned()),
                ("f.listed".to_owned(), "hosted".to_owned()),
            ]
            .into(),
            corrected_forms: vec![
                corrected("f.both", NotTranslatable),
                corrected("f.corrected", Refused),
            ],
            ..ResultsBaseline::default()
        };

        let diff = diff_results(&base, &head, &BTreeMap::new());

        assert_eq!(
            (diff.regressions.len(), diff.changes.len(), diff.inert.len()),
            test_case.expected_counts,
            "{}: {diff:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_signed_rule_change_when_diffing_then_it_excuses_only_its_exact_counted_move_between_the_baselines_it_names()
 {
    use ObligationState::{Met, Unmet};
    use ResultState::{Matching, MatchingWithDeclaredRefusals, Refused, UnmetObligations};
    use StatementOutcome::MatchingError;
    let test_cases = [
        RuleChangeDiffTestCase {
            description: "the named move: the form and the obligation are changes",
            base_obligation: Met,
            base_form: Matching,
            head_statement: MatchingError,
            head_form: UnmetObligations,
            head_obligation: Unmet,
            names_base: true,
            head_set_aside: &[],
            counts: (1, 1, 0),
            expected_counts: (0, 2, 0),
        },
        RuleChangeDiffTestCase {
            description: "the named move, where the head sets statements aside by signed convert-refusal groups: still only changes",
            base_obligation: Met,
            base_form: Matching,
            head_statement: MatchingError,
            head_form: UnmetObligations,
            head_obligation: Unmet,
            names_base: true,
            head_set_aside: &["b.toml#t001"],
            counts: (1, 1, 0),
            expected_counts: (0, 2, 0),
        },
        RuleChangeDiffTestCase {
            description: "an entry naming another base is inert and excuses nothing",
            base_obligation: Met,
            base_form: Matching,
            head_statement: MatchingError,
            head_form: UnmetObligations,
            head_obligation: Unmet,
            names_base: false,
            head_set_aside: &[],
            counts: (1, 1, 0),
            expected_counts: (2, 0, 1),
        },
        RuleChangeDiffTestCase {
            description: "a statement outcome changing, even for the better, breaks it",
            base_obligation: Met,
            base_form: Matching,
            head_statement: StatementOutcome::Matching,
            head_form: UnmetObligations,
            head_obligation: Unmet,
            names_base: true,
            head_set_aside: &[],
            counts: (1, 1, 0),
            expected_counts: (3, 1, 0),
        },
        RuleChangeDiffTestCase {
            description: "a count other than the measure's breaks it",
            base_obligation: Met,
            base_form: Matching,
            head_statement: MatchingError,
            head_form: UnmetObligations,
            head_obligation: Unmet,
            names_base: true,
            head_set_aside: &[],
            counts: (2, 1, 0),
            expected_counts: (3, 0, 0),
        },
        RuleChangeDiffTestCase {
            description: "a form moving to anything but unmet obligations breaks it",
            base_obligation: Met,
            base_form: Matching,
            head_statement: MatchingError,
            head_form: Refused,
            head_obligation: Unmet,
            names_base: true,
            head_set_aside: &[],
            counts: (1, 1, 0),
            expected_counts: (3, 0, 0),
        },
        RuleChangeDiffTestCase {
            description: "an obligation moving from unmet to met is not its move",
            base_obligation: Unmet,
            base_form: Matching,
            head_statement: MatchingError,
            head_form: UnmetObligations,
            head_obligation: Met,
            names_base: true,
            head_set_aside: &[],
            counts: (0, 1, 0),
            expected_counts: (2, 1, 0),
        },
        RuleChangeDiffTestCase {
            description: "a form leaving matching with declared refusals counts apart from matching ones",
            base_obligation: Met,
            base_form: MatchingWithDeclaredRefusals,
            head_statement: MatchingError,
            head_form: UnmetObligations,
            head_obligation: Unmet,
            names_base: true,
            head_set_aside: &[],
            counts: (1, 1, 0),
            expected_counts: (3, 0, 0),
        },
        RuleChangeDiffTestCase {
            description: "a form leaving matching with declared refusals that the entry does not count breaks it",
            base_obligation: Met,
            base_form: MatchingWithDeclaredRefusals,
            head_statement: MatchingError,
            head_form: UnmetObligations,
            head_obligation: Unmet,
            names_base: true,
            head_set_aside: &[],
            counts: (1, 0, 0),
            expected_counts: (3, 0, 0),
        },
        RuleChangeDiffTestCase {
            description: "the same form named under its own count is excused",
            base_obligation: Met,
            base_form: MatchingWithDeclaredRefusals,
            head_statement: MatchingError,
            head_form: UnmetObligations,
            head_obligation: Unmet,
            names_base: true,
            head_set_aside: &[],
            counts: (1, 0, 1),
            expected_counts: (0, 2, 0),
        },
    ];
    let measured =
        |statement: StatementOutcome, form: ResultState, met: ObligationState| ResultsBaseline {
            statements: [("a.toml#t001".to_owned(), statement)].into(),
            forms: [("f.a".to_owned(), form)].into(),
            obligations: [("f.a.t001".to_owned(), met)].into(),
            ..ResultsBaseline::default()
        };
    let recorded = |baseline: &ResultsBaseline| {
        sha256(&(serde_json::to_string_pretty(baseline).expect("json") + "\n"))
    };
    for test_case in test_cases {
        let base = measured(
            MatchingError,
            test_case.base_form,
            test_case.base_obligation,
        );
        let mut head = measured(
            test_case.head_statement,
            test_case.head_form,
            test_case.head_obligation,
        );
        head.declared_convert_refusals = test_case
            .head_set_aside
            .iter()
            .map(|key| (*key).to_owned())
            .collect();
        head.declared_obligation_cases = test_case
            .head_set_aside
            .iter()
            .map(|key| (format!("f.{key}"), [(*key).to_owned()].into()))
            .collect();
        let (obligations, forms, declared_forms) = test_case.counts;
        let candidates = [recorded(&ResultsBaseline::default()), recorded(&base)];
        let named_base = candidates[usize::from(test_case.names_base)].clone();
        head.rule_changes = vec![RuleChange {
            id: "rows-observed".to_owned(),
            base_sha256: named_base,
            head_sha256: recorded(&head),
            obligations,
            forms,
            declared_forms,
            reason: "a type obligation needs a cited case returning rows".to_owned(),
        }];

        let diff = diff_results(&base, &head, &BTreeMap::new());

        assert_eq!(
            (diff.regressions.len(), diff.changes.len(), diff.inert.len()),
            test_case.expected_counts,
            "{}: {diff:?}",
            test_case.description
        );
    }
}

#[test]
fn given_signed_retired_statements_when_diffing_then_only_their_drop_is_excused_and_their_keys_are_never_reused()
 {
    use StatementOutcome::{Matching, MatchingRejection};
    let test_cases = [
        RetiredStatementDiffTestCase {
            description: "a matching statement dropped and retired: two changes",
            base: &[("a.toml#t001", MatchingRejection)],
            base_retired: &[],
            head: &[],
            head_retired: &["a.toml#t001"],
            expected_counts: (0, 2),
        },
        RetiredStatementDiffTestCase {
            description: "a matching statement dropped without retiring it regresses",
            base: &[("a.toml#t001", MatchingRejection)],
            base_retired: &[],
            head: &[],
            head_retired: &[],
            expected_counts: (1, 0),
        },
        RetiredStatementDiffTestCase {
            description: "retiring one key excuses no other dropped statement",
            base: &[("a.toml#t001", Matching), ("a.toml#t002", Matching)],
            base_retired: &[],
            head: &[],
            head_retired: &["a.toml#t001"],
            expected_counts: (1, 2),
        },
        RetiredStatementDiffTestCase {
            description: "the head still records a key it retires",
            base: &[("a.toml#t001", Matching)],
            base_retired: &[],
            head: &[("a.toml#t001", Matching)],
            head_retired: &["a.toml#t001"],
            expected_counts: (1, 1),
        },
        RetiredStatementDiffTestCase {
            description: "a later statement reusing a retired key regresses",
            base: &[],
            base_retired: &["a.toml#t001"],
            head: &[("a.toml#t001", Matching)],
            head_retired: &["a.toml#t001"],
            expected_counts: (1, 1),
        },
        RetiredStatementDiffTestCase {
            description: "a retired key the head no longer lists regresses",
            base: &[],
            base_retired: &["a.toml#t001"],
            head: &[],
            head_retired: &[],
            expected_counts: (1, 0),
        },
        RetiredStatementDiffTestCase {
            description: "against a baseline already re-recorded: nothing",
            base: &[],
            base_retired: &["a.toml#t001"],
            head: &[],
            head_retired: &["a.toml#t001"],
            expected_counts: (0, 0),
        },
    ];
    let baseline = |statements: &[(&str, StatementOutcome)], retired: &[&str]| ResultsBaseline {
        statements: statements
            .iter()
            .map(|(key, outcome)| ((*key).to_owned(), *outcome))
            .collect(),
        retired_statements: retired.iter().map(|key| (*key).to_owned()).collect(),
        ..ResultsBaseline::default()
    };
    for test_case in test_cases {
        let diff = diff_results(
            &baseline(test_case.base, test_case.base_retired),
            &baseline(test_case.head, test_case.head_retired),
            &BTreeMap::new(),
        );

        assert_eq!(
            (diff.regressions.len(), diff.changes.len()),
            test_case.expected_counts,
            "{}: {diff:?}",
            test_case.description
        );
    }
}

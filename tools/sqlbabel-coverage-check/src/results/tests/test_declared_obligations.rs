use crate::results::models::{
    Classification, ObligationState, RecordedStatement, ResultState, StatementOutcome,
};
use crate::results::tests::helpers::{
    COUNT_IF_CASE, DIVERGED, DIVERGENCE, convert_refused, convert_refused_signoff, declared,
    declared_signoff, measure_declared_citing, statement,
};
use crate::results::tests::test_types::{
    ConversionLinksTestCase, DeclaredObligationTestCase, LimitTestCase,
};

#[test]
fn given_a_signed_conversion_refusal_when_measuring_then_only_its_linked_form_is_refused() {
    let test_cases = [
        ConversionLinksTestCase {
            description: "the only link is a signed conversion refusal",
            key: "fn:COUNT_IF",
            matches: vec![],
            expected_form: (ResultState::Refused, 1),
        },
        ConversionLinksTestCase {
            description: "a matching link remains beside the refusal",
            key: "fn:COUNT_IF",
            matches: vec![statement(
                COUNT_IF_CASE,
                StatementOutcome::Matching,
                &["fn:COUNT_IF"],
            )],
            expected_form: (ResultState::MatchingWithDeclaredRefusals, 2),
        },
        ConversionLinksTestCase {
            description: "the refusal belongs to SUM, leaving COUNT_IF with no links",
            key: "fn:SUM",
            matches: vec![],
            expected_form: (ResultState::Unmeasured, 0),
        },
    ];
    for test_case in test_cases {
        let refusal = ("SBL0003", test_case.key);
        let declared = convert_refused(refusal, &[DIVERGED], &[DIVERGED]);
        let review = convert_refused_signoff(refusal, &[DIVERGED], &[DIVERGED]);
        let mut statements = test_case.matches;
        statements.push(RecordedStatement {
            codes: vec![refusal.0.to_owned()],
            refused: vec![test_case.key.to_owned()],
            ..statement(
                DIVERGED,
                StatementOutcome::Refused,
                &std::collections::BTreeSet::from([test_case.key, "fn:COUNT_IF"])
                    .into_iter()
                    .collect::<Vec<_>>(),
            )
        });
        let report = measure_declared_citing(statements, (&declared, &review), &[DIVERGED])
            .expect(test_case.description);
        let form = report
            .form_results
            .iter()
            .find(|form| form.id == "sf.functions.count-if")
            .expect("COUNT_IF");
        assert_eq!(
            (form.state, form.statements),
            test_case.expected_form,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_only_a_signed_guard_when_classifying_then_the_limit_stays_unmeasured() {
    let recorded = RecordedStatement {
        codes: vec![format!("divergence:{DIVERGENCE}")],
        ..statement(
            DIVERGED,
            StatementOutcome::DeclaredDivergence,
            &["fn:COUNT_IF"],
        )
    };
    let group = declared(DIVERGENCE, &[DIVERGED]);
    let signed = declared_signoff(DIVERGENCE, &[DIVERGED]);
    let test_cases = [
        LimitTestCase {
            description: "without classification the raw report is unchanged",
            review: signed.clone(),
            expected_limit: false,
        },
        LimitTestCase {
            description: "a signed raise documents a limit, but not an unrelated gap",
            review: format!("{signed}\n[limits]\n"),
            expected_limit: true,
        },
    ];
    for test_case in test_cases {
        let report = measure_declared_citing(
            vec![recorded.clone()],
            (&group, &test_case.review),
            &[DIVERGED],
        )
        .expect(test_case.description);
        let form = report
            .form_results
            .iter()
            .find(|form| form.id == "sf.functions.count-if")
            .expect("COUNT_IF");
        assert_eq!(
            form.state,
            ResultState::Unmeasured,
            "{}",
            test_case.description
        );
        assert_eq!(
            matches!(&form.classification, Some(Classification::DocumentedLimit { evidence }) if evidence.contains_key(DIVERGED)),
            test_case.expected_limit,
            "{}",
            test_case.description
        );
        assert_eq!(
            report
                .form_results
                .iter()
                .any(|form| matches!(form.classification, Some(Classification::Unclassified))),
            test_case.expected_limit,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_obligation_citing_a_declared_divergence_when_measuring_then_only_a_signed_group_makes_it_a_declared_refusal_never_matching()
 {
    use StatementOutcome::{DeclaredDivergence, Matching};
    let code = format!("divergence:{DIVERGENCE}");
    let declared = declared(DIVERGENCE, &[DIVERGED]);
    let signed = declared_signoff(DIVERGENCE, &[DIVERGED]);
    let statements = [
        (COUNT_IF_CASE, Matching, ""),
        (DIVERGED, DeclaredDivergence, code.as_str()),
    ];
    let test_cases = [
        DeclaredObligationTestCase {
            description: "citing only the signed group's raise: a declared refusal, never strict",
            cited: vec![DIVERGED],
            review: signed.clone(),
            expected_states: (
                ObligationState::DeclaredRefusal,
                ResultState::MatchingWithDeclaredRefusals,
            ),
        },
        DeclaredObligationTestCase {
            description: "the same group unsigned leaves the obligation unmet and the form refused",
            cited: vec![DIVERGED],
            review: String::new(),
            expected_states: (ObligationState::Unmet, ResultState::Refused),
        },
        DeclaredObligationTestCase {
            description: "a matching case beside the signed raise is mixed: the obligation stays unmet",
            cited: vec![COUNT_IF_CASE, DIVERGED],
            review: signed.clone(),
            expected_states: (ObligationState::Unmet, ResultState::UnmetObligations),
        },
        DeclaredObligationTestCase {
            description: "citing only the matching case: met, the form matching apart from the signed raise",
            cited: vec![COUNT_IF_CASE],
            review: signed.clone(),
            expected_states: (
                ObligationState::Met,
                ResultState::MatchingWithDeclaredRefusals,
            ),
        },
    ];
    for test_case in test_cases {
        let recorded: Vec<RecordedStatement> = statements
            .iter()
            .map(|(reference, outcome, code)| RecordedStatement {
                codes: [*code]
                    .into_iter()
                    .filter(|c| !c.is_empty())
                    .map(str::to_owned)
                    .collect(),
                ..statement(reference, *outcome, &["fn:COUNT_IF"])
            })
            .collect();
        let report =
            measure_declared_citing(recorded, (&declared, &test_case.review), &test_case.cited)
                .unwrap_or_else(|problems| panic!("{}: {problems:?}", test_case.description));

        let form = report
            .form_results
            .iter()
            .find(|form| form.id == "sf.functions.count-if")
            .expect("COUNT_IF's form is measured");
        assert_eq!(
            (
                report.obligation_states["sf.functions.count-if.t001"],
                form.state
            ),
            test_case.expected_states,
            "{}",
            test_case.description
        );
    }
}

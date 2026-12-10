use crate::results::models::{ObligationState, RecordedStatement, ResultState, StatementOutcome};
use crate::results::tests::helpers::{
    COUNT_IF_CASE, DIVERGED, DIVERGENCE, declared, declared_signoff, measure_declared_citing,
    statement,
};
use crate::results::tests::test_types::DeclaredObligationTestCase;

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

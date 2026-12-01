use crate::results::models::{ResultState, StatementOutcome};
use crate::results::tests::helpers::{
    COUNT_IF_CASE, LINKS, citing, coded, measure_linked, obligation,
};
use crate::results::tests::test_types::{RepeatedUncreditedTestCase, UncreditedTestCase};

/// COUNT_IF's other case, which a second obligation cites as the stand-in.
const STAND_IN: &str = "translation/functions/count-if.toml#t009";
/// The section leaving COUNT_IF's case t001 uncredited for its row order.
const ROW_ORDER: &str = "[[uncredited]]\ncases = [\"translation/functions/count-if.toml#t001\"]\nreason = \"unspecified_row_order\"\n";
/// The codes of a statement whose row-order guard raised.
const ROW_ORDER_RAISED: &[&str] = &["divergence:aggregate_row_order"];
/// The codes of a statement whose float accumulation raised for its order of addition.
const FLOAT_ORDER_RAISED: &[&str] = &["divergence:float_sum_order"];

#[test]
fn given_uncredited_cases_when_measuring_then_they_count_for_no_form_and_never_hide_a_gap() {
    let both = obligation(1, &citing(COUNT_IF_CASE)) + &obligation(2, &citing(STAND_IN));
    let diverging = (StatementOutcome::DeclaredDivergence, ROW_ORDER_RAISED);
    let test_cases = [
        UncreditedTestCase {
            description: "a diverging case beside a matching stand-in: the form matches on the stand-in",
            uncredited: ROW_ORDER,
            obligations: both.clone(),
            listed: diverging,
            stand_in: StatementOutcome::Matching,
            expected_state: Some(ResultState::Matching),
            expected_uncredited: (1, 1),
            expected_problem: "",
        },
        UncreditedTestCase {
            description: "a diverging case beside a refused stand-in: exclusion alone matches nothing",
            uncredited: ROW_ORDER,
            obligations: both.clone(),
            listed: diverging,
            stand_in: StatementOutcome::Refused,
            expected_state: Some(ResultState::Refused),
            expected_uncredited: (1, 1),
            expected_problem: "",
        },
        UncreditedTestCase {
            description: "a reason the checker does not know",
            uncredited: "[[uncredited]]\ncases = [\"translation/functions/count-if.toml#t001\"]\nreason = \"depends on row order\"\n",
            obligations: both.clone(),
            listed: diverging,
            stand_in: StatementOutcome::Matching,
            expected_state: None,
            expected_uncredited: (0, 0),
            expected_problem: "unknown variant",
        },
        UncreditedTestCase {
            description: "no other obligation of the form stands in for the uncredited one",
            uncredited: ROW_ORDER,
            obligations: obligation(1, &citing(COUNT_IF_CASE)),
            listed: diverging,
            stand_in: StatementOutcome::Matching,
            expected_state: None,
            expected_uncredited: (0, 0),
            expected_problem: "with no TypeCombination obligation of sf.functions.count-if",
        },
        UncreditedTestCase {
            description: "the only other obligation is of another kind",
            uncredited: ROW_ORDER,
            obligations: obligation(1, &citing(COUNT_IF_CASE))
                + &obligation(2, &citing(STAND_IN)).replace("type_combination", "null_argument"),
            listed: diverging,
            stand_in: StatementOutcome::Matching,
            expected_state: None,
            expected_uncredited: (0, 0),
            expected_problem: "with no TypeCombination obligation of sf.functions.count-if",
        },
        UncreditedTestCase {
            description: "the only other obligation is a boundary of another subkind",
            uncredited: ROW_ORDER,
            obligations: obligation(1, &citing(COUNT_IF_CASE))
                .replace("type_combination\"", "boundary\"\nsubkind = \"overflow\"")
                + &obligation(2, &citing(STAND_IN))
                    .replace("type_combination\"", "boundary\"\nsubkind = \"magnitude\""),
            listed: diverging,
            stand_in: StatementOutcome::Matching,
            expected_state: None,
            expected_uncredited: (0, 0),
            expected_problem: "with no Boundary obligation of sf.functions.count-if",
        },
        UncreditedTestCase {
            description: "the stand-in's only obligation also cites the uncredited case",
            uncredited: ROW_ORDER,
            obligations: obligation(1, &citing(COUNT_IF_CASE))
                + &obligation(
                    2,
                    &format!(
                        "cases = [\"cases/{COUNT_IF_CASE}\", \"cases/{STAND_IN}\"]\nrequired = true"
                    ),
                ),
            listed: diverging,
            stand_in: StatementOutcome::Matching,
            expected_state: None,
            expected_uncredited: (0, 0),
            expected_problem: "citing only credited cases",
        },
        UncreditedTestCase {
            description: "a listed case no required obligation cites",
            uncredited: "[[uncredited]]\ncases = [\"translation/functions/count-if.toml#t005\"]\nreason = \"unspecified_row_order\"\n",
            obligations: both.clone(),
            listed: diverging,
            stand_in: StatementOutcome::Matching,
            expected_state: None,
            expected_uncredited: (0, 0),
            expected_problem: "count-if.toml#t005 is cited by no required obligation",
        },
        UncreditedTestCase {
            description: "a case listed twice",
            uncredited: "[[uncredited]]\ncases = [\"translation/functions/count-if.toml#t001\", \"translation/functions/count-if.toml#t001\"]\nreason = \"unspecified_row_order\"\n",
            obligations: both.clone(),
            listed: diverging,
            stand_in: StatementOutcome::Matching,
            expected_state: None,
            expected_uncredited: (0, 0),
            expected_problem: "listed twice",
        },
        UncreditedTestCase {
            description: "the listed case has no recorded result",
            uncredited: ROW_ORDER,
            obligations: both.clone(),
            listed: (StatementOutcome::UnrecordedRefused, ROW_ORDER_RAISED),
            stand_in: StatementOutcome::Matching,
            expected_state: None,
            expected_uncredited: (0, 0),
            expected_problem: "no recorded statement is the case translation/functions/count-if.toml#t001",
        },
        UncreditedTestCase {
            description: "the listed case matches instead of diverging",
            uncredited: ROW_ORDER,
            obligations: both.clone(),
            listed: (StatementOutcome::Matching, &[]),
            stand_in: StatementOutcome::Matching,
            expected_state: None,
            expected_uncredited: (0, 0),
            expected_problem: "is Matching, not a declared divergence of aggregate_row_order",
        },
        UncreditedTestCase {
            description: "the listed case is refused outright",
            uncredited: ROW_ORDER,
            obligations: both.clone(),
            listed: (StatementOutcome::Refused, &["SBL0002"]),
            stand_in: StatementOutcome::Matching,
            expected_state: None,
            expected_uncredited: (0, 0),
            expected_problem: "is Refused, not a declared divergence",
        },
        UncreditedTestCase {
            description: "a case whose float accumulation raised beside a matching stand-in: the form matches on the stand-in",
            uncredited: ROW_ORDER,
            obligations: both.clone(),
            listed: (StatementOutcome::DeclaredDivergence, FLOAT_ORDER_RAISED),
            stand_in: StatementOutcome::Matching,
            expected_state: Some(ResultState::Matching),
            expected_uncredited: (1, 1),
            expected_problem: "",
        },
        UncreditedTestCase {
            description: "a case whose float accumulation raised beside a refused stand-in: the raise earns no credit",
            uncredited: ROW_ORDER,
            obligations: both.clone(),
            listed: (StatementOutcome::DeclaredDivergence, FLOAT_ORDER_RAISED),
            stand_in: StatementOutcome::Refused,
            expected_state: Some(ResultState::Refused),
            expected_uncredited: (1, 1),
            expected_problem: "",
        },
        UncreditedTestCase {
            description: "a float accumulation raise no uncredited section lists: it counts against the form",
            uncredited: "",
            obligations: both.clone(),
            listed: (StatementOutcome::DeclaredDivergence, FLOAT_ORDER_RAISED),
            stand_in: StatementOutcome::Matching,
            expected_state: Some(ResultState::Refused),
            expected_uncredited: (0, 0),
            expected_problem: "",
        },
        UncreditedTestCase {
            description: "the listed case diverges for another reason",
            uncredited: ROW_ORDER,
            obligations: both,
            listed: (
                StatementOutcome::DeclaredDivergence,
                &["divergence:window_row_order"],
            ),
            stand_in: StatementOutcome::Matching,
            expected_state: None,
            expected_uncredited: (0, 0),
            expected_problem: "is DeclaredDivergence, not a declared divergence of aggregate_row_order or float_sum_order",
        },
    ];
    for test_case in test_cases {
        let measured = measure_linked(
            vec![
                coded(COUNT_IF_CASE, test_case.listed),
                coded(STAND_IN, (test_case.stand_in, &["SBL0003"])),
            ],
            &format!("{LINKS}{}", test_case.uncredited),
            (&test_case.obligations, ""),
        );
        let state = measured.as_ref().ok().map(|report| {
            report
                .form_results
                .iter()
                .find(|form| form.id == "sf.functions.count-if")
                .expect("form")
                .state
        });
        let counts = measured.as_ref().map_or((0, 0), |report| {
            assert_eq!(
                report.forms.uncredited_cases,
                report.uncredited_cases.len(),
                "{}",
                test_case.description
            );
            (report.uncredited_cases.len(), report.obligations.uncredited)
        });
        let problems = measured.err().unwrap_or_default().join("; ");
        assert_eq!(
            (state, counts),
            (test_case.expected_state, test_case.expected_uncredited),
            "{}: {problems}",
            test_case.description
        );
        assert!(
            problems.contains(test_case.expected_problem),
            "{}: {problems}",
            test_case.description
        );
    }
}

#[test]
fn given_an_uncredited_case_recorded_twice_when_measuring_then_the_measure_fails() {
    let obligations = obligation(1, &citing(COUNT_IF_CASE)) + &obligation(2, &citing(STAND_IN));
    let diverging = (StatementOutcome::DeclaredDivergence, ROW_ORDER_RAISED);
    let differing = (StatementOutcome::Differs, &[] as &[&str]);
    let test_cases = [
        RepeatedUncreditedTestCase {
            description: "a differing statement, then the diverging one",
            recorded: [differing, diverging],
            expected_problem: "listed twice",
        },
        RepeatedUncreditedTestCase {
            description: "the diverging statement, then a differing one",
            recorded: [diverging, differing],
            expected_problem: "is Differs, not a declared divergence",
        },
    ];
    for test_case in test_cases {
        let [first, second] = test_case.recorded;
        let measured = measure_linked(
            vec![
                coded(COUNT_IF_CASE, first),
                coded(COUNT_IF_CASE, second),
                coded(STAND_IN, (StatementOutcome::Matching, &["SBL0003"])),
            ],
            &format!("{LINKS}{ROW_ORDER}"),
            (&obligations, ""),
        );
        let problems = measured.err().unwrap_or_default().join("; ");
        assert!(
            problems.contains(test_case.expected_problem),
            "{}: {problems}",
            test_case.description
        );
    }
}

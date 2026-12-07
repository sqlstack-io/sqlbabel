//! Type obligations whose cited cases only raise on their values, and the forms documented to raise.

use crate::results::models::{ObligationState, StatementOutcome};
use crate::results::tests::helpers::{
    COUNT_IF_CASE, MATCHING, RAISING, measure_raising, obligation, raising_signoff, statement,
};
use crate::results::tests::test_types::ErrorOnlyTypeTestCase;

/// The second case's constructs alone, with no tolerance.
const ALONE: (&[&str], &[&str]) = (&["fn:COUNT_IF"], &[]);
/// The second case also calls IFF, whose within-ULP match the policy charges to IFF's form.
const CHARGED: (&[&str], &[&str]) = (&["fn:IFF", "fn:COUNT_IF"], &["fn:IFF"]);

#[test]
fn given_a_type_obligation_whose_cases_only_raise_on_values_when_measuring_then_only_returned_rows_or_a_raising_form_meet_it()
 {
    use StatementOutcome::{Matching, MatchingError, MatchingRejection, MatchingWithinUlps};
    let test_cases = [
        ErrorOnlyTypeTestCase {
            description: "both cases raise on their values: no result type is observed",
            kind: "type_combination",
            outcomes: [MatchingError, MatchingError],
            raising: "",
            review: String::new,
            constructs: ALONE,
            expected_state: Some(ObligationState::Unmet),
            expected_problem: "",
        },
        ErrorOnlyTypeTestCase {
            description: "one case raises on its values and one returns rows",
            kind: "type_combination",
            outcomes: [MatchingError, Matching],
            raising: "",
            review: String::new,
            constructs: ALONE,
            expected_state: Some(ObligationState::Met),
            expected_problem: "",
        },
        ErrorOnlyTypeTestCase {
            description: "the source refused to compile both: the types themselves are rejected",
            kind: "type_combination",
            outcomes: [MatchingRejection, MatchingRejection],
            raising: "",
            review: String::new,
            constructs: ALONE,
            expected_state: Some(ObligationState::Met),
            expected_problem: "",
        },
        ErrorOnlyTypeTestCase {
            description: "a compile refusal does not excuse a case raising on its values",
            kind: "type_combination",
            outcomes: [MatchingRejection, MatchingError],
            raising: "",
            review: String::new,
            constructs: ALONE,
            expected_state: Some(ObligationState::Unmet),
            expected_problem: "",
        },
        ErrorOnlyTypeTestCase {
            description: "a form documented to raise: its matching errors meet it",
            kind: "type_combination",
            outcomes: [MatchingError, MatchingError],
            raising: RAISING,
            review: raising_signoff,
            constructs: ALONE,
            expected_state: Some(ObligationState::Met),
            expected_problem: "",
        },
        ErrorOnlyTypeTestCase {
            description: "an error parity obligation is met by matching errors",
            kind: "error_parity",
            outcomes: [MatchingError, MatchingError],
            raising: "",
            review: String::new,
            constructs: ALONE,
            expected_state: Some(ObligationState::Met),
            expected_problem: "",
        },
        ErrorOnlyTypeTestCase {
            description: "a raising form citing another page than its catalogue source",
            kind: "type_combination",
            outcomes: [MatchingError, MatchingError],
            raising: "[[form]]\nid = \"sf.functions.count-if\"\nsource = \"doc.other\"\nquote = \"It raises.\"\n",
            review: String::new,
            constructs: ALONE,
            expected_state: None,
            expected_problem: "not its catalogue source",
        },
        ErrorOnlyTypeTestCase {
            description: "a raising form without the sentence saying it raises",
            kind: "type_combination",
            outcomes: [MatchingError, MatchingError],
            raising: "[[form]]\nid = \"sf.functions.count-if\"\nsource = \"doc.select\"\nquote = \"\"\n",
            review: String::new,
            constructs: ALONE,
            expected_state: None,
            expected_problem: "needs its source and the sentence",
        },
        ErrorOnlyTypeTestCase {
            description: "a raising form no reviewer signed off exempts nothing",
            kind: "type_combination",
            outcomes: [MatchingError, MatchingError],
            raising: RAISING,
            review: String::new,
            constructs: ALONE,
            expected_state: Some(ObligationState::Unmet),
            expected_problem: "",
        },
        ErrorOnlyTypeTestCase {
            description: "rows matching within ULPs charged to another form do not count for it",
            kind: "type_combination",
            outcomes: [MatchingError, MatchingWithinUlps],
            raising: "",
            review: String::new,
            constructs: CHARGED,
            expected_state: Some(ObligationState::Unmet),
            expected_problem: "",
        },
    ];
    for test_case in test_cases {
        let obligations = obligation(
            1,
            &format!("cases = [\"cases/{MATCHING}\", \"cases/{COUNT_IF_CASE}\"]\nrequired = true"),
        )
        .replace("type_combination", test_case.kind);
        let (constructs, tolerance) = test_case.constructs;
        let measured = measure_raising(
            vec![
                statement(MATCHING, test_case.outcomes[0], &["fn:COUNT_IF"]),
                statement(COUNT_IF_CASE, test_case.outcomes[1], constructs),
            ],
            (&obligations, test_case.raising, &(test_case.review)()),
            tolerance,
        );
        let state = measured
            .as_ref()
            .ok()
            .map(|report| report.obligation_states["sf.functions.count-if.t001"]);
        let problems = measured.err().unwrap_or_default().join("; ");

        assert_eq!(
            state, test_case.expected_state,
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

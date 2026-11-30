use crate::results::main::diff_results::diff_results;
use crate::results::models::{ResultState, ResultsBaseline, StatementOutcome};
use crate::results::tests::helpers::baseline;
use crate::results::tests::test_types::DiffTestCase;

#[test]
fn given_a_changed_statement_when_diffing_then_only_drops_from_matching_and_new_differs_regress() {
    let test_cases = [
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
        let diff = diff_results(&baseline(test_case.base), &baseline(test_case.head));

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
fn given_a_form_matching_with_declared_refusals_when_diffing_then_leaving_it_for_anything_but_matching_regresses()
 {
    use ResultState::{Matching, MatchingWithDeclaredRefusals, Refused};
    let test_cases = [
        (
            Matching,
            MatchingWithDeclaredRefusals,
            true,
            "matching to matching only with declared refusals",
        ),
        (
            MatchingWithDeclaredRefusals,
            Refused,
            true,
            "declared refusals no longer signed off",
        ),
        (
            MatchingWithDeclaredRefusals,
            Matching,
            false,
            "declared refusals that now match",
        ),
        (
            Refused,
            MatchingWithDeclaredRefusals,
            false,
            "a refused form whose raises are signed off",
        ),
    ];
    for (base, head, expected_regression, description) in test_cases {
        let forms = |state: ResultState| ResultsBaseline {
            forms: [("sf.functions.count-if".to_owned(), state)].into(),
            ..ResultsBaseline::default()
        };
        let diff = diff_results(&forms(base), &forms(head));
        assert_eq!(
            (
                !diff.regressions.is_empty(),
                diff.regressions.len() + diff.changes.len()
            ),
            (expected_regression, 1),
            "{description}"
        );
    }
}

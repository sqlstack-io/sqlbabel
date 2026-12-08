use crate::results::models::ResultState;
use crate::results::tests::helpers::{EXEMPTION, exemption_signoff, measure_distinct};
use crate::results::tests::test_types::DistinctArgumentTestCase;

/// Rows that repeat one value across both columns, with NULLs.
const REPEATED: &str = "[[\"1\", \"1\"], [\"-7\", \"-7\"], [\"NULL\", \"NULL\"]]";

#[test]
fn given_a_multi_column_case_when_measuring_then_the_form_matches_only_once_a_row_passes_distinct_values()
 {
    let test_cases = [
        DistinctArgumentTestCase {
            description: "every row repeats one value",
            rows: REPEATED,
            exemptions: "",
            signed: false,
            expected_state: Some(ResultState::UnmetObligations),
            expected_problem: "",
        },
        DistinctArgumentTestCase {
            description: "one row gives two values",
            rows: "[[\"1\", \"1\"], [\"1\", \"2\"]]",
            exemptions: "",
            signed: false,
            expected_state: Some(ResultState::Matching),
            expected_problem: "",
        },
        DistinctArgumentTestCase {
            description: "a value beside NULL is no second value",
            rows: "[[\"1\", \"NULL\"], [\"null\", \"2\"]]",
            exemptions: "",
            signed: false,
            expected_state: Some(ResultState::UnmetObligations),
            expected_problem: "",
        },
        DistinctArgumentTestCase {
            description: "two values that differ only in their quoting",
            rows: "[[\"'a'\", \"a\"]]",
            exemptions: "",
            signed: false,
            expected_state: Some(ResultState::Matching),
            expected_problem: "",
        },
        DistinctArgumentTestCase {
            description: "one value written as an integer, a decimal and a cast",
            rows: "[[\"1\", \"1.0\"], [\"'a'\", \"'a'::VARCHAR\"], [\"CAST(-2.50 AS DOUBLE)\", \"-2.5\"]]",
            exemptions: "",
            signed: false,
            expected_state: Some(ResultState::UnmetObligations),
            expected_problem: "",
        },
        DistinctArgumentTestCase {
            description: "a cast of a different value is a second value",
            rows: "[[\"CAST(1 AS DOUBLE)\", \"1.5\"]]",
            exemptions: "",
            signed: false,
            expected_state: Some(ResultState::Matching),
            expected_problem: "",
        },
        DistinctArgumentTestCase {
            description: "repeated rows under a signed exemption",
            rows: REPEATED,
            exemptions: EXEMPTION,
            signed: true,
            expected_state: Some(ResultState::Matching),
            expected_problem: "",
        },
        DistinctArgumentTestCase {
            description: "repeated rows under an unsigned exemption",
            rows: REPEATED,
            exemptions: EXEMPTION,
            signed: false,
            expected_state: Some(ResultState::UnmetObligations),
            expected_problem: "",
        },
        DistinctArgumentTestCase {
            description: "an exemption for a form whose case gives two values",
            rows: "[[\"1\", \"2\"]]",
            exemptions: EXEMPTION,
            signed: true,
            expected_state: None,
            expected_problem: "sf.functions.count-if needs none",
        },
        DistinctArgumentTestCase {
            description: "an exemption naming no catalogued form",
            rows: REPEATED,
            exemptions: "[[group]]\nid = \"repeated\"\nreason = \"r\"\nforms = [\"sf.functions.nope\"]\n",
            signed: false,
            expected_state: None,
            expected_problem: "sf.functions.nope is not a catalogued form",
        },
    ];
    for test_case in test_cases {
        let review = [String::new(), exemption_signoff()][usize::from(test_case.signed)].clone();

        let measured = measure_distinct((test_case.rows, test_case.exemptions, &review));

        let state = measured.as_ref().ok().map(|report| {
            report
                .form_results
                .iter()
                .find(|form| form.id == "sf.functions.count-if")
                .expect("form")
                .state
        });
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

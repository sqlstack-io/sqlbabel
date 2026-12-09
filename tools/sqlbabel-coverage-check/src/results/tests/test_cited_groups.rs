use crate::results::models::{ResultState, StatementOutcome};
use crate::results::tests::helpers::{LINKS, iff_obligation, measure_linked, statement};
use crate::results::tests::test_types::CitedGroupsTestCase;

/// IFF listed in two groups, one keyed `node:case` and `node:if`, the other `node:pos` and `node:neg`.
const TWO_GROUPS: &str = "[[cited_forms]]\nforms = [\"sf.functions.iff\"]\nreason = \"r\"\nconstructs = [\"node:case\", \"node:if\"]\n\
    [[cited_forms]]\nforms = [\"sf.functions.iff\"]\nreason = \"r\"\nconstructs = [\"node:pos\", \"node:neg\"]\n\
    [[no_form]]\nconstructs = [\"node:case\", \"node:if\", \"node:pos\", \"node:neg\"]\nreason = \"cited\"\n";

#[test]
fn given_a_form_in_two_cited_groups_when_measuring_then_a_case_reaches_it_only_through_every_key_of_one_group()
 {
    let test_cases = [
        CitedGroupsTestCase {
            description: "every key of the first group",
            cited: TWO_GROUPS,
            keys: &["node:case", "node:if"],
            expected_state: Some(ResultState::Matching),
            expected_problem: "",
        },
        CitedGroupsTestCase {
            description: "every key of the second group",
            cited: TWO_GROUPS,
            keys: &["node:pos", "node:neg"],
            expected_state: Some(ResultState::Matching),
            expected_problem: "",
        },
        CitedGroupsTestCase {
            description: "some keys of each group, all of neither: unreached",
            cited: TWO_GROUPS,
            keys: &["node:case", "node:neg"],
            expected_state: None,
            expected_problem: "no statement of the case reaches its obligation's form",
        },
        CitedGroupsTestCase {
            description: "the form twice in one group is still rejected",
            cited: "[[cited_forms]]\nforms = [\"sf.functions.iff\", \"sf.functions.iff\"]\nreason = \"r\"\nconstructs = [\"node:column\"]\n",
            keys: &[],
            expected_state: None,
            expected_problem: "cited_forms: sf.functions.iff listed twice in one group",
        },
        CitedGroupsTestCase {
            description: "a malformed key in the second group is still an error",
            cited: "[[cited_forms]]\nforms = [\"sf.functions.iff\"]\nreason = \"r\"\nconstructs = [\"node:column\"]\n\
                    [[cited_forms]]\nforms = [\"sf.functions.iff\"]\nreason = \"r\"\nconstructs = [\"pos\"]\n",
            keys: &[],
            expected_state: None,
            expected_problem: "cited_forms: pos is not a construct key",
        },
    ];
    for test_case in test_cases {
        let constructs: Vec<&str> = [&["node:column"], test_case.keys].concat();
        let measured = measure_linked(
            vec![
                statement(
                    "translation/functions/iff.toml#t001",
                    StatementOutcome::Matching,
                    &constructs,
                ),
                statement(
                    "translation/functions/iff.toml#t002",
                    StatementOutcome::Matching,
                    &["node:column"],
                ),
            ],
            &format!("{LINKS}{}", test_case.cited),
            (&iff_obligation(1, "t001"), ""),
        );
        let state = measured.as_ref().ok().map(|report| {
            report
                .form_results
                .iter()
                .find(|form| form.id == "sf.functions.iff")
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

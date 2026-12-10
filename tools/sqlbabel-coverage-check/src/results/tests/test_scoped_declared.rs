use crate::results::models::ResultState;
use crate::results::tests::helpers::{
    DIVERGED, DIVERGENCE, declared, declared_signoff, scoped_declared, scoped_signoff,
    scoped_states,
};
use crate::results::tests::test_types::ScopedDeclaredTestCase;

#[test]
fn given_a_declared_group_scoped_to_forms_when_measuring_then_its_raise_counts_neither_for_nor_against_other_forms()
 {
    use ResultState::{Matching, MatchingWithDeclaredRefusals, Refused};
    const COUNT_IF: &str = "sf.functions.count-if";
    let test_cases = [
        ScopedDeclaredTestCase {
            description: "an unscoped group sets the raise aside for every linked form, as before",
            declared: declared(DIVERGENCE, &[DIVERGED]),
            review: declared_signoff(DIVERGENCE, &[DIVERGED]),
            expected_states: Ok((MatchingWithDeclaredRefusals, MatchingWithDeclaredRefusals)),
        },
        ScopedDeclaredTestCase {
            description: "a group scoped to COUNT_IF leaves IFF strictly matching",
            declared: scoped_declared(&[COUNT_IF]),
            review: scoped_signoff(&[COUNT_IF]),
            expected_states: Ok((MatchingWithDeclaredRefusals, Matching)),
        },
        ScopedDeclaredTestCase {
            description: "the unscoped group's sign-off does not sign the scoped group",
            declared: scoped_declared(&[COUNT_IF]),
            review: declared_signoff(DIVERGENCE, &[DIVERGED]),
            expected_states: Ok((Refused, Refused)),
        },
        ScopedDeclaredTestCase {
            description: "a form the catalogue lacks fails",
            declared: scoped_declared(&["sf.functions.nope"]),
            review: scoped_signoff(&["sf.functions.nope"]),
            expected_states: Err("sf.functions.nope is not a catalogued form"),
        },
        ScopedDeclaredTestCase {
            description: "a catalogued form no statement of the group links fails, signed or not",
            declared: scoped_declared(&["sf.functions.sum"]),
            review: String::new(),
            expected_states: Err("none of its statements links sf.functions.sum"),
        },
    ];
    for test_case in test_cases {
        let measured = scoped_states(&test_case.declared, &test_case.review);

        assert!(
            measured.as_ref().map_or_else(
                |problem| test_case
                    .expected_states
                    .is_err_and(|expected| problem.contains(expected)),
                |states| test_case.expected_states == Ok(*states),
            ),
            "{}: {measured:?}",
            test_case.description
        );
    }
}

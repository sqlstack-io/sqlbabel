use crate::audit::models::AuditOutcome;
use crate::audit::tests::helpers::exempted;
use crate::audit::tests::test_types::ExemptTestCase;

#[test]
fn given_a_nondeterministic_list_when_exempting_then_a_listed_case_is_exempt_and_never_matched() {
    let differed = || AuditOutcome::Differed {
        detail: "row 0, column 0".to_owned(),
    };
    let listed = "[[case]]\nreference = \"translation/functions/datetime.now.hand.toml#h001\"\nreason = \"reads the clock: now()\"\n";
    let test_cases = [
        ExemptTestCase {
            description: "a listed case that differs is exempt with its reason and difference",
            outcome: differed(),
            list: listed,
            expected_outcome: Ok("exempt: reads the clock: now(): row 0, column 0"),
        },
        ExemptTestCase {
            description: "a listed case that happened to match is still exempt, not matched",
            outcome: AuditOutcome::Matched,
            list: listed,
            expected_outcome: Ok("exempt: reads the clock: now(): matched this time"),
        },
        ExemptTestCase {
            description: "an unlisted case that differs still differs",
            outcome: differed(),
            list: "case = []\n",
            expected_outcome: Ok("differed: row 0, column 0"),
        },
        ExemptTestCase {
            description: "a list naming a case with no re-recording fails",
            outcome: differed(),
            list: "[[case]]\nreference = \"other.toml#a\"\nreason = \"r\"\n",
            expected_outcome: Err("other.toml#a, which has no re-recording"),
        },
        ExemptTestCase {
            description: "a listed case whose result does not read stays invalid",
            outcome: AuditOutcome::Invalid {
                detail: "does not parse".to_owned(),
            },
            list: listed,
            expected_outcome: Ok("invalid: does not parse"),
        },
        ExemptTestCase {
            description: "a list naming a case twice fails",
            outcome: differed(),
            list: "[[case]]\nreference = \"translation/functions/datetime.now.hand.toml#h001\"\nreason = \"a\"\n[[case]]\nreference = \"translation/functions/datetime.now.hand.toml#h001\"\nreason = \"b\"\n",
            expected_outcome: Err("twice"),
        },
        ExemptTestCase {
            description: "a case without a reason fails to parse",
            outcome: differed(),
            list: "[[case]]\nreference = \"translation/functions/datetime.now.hand.toml#h001\"\n",
            expected_outcome: Err("missing field `reason`"),
        },
    ];
    for test_case in test_cases {
        let actual = exempted(test_case.outcome, test_case.list);
        assert!(
            actual.as_ref().map_or_else(
                |error| test_case
                    .expected_outcome
                    .is_err_and(|expected| error.contains(expected)),
                |rendered| test_case.expected_outcome == Ok(rendered.as_str()),
            ),
            "{}: {actual:?}",
            test_case.description
        );
    }
}

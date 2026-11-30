use crate::verify::tests::helpers::{
    TAMPERED_ADD_COLUMN, TAMPERED_INSERT, TAMPERED_RETURNING, TWO_ERRORS, effect_round_trip,
    receipt_count_changed, receipt_parameters_edited, receipt_probe_dropped, receipt_probes_edited,
    receipt_returned_changed, receipt_returned_dropped, receipt_setup_edited,
    receipt_shows_no_change, receipt_statements_edited, untouched,
};
use crate::verify::tests::test_types::EffectTestCase;

#[test]
fn given_effect_receipts_when_verifying_then_only_a_fresh_receipt_the_replay_matches_passes() {
    let test_cases = [
        EffectTestCase {
            description: "a counted statement whose receipt and replay agree passes",
            tampered: TAMPERED_INSERT,
            tampering: untouched,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a statement whose returned rows and table effect both match passes",
            tampered: TAMPERED_RETURNING,
            tampering: untouched,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "returned rows that differ fail, though the table effect matches",
            tampered: TAMPERED_RETURNING,
            tampering: receipt_returned_changed,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "statement 1: the rows it returned",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt without the rows a case records is stale",
            tampered: TAMPERED_RETURNING,
            tampering: receipt_returned_dropped,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "omits the rows statement 1 returned",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a statement DuckDB reports no count for passes when the source reports none",
            tampered: TAMPERED_ADD_COLUMN,
            tampering: untouched,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a converter that drops the statement leaves the state the receipt shows changing",
            tampered: TAMPERED_ADD_COLUMN,
            tampering: untouched,
            dropping: true,
            expected_verdict: "failed",
            expected_reason: "probe 1 after the statements",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt naming other statements is stale",
            tampered: TAMPERED_INSERT,
            tampering: receipt_statements_edited,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "stale effect receipt: it names statements",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt naming another setup is stale",
            tampered: TAMPERED_INSERT,
            tampering: receipt_setup_edited,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "stale effect receipt: it names setup",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt naming other session parameters is stale",
            tampered: TAMPERED_INSERT,
            tampering: receipt_parameters_edited,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "stale effect receipt: it names session parameters",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt naming other probes is stale",
            tampered: TAMPERED_INSERT,
            tampering: receipt_probes_edited,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "stale effect receipt: it names probes",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt with a probe fewer than the case fails",
            tampered: TAMPERED_INSERT,
            tampering: receipt_probe_dropped,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "records 0 probes for 1",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "an affected-row count DuckDB does not reproduce fails",
            tampered: TAMPERED_INSERT,
            tampering: receipt_count_changed,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "affected 2 rows, DuckDB 1",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "a receipt whose state does not change proves no effect",
            tampered: TAMPERED_INSERT,
            tampering: receipt_shows_no_change,
            dropping: false,
            expected_verdict: "failed",
            expected_reason: "proves no effect",
            expected_error_check: "",
        },
        EffectTestCase {
            description: "two statements both engines reject: the second's errors are compared too, and differ in kind",
            tampered: TWO_ERRORS,
            tampering: untouched,
            dropping: false,
            expected_verdict: "passed",
            expected_reason: "",
            expected_error_check: "kind_mismatch",
        },
    ];
    for test_case in test_cases {
        let verdicts = effect_round_trip(
            (test_case.tampering, test_case.tampered),
            test_case.dropping,
        );
        let (_, verdict, reason, error_check) = verdicts
            .iter()
            .find(|(reference, _, _, _)| reference == test_case.tampered)
            .expect("the tampered case is judged");
        assert_eq!(
            (
                verdict.as_str(),
                reason.contains(test_case.expected_reason),
                error_check.as_str()
            ),
            (
                test_case.expected_verdict,
                true,
                test_case.expected_error_check
            ),
            "{}: {reason}",
            test_case.description
        );
        let declared = verdicts
            .iter()
            .find(|(reference, _, _, _)| reference.ends_with("#declared_unchanged"))
            .expect("the case declaring no change is judged");
        assert_eq!(
            (
                declared.1.as_str(),
                declared.2.contains("declares its statements leave")
            ),
            ("failed", true),
            "{}: a case declaring no change whose statement changes the state fails: {}",
            test_case.description,
            declared.2
        );
    }
}

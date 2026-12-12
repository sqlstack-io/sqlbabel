use crate::audit::tests::helpers::{
    BIGQUERY_TEXT, HASH, POSTGRES_TEXT, audited, effect_result, error_result,
    identified_error_result, probed_effect_result, write,
};
use crate::audit::tests::test_types::AuditTestCase;

#[test]
fn given_a_re_recorded_case_when_compared_then_only_the_same_answer_matches() {
    let test_cases = [
        AuditTestCase {
            description: "the same error matches",
            stored: |dir| error_result(dir, "42804"),
            fresh: |dir| error_result(dir, "42804"),
            expected_outcome: "matched",
            expected_detail: "",
        },
        AuditTestCase {
            description: "an error of another SQLSTATE differs",
            stored: |dir| error_result(dir, "42804"),
            fresh: |dir| error_result(dir, "22012"),
            expected_outcome: "differed",
            expected_detail: "22012",
        },
        AuditTestCase {
            description: "a re-recording with a query ID of its own matches",
            stored: |dir| identified_error_result(dir, ("42804", "\"aa\"")),
            fresh: |dir| identified_error_result(dir, ("42804", "\"bb\"")),
            expected_outcome: "matched",
            expected_detail: "",
        },
        AuditTestCase {
            description: "a re-recording carrying the stored result's query ID is a copy, so invalid",
            stored: |dir| identified_error_result(dir, ("42804", "\"aa\"")),
            fresh: |dir| identified_error_result(dir, ("42804", "\"aa\"")),
            expected_outcome: "invalid",
            expected_detail: "a copy, not a second run",
        },
        AuditTestCase {
            description: "a re-recording without the query ID its stored result has is invalid",
            stored: |dir| identified_error_result(dir, ("42804", "\"aa\"")),
            fresh: |dir| identified_error_result(dir, ("42804", "null")),
            expected_outcome: "invalid",
            expected_detail: "cannot be told from a copy",
        },
        AuditTestCase {
            description: "a re-recording with a query ID its stored result lacks matches",
            stored: |dir| identified_error_result(dir, ("42804", "null")),
            fresh: |dir| identified_error_result(dir, ("42804", "\"bb\"")),
            expected_outcome: "matched",
            expected_detail: "",
        },
        AuditTestCase {
            description: "a fresh result that does not parse is invalid",
            stored: |dir| error_result(dir, "42804"),
            fresh: |dir| write(dir, &format!("{HASH}.json"), "{ not json"),
            expected_outcome: "invalid",
            expected_detail: "",
        },
        AuditTestCase {
            description: "an effect whose receipt matches matches, its receipt read with it rather than as a result",
            stored: |dir| effect_result(dir, 3),
            fresh: |dir| effect_result(dir, 3),
            expected_outcome: "matched",
            expected_detail: "",
        },
        AuditTestCase {
            description: "an effect whose statement touched other rows differs",
            stored: |dir| effect_result(dir, 3),
            fresh: |dir| effect_result(dir, 2),
            expected_outcome: "differed",
            expected_detail: "statement 0",
        },
        AuditTestCase {
            description: "an effect whose receipt does not parse is invalid",
            stored: |dir| effect_result(dir, 3),
            fresh: |dir| {
                effect_result(dir, 3);
                write(dir, &format!("{HASH}.effect.json"), "{ not json");
            },
            expected_outcome: "invalid",
            expected_detail: "does not parse",
        },
        AuditTestCase {
            description: "a BigQuery probe, which reads a table in no order, matches with its rows in another order",
            stored: |dir| probed_effect_result(dir, BIGQUERY_TEXT, &["x", "y", "z"]),
            fresh: |dir| probed_effect_result(dir, BIGQUERY_TEXT, &["z", "x", "y"]),
            expected_outcome: "matched",
            expected_detail: "",
        },
        AuditTestCase {
            description: "a BigQuery probe holding other rows differs",
            stored: |dir| probed_effect_result(dir, BIGQUERY_TEXT, &["x", "y", "z"]),
            fresh: |dir| probed_effect_result(dir, BIGQUERY_TEXT, &["x", "y", "y"]),
            expected_outcome: "differed",
            expected_detail: "probe 0 before",
        },
        AuditTestCase {
            description: "a PostgreSQL probe, which orders its rows, differs with its rows in another order",
            stored: |dir| probed_effect_result(dir, POSTGRES_TEXT, &["x", "y", "z"]),
            fresh: |dir| probed_effect_result(dir, POSTGRES_TEXT, &["z", "x", "y"]),
            expected_outcome: "differed",
            expected_detail: "probe 0 before",
        },
    ];
    for test_case in test_cases {
        let entries = audited(test_case.stored, test_case.fresh);
        assert_eq!(
            entries.len(),
            1,
            "{}: one entry per case",
            test_case.description
        );
        assert!(
            entries[0].starts_with(test_case.expected_outcome)
                && entries[0].contains(test_case.expected_detail),
            "{}: {}",
            test_case.description,
            entries[0]
        );
    }
}

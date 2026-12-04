//! Effect journal lines imported as receipts, and the lines that leave a case pending.

use crate::postgres::journal::_helpers::outcomes::recorded_failure;
use crate::postgres::journal::models::JournalFailure;
use crate::postgres::journal::tests::helpers::effect_import;
use crate::postgres::journal::tests::test_types::{EffectImportTestCase, RecordedFailureTestCase};

/// One row a statement returned, as a journal line holds it.
const ROWS: &str = r#"{ "columns": [{ "name": "a", "type_name": "INT4", "type_text": "integer" }], "rows": [["1"]], "row_count": 1 }"#;

#[test]
fn given_effect_journal_lines_when_imported_then_each_answers_only_its_own_case() {
    let test_cases = [
        EffectImportTestCase {
            description: "a full answer writes the receipt, its probe files and the metadata, and no other case's",
            outcomes: 1,
            own_hash: true,
            returning: "",
            returned: "null",
            no_result_set: false,
            expected_effects: 1,
            expected_pending: 0,
            expected_receipt: true,
        },
        EffectImportTestCase {
            description: "an answer missing a statement's outcome leaves the case pending",
            outcomes: 0,
            own_hash: true,
            returning: "",
            returned: "null",
            no_result_set: false,
            expected_effects: 0,
            expected_pending: 1,
            expected_receipt: false,
        },
        EffectImportTestCase {
            description: "an answer the recorder ran for another pending case, as after an edit to the case, leaves it pending",
            outcomes: 1,
            own_hash: false,
            returning: "",
            returned: "null",
            no_result_set: false,
            expected_effects: 0,
            expected_pending: 1,
            expected_receipt: false,
        },
        EffectImportTestCase {
            description: "rows a statement returned, which the case records, are written and read back with the receipt",
            outcomes: 1,
            own_hash: true,
            returning: "returning = true\n",
            returned: ROWS,
            no_result_set: false,
            expected_effects: 1,
            expected_pending: 0,
            expected_receipt: true,
        },
        EffectImportTestCase {
            description: "a case recording returned rows the line lacks stays pending",
            outcomes: 1,
            own_hash: true,
            returning: "returning = true\n",
            returned: "null",
            no_result_set: false,
            expected_effects: 0,
            expected_pending: 1,
            expected_receipt: false,
        },
        EffectImportTestCase {
            description: "a case recording returned rows imports a statement the server answered with no result set, as BEGIN, with none",
            outcomes: 1,
            own_hash: true,
            returning: "returning = true\n",
            returned: "null",
            no_result_set: true,
            expected_effects: 1,
            expected_pending: 0,
            expected_receipt: true,
        },
        EffectImportTestCase {
            description: "a line saying a statement returned rows and no result set contradicts itself and leaves the case pending",
            outcomes: 1,
            own_hash: true,
            returning: "returning = true\n",
            returned: ROWS,
            no_result_set: true,
            expected_effects: 0,
            expected_pending: 1,
            expected_receipt: false,
        },
        EffectImportTestCase {
            description: "rows a statement returned, which the case does not record, leave it pending",
            outcomes: 1,
            own_hash: true,
            returning: "",
            returned: ROWS,
            no_result_set: false,
            expected_effects: 0,
            expected_pending: 1,
            expected_receipt: false,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            effect_import(
                (test_case.outcomes, test_case.own_hash),
                (
                    test_case.returning,
                    (test_case.no_result_set, test_case.returned)
                )
            ),
            (
                test_case.expected_effects,
                test_case.expected_pending,
                false,
                test_case.expected_receipt
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_postgres_errors_when_recorded_then_only_the_case_s_own_classes_are_outcomes() {
    let test_cases = [
        RecordedFailureTestCase {
            description: "a DROP of an object another one uses raises 2BP01, which the case's objects alone cause",
            sqlstate: "2BP01",
            expected_recorded: Some("2BP01"),
        },
        RecordedFailureTestCase {
            description: "a shared class, division by zero, still records",
            sqlstate: "22012",
            expected_recorded: Some("22012"),
        },
        RecordedFailureTestCase {
            description: "a duplicate key's 23505, which the case's rows and keys alone raise, records",
            sqlstate: "23505",
            expected_recorded: Some("23505"),
        },
        RecordedFailureTestCase {
            description: "55006, a TRUNCATE or DROP of a table the case's own open cursor reads, records",
            sqlstate: "55006",
            expected_recorded: Some("55006"),
        },
        RecordedFailureTestCase {
            description: "another object-state error of class 55, such as a lock not available, stays no outcome",
            sqlstate: "55P03",
            expected_recorded: None,
        },
        RecordedFailureTestCase {
            description: "a NULL in a NOT NULL column's 23502 records",
            sqlstate: "23502",
            expected_recorded: Some("23502"),
        },
        RecordedFailureTestCase {
            description: "a foreign key's 23503, which the profile reads as no kind, stays no outcome",
            sqlstate: "23503",
            expected_recorded: None,
        },
        RecordedFailureTestCase {
            description: "an aborted transaction's 25P02 stays no outcome",
            sqlstate: "25P02",
            expected_recorded: None,
        },
        RecordedFailureTestCase {
            description: "a serialization failure's 40001 stays no outcome",
            sqlstate: "40001",
            expected_recorded: None,
        },
        RecordedFailureTestCase {
            description: "the recording account's missing privilege, 42501, stays no outcome",
            sqlstate: "42501",
            expected_recorded: None,
        },
    ];
    for test_case in test_cases {
        let failure = JournalFailure {
            sqlstate: test_case.sqlstate.to_owned(),
            message: "the message".to_owned(),
        };
        let recorded = recorded_failure(&failure)
            .ok()
            .and_then(|recorded| recorded.sqlstate);
        assert_eq!(
            recorded.as_deref(),
            test_case.expected_recorded,
            "{}",
            test_case.description
        );
    }
}

//! SQLite's stored cells, each its storage class and value, read as the values DuckDB holds.

use crate::sqlite::profile::tests::helpers::read;
use crate::sqlite::profile::tests::test_types::StoredCellsTestCase;

#[test]
fn given_stored_sqlite_cells_when_read_then_each_column_holds_its_one_class_or_fails() {
    let test_cases = [
        StoredCellsTestCase {
            description: "integers are 64-bit, NULL beside them",
            type_name: "INTEGER",
            cells: &[
                Some("integer:42"),
                None,
                Some("integer:-9223372036854775808"),
            ],
            expected_values: Some(&["42", "", "-9223372036854775808"]),
        },
        StoredCellsTestCase {
            description: "reals read back exactly, the infinities included",
            type_name: "REAL",
            cells: &[Some("real:0.30000000000000004"), Some("real:-inf")],
            expected_values: Some(&["0.30000000000000004", "-inf"]),
        },
        StoredCellsTestCase {
            description: "blobs are hex bytes",
            type_name: "BLOB",
            cells: &[Some("blob:00ff")],
            expected_values: Some(&["00ff"]),
        },
        StoredCellsTestCase {
            description: "a column of NULLs alone is recorded as NULL",
            type_name: "NULL",
            cells: &[None, None],
            expected_values: Some(&["", ""]),
        },
        StoredCellsTestCase {
            description: "a text cell in a column recorded as INTEGER fails",
            type_name: "INTEGER",
            cells: &[Some("integer:1"), Some("text:2")],
            expected_values: None,
        },
        StoredCellsTestCase {
            description: "a value in a column recorded as NULL fails",
            type_name: "NULL",
            cells: &[None, Some("integer:1")],
            expected_values: None,
        },
        StoredCellsTestCase {
            description: "a NaN, which SQLite never stores, fails",
            type_name: "REAL",
            cells: &[Some("real:nan")],
            expected_values: None,
        },
        StoredCellsTestCase {
            description: "a result type that is no storage class fails",
            type_name: "NUMERIC",
            cells: &[Some("integer:1")],
            expected_values: None,
        },
    ];
    for test_case in test_cases {
        let read = read(test_case.type_name, test_case.cells);
        assert_eq!(
            read.as_ref().ok().map(Vec::as_slice),
            test_case
                .expected_values
                .map(|values| values
                    .iter()
                    .map(|value| (*value).to_owned())
                    .collect::<Vec<_>>())
                .as_deref(),
            "{}: {read:?}",
            test_case.description
        );
    }
}

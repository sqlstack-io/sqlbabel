use crate::tree::models::{Column, Node, Value};
use crate::writing::errors::Refusal;
use crate::writing::main::write_sql::write_sql;
use crate::writing::models::Warehouse;
use crate::writing::tests::helpers::column;
use crate::writing::tests::test_types::{SpellingTestCase, UnwritableTestCase};

#[test]
fn given_quotes_in_names_and_text_when_writing_then_they_cannot_end_the_quoting() {
    let test_cases = [
        SpellingTestCase {
            description: "Snowflake",
            warehouse: Warehouse::Snowflake,
            expected_name: "\"a\"\"b`c\\\"",
            expected_text: "'a\\'b\\\\\\n'",
        },
        SpellingTestCase {
            description: "Databricks",
            warehouse: Warehouse::Databricks,
            expected_name: "`a\"b``c\\`",
            expected_text: "'a\\'b\\\\\\n'",
        },
        SpellingTestCase {
            description: "BigQuery",
            warehouse: Warehouse::BigQuery,
            expected_name: "`a\"b\\`c\\\\`",
            expected_text: "'a\\'b\\\\\\n'",
        },
        SpellingTestCase {
            description: "PostgreSQL",
            warehouse: Warehouse::Postgres,
            expected_name: "\"a\"\"b`c\\\"",
            expected_text: "'a''b\\\n'",
        },
        SpellingTestCase {
            description: "ClickHouse",
            warehouse: Warehouse::ClickHouse,
            expected_name: "`a\"b\\`c\\\\`",
            expected_text: "'a\\'b\\\\\\n'",
        },
        SpellingTestCase {
            description: "DuckDB",
            warehouse: Warehouse::DuckDb,
            expected_name: "\"a\"\"b`c\\\"",
            expected_text: "'a''b\\\n'",
        },
    ];

    for test_case in test_cases {
        let text = Node::Value(Value::Text("a'b\\\n".to_owned()));
        assert_eq!(
            (
                write_sql(&column("a\"b`c\\"), test_case.warehouse, &|_| None),
                write_sql(&text, test_case.warehouse, &|_| None)
            ),
            (
                Ok(test_case.expected_name.to_owned()),
                Ok(test_case.expected_text.to_owned())
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_unwritable_names_or_text_when_writing_then_refuses() {
    let test_cases = [
        UnwritableTestCase {
            description: "an empty column name",
            node: column(""),
            expected_refusal: Refusal::Unwritable,
        },
        UnwritableTestCase {
            description: "an empty table name",
            node: Node::Column(Column {
                relation: Some(String::new()),
                name: "a".to_owned(),
            }),
            expected_refusal: Refusal::Unwritable,
        },
        UnwritableTestCase {
            description: "a NUL character in text",
            node: Node::Value(Value::Text("a\0b".to_owned())),
            expected_refusal: Refusal::Unwritable,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write_sql(&test_case.node, Warehouse::DuckDb, &|_| None),
            Err(test_case.expected_refusal),
            "{}",
            test_case.description
        );
    }
}

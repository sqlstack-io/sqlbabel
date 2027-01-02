use crate::tree::models::{Column, DecimalConstant, Node, Value};
use crate::writing::errors::Refusal;
use crate::writing::main::write_sql::write_sql;
use crate::writing::models::Piece::{Number, Operand, Sql};
use crate::writing::models::Warehouse;
use crate::writing::tests::helpers::{column, divide, only};
use crate::writing::tests::test_types::{
    DecimalTestCase, HoldTestCase, SpellingTestCase, UnwritableTestCase,
};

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
                write_sql(&column("a\"b`c\\"), test_case.warehouse, only(|_| None)),
                write_sql(&text, test_case.warehouse, only(|_| None))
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
        UnwritableTestCase {
            description: "a number of 39 digits",
            node: Node::Value(Value::Decimal(DecimalConstant {
                unscaled: 10_i128.pow(38),
                scale: 2,
            })),
            expected_refusal: Refusal::Unwritable,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write_sql(&test_case.node, Warehouse::DuckDb, only(|_| None)),
            Err(test_case.expected_refusal),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_decimal_when_writing_then_every_digit_and_its_type_are_kept() {
    let test_cases = [
        DecimalTestCase {
            description: "a zero after the point stays",
            warehouse: Warehouse::Databricks,
            unscaled: 150,
            scale: 2,
            expected_sql: "1.50",
        },
        DecimalTestCase {
            description: "zeros the digits lack are added",
            warehouse: Warehouse::Snowflake,
            unscaled: -5,
            scale: 3,
            expected_sql: "-0.005",
        },
        DecimalTestCase {
            description: "no decimals, but still a decimal",
            warehouse: Warehouse::Postgres,
            unscaled: 7,
            scale: 0,
            expected_sql: "7.",
        },
        DecimalTestCase {
            description: "every number is a decimal on Snowflake",
            warehouse: Warehouse::Snowflake,
            unscaled: 7,
            scale: 0,
            expected_sql: "7",
        },
        DecimalTestCase {
            description: "as many digits as decimals",
            warehouse: Warehouse::DuckDb,
            unscaled: 25,
            scale: 2,
            expected_sql: "0.25",
        },
        DecimalTestCase {
            description: "the most a NUMERIC holds after the point",
            warehouse: Warehouse::BigQuery,
            unscaled: -15,
            scale: 9,
            expected_sql: "NUMERIC '-0.000000015'",
        },
        DecimalTestCase {
            description: "one more is a BIGNUMERIC",
            warehouse: Warehouse::BigQuery,
            unscaled: 15,
            scale: 10,
            expected_sql: "BIGNUMERIC '0.0000000015'",
        },
        DecimalTestCase {
            description: "the most a NUMERIC holds before the point",
            warehouse: Warehouse::BigQuery,
            unscaled: 10_i128.pow(28),
            scale: 0,
            expected_sql: "NUMERIC '10000000000000000000000000000'",
        },
        DecimalTestCase {
            description: "one more before the point is a BIGNUMERIC",
            warehouse: Warehouse::BigQuery,
            unscaled: 10_i128.pow(29),
            scale: 0,
            expected_sql: "BIGNUMERIC '100000000000000000000000000000'",
        },
        DecimalTestCase {
            description: "ClickHouse is never given a floating-point number",
            warehouse: Warehouse::ClickHouse,
            unscaled: 150,
            scale: 2,
            expected_sql: "toDecimal128('1.50', 2)",
        },
    ];

    for test_case in test_cases {
        let number = Node::Value(Value::Decimal(DecimalConstant {
            unscaled: test_case.unscaled,
            scale: test_case.scale,
        }));
        assert_eq!(
            write_sql(&number, test_case.warehouse, only(|_| None)),
            Ok(test_case.expected_sql.to_owned()),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_divisor_when_writing_then_only_a_written_number_other_than_zero_loses_its_nullif() {
    let over = |divisor: i64| divide(column("a"), Node::Value(Value::Integer(divisor)));
    let test_cases = [
        HoldTestCase {
            description: "a written number is never zero",
            node: over(-1),
            expected_sql: r#""a"/(-1)"#.to_owned(),
        },
        HoldTestCase {
            description: "a written zero",
            node: over(0),
            expected_sql: r#""a"/NULLIF(0, 0)"#.to_owned(),
        },
        HoldTestCase {
            description: "a column may be zero",
            node: divide(column("a"), column("b")),
            expected_sql: r#""a"/NULLIF("b", 0)"#.to_owned(),
        },
    ];
    let recipe = only(|_| {
        Some(vec![
            Operand(0),
            Sql("/"),
            Sql("NULLIF("),
            Operand(1),
            Sql(", "),
            Number(0),
            Sql(")"),
        ])
    });

    for test_case in test_cases {
        assert_eq!(
            write_sql(&test_case.node, Warehouse::DuckDb, recipe),
            Ok(test_case.expected_sql.to_owned()),
            "{}",
            test_case.description
        );
    }
}

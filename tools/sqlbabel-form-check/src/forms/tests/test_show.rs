use crate::forms::_helpers::show::show;
use crate::forms::models::{Asked, AskedColumn, Kind};
use crate::forms::tests::test_types::{FloatColumnTestCase, ZeroSignTestCase};

#[test]
fn given_a_floating_point_column_when_the_warehouse_has_no_such_width_then_it_is_refused() {
    let test_cases = [
        FloatColumnTestCase {
            description: "Snowflake, 32 bits",
            warehouse: "snowflake",
            bits: 32,
            expected_unread: Some("UnsupportedTypes"),
        },
        FloatColumnTestCase {
            description: "Snowflake, 64 bits",
            warehouse: "snowflake",
            bits: 64,
            expected_unread: None,
        },
        FloatColumnTestCase {
            description: "BigQuery, 32 bits",
            warehouse: "bigquery",
            bits: 32,
            expected_unread: Some("UnsupportedTypes"),
        },
        FloatColumnTestCase {
            description: "BigQuery, 64 bits",
            warehouse: "bigquery",
            bits: 64,
            expected_unread: None,
        },
        FloatColumnTestCase {
            description: "Databricks, which has 32 bits",
            warehouse: "databricks",
            bits: 32,
            expected_unread: None,
        },
    ];

    for test_case in test_cases {
        let shown = show(&Asked {
            warehouse: test_case.warehouse.to_owned(),
            sql: "-A".to_owned(),
            columns: vec![AskedColumn {
                name: "A".to_owned(),
                kind: Kind::Float(test_case.bits),
            }],
        });
        assert_eq!(
            shown.unread.as_deref(),
            test_case.expected_unread,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_bigquery_sql_when_a_zero_can_have_either_sign_then_duckdb_is_told() {
    let test_cases = [
        ZeroSignTestCase {
            description: "a rounding",
            sql: "ROUND(a)",
            expected_names: &["sign of a zero on BigQuery"],
        },
        ZeroSignTestCase {
            description: "adding 0 leaves no minus sign",
            sql: "ROUND(a) + 0",
            expected_names: &[],
        },
        ZeroSignTestCase {
            description: "adding a written -0 keeps it",
            sql: "ROUND(a) + -0e0",
            expected_names: &["sign of a zero on BigQuery"],
        },
        ZeroSignTestCase {
            description: "an exact -0.0 cannot be read",
            sql: "ROUND(a) + -0.0",
            expected_names: &["not read"],
        },
        ZeroSignTestCase {
            description: "subtracting 0 keeps it too",
            sql: "ROUND(a) - 0",
            expected_names: &["sign of a zero on BigQuery"],
        },
        ZeroSignTestCase {
            description: "a column holds no -0",
            sql: "a + b",
            expected_names: &[],
        },
        ZeroSignTestCase {
            description: "nor does its opposite give two zeros",
            sql: "-a",
            expected_names: &[],
        },
        ZeroSignTestCase {
            description: "an infinity is not put right by adding 0",
            sql: "IEEE_DIVIDE(1, ROUND(a)) + 0",
            expected_names: &["number changed by the sign of a zero on BigQuery"],
        },
        ZeroSignTestCase {
            description: "0 added before it does",
            sql: "IEEE_DIVIDE(1, ROUND(a) + 0)",
            expected_names: &["sign of a zero on BigQuery"],
        },
        ZeroSignTestCase {
            description: "rounding down never makes a -0",
            sql: "FLOOR(a)",
            expected_names: &[],
        },
        ZeroSignTestCase {
            description: "rounding up does",
            sql: "CEIL(a)",
            expected_names: &["sign of a zero on BigQuery"],
        },
        ZeroSignTestCase {
            description: "an odd power passes the sign on",
            sql: "POWER(ROUND(a), 3)",
            expected_names: &["sign of a zero on BigQuery"],
        },
        ZeroSignTestCase {
            description: "an even one does not",
            sql: "POWER(ROUND(a), 2)",
            expected_names: &[],
        },
        ZeroSignTestCase {
            description: "nor one that is not whole",
            sql: "POWER(ROUND(a), 0.5)",
            expected_names: &[],
        },
        ZeroSignTestCase {
            description: "an ordinary divide fails on zero and only its answer can be one",
            sql: "a / b",
            expected_names: &["sign of a zero on BigQuery"],
        },
    ];

    for test_case in test_cases {
        let shown = show(&Asked {
            warehouse: "bigquery".to_owned(),
            sql: test_case.sql.to_owned(),
            columns: ["a", "b"]
                .map(|name| AskedColumn {
                    name: name.to_owned(),
                    kind: Kind::Float(64),
                })
                .into(),
        });
        let names: Vec<&str> = shown.written.get("duckdb").map_or_else(
            || vec!["not read"],
            |written| {
                written
                    .differences
                    .iter()
                    .copied()
                    .filter(|name| name.contains("sign of a zero"))
                    .collect()
            },
        );
        assert_eq!(names, test_case.expected_names, "{}", test_case.description);
    }
}

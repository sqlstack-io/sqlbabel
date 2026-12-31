use crate::forms::_helpers::show::show;
use crate::forms::models::{Asked, AskedColumn, Kind};
use crate::forms::tests::test_types::FloatColumnTestCase;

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

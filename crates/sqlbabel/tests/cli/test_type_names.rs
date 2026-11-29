use crate::helpers::{converted_first_value, databricks_column};
use crate::test_types::{ChainValueTestCase, ValueTestCase};

#[test]
fn given_system_typeof_of_an_aggregate_when_converting_then_the_query_still_aggregates() {
    let test_cases = [
        ValueTestCase {
            description: "SYSTEM$TYPEOF of SUM alone returns one row, not one per input row",
            sql: "SELECT TO_VARCHAR(COUNT(*)) AS n FROM (SELECT REGEXP_REPLACE(SYSTEM$TYPEOF(SUM(x)), \
                  '\\\\[.*\\\\]$', '') AS t FROM (SELECT 1 AS x UNION ALL SELECT 2))",
            expected_value: "1",
        },
        ValueTestCase {
            description: "SYSTEM$TYPEOF of a window aggregate stays one row per input row",
            sql: "SELECT TO_VARCHAR(COUNT(*)) AS n FROM (SELECT REGEXP_REPLACE(SYSTEM$TYPEOF(SUM(x) OVER ()), \
                  '\\\\[.*\\\\]$', '') AS t FROM (SELECT 1 AS x UNION ALL SELECT 2))",
            expected_value: "2",
        },
        ValueTestCase {
            description: "SYSTEM$TYPEOF of a scalar subquery's aggregate stays one row per input row",
            sql: "SELECT TO_VARCHAR(COUNT(*)) AS n FROM (SELECT REGEXP_REPLACE(SYSTEM$TYPEOF((SELECT SUM(1))), \
                  '\\\\[.*\\\\]$', '') AS t FROM (SELECT 1 AS x UNION ALL SELECT 2))",
            expected_value: "2",
        },
        ValueTestCase {
            description: "SYSTEM$TYPEOF of IN over a subquery's aggregate stays one row per input row",
            sql: "WITH t AS (SELECT 1 AS x UNION ALL SELECT 2) SELECT TO_VARCHAR(COUNT(*)) AS n FROM \
                  (SELECT REGEXP_REPLACE(SYSTEM$TYPEOF(x IN (SELECT MAX(x) FROM t)), '\\\\[.*\\\\]$', '') AS r FROM t)",
            expected_value: "2",
        },
        ValueTestCase {
            description: "SYSTEM$TYPEOF of a column stays one row per input row",
            sql: "SELECT TO_VARCHAR(COUNT(*)) AS n FROM (SELECT REGEXP_REPLACE(SYSTEM$TYPEOF(x), \
                  '\\\\[.*\\\\]$', '') AS t FROM (SELECT 1 AS x UNION ALL SELECT 2))",
            expected_value: "2",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_typeof_of_an_aggregate_when_converting_then_the_query_still_aggregates() {
    let test_cases = [
        ChainValueTestCase {
            description: "TYPEOF of an aggregate still aggregates the rows into one",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1 AS INT)), (CAST(2 AS INT)) AS input(x)) SELECT typeof(sum(x)) AS r FROM input",
            expected_value: "Text(\"bigint\")",
        },
        ChainValueTestCase {
            description: "TYPEOF of a column stays one value per row",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1 AS INT)), (CAST(2 AS INT)) AS input(x)) SELECT typeof(x) AS r FROM input",
            expected_value: "Text(\"int\"), Text(\"int\")",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            databricks_column(test_case.sql).as_deref(),
            Ok(test_case.expected_value),
            "{}",
            test_case.description
        );
    }
}

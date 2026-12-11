use crate::helpers::databricks_column;
use crate::test_types::ChainValueTestCase;

#[test]
fn given_timestamp_nanos_in_a_default_session_when_run_then_duckdb_raises_as_databricks_does() {
    let test_cases = [
        ChainValueTestCase {
            description: "an INT count",
            sql: "SELECT timestamp_nanos(12) AS r",
            expected_value: "Nanosecond-precision timestamp types is not enabled",
        },
        ChainValueTestCase {
            description: "a DECIMAL count",
            sql: "SELECT timestamp_nanos(CAST(1.5 AS DECIMAL(10, 2))) AS r",
            expected_value: "Nanosecond-precision timestamp types is not enabled",
        },
        ChainValueTestCase {
            description: "a NULL BIGINT, as Databricks raises before reading any row",
            sql: "SELECT timestamp_nanos(CAST(NULL AS BIGINT)) AS r",
            expected_value: "Nanosecond-precision timestamp types is not enabled",
        },
    ];
    for test_case in test_cases {
        let result = databricks_column(test_case.sql);
        assert!(
            result
                .as_ref()
                .is_err_and(|error| error.contains(test_case.expected_value)),
            "{}: {result:?}",
            test_case.description
        );
    }
}

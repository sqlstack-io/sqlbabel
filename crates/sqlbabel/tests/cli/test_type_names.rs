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

#[test]
fn given_a_minus_on_an_integer_literal_when_converting_then_the_literal_is_typed_as_spark_reads_the_signed_number()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "-2147483648 is an INT, as the minus is part of the literal",
            sql: "SELECT typeof(-2147483648) AS r",
            expected_value: "Text(\"int\")",
        },
        ChainValueTestCase {
            description: "-2147483649 is past INT, so a BIGINT",
            sql: "SELECT typeof(-2147483649) AS r",
            expected_value: "Text(\"bigint\")",
        },
        ChainValueTestCase {
            description: "-9223372036854775808 is a BIGINT",
            sql: "SELECT typeof(-9223372036854775808) AS r",
            expected_value: "Text(\"bigint\")",
        },
        ChainValueTestCase {
            description: "-9223372036854775809 is past BIGINT, so a DECIMAL of scale 0",
            sql: "SELECT typeof(-9223372036854775809) AS r",
            expected_value: "Text(\"decimal(19,0)\")",
        },
        ChainValueTestCase {
            description: "a minus on a parenthesised 2147483648 negates a BIGINT",
            sql: "SELECT typeof(-(2147483648)) AS r",
            expected_value: "Text(\"bigint\")",
        },
        ChainValueTestCase {
            description: "a minus on a small negative literal stays in INT",
            sql: "SELECT - -5 AS r",
            expected_value: "Int(5)",
        },
        ChainValueTestCase {
            description: "-2147483648 + 1 stays in INT",
            sql: "SELECT -2147483648 + 1 AS r",
            expected_value: "Int(-2147483647)",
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

#[test]
fn given_arithmetic_past_a_signed_literal_type_when_run_then_duckdb_raises_as_databricks_does() {
    let test_cases = [
        ChainValueTestCase {
            description: "-2147483648 - 1 overflows INT",
            sql: "SELECT -2147483648 - 1 AS r",
            expected_value: "Out of Range",
        },
        ChainValueTestCase {
            description: "a minus on -2147483648 overflows INT",
            sql: "SELECT - -2147483648 AS r",
            expected_value: "Out of Range",
        },
        ChainValueTestCase {
            description: "a minus on a parenthesised -2147483648 overflows INT",
            sql: "SELECT -(-2147483648) AS r",
            expected_value: "Out of Range",
        },
        ChainValueTestCase {
            description: "a minus on -9223372036854775808 overflows BIGINT",
            sql: "SELECT - -9223372036854775808 AS r",
            expected_value: "Out of Range",
        },
        ChainValueTestCase {
            description: "-9223372036854775808 - 1 overflows BIGINT",
            sql: "SELECT -9223372036854775808 - 1 AS r",
            expected_value: "Out of Range",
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

#[test]
fn given_a_minus_on_an_integer_expression_at_its_minimum_when_run_then_duckdb_raises_as_databricks_does()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "a minus on CAST(-2147483648 AS INT) overflows INT",
            sql: "SELECT - CAST(-2147483648 AS INT) AS r",
            expected_value: "Out of Range",
        },
        ChainValueTestCase {
            description: "a minus on an INT expression reaching -2147483648 overflows INT",
            sql: "SELECT -(CAST(-2147483647 AS INT) - 1) AS r",
            expected_value: "Out of Range",
        },
        ChainValueTestCase {
            description: "a minus on CAST(-128 AS TINYINT) overflows TINYINT",
            sql: "SELECT - CAST(-128 AS TINYINT) AS r",
            expected_value: "Out of Range",
        },
        ChainValueTestCase {
            description: "a minus on CAST(-32768 AS SMALLINT) overflows SMALLINT",
            sql: "SELECT - CAST(-32768 AS SMALLINT) AS r",
            expected_value: "Out of Range",
        },
        ChainValueTestCase {
            description: "a minus on CAST(-9223372036854775808 AS BIGINT) overflows BIGINT",
            sql: "SELECT - CAST(-9223372036854775808 AS BIGINT) AS r",
            expected_value: "Out of Range",
        },
        ChainValueTestCase {
            description: "NEGATIVE of CAST(-2147483648 AS INT) overflows INT",
            sql: "SELECT NEGATIVE(CAST(-2147483648 AS INT)) AS r",
            expected_value: "Out of Range",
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

#[test]
fn given_a_minus_on_an_integer_expression_within_its_range_when_run_then_it_keeps_the_type() {
    let test_cases = [
        ChainValueTestCase {
            description: "a minus on CAST(-2147483647 AS INT) is INT 2147483647",
            sql: "SELECT - CAST(-2147483647 AS INT) AS r",
            expected_value: "Int(2147483647)",
        },
        ChainValueTestCase {
            description: "a minus on a TINYINT stays TINYINT",
            sql: "SELECT typeof(- CAST(-127 AS TINYINT)) AS r",
            expected_value: "Text(\"tinyint\")",
        },
        ChainValueTestCase {
            description: "a minus on a SMALLINT stays SMALLINT",
            sql: "SELECT typeof(- CAST(-32767 AS SMALLINT)) AS r",
            expected_value: "Text(\"smallint\")",
        },
        ChainValueTestCase {
            description: "NEGATIVE of 2147483648 is the BIGINT -2147483648",
            sql: "SELECT typeof(NEGATIVE(2147483648)) || ' ' || NEGATIVE(2147483648) AS r",
            expected_value: "Text(\"bigint -2147483648\")",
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

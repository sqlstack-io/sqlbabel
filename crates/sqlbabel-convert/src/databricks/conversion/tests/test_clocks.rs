//! The clock functions and DATEPART converted to DuckDB, and the shapes refused: types, one reading per statement, and reads inside a transaction.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::analysis::main::analyze_effect::analyze_effect;
use crate::databricks::conversion::models::DatabricksType;
use crate::databricks::conversion::tests::test_types::{
    ConvertTestCase, DivergenceTestCase, EffectTestCase, RefuseTestCase,
};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_a_clock_or_datepart_call_when_converted_then_it_keeps_the_databricks_type() {
    let test_cases = [
        ConvertTestCase {
            description: "the timestamp clocks read DuckDB's statement start as a session-zone TIMESTAMP, also at precision 6",
            query: "SELECT now() AS a, getdate(6) AS b, current_timestamp AS c, current_timestamp() AS d FROM input",
            expected_sql: &[
                "get_current_timestamp() AS \"a\"",
                "get_current_timestamp() AS \"b\"",
                "get_current_timestamp() AS \"c\"",
                "get_current_timestamp() AS \"d\"",
            ],
            expected_types: &[
                DatabricksType::Timestamp,
                DatabricksType::Timestamp,
                DatabricksType::Timestamp,
                DatabricksType::Timestamp,
            ],
        },
        ConvertTestCase {
            description: "the date, local timestamp and time clocks keep Databricks' DATE, TIMESTAMP_NTZ and TIME, the local timestamp and time also at precision 6",
            query: "SELECT curdate() AS a, current_date AS b, localtimestamp() AS c, current_time AS d, localtime() AS e, localtimestamp(6) AS f, current_time(6) AS g, localtime(6) AS h FROM input",
            expected_sql: &[
                "current_date AS \"a\"",
                "current_date AS \"b\"",
                "current_localtimestamp() AS \"c\"",
                "current_localtime() AS \"d\"",
                "current_localtime() AS \"e\"",
                "current_localtimestamp() AS \"f\"",
                "current_localtime() AS \"g\"",
                "current_localtime() AS \"h\"",
            ],
            expected_types: &[
                DatabricksType::Date,
                DatabricksType::Date,
                DatabricksType::TimestampNtz,
                DatabricksType::Time,
                DatabricksType::Time,
                DatabricksType::TimestampNtz,
                DatabricksType::Time,
                DatabricksType::Time,
            ],
        },
        ConvertTestCase {
            description: "HOUR of a TIME, and DATEPART of an interval's days counted toward zero",
            query: "SELECT hour(current_time) AS h, DATEPART('DAY', INTERVAL '-1' DAY) AS d FROM input",
            expected_sql: &["CAST(hour(current_localtime()) AS INTEGER) AS \"h\""],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "DATEPART's YEAROFWEEK is the ISO week-numbering year, of a date and of a timestamp",
            query: "SELECT DATEPART('YEAROFWEEK', DATE'2005-01-02') AS d, DATEPART('yearofweek', TIMESTAMP'2005-01-02 12:00:00') AS t FROM input",
            expected_sql: &[
                "CAST(isoyear(DATE '2005-01-02') AS INTEGER) AS \"d\"",
                "CAST(isoyear(CAST('2005-01-02 12:00:00' AS TIMESTAMPTZ)) AS INTEGER) AS \"t\"",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        for expected in test_case.expected_sql {
            assert!(
                converted.sql.contains(expected),
                "{}: {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<DatabricksType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_a_clock_or_datepart_call_outside_its_rules_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "a timestamp clock below microseconds, which Databricks rejects",
            query: "SELECT now(3) AS a, current_timestamp(0) AS b FROM input",
            expected_reason: "Databricks rejects a TIMESTAMP clock read at a seconds precision below 6",
        },
        RefuseTestCase {
            description: "a timestamp clock at precision 9, which needs Databricks' nanosecond types",
            query: "SELECT current_timestamp(9) AS r FROM input",
            expected_reason: "no rule converts CURRENT_TIMESTAMP of",
        },
        RefuseTestCase {
            description: "a date clock given a precision",
            query: "SELECT curdate(6) AS r FROM input",
            expected_reason: "no rule converts CURDATE of",
        },
        RefuseTestCase {
            description: "a local timestamp clock at precision 3",
            query: "SELECT localtimestamp(3) AS r FROM input",
            expected_reason: "no rule converts LOCALTIMESTAMP of",
        },
        RefuseTestCase {
            description: "a time clock at a precision below microseconds, which no recording shows",
            query: "SELECT current_time(3) AS r FROM input",
            expected_reason: "no rule converts CURRENT_TIME of",
        },
        RefuseTestCase {
            description: "a bare keyword other than a clock",
            query: "SELECT current_user AS r FROM input",
            expected_reason: "no rule converts CURRENT_USER written without parentheses",
        },
        RefuseTestCase {
            description: "DATEPART of a field Databricks does not know",
            query: "SELECT DATEPART('FORTNIGHT', current_timestamp) AS r FROM input",
            expected_reason: "no rule converts DATEPART of",
        },
        RefuseTestCase {
            description: "DATEPART of an hour from an interval, which no rule reads",
            query: "SELECT DATEPART('HOUR', INTERVAL '3' DAY) AS r FROM input",
            expected_reason: "no rule converts DATEPART of",
        },
    ];
    for test_case in test_cases {
        let reason = analyze(&format!("{FIXTURE}{}", test_case.query))
            .expect_err(test_case.description)
            .reason;
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_a_clock_read_in_effect_statements_when_converted_then_only_one_outside_a_transaction_converts()
 {
    let test_cases = [
        EffectTestCase {
            description: "a clock read in an autocommit insert converts, read once for the statement",
            setup: &["CREATE TABLE log (ok BOOLEAN)"],
            statements: &["INSERT INTO log SELECT now() IS NOT NULL AS ok"],
            expected_statements: &[
                "INSERT INTO \"log\" SELECT (get_current_timestamp() IS NOT NULL) AS \"ok\"",
            ],
            expected_refusal: "",
        },
        EffectTestCase {
            description: "a clock read inside a transaction is refused, as DuckDB reads it once per transaction",
            setup: &[
                "CREATE TABLE log (ok BOOLEAN) TBLPROPERTIES ('delta.feature.catalogManaged' = 'supported')",
            ],
            statements: &[
                "BEGIN TRANSACTION",
                "INSERT INTO log SELECT now() IS NOT NULL AS ok",
                "COMMIT",
            ],
            expected_statements: &[],
            expected_refusal: "no rule converts a clock read inside a transaction",
        },
        EffectTestCase {
            description: "a column default reading the clock is refused",
            setup: &[],
            statements: &["CREATE TABLE log (a INT, t TIMESTAMP DEFAULT current_timestamp())"],
            expected_statements: &[],
            expected_refusal: "no rule converts a column default that reads the clock",
        },
    ];
    for test_case in test_cases {
        let setup: Vec<String> = test_case
            .setup
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        let converted = analyze_effect((&setup, &statements), &[], false);
        let converted_statements: Vec<String> = converted
            .as_ref()
            .map_or_else(|_| Vec::new(), |converted| converted.statements.clone());
        let reason: String = converted
            .as_ref()
            .map_or_else(|refusal| refusal.reason.clone(), |_| String::new());
        let expected_statements: Vec<String> = test_case
            .expected_statements
            .iter()
            .map(|sql| (*sql).to_owned())
            .collect();
        assert_eq!(
            (
                converted_statements,
                reason.contains(test_case.expected_refusal),
                reason.is_empty()
            ),
            (
                expected_statements,
                true,
                test_case.expected_refusal.is_empty()
            ),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_a_value_shown_in_the_session_time_zone_when_converted_then_it_relies_on_the_session_zone()
{
    let test_cases = [
        DivergenceTestCase {
            description: "a TIMESTAMP literal, read as wall time in the session zone",
            query: "SELECT TIMESTAMP '2016-07-30 12:34:56' AS r FROM input",
            expected_divergences: &["databricks_session_zone"],
        },
        DivergenceTestCase {
            description: "CURRENT_TIMESTAMP, shown in the session zone",
            query: "SELECT current_timestamp() AS r FROM input",
            expected_divergences: &["databricks_session_zone"],
        },
        DivergenceTestCase {
            description: "UNIX_SECONDS of a TIMESTAMP cast from text",
            query: "SELECT unix_seconds(CAST(s AS TIMESTAMP)) AS r FROM input",
            expected_divergences: &["databricks_session_zone"],
        },
        DivergenceTestCase {
            description: "TO_JSON of a struct holding a TIMESTAMP, written as session-zone text",
            query: "SELECT to_json(named_struct('t', TIMESTAMP '2016-07-30 12:34:56')) AS r FROM input",
            expected_divergences: &["databricks_session_zone"],
        },
        DivergenceTestCase {
            description: "TO_JSON of a struct whose TIMESTAMP field is a column",
            query: "SELECT to_json(named_struct('t', ts)) AS r FROM (SELECT CAST(s AS TIMESTAMP) AS ts FROM input)",
            expected_divergences: &["databricks_session_zone"],
        },
        DivergenceTestCase {
            description: "INLINE of an array of structs with a TIMESTAMP field, whose values are read in the session zone",
            query: "SELECT 1 AS r FROM (SELECT inline(CAST(NULL AS ARRAY<STRUCT<t: TIMESTAMP>>)))",
            expected_divergences: &["databricks_session_zone"],
        },
        DivergenceTestCase {
            description: "INLINE of an array of structs with a TIMESTAMP_NTZ field, which reads no session zone",
            query: "SELECT 1 AS r FROM (SELECT inline(CAST(NULL AS ARRAY<STRUCT<t: TIMESTAMP_NTZ>>)))",
            expected_divergences: &[],
        },
        DivergenceTestCase {
            description: "FROM_CSV into a TIMESTAMP field, read from session-zone text",
            query: "SELECT from_csv(s, 'd DATE, t TIMESTAMP') AS r FROM input",
            expected_divergences: &["databricks_session_zone"],
        },
        DivergenceTestCase {
            description: "FROM_JSON into a TIMESTAMP field, read from session-zone text",
            query: "SELECT from_json(s, 't TIMESTAMP') AS r FROM input",
            expected_divergences: &["databricks_session_zone"],
        },
        DivergenceTestCase {
            description: "FROM_UNIXTIME, text written in the session zone",
            query: "SELECT from_unixtime(x1) AS r FROM input",
            expected_divergences: &["databricks_session_zone"],
        },
        DivergenceTestCase {
            description: "CONVERT_TIMEZONE without a source zone, which Databricks reads as the session's",
            query: "SELECT convert_timezone('UTC', TIMESTAMP_NTZ '2024-01-01 10:00:00') AS r FROM input",
            expected_divergences: &["databricks_session_zone"],
        },
        DivergenceTestCase {
            description: "CONVERT_TIMEZONE with a source zone of a TIMESTAMP_NTZ, which reads no session zone",
            query: "SELECT convert_timezone('UTC', 'UTC', TIMESTAMP_NTZ '2024-01-01 10:00:00') AS r FROM input",
            expected_divergences: &[],
        },
        DivergenceTestCase {
            description: "a TIMESTAMP_NTZ literal, a wall time with no zone",
            query: "SELECT TIMESTAMP_NTZ '2016-07-30 12:34:56' AS r FROM input",
            expected_divergences: &[],
        },
        DivergenceTestCase {
            description: "a DATE literal",
            query: "SELECT DATE '2016-07-30' AS r FROM input",
            expected_divergences: &[],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        let relied: Vec<&str> = converted
            .provenance
            .divergences
            .keys()
            .map(String::as_str)
            .filter(|divergence| *divergence == "databricks_session_zone")
            .collect();
        assert_eq!(
            relied, test_case.expected_divergences,
            "{}",
            test_case.description
        );
    }
}

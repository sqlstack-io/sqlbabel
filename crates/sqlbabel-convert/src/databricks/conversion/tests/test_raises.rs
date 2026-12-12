//! Databricks functions that raise: the query's own RAISE_ERROR and ASSERT_TRUE, argument rejections, and IP readings no recording shows.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::models::{DatabricksType, Element};
use crate::databricks::conversion::tests::test_types::{
    ConstructDivergenceTestCase, ConvertTestCase, DivergenceTestCase, RefuseTestCase,
};
use crate::databricks::zones::constants::{REGION_LOOKUP, UNREAD_ZONE_ERROR};
use crate::databricks::zones::main::with_zone_rules::with_zone_rules;

/// What the refusal of a NULL literal beside an operand that can raise says.
const NULL_OPERAND: &str = "a NULL literal beside an operand that can raise";

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_a_function_that_raises_when_converted_then_duckdb_raises_as_databricks_does() {
    let test_cases = [
        ConvertTestCase {
            description: "FROM_UTC_TIMESTAMP shifts by a region name ICU holds from 1970 on, keeps the instant for a zone at offset zero; text no zone ID can be raises, other zones loudly",
            query: "SELECT from_utc_timestamp(CAST(s AS TIMESTAMP), s) AS t FROM input",
            expected_sql: &[
                "AND NOT (strpos(\"s\", '/') > 0 AND \"s\" IN (SELECT name FROM pg_timezone_names()) AND NOT regexp_full_match(\"s\", 'SystemV/.*|Canada/East-Saskatchewan|US/Pacific-New')) THEN CASE WHEN NOT regexp_full_match(\"s\", '[\\x00-\\x20]*([A-Za-z][A-Za-z0-9~/._+-]+|(UTC|GMT|UT)[+-][0-9:]+|[+-][0-9:]+|Z)[\\x00-\\x20]*')",
                "< TIMESTAMPTZ '1970-01-01 00:00:00+00' THEN CAST(error('no rule reads this region name before 1970 as Databricks reads it') AS TIMESTAMPTZ)",
                "timezone('UTC', timezone((CASE WHEN \"s\" IN ('UTC', 'GMT', 'UT', 'Z', 'Etc/UTC', 'Etc/GMT') THEN 'UTC' ELSE \"s\" END),",
                "THEN CAST(error('argument rejected: the text names no time zone') AS TIMESTAMPTZ)",
                "ELSE CAST(error('no rule reads this zone name as Databricks reads a zone') AS TIMESTAMPTZ) END",
            ],
            expected_types: &[DatabricksType::Timestamp],
        },
        ConvertTestCase {
            description: "CONVERT_TIMEZONE of a timestamp is its UTC wall clock, and a timestamp as the zone is never one",
            query: "SELECT convert_timezone(CAST(s AS TIMESTAMP), CAST(s AS TIMESTAMP)) AS t FROM input",
            expected_sql: &[
                "WHEN TRUE THEN CAST(error('argument rejected: the text names no time zone') AS TIMESTAMP)",
                "AS TIMESTAMP) END) AS \"t\"",
            ],
            expected_types: &[DatabricksType::TimestampNtz],
        },
        ConvertTestCase {
            description: "IP_HOST of text rejects what is no address and raises loudly for shapes no recording shows",
            query: "SELECT ip_host(s) AS h, try_ip_host(s) AS t, ip_cidr_contains(s, s) AS c FROM input",
            expected_sql: &[
                "error('argument rejected: the value is no IP address or CIDR block')",
                "error('no recording shows how Databricks reads this IP address or CIDR block')",
                "list_transform([{'b': \"s\", 'a': \"s\"}], lambda ip_s:",
                "WHEN ip_b['v'] <> ip_h['v'] THEN FALSE",
            ],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::String,
                DatabricksType::Boolean,
            ],
        },
        ConvertTestCase {
            description: "FORMAT_NUMBER of a DOUBLE rounds its exact value to the places, raising past the digits every reading of it agrees on",
            query: "SELECT format_number(CAST(x1 AS DOUBLE), 2) AS r FROM input",
            expected_sql: &[
                "printf('%.' || least(2, 340) || 'f', CASE WHEN",
                "THEN (CASE WHEN CAST(\"x1\" AS DOUBLE) > 0 THEN '\u{221e}' ELSE '-\u{221e}' END)",
                "java_double_digits#?: a DOUBLE shown to more than 15 significant digits",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "CONV of a DOUBLE reads Java's text up to its dot, raising where Java's first digit is ambiguous",
            query: "SELECT conv(CAST(x1 AS DOUBLE), 10, 36) AS r FROM input",
            expected_sql: &[
                "WHEN isnan(CAST(\"x1\" AS DOUBLE)) THEN 'NaN'",
                "THEN CAST(CAST(trunc(abs(CAST(\"x1\" AS DOUBLE))) AS BIGINT) AS VARCHAR)",
                "java_double_digits#?: a DOUBLE just below the one-digit value it rounds to",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "ST_GEOGFROMTEXT rejects WKT past longitude 180 or latitude 90 as an invalid argument, as Databricks does",
            query: "SELECT st_astext(st_geogfromtext(s)) AS r FROM input",
            expected_sql: &[
                "ELSE 90 END)) THEN CAST(error('argument rejected: the text is no WKT shape') AS GEOMETRY)",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "RAISE_ERROR raises the user's message, null for NULL, as the query's own error",
            query: "SELECT raise_error(s) AS r FROM input",
            expected_sql: &[
                "CAST(error('raised by the query: ' || coalesce(\"s\", 'null')) AS VARCHAR) AS \"r\"",
            ],
            expected_types: &[DatabricksType::Null],
        },
        ConvertTestCase {
            description: "ASSERT_TRUE is NULL for a true condition and raises its message for a false or NULL one",
            query: "SELECT assert_true(x1 > 0, s) AS r FROM input",
            expected_sql: &[
                "THEN NULL ELSE error('raised by the query: ' || coalesce(\"s\", 'null')) END)",
            ],
            expected_types: &[DatabricksType::Null],
        },
        ConvertTestCase {
            description: "COUNTER_DIFF rejects a negative counter before taking any difference",
            query: "SELECT counter_diff(x1) OVER (ORDER BY ordinal) AS r FROM input",
            expected_sql: &[
                "CASE WHEN \"x1\" < 0 THEN CAST(error('argument rejected: the counter value is negative') AS INTEGER) WHEN \"x1\" >= last_value(",
            ],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "FORMAT_NUMBER writes at most 340 places of an integer, and raises past them for a DECIMAL no recording shows",
            query: "SELECT format_number(x1, x1) AS i, format_number(CAST(x1 AS DECIMAL(5, 2)), x1) AS d FROM input",
            expected_sql: &[
                "repeat('0', least(\"x1\", 340))",
                "CASE WHEN \"x1\" > 340 THEN CAST(error('no recording shows FORMAT_NUMBER of a DECIMAL with more than 340 places') AS VARCHAR)",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::String],
        },
        ConvertTestCase {
            description: "ARRAY_REPEAT rejects a count past the most elements an array holds",
            query: "SELECT array_repeat(s, x1) AS r FROM input",
            expected_sql: &["WHEN \"x1\" > 2147483632 THEN CAST(error('argument rejected: "],
            expected_types: &[DatabricksType::Array(Element::String)],
        },
        ConvertTestCase {
            description: "SEQUENCE reads a STRING bound beside an INT one as BIGINT, raising for text that is no whole number",
            query: "SELECT sequence(s, x1) AS r FROM input",
            expected_sql: &[
                "THEN CAST(trim(\"s\", ' ') AS BIGINT) WHEN",
                "THEN CAST(error('text rejected as a number: ",
            ],
            expected_types: &[DatabricksType::Array(Element::BigInt)],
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
fn given_a_raising_function_of_arguments_databricks_rejects_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "an IP function of a number, which Databricks rejects",
            query: "SELECT ip_version(x1) AS r FROM input",
            expected_reason: "IP_VERSION of (INT)",
        },
        RefuseTestCase {
            description: "ASSERT_TRUE of a condition that is no BOOLEAN, which Databricks rejects",
            query: "SELECT assert_true(x1) AS r FROM input",
            expected_reason: "ASSERT_TRUE of (INT)",
        },
        RefuseTestCase {
            description: "SEQUENCE of two STRING bounds, which Databricks rejects",
            query: "SELECT sequence(s, s) AS r FROM input",
            expected_reason: "SEQUENCE of (STRING, STRING)",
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
fn given_a_null_literal_beside_an_operand_a_recorded_case_shows_when_converted_then_duckdb_reads_it_as_databricks_does()
 {
    let test_cases = [
        ConvertTestCase {
            description: "an overflowing sum of the input rows before a cast NULL is evaluated, as Databricks raises on it",
            query: "SELECT (x1 + 1) + CAST(NULL AS INT) AS r FROM input",
            expected_sql: &["IS NULL THEN NULL END) AS INTEGER) AS \"r\""],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a division of the input rows before a NULL typed DOUBLE is evaluated as a DOUBLE",
            query: "SELECT (1 / x1) + CAST(NULL AS DOUBLE) AS r FROM input",
            expected_sql: &["IS NULL THEN NULL END) AS DOUBLE) AS \"r\""],
            expected_types: &[DatabricksType::Double],
        },
        ConvertTestCase {
            description: "a column of a joined subquery that casts the input rows, before a NULL, is evaluated",
            query: "SELECT b.v + CAST(NULL AS INT) AS r FROM input AS a JOIN (SELECT ordinal, CAST(s AS INT) AS v FROM input) AS b ON a.ordinal = b.ordinal",
            expected_sql: &["IS NULL THEN NULL END) AS INTEGER) AS \"r\""],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a NULL first beside an aggregate of an overflowing sum stays the add, which DuckDB folds to NULL as Databricks does",
            query: "SELECT CAST(NULL AS INT) + SUM(x1 + 1) AS r FROM input",
            expected_sql: &["CAST(NULL AS INTEGER)"],
            expected_types: &[DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "a NULL first beside a window over an overflowing sum stays the add",
            query: "SELECT CAST(NULL AS INT) + SUM(x1 + 1) OVER () AS r FROM input",
            expected_sql: &["CAST(NULL AS INTEGER)"],
            expected_types: &[DatabricksType::BigInt],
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
fn given_a_null_literal_beside_an_operand_that_can_raise_on_rows_of_values_when_converted_then_it_is_refused()
 {
    let test_cases = [
        RefuseTestCase {
            description: "an aggregate of an overflowing sum before a NULL, an order no recorded case shows",
            query: "SELECT SUM(x1 + 1) + CAST(NULL AS INT) AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a join condition on a column of a joined subquery that casts the input rows, a place no recorded case shows",
            query: "SELECT a.ordinal AS r FROM input AS a JOIN (SELECT ordinal, CAST(s AS INT) AS v FROM input) AS b ON b.v + CAST(NULL AS INT) = 1",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a filter on an overflowing sum before a NULL, a place no recorded case shows",
            query: "SELECT x1 FROM input WHERE (x1 + 1) + CAST(NULL AS INT) = 1",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "the NULL on the left of a subtraction from a cast of the input rows, an operator no recorded case shows",
            query: "SELECT CAST(NULL AS INT) - CAST(s AS INT) AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "the NULL on the left of a column of a joined subquery that casts the input rows",
            query: "SELECT CAST(NULL AS INT) + b.v AS r FROM input AS a JOIN (SELECT ordinal, CAST(s AS INT) AS v FROM input) AS b ON a.ordinal = b.ordinal",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a NULL beside an overflowing difference on rows of a join, an operator no recorded case shows",
            query: "SELECT (b.x1 - 1) - CAST(NULL AS INT) AS r FROM input AS a JOIN input AS b ON a.ordinal = b.ordinal",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "REPEAT of an overflowing sum a NULL number of times, the NULL second",
            query: "SELECT repeat(CAST(x1 + 1 AS STRING), CAST(NULL AS INT)) AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a VALUES cell adding a cast that rejects its text to a NULL first, on no rows a block reads",
            query: "SELECT a FROM VALUES (CAST(NULL AS INT) + CAST('x' AS INT)) AS v(a)",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a division of the input rows compared with a bare NULL",
            query: "SELECT (1 / x1) = NULL AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a subquery reading the input rows",
            query: "SELECT (x1 * 2) - CAST(NULL AS INT) AS r FROM (SELECT x1 FROM input) AS q",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a column of a subquery that casts the input rows",
            query: "SELECT v + CAST(NULL AS INT) AS r FROM (SELECT CAST(s AS INT) AS v FROM input) AS q",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a column of a common table that casts the input rows",
            query: ", c AS (SELECT CAST(s AS INT) AS v FROM input) SELECT v + CAST(NULL AS INT) AS r FROM c",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a column of a joined subquery that divides the input rows",
            query: "SELECT v = NULL AS r FROM input AS a JOIN (SELECT ordinal, 1 / x1 AS v FROM input) AS b ON a.ordinal = b.ordinal",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a LATERAL subquery reading a column of a subquery that casts the input rows",
            query: "SELECT l.r FROM (SELECT CAST(s AS INT) AS v FROM input) AS q, LATERAL (SELECT v + CAST(NULL AS INT) AS r) AS l",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "DATE_ADD of a cast of the input rows and a NULL day count",
            query: "SELECT date_add(CAST(s AS DATE), CAST(NULL AS INT)) AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "SUBSTRING of a cast of an overflowing sum from a NULL position",
            query: "SELECT substring(CAST(x1 + 1 AS STRING), CAST(NULL AS INT)) AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "SUBSTRING from a NULL position written as an operator on a NULL",
            query: "SELECT substring(CAST(x1 + 1 AS STRING), CAST(NULL AS INT) + 0) AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "LIKE of a cast of an overflowing sum and a NULL pattern",
            query: "SELECT CAST(x1 + 1 AS STRING) LIKE CAST(NULL AS STRING) AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "TRIM of NULL characters from a cast of an overflowing sum",
            query: "SELECT trim(CAST(NULL AS STRING) FROM CAST(x1 + 1 AS STRING)) AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a NULL subscript of an array holding an overflowing sum",
            query: "SELECT array(x1 + 1)[CAST(NULL AS INT)] AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a VALUES cell adding a NULL to a cast that rejects its text",
            query: "SELECT a FROM VALUES (CAST('x' AS INT) + CAST(NULL AS INT)) AS v(a)",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "a simple CASE of an overflowing sum with a NULL WHEN value",
            query: "SELECT CASE x1 + 1 WHEN NULL THEN 1 ELSE 0 END AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "an overflowing sum BETWEEN NULL bounds",
            query: "SELECT (x1 + 1) BETWEEN NULL AND NULL AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "PMOD of an overflowing sum by a NULL",
            query: "SELECT pmod(x1 + 1, CAST(NULL AS INT)) AS r FROM input",
            expected_reason: NULL_OPERAND,
        },
        RefuseTestCase {
            description: "CONCAT of a cast of the input rows and a NULL",
            query: "SELECT concat(CAST(x1 + 1 AS STRING), CAST(NULL AS STRING)) AS r FROM input",
            expected_reason: NULL_OPERAND,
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
fn given_a_null_literal_beside_an_operand_databricks_folds_when_converted_then_it_converts() {
    let test_cases = [
        ConvertTestCase {
            description: "constants only, which Databricks folds to NULL as DuckDB does",
            query: "SELECT (2147483647 + 1) + CAST(NULL AS INT) AS r",
            expected_sql: &["+ CAST(NULL AS INTEGER)"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a subquery of constants, which Databricks folds to NULL as DuckDB does",
            query: "SELECT (a + 1) + CAST(NULL AS INT) AS r FROM (SELECT 2147483647 AS a) AS s",
            expected_sql: &["+ CAST(NULL AS INTEGER)"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "rows of range(), which Databricks folds to NULL as DuckDB does",
            query: "SELECT (id + 1) + CAST(NULL AS BIGINT) AS r FROM range(3)",
            expected_sql: &["+ CAST(NULL AS BIGINT)"],
            expected_types: &[DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "a column of the input rows beside NULL, which cannot raise",
            query: "SELECT x1 + CAST(NULL AS INT) AS r FROM input",
            expected_sql: &["+ CAST(NULL AS INTEGER)"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a simple CASE of a column of the input rows with a NULL WHEN value",
            query: "SELECT CASE x1 WHEN NULL THEN 1 ELSE 0 END AS r FROM input",
            expected_sql: &["= NULL)"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a function of a column of the input rows and a NULL, which cannot raise",
            query: "SELECT repeat(s, CAST(NULL AS INT)) AS r FROM input",
            expected_sql: &["CAST(NULL AS INTEGER)"],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "a VALUES cell calling a function of a negative literal and a NULL, which cannot raise",
            query: "SELECT a FROM VALUES (coalesce(-1, CAST(NULL AS INT))) AS v(a)",
            expected_sql: &["CAST(NULL AS INTEGER)"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a VALUES cell adding a NULL to a constant, which cannot raise",
            query: "SELECT a FROM VALUES (1 + CAST(NULL AS INT)) AS v(a)",
            expected_sql: &["+ CAST(NULL AS INTEGER)"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "the NULL on the left of a cast of the input rows, which Databricks evaluates first and returns NULL for",
            query: "SELECT CAST(NULL AS INT) + CAST(s AS INT) AS r FROM input",
            expected_sql: &["CAST(NULL AS INTEGER) +"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "the NULL on the left of an overflowing sum of the input rows",
            query: "SELECT CAST(NULL AS INT) + (x1 + 1) AS r FROM input",
            expected_sql: &["CAST(NULL AS INTEGER) +"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a NULL beside an overflowing sum on rows of a join, which Databricks folds to NULL as DuckDB does",
            query: "SELECT (b.x1 + 1) + CAST(NULL AS INT) AS r FROM input AS a JOIN input AS b ON a.ordinal = b.ordinal",
            expected_sql: &["+ CAST(NULL AS INTEGER)"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "REPEAT of a NULL an overflowing number of times, which Databricks evaluates first and returns NULL for",
            query: "SELECT repeat(CAST(NULL AS STRING), x1 + 1) AS r FROM input",
            expected_sql: &["CAST(NULL AS VARCHAR)"],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "an operand that can raise beside a column rather than a NULL",
            query: "SELECT (x1 + 1) + x1 AS r FROM input",
            expected_sql: &["+ \"x1\")"],
            expected_types: &[DatabricksType::Int],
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
fn given_zone_rules_refused_when_a_zone_function_converts_then_it_reads_no_region_name() {
    let test_cases = [
        DivergenceTestCase {
            description: "a zone column converts with only the check for zones at offset zero",
            query: "SELECT from_utc_timestamp(CAST('2020-01-01 00:00:00' AS TIMESTAMP), s) AS a FROM input",
            expected_divergences: &["databricks_session_zone", "zone_names"],
        },
        DivergenceTestCase {
            description: "a literal region name converts, raising for it at run time",
            query: "SELECT convert_timezone('Asia/Tokyo', 'UTC', CAST('2020-01-01 00:00:00' AS TIMESTAMP_NTZ)) AS a FROM input",
            expected_divergences: &["zone_names"],
        },
    ];
    for test_case in test_cases {
        let converted =
            with_zone_rules(false, || analyze(&format!("{FIXTURE}{}", test_case.query)))
                .expect("the query converts");
        let relied: Vec<&str> = converted
            .provenance
            .divergences
            .keys()
            .map(String::as_str)
            .collect();

        assert_eq!(
            relied, test_case.expected_divergences,
            "{}",
            test_case.description
        );
        assert!(
            !converted.sql.contains(REGION_LOOKUP) && converted.sql.contains(UNREAD_ZONE_ERROR),
            "{}: {}",
            test_case.description,
            converted.sql
        );
    }
}

#[test]
fn given_a_zone_function_reading_a_region_name_when_converted_then_the_function_relies_on_zone_rules()
 {
    let test_cases = [
        ConstructDivergenceTestCase {
            description: "a literal quoting the region lookup relies on nothing",
            query: "SELECT 'SELECT name FROM pg_timezone_names()' AS a FROM input",
            expected_divergences: &[],
        },
        ConstructDivergenceTestCase {
            description: "CONVERT_TIMEZONE to a literal region name relies on zone_rules itself",
            query: "SELECT convert_timezone('UTC', 'Asia/Tokyo', CAST('2020-01-01 00:00:00' AS TIMESTAMP_NTZ)) AS a FROM input",
            expected_divergences: &[
                ("zone_names", &["fn:CONVERT_TIMEZONE"]),
                ("zone_rules", &["fn:CONVERT_TIMEZONE"]),
            ],
        },
        ConstructDivergenceTestCase {
            description: "FROM_UTC_TIMESTAMP of a zone column relies on zone_rules itself",
            query: "SELECT from_utc_timestamp(CAST('2020-01-01 00:00:00' AS TIMESTAMP), s) AS a FROM input",
            expected_divergences: &[
                (
                    "databricks_session_zone",
                    &["fn:FROM_UTC_TIMESTAMP", "node:cast"],
                ),
                ("zone_names", &["fn:FROM_UTC_TIMESTAMP"]),
                ("zone_rules", &["fn:FROM_UTC_TIMESTAMP"]),
            ],
        },
        ConstructDivergenceTestCase {
            description: "CONVERT_TIMEZONE between zones always at offset zero reads no region name",
            query: "SELECT convert_timezone('UTC', 'Etc/UTC', CAST('2020-01-01 00:00:00' AS TIMESTAMP_NTZ)) AS a FROM input",
            expected_divergences: &[("zone_names", &["fn:CONVERT_TIMEZONE"])],
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect("the query converts");
        let relied: Vec<(&str, Vec<&str>)> = converted
            .provenance
            .divergences
            .iter()
            .map(|(divergence, constructs)| {
                (
                    divergence.as_str(),
                    constructs.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            relied,
            test_case
                .expected_divergences
                .iter()
                .map(|(divergence, constructs)| (*divergence, constructs.to_vec()))
                .collect::<Vec<_>>(),
            "{}",
            test_case.description
        );
    }
}

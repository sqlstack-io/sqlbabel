use crate::helpers::{databricks_column, databricks_column_with};
use crate::test_types::{ChainValueTestCase, FlaggedColumnTestCase, RunErrorTestCase};

#[test]
fn given_databricks_zone_functions_of_region_names_when_running_then_duckdb_returns_what_databricks_returned()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "TIMESTAMP_NANOS floors fractional counts and trims only trailing zeros",
            sql: "SELECT CAST(timestamp_nanos(x) AS STRING) = e AS r FROM VALUES (CAST(-2.50 AS DECIMAL(10,2)), '1969-12-31 23:59:59.999999997'), (CAST(120.99 AS DECIMAL(10,2)), '1970-01-01 00:00:00.00000012'), (CAST(0.01 AS DECIMAL(10,2)), '1970-01-01 00:00:00') AS v(x, e)",
            expected_value: "Boolean(true), Boolean(true), Boolean(true)",
        },
        ChainValueTestCase {
            description: "UNIX_NANOS keeps the digits below a microsecond even beyond exact DOUBLE precision",
            sql: "SELECT unix_nanos(timestamp_nanos(x)) AS r FROM VALUES (1469882096123456789L), (-7L) AS v(x)",
            expected_value: "Decimal(Decimal { width: 21, scale: 0, value: 1469882096123456789 }), Decimal(Decimal { width: 21, scale: 0, value: -7 })",
        },
        ChainValueTestCase {
            description: "CONVERT_TIMEZONE to a region from the UTC session gives its wall clock",
            sql: "SELECT convert_timezone(z, t) = e AS r FROM VALUES ('Asia/Tokyo', TIMESTAMP_NTZ'1999-12-31 23:59:59.999999', TIMESTAMP_NTZ'2000-01-01 08:59:59.999999'), ('America/New_York', TIMESTAMP_NTZ'2024-02-29 00:00:00', TIMESTAMP_NTZ'2024-02-28 19:00:00') AS v(z, t, e)",
            expected_value: "Boolean(true), Boolean(true)",
        },
        ChainValueTestCase {
            description: "CONVERT_TIMEZONE from one region to another reads the wall clock in the first",
            sql: "SELECT convert_timezone(s, z, t) = e AS r FROM VALUES ('America/New_York', 'Asia/Tokyo', TIMESTAMP_NTZ'2024-02-28 19:00:00', TIMESTAMP_NTZ'2024-02-29 09:00:00') AS v(s, z, t, e)",
            expected_value: "Boolean(true)",
        },
        ChainValueTestCase {
            description: "FROM_UTC_TIMESTAMP gives the instant whose UTC wall clock is the region's, and UTC keeps it",
            sql: "SELECT from_utc_timestamp(t, z) = e AS r FROM VALUES (TIMESTAMP_NTZ'2016-07-30 12:34:56', 'UTC', TIMESTAMP'2016-07-30 12:34:56'), (TIMESTAMP_NTZ'2024-02-29 00:00:00', 'Asia/Tokyo', TIMESTAMP'2024-02-29 09:00:00'), (TIMESTAMP_NTZ'1999-12-31 23:59:59.999999', 'America/New_York', TIMESTAMP'1999-12-31 18:59:59.999999') AS v(t, z, e)",
            expected_value: "Boolean(true), Boolean(true), Boolean(true)",
        },
        ChainValueTestCase {
            description: "TO_UTC_TIMESTAMP reads the wall clock in the region",
            sql: "SELECT to_utc_timestamp(t, z) = e AS r FROM VALUES (TIMESTAMP_NTZ'2024-02-29 00:00:00', 'Asia/Tokyo', TIMESTAMP'2024-02-28 15:00:00'), (TIMESTAMP_NTZ'1999-12-31 23:59:59.999999', 'America/New_York', TIMESTAMP'2000-01-01 04:59:59.999999') AS v(t, z, e)",
            expected_value: "Boolean(true), Boolean(true)",
        },
        ChainValueTestCase {
            description: "TO_UTC_TIMESTAMP of a time the clocks skip moves it later by the shift, and of a time they repeat takes the earlier instant, as Java does",
            sql: "SELECT to_utc_timestamp(t, 'America/New_York') = e AS r FROM VALUES (TIMESTAMP_NTZ'2024-03-10 02:30:00', TIMESTAMP'2024-03-10 07:30:00'), (TIMESTAMP_NTZ'2024-11-03 01:30:00', TIMESTAMP'2024-11-03 05:30:00') AS v(t, e)",
            expected_value: "Boolean(true), Boolean(true)",
        },
        ChainValueTestCase {
            description: "TO_UTC_TIMESTAMP of a time Antarctica/Vostok repeats when its clocks went back seven hours on 1994-02-01 takes the earlier instant, as Java does, and of the hour after it the only one",
            sql: "SELECT to_utc_timestamp(t, 'Antarctica/Vostok') = e AS r FROM VALUES (TIMESTAMP_NTZ'1994-01-31 20:30:00', TIMESTAMP'1994-01-31 13:30:00'), (TIMESTAMP_NTZ'1994-01-31 23:00:00', TIMESTAMP'1994-01-31 16:00:00'), (TIMESTAMP_NTZ'1994-02-01 00:30:00', TIMESTAMP'1994-02-01 00:30:00') AS v(t, e)",
            expected_value: "Boolean(true), Boolean(true), Boolean(true)",
        },
        ChainValueTestCase {
            description: "CONVERT_TIMEZONE from Antarctica/Vostok reads a repeated wall clock at its earlier instant",
            sql: "SELECT convert_timezone('Antarctica/Vostok', 'UTC', t) = e AS r FROM VALUES (TIMESTAMP_NTZ'1994-01-31 20:30:00', TIMESTAMP_NTZ'1994-01-31 13:30:00') AS v(t, e)",
            expected_value: "Boolean(true)",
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
fn given_databricks_zone_functions_of_zones_no_rule_reads_when_running_then_duckdb_raises() {
    let test_cases = [
        RunErrorTestCase {
            description: "a region name before 1970, where tz database releases differ, raises",
            sql: "SELECT from_utc_timestamp(t, z) AS r FROM VALUES (TIMESTAMP_NTZ'1960-01-01 00:00:00', 'Asia/Tokyo') AS v(t, z)",
            expected_mention: "no rule reads this region name before 1970 as Databricks reads it",
        },
        RunErrorTestCase {
            description: "an abbreviation, which Java reads otherwise, raises",
            sql: "SELECT to_utc_timestamp(t, z) AS r FROM VALUES (TIMESTAMP_NTZ'2024-01-01 00:00:00', 'PST') AS v(t, z)",
            expected_mention: "no rule reads this zone name as Databricks reads a zone",
        },
        RunErrorTestCase {
            description: "a region name ICU keeps and the tz database dropped raises",
            sql: "SELECT convert_timezone(z, t) AS r FROM VALUES ('SystemV/PST8', TIMESTAMP_NTZ'2024-01-01 00:00:00') AS v(z, t)",
            expected_mention: "no rule reads this zone name as Databricks reads a zone",
        },
    ];
    for test_case in test_cases {
        let error = databricks_column(test_case.sql).err();

        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_zone_functions_under_strict_when_running_then_only_zones_at_offset_zero_convert()
 {
    let test_cases = [
        FlaggedColumnTestCase {
            description: "--strict refuses zone_rules, so a region name raises rather than read DuckDB's tz database release",
            sql: "SELECT to_utc_timestamp(t, z) AS r FROM VALUES (TIMESTAMP_NTZ'2024-01-01 00:00:00', 'UTC'), (TIMESTAMP_NTZ'2024-01-01 00:00:00', 'Asia/Tokyo') AS v(t, z)",
            flags: &["--strict", "--session", "TIMEZONE=Etc/UTC"],
            expected_value: None,
            expected_mention: "no rule reads this zone name as Databricks reads a zone",
        },
        FlaggedColumnTestCase {
            description: "--strict still converts a zone at offset zero",
            sql: "SELECT to_utc_timestamp(t, 'UTC') = TIMESTAMP'2024-01-01 00:00:00' AS r FROM VALUES (TIMESTAMP_NTZ'2024-01-01 00:00:00') AS v(t)",
            flags: &["--strict", "--session", "TIMEZONE=Etc/UTC"],
            expected_value: Some("Boolean(true)"),
            expected_mention: "",
        },
        FlaggedColumnTestCase {
            description: "without --strict the same region name reads DuckDB's zone rules",
            sql: "SELECT to_utc_timestamp(t, z) = TIMESTAMP'2023-12-31 15:00:00' AS r FROM VALUES (TIMESTAMP_NTZ'2024-01-01 00:00:00', 'Asia/Tokyo') AS v(t, z)",
            flags: &[],
            expected_value: Some("Boolean(true)"),
            expected_mention: "",
        },
        FlaggedColumnTestCase {
            description: "--strict converts text quoting the region lookup, which reads no zone",
            sql: "SELECT 'SELECT name FROM pg_timezone_names()' AS r",
            flags: &["--strict"],
            expected_value: Some("Text(\"SELECT name FROM pg_timezone_names()\")"),
            expected_mention: "",
        },
    ];
    for test_case in test_cases {
        let outcome = databricks_column_with(test_case.sql, test_case.flags);

        assert_eq!(
            outcome.as_deref().ok(),
            test_case.expected_value,
            "{}: {outcome:?}",
            test_case.description
        );
        assert!(
            outcome
                .as_ref()
                .err()
                .is_none_or(|error| error.contains(test_case.expected_mention)),
            "{}: {outcome:?}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_time_windows_when_running_then_duckdb_returns_what_databricks_returned() {
    let test_cases = [
        ChainValueTestCase {
            description: "WINDOW of a TIMESTAMP is the struct of its window's start and end, and drops a row whose time is NULL",
            sql: "SELECT window(t, '10 minutes') AS r FROM VALUES (1, TIMESTAMP'2016-07-30 12:34:56'), (2, TIMESTAMP'1999-12-31 23:59:59.999999'), (3, CAST(NULL AS TIMESTAMP)) AS v(o, t) ORDER BY o",
            expected_value: r#"Text("{\"start\":\"2016-07-30T12:30:00.000Z\",\"end\":\"2016-07-30T12:40:00.000Z\"}"), Text("{\"start\":\"1999-12-31T23:50:00.000Z\",\"end\":\"2000-01-01T00:00:00.000Z\"}")"#,
        },
        ChainValueTestCase {
            description: "WINDOW of a TIMESTAMP_NTZ writes its start and end without a zone, a time on a window's edge starting it",
            sql: "SELECT window(t, '10 minutes') AS r FROM VALUES (1, TIMESTAMP_NTZ'2016-07-30 12:40:00'), (2, CAST(NULL AS TIMESTAMP_NTZ)) AS v(o, t) ORDER BY o",
            expected_value: r#"Text("{\"start\":\"2016-07-30T12:40:00.000\",\"end\":\"2016-07-30T12:50:00.000\"}")"#,
        },
        ChainValueTestCase {
            description: "a GROUP BY of WINDOW names its window `window`, and WINDOW_TIME of it is the window's last microsecond",
            sql: "SELECT concat_ws(' ', CAST(unix_micros(window_time(window)) AS STRING), CAST(c AS STRING)) AS r FROM (SELECT window, count(*) AS c FROM VALUES (TIMESTAMP'2026-01-01 00:01:00'), (TIMESTAMP'2026-01-01 00:04:59'), (TIMESTAMP'2026-01-01 00:07:30'), (CAST(NULL AS TIMESTAMP)) AS v(x1) GROUP BY window(x1, '5 minutes')) ORDER BY r",
            expected_value: r#"Text("1767225899999999 2"), Text("1767226199999999 1")"#,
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
    let error = databricks_column(
        "SELECT window(t, '1 hour') AS r FROM VALUES (TIMESTAMP'1969-12-31 23:00:00') AS v(t)",
    )
    .err();
    assert!(
        error
            .as_deref()
            .is_some_and(|error| error.contains("before 1970")),
        "WINDOW of a time before 1970 raises: {error:?}"
    );
}

#[test]
fn given_databricks_session_windows_when_running_then_duckdb_returns_what_databricks_returned() {
    let test_cases = [
        ChainValueTestCase {
            description: "a variable gap accepts the Kelvin sign in week and drops dotted I in minutes",
            sql: "SELECT session_window(t, g) AS r FROM VALUES (TIMESTAMP_NTZ'2024-02-28 23:30:00', '1 weeK'), (TIMESTAMP_NTZ'2024-02-28 23:30:00', '1 MİNUTES') AS v(t, g)",
            expected_value: r#"Text("{\"start\":\"2024-02-28T23:30:00.000\",\"end\":\"2024-03-06T23:30:00.000\"}")"#,
        },
        ChainValueTestCase {
            description: "SESSION_WINDOW of a literal gap is the struct of the time and the time plus the gap, and drops a row whose time is NULL",
            sql: "SELECT session_window(t, '1 day 2 hours') AS r FROM VALUES (1, TIMESTAMP_NTZ'2024-02-28 23:30:00'), (2, CAST(NULL AS TIMESTAMP_NTZ)) AS v(o, t) ORDER BY o",
            expected_value: r#"Text("{\"start\":\"2024-02-28T23:30:00.000\",\"end\":\"2024-03-01T01:30:00.000\"}")"#,
        },
        ChainValueTestCase {
            description: "a gap column keeps each spelling Spark reads as an interval above zero, months by the calendar, and drops text it rejects and gaps of zero or below",
            sql: "SELECT session_window(t, g) AS r FROM VALUES (1, TIMESTAMP_NTZ'2016-07-30 12:00:00', 'INTERVAL 5 MINUTES'), (2, TIMESTAMP_NTZ'2016-07-30 12:00:00', '- 5 minutes'), (3, TIMESTAMP_NTZ'2016-07-30 12:00:00', '1.5 seconds'), (4, TIMESTAMP_NTZ'2016-07-30 12:00:00', '1.5 minutes'), (5, TIMESTAMP_NTZ'2016-07-30 12:00:00', '1 day -2 hours'), (6, TIMESTAMP_NTZ'2016-07-30 12:00:00', '5minutes'), (7, TIMESTAMP_NTZ'2016-01-31 12:00:00', '1 month'), (8, TIMESTAMP_NTZ'2016-07-30 12:00:00', '10 mins'), (9, TIMESTAMP_NTZ'2016-07-30 12:00:00', '  2 days  '), (10, TIMESTAMP_NTZ'2016-07-30 12:00:00', '0 seconds'), (11, TIMESTAMP_NTZ'2016-07-30 12:00:00', '9223372036854775808 seconds'), (12, TIMESTAMP_NTZ'2016-07-30 12:00:00', '1 day 1 day'), (13, TIMESTAMP_NTZ'2016-07-30 12:00:00', CAST(NULL AS STRING)) AS v(o, t, g) ORDER BY o",
            expected_value: r#"Text("{\"start\":\"2016-07-30T12:00:00.000\",\"end\":\"2016-07-30T12:05:00.000\"}"), Text("{\"start\":\"2016-07-30T12:00:00.000\",\"end\":\"2016-07-30T12:00:01.500\"}"), Text("{\"start\":\"2016-07-30T12:00:00.000\",\"end\":\"2016-07-31T10:00:00.000\"}"), Text("{\"start\":\"2016-01-31T12:00:00.000\",\"end\":\"2016-02-29T12:00:00.000\"}"), Text("{\"start\":\"2016-07-30T12:00:00.000\",\"end\":\"2016-08-01T12:00:00.000\"}"), Text("{\"start\":\"2016-07-30T12:00:00.000\",\"end\":\"2016-08-01T12:00:00.000\"}")"#,
        },
        ChainValueTestCase {
            description: "a literal gap keeps the spellings a gap column keeps and drops the ones it drops",
            sql: "SELECT r FROM (SELECT 1 AS o, session_window(t, 'INTERVAL 5 MINUTES') AS r FROM VALUES (TIMESTAMP_NTZ'2016-07-30 12:00:00') AS v(t) UNION ALL SELECT 2, session_window(t, '- 5 minutes') AS r FROM VALUES (TIMESTAMP_NTZ'2016-07-30 12:00:00') AS v(t) UNION ALL SELECT 3, session_window(t, '1.5 minutes') AS r FROM VALUES (TIMESTAMP_NTZ'2016-07-30 12:00:00') AS v(t) UNION ALL SELECT 4, session_window(t, '1 day -2 hours') AS r FROM VALUES (TIMESTAMP_NTZ'2016-07-30 12:00:00') AS v(t) UNION ALL SELECT 5, session_window(t, '5minutes') AS r FROM VALUES (TIMESTAMP_NTZ'2016-07-30 12:00:00') AS v(t) UNION ALL SELECT 6, session_window(t, '  2 HOURS 1.5 SECONDS ') AS r FROM VALUES (TIMESTAMP_NTZ'2016-07-30 12:00:00') AS v(t) UNION ALL SELECT 7, session_window(t, '9223372036854775808 seconds') AS r FROM VALUES (TIMESTAMP_NTZ'2016-07-30 12:00:00') AS v(t) UNION ALL SELECT 8, session_window(t, '1 year') AS r FROM VALUES (TIMESTAMP_NTZ'2016-02-29 12:00:00') AS v(t)) ORDER BY o",
            expected_value: r#"Text("{\"start\":\"2016-07-30T12:00:00.000\",\"end\":\"2016-07-30T12:05:00.000\"}"), Text("{\"start\":\"2016-07-30T12:00:00.000\",\"end\":\"2016-07-31T10:00:00.000\"}"), Text("{\"start\":\"2016-07-30T12:00:00.000\",\"end\":\"2016-07-30T14:00:01.500\"}"), Text("{\"start\":\"2016-02-29T12:00:00.000\",\"end\":\"2017-02-28T12:00:00.000\"}")"#,
        },
        ChainValueTestCase {
            description: "a literal gap of zero drops every row",
            sql: "SELECT count(*) AS r FROM (SELECT session_window(t, '0 seconds') AS w FROM VALUES (TIMESTAMP_NTZ'2016-07-30 12:34:56') AS v(t))",
            expected_value: "BigInt(0)",
        },
        ChainValueTestCase {
            description: "a GROUP BY of SESSION_WINDOW merges rows within each key while each starts no later than the latest end so far, a row at that end joining, and leaves out rows without a time or a gap",
            sql: "SELECT concat_ws(' ', k, CAST(unix_micros(session_window.start) AS STRING), CAST(unix_micros(session_window.end) AS STRING), CAST(count(*) AS STRING), CAST(sum(x) AS STRING)) AS r FROM VALUES ('a', TIMESTAMP'2016-07-30 12:00:00', '30 minutes', 1), ('a', TIMESTAMP'2016-07-30 12:10:00', '1 minute', 2), ('a', TIMESTAMP'2016-07-30 12:29:59', '5 minutes', 3), ('a', TIMESTAMP'2016-07-30 12:40:00', 'not a gap', 4), ('a', TIMESTAMP'2016-07-30 12:40:00', '10 minutes', 5), ('a', TIMESTAMP'2016-07-30 12:50:00', '10 minutes', 6), ('a', CAST(NULL AS TIMESTAMP), '10 minutes', 7), ('b', TIMESTAMP'2016-07-30 12:10:00', '10 minutes', 8), ('b', TIMESTAMP'2016-07-30 12:10:00', '20 minutes', 9) AS v(k, t, g, x) GROUP BY k, session_window(t, g) ORDER BY r",
            expected_value: r#"Text("a 1469880000000000 1469882099000000 3 6"), Text("a 1469882400000000 1469883600000000 2 11"), Text("b 1469880600000000 1469881800000000 2 17")"#,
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
fn given_databricks_date_format_of_a_pattern_column_when_running_then_duckdb_returns_what_databricks_returned()
 {
    assert_eq!(
        databricks_column(
            "SELECT coalesce(date_format(x, p), '-') AS r FROM VALUES (1, DATE'2016-07-30', 'yyyy-MM-dd'), (2, DATE'2024-02-29', 'dd/MM/yyyy HH:mm'), (3, DATE'0099-12-31', 'yyyy'), (4, CAST(NULL AS DATE), 'Spark SQL'), (5, DATE'2024-02-29', CAST(NULL AS STRING)) AS v(o, x, p) ORDER BY o"
        )
        .as_deref(),
        Ok(r#"Text("2016-07-30"), Text("29/02/2024 00:00"), Text("0099"), Text("-"), Text("-")"#),
        "DATE_FORMAT writes each field of a pattern column, and is NULL where the value or the pattern is"
    );
    let test_cases = [
        RunErrorTestCase {
            description: "a pattern column holding a letter Spark rejects raises Databricks's rejection",
            sql: "SELECT date_format(x, p) AS r FROM VALUES (TIMESTAMP_NTZ'2016-07-30 12:34:56', 'Spark SQL') AS v(x, p)",
            expected_mention: "argument rejected",
        },
        RunErrorTestCase {
            description: "a pattern column of letters no rule writes raises",
            sql: "SELECT date_format(x, p) AS r FROM VALUES (TIMESTAMP_NTZ'2016-07-30 12:34:56', 'EEE yyyy') AS v(x, p)",
            expected_mention: "no rule writes",
        },
    ];
    for test_case in test_cases {
        let error = databricks_column(test_case.sql).err();
        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

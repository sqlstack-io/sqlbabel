use crate::helpers::{databricks_column, databricks_column_with};
use crate::test_types::{ChainValueTestCase, FlaggedColumnTestCase, RunErrorTestCase};

#[test]
fn given_databricks_zone_functions_of_region_names_when_running_then_duckdb_returns_what_databricks_returned()
 {
    let test_cases = [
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

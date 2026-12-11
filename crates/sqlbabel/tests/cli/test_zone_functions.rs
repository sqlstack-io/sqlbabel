use crate::helpers::databricks_column;
use crate::test_types::{ChainValueTestCase, RunErrorTestCase};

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

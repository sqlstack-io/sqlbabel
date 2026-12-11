//! BigQuery named zones converted and run on DuckDB: the instant a repeated wall time reads as.

use crate::helpers::bigquery_column;
use crate::test_types::ChainValueTestCase;

#[test]
fn given_a_bigquery_wall_time_a_zone_repeats_when_running_then_duckdb_returns_its_earlier_instant()
{
    let test_cases = [
        ChainValueTestCase {
            description: "Los Angeles fell back an hour on 2016-11-06, so 01:30 is first 08:30 UTC",
            sql: "SELECT UNIX_SECONDS(TIMESTAMP('2016-11-06 01:30:00', 'America/Los_Angeles')) AS r",
            expected_value: "BigInt(1478421000)",
        },
        ChainValueTestCase {
            description: "Vostok fell back 7 hours on 1994-02-01, so 23:59 the night before is first 16:59 UTC",
            sql: "SELECT UNIX_SECONDS(TIMESTAMP('1994-01-31 23:59:00', 'Antarctica/Vostok')) AS r",
            expected_value: "BigInt(760035540)",
        },
        ChainValueTestCase {
            description: "Kwajalein fell back 23 hours on 1969-10-01, so 23:59 the night before is first 12:59 UTC",
            sql: "SELECT UNIX_SECONDS(TIMESTAMP('1969-09-30 23:59:00', 'Pacific/Kwajalein')) AS r",
            expected_value: "BigInt(-7988460)",
        },
        ChainValueTestCase {
            description: "Juneau fell back 24 hours on 1867-10-19, the most of any zone, so a time just before the repeat ends is its reading a day earlier",
            sql: "SELECT UNIX_SECONDS(TIMESTAMP('1867-10-19 15:33:00', 'America/Juneau')) AS r",
            expected_value: "BigInt(-3225223759)",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            bigquery_column(test_case.sql).as_deref(),
            Ok(test_case.expected_value),
            "{}",
            test_case.description
        );
    }
}

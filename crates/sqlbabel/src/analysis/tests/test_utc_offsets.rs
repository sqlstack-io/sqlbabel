use crate::analysis::tests::helpers::shop_first_outcome;
use crate::analysis::tests::test_types::FirstValueTestCase;

#[test]
fn given_utc_offset_values_when_carried_through_queries_then_their_wall_times_convert() {
    let test_cases = [
        FirstValueTestCase {
            description: "an hour across the spring gap retains the original offset",
            sql: "SELECT HOUR(DATEADD(hour, 1, CONVERT_TIMEZONE('America/New_York', '2024-03-10 06:30:00'::TIMESTAMP_NTZ))::TIMESTAMP_NTZ) AS v",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "a negative half hour cannot silently take the wrong minute sign",
            sql: "SELECT DATE_PART(timezone_minute, '2024-10-01 12:00:00 -0330'::TIMESTAMP_TZ) AS v",
            expected_outcome: Err("Unproven minute sign"),
        },
        FirstValueTestCase {
            description: "epoch seconds retain the numeric scale even with an NTZ(0) target",
            sql: "SELECT DATE_PART(EPOCH_MILLISECOND, CAST(-1.25 AS TIMESTAMP_NTZ(0))) AS v",
            expected_outcome: Ok("-1250"),
        },
        FirstValueTestCase {
            description: "a whole second before the epoch uses the UTC session date",
            sql: "SELECT CAST(CAST(-1 AS TIMESTAMP_TZ) AS DATE) AS v",
            expected_outcome: Ok("1969-12-31"),
        },
        FirstValueTestCase {
            description: "a FLOAT is not a fixed point epoch count",
            sql: "SELECT CAST(1.5::FLOAT AS TIMESTAMP_NTZ) AS v",
            expected_outcome: Err("error 1007"),
        },
        FirstValueTestCase {
            description: "negative nanoseconds carry across midnight in a UTC session",
            sql: "SELECT DATE_PART(EPOCH_MILLISECOND, TIMESTAMP_LTZ_FROM_PARTS(1970,1,1,0,0,0,-123000000)) AS v",
            expected_outcome: Ok("-123"),
        },
        FirstValueTestCase {
            description: "a fractional microsecond cannot be stored in a zoned timestamp",
            sql: "SELECT TIMESTAMP_TZ_FROM_PARTS(2024,1,1,0,0,0,1001) AS v",
            expected_outcome: Err("timestamp_tz_submicro"),
        },
        FirstValueTestCase {
            description: "an explicit zone is not another numeric clock part",
            sql: "SELECT TIMESTAMP_TZ_FROM_PARTS(2024,1,1,0,0,0,0,'America/New_York') AS v",
            expected_outcome: Err("six or seven numeric parts"),
        },
        FirstValueTestCase {
            description: "UNION ALL preserves each branch's local date for the same instant",
            sql: "WITH v AS (SELECT 1 AS i, '2024-12-31 14:30:00 -0800'::TIMESTAMP_TZ AS t \
                  UNION ALL SELECT 2 AS i, '2025-01-01 04:00:00 +0530'::TIMESTAMP_TZ AS t) \
                  SELECT MONTHNAME(t) AS v FROM v WHERE i = 2",
            expected_outcome: Ok("Jan"),
        },
        FirstValueTestCase {
            description: "UNION must not deduplicate different strings instead of equal instants",
            sql: "WITH v AS (SELECT '2024-12-31 14:30:00 -0800'::TIMESTAMP_TZ AS t \
                  UNION SELECT '2025-01-01 04:00:00 +0530'::TIMESTAMP_TZ AS t) \
                  SELECT HOUR(t) AS v FROM v",
            expected_outcome: Err("reads the local time"),
        },
        FirstValueTestCase {
            description: "epoch microseconds span dates beyond the nanosecond clock",
            sql: "SELECT DATE_PART(EPOCH_MICROSECOND, column1::TIMESTAMP_NTZ(9)) AS v FROM VALUES ('9999-12-31 23:59:59.999999999')",
            expected_outcome: Ok("253402300799999999"),
        },
        FirstValueTestCase {
            description: "an empty pair of minima formats the common future fallback",
            sql: "SELECT TO_CHAR(LEAST(COALESCE(MIN(x),'9999-12-31'::TIMESTAMP_NTZ(9)), \
                  COALESCE(MIN(y),'9999-12-31'::TIMESTAMP_NTZ(9))),'YYYY-MM-DD HH24:MI:SS.FF9') AS v \
                  FROM (SELECT '2025-01-01'::TIMESTAMP_NTZ(9) AS x, '2025-02-01'::TIMESTAMP_NTZ(9) AS y) AS t WHERE FALSE",
            expected_outcome: Ok("9999-12-31 00:00:00.000000000"),
        },
        FirstValueTestCase {
            description: "a finite minimum beats the fallback without losing its ninth digit",
            sql: "SELECT TO_CHAR(LEAST(COALESCE(MIN(x),'9999-12-31'::TIMESTAMP_NTZ(9)), \
                  COALESCE(MIN(y),'9999-12-31'::TIMESTAMP_NTZ(9))),'YYYY-MM-DD HH24:MI:SS.FF9') AS v \
                  FROM (SELECT NULL::TIMESTAMP_NTZ(9) AS x, '2025-01-01 00:00:00.000000002'::TIMESTAMP_NTZ(9) AS y) AS t",
            expected_outcome: Ok("2025-01-01 00:00:00.000000002"),
        },
        FirstValueTestCase {
            description: "epoch nanoseconds retain the remainder before the epoch",
            sql: "SELECT DATE_PART(EPOCH_NANOSECOND, '1969-12-31 23:59:59.999998999'::TIMESTAMP_NTZ) AS v",
            expected_outcome: Ok("-1001"),
        },
        FirstValueTestCase {
            description: "scaling microseconds to nanoseconds widens before multiplication",
            sql: "SELECT DATE_PART(EPOCH_NANOSECOND, '9999-12-31 23:59:59.999999'::TIMESTAMP_NTZ(6)) AS v",
            expected_outcome: Ok("253402300799999999000"),
        },
        FirstValueTestCase {
            description: "epoch microseconds floor negative nanoseconds toward the past",
            sql: "SELECT DATE_PART(EPOCH_MICROSECOND, '1969-12-31 23:59:59.999998999'::TIMESTAMP_NTZ) AS v",
            expected_outcome: Ok("-2"),
        },
        FirstValueTestCase {
            description: "epoch microseconds discard the final three positive digits",
            sql: "SELECT DATE_PART(EPOCH_MICROSECOND, '1970-01-01 00:00:01.234567999'::TIMESTAMP_NTZ) AS v",
            expected_outcome: Ok("1234567"),
        },
        FirstValueTestCase {
            description: "a UTC-offset value through a CTE casts to its UTC wall time",
            sql: "WITH z AS (SELECT CONVERT_TIMEZONE('UTC', \
                  '2024-03-10 22:30:00 -05:00'::TIMESTAMP_TZ) AS u) \
                  SELECT CAST(u AS DATE)::VARCHAR AS v FROM z",
            expected_outcome: Ok("2024-03-11"),
        },
        FirstValueTestCase {
            description: "DATE_TRUNC of a UTC-offset value through MIN and a CTE",
            sql: "WITH z AS (SELECT MIN(CONVERT_TIMEZONE('UTC', \
                  '2024-03-10 22:30:00 -05:00'::TIMESTAMP_TZ)) AS u) \
                  SELECT CAST(DATE_TRUNC('month', u) AS DATE)::VARCHAR AS v FROM z",
            expected_outcome: Ok("2024-03-01"),
        },
        FirstValueTestCase {
            description: "DATEDIFF of two naive values cast to TIMESTAMP_TZ in the UTC session",
            sql: "WITH z AS (SELECT '2024-03-10 22:30:00'::TIMESTAMP_NTZ::TIMESTAMP_TZ AS a, \
                  '2024-03-11 01:00:00'::TIMESTAMP_NTZ::TIMESTAMP_TZ AS b) \
                  SELECT DATEDIFF('day', a, b) AS v FROM z",
            expected_outcome: Ok("1"),
        },
        FirstValueTestCase {
            description: "a UTC-offset value in an object is written with a trailing Z, as recorded",
            sql: "SELECT OBJECT_CONSTRUCT_KEEP_NULL('at', CONVERT_TIMEZONE('UTC', \
                  '2024-03-10 02:30:00 -05:00'::TIMESTAMP_TZ))::VARCHAR AS v",
            expected_outcome: Ok("{\"at\":\"2024-03-10 07:30:00.000 Z\"}"),
        },
        FirstValueTestCase {
            description: "the target spelled 'utc', which Snowflake rejects, is refused",
            sql: "SELECT CAST(CONVERT_TIMEZONE('utc', \
                  '2024-03-10 22:30:00 -05:00'::TIMESTAMP_TZ) AS TIMESTAMP_NTZ) AS v",
            expected_outcome: Err("no recording shows Snowflake accepting"),
        },
        FirstValueTestCase {
            description: "an explicit offset preserves the local clock when cast to NTZ",
            sql: "SELECT CAST('2024-03-10 22:30:00 -05:00'::TIMESTAMP_TZ AS TIMESTAMP_NTZ) AS v",
            expected_outcome: Ok("2024-03-10 22:30:00"),
        },
        FirstValueTestCase {
            description: "the local year starts before the UTC year",
            sql: "SELECT YEAR('2025-01-01 00:15:00 +02:00'::TIMESTAMP_TZ) AS v",
            expected_outcome: Ok("2025"),
        },
        FirstValueTestCase {
            description: "the local date ends after the UTC year changes",
            sql: "SELECT '2024-12-31 23:59:59 -02:00'::TIMESTAMP_TZ::DATE AS v",
            expected_outcome: Ok("2024-12-31"),
        },
        FirstValueTestCase {
            description: "TO_TIME keeps a half-hour offset's local clock and all nine digits",
            sql: "SELECT TO_TIME('2025-01-01 00:15:00.123456789 +05:30'::TIMESTAMP_TZ) AS v",
            expected_outcome: Ok("00:15:00.123456789"),
        },
        FirstValueTestCase {
            description: "a typed NULL has no offset to lose",
            sql: "SELECT YEAR(NULL::TIMESTAMP_TZ) IS NULL AND TO_TIME(NULL::TIMESTAMP_TZ) IS NULL AS v",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a cast to TIME reads the literal's own midnight",
            sql: "SELECT '2025-01-01 00:00:00 +14:00'::TIMESTAMP_TZ::TIME AS v",
            expected_outcome: Ok("00:00:00"),
        },
        FirstValueTestCase {
            description: "equal instants can cross a local day backwards",
            sql: "SELECT DATEDIFF('day', '2025-01-01 00:15:00 +02:00'::TIMESTAMP_TZ, \
                  '2024-12-31 22:15:00 +00:00'::TIMESTAMP_TZ) AS v",
            expected_outcome: Ok("-1"),
        },
        FirstValueTestCase {
            description: "a projected explicit offset keeps its local year",
            sql: "WITH t AS (SELECT '2025-01-01 00:15:00 +02:00'::TIMESTAMP_TZ AS z) SELECT YEAR(z) AS v FROM t",
            expected_outcome: Ok("2025"),
        },
        FirstValueTestCase {
            description: "a qualified filter separates equal instants by their local years",
            sql: "WITH t AS (SELECT column1 AS id, column2::TIMESTAMP_TZ AS z FROM VALUES \
                  (1,'2025-01-01 00:15:00 +02:00'), (2,'2024-12-31 22:15:00 +00:00'), (3,NULL)) \
                  SELECT src.id AS v FROM t AS src WHERE YEAR(src.z)=2025",
            expected_outcome: Ok("1"),
        },
        FirstValueTestCase {
            description: "an aliased source keeps its negative offset across the year boundary",
            sql: "WITH t AS (SELECT '2024-12-31 23:59:59 -02:00'::TIMESTAMP_TZ AS z) \
                  SELECT YEAR(src.z) AS v FROM t src",
            expected_outcome: Ok("2024"),
        },
        FirstValueTestCase {
            description: "a qualified clock retains all nine digits through a typed variant read",
            sql: "WITH t AS (SELECT column1::TIMESTAMP_TZ(9) AS z FROM VALUES ('2025-01-01 00:15:00.123456789 +05:30')) \
                  SELECT TO_CHAR(AS_TIMESTAMP_TZ(TO_VARIANT(t.z)), 'YYYY-MM-DD HH24:MI:SS.FF9 TZH:TZM') AS v FROM t",
            expected_outcome: Ok("2025-01-01 00:15:00.123456789 +05:30"),
        },
        FirstValueTestCase {
            description: "instant differences cross the year without rounding nanoseconds",
            sql: "WITH t AS (SELECT column1::TIMESTAMP_TZ AS z FROM VALUES ('2025-01-01 00:15:00.000000001 +02:00')) \
                  SELECT DATEDIFF(nanosecond, '2024-12-31 22:15:00 +00:00'::TIMESTAMP_TZ, z) AS v FROM t",
            expected_outcome: Ok("1"),
        },
        FirstValueTestCase {
            description: "truncation keeps the offset at local midnight",
            sql: "WITH t AS (SELECT '2024-12-31 23:59:59 -02:00'::TIMESTAMP_TZ AS z) \
                  SELECT TO_CHAR(DATE_TRUNC('day',z),'YYYY-MM-DD HH24:MI:SS.FF9 TZH:TZM') AS v FROM t",
            expected_outcome: Ok("2024-12-31 00:00:00.000000000 -02:00"),
        },
        FirstValueTestCase {
            description: "a zoned third argument is invalid even with a known clock",
            sql: "WITH t AS (SELECT '2025-01-01 00:15:00 +02:00'::TIMESTAMP_TZ AS z) \
                  SELECT CONVERT_TIMEZONE('UTC','America/New_York',z) AS v FROM t",
            expected_outcome: Err("Snowflake error 1044"),
        },
        FirstValueTestCase {
            description: "a second projection cannot recover a lost offset",
            sql: "WITH t AS (SELECT '2025-01-01 00:15:00 +02:00'::TIMESTAMP_TZ AS z), \
                  u AS (SELECT z FROM t) SELECT YEAR(z) AS v FROM u",
            expected_outcome: Err("reads the local time of an offset"),
        },
        FirstValueTestCase {
            description: "COALESCE with a zoned value of unknown offset loses the UTC offset",
            sql: "SELECT CAST(COALESCE(CONVERT_TIMEZONE('UTC', \
                  '2024-03-10 22:30:00 -05:00'::TIMESTAMP_TZ), \
                  '2024-03-10 22:30:00 -05:00'::TIMESTAMP_TZ) AS TIMESTAMP_NTZ) AS v",
            expected_outcome: Err("reads the local time of an offset"),
        },
        FirstValueTestCase {
            description: "DATEDIFF of a UTC-offset value against a naive one is refused",
            sql: "SELECT DATEDIFF('hour', CONVERT_TIMEZONE('UTC', \
                  '2024-03-10 22:30:00 -05:00'::TIMESTAMP_TZ), \
                  '2024-03-11 01:00:00'::TIMESTAMP_NTZ) AS v",
            expected_outcome: Err("another kind"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            shop_first_outcome(test_case.sql, test_case.expected_outcome),
            test_case
                .expected_outcome
                .map(str::to_owned)
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

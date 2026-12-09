//! Databricks statements converted to DuckDB, and the ones refused.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::constants::{DAY_TO_SECOND, YEAR_TO_MONTH};
use crate::databricks::conversion::models::{DatabricksType, Element, IntervalField};

use crate::databricks::conversion::tests::test_types::{
    ConvertTestCase, DivergenceTestCase, RefuseTestCase,
};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_a_query_over_the_fixture_when_converted_then_duckdb_sql_keeps_databricks_types() {
    let test_cases = [
        ConvertTestCase {
            description: "the fixture as a VALUES list, a same-named function, NULLs first ascending",
            query: "SELECT ABS ( x1 ) AS r FROM input ORDER BY ordinal",
            expected_sql: &[
                "WITH \"input\" AS (SELECT * FROM (VALUES (1, CAST(-7 AS INTEGER), CAST('a' AS VARCHAR)), \
                 (2, CAST(NULL AS INTEGER), CAST(NULL AS VARCHAR))) AS \"input\"(\"ordinal\", \"x1\", \"s\")) \
                 SELECT abs(\"x1\") AS \"r\" FROM \"input\" ORDER BY \"ordinal\" ASC NULLS FIRST",
            ],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "decimal literals keep their digits, a negated 2^31 is BIGINT, 1e3 is DOUBLE",
            query: "SELECT 2.50 AS d, 0.01 AS e, 2147483648 AS b, -2147483648 AS n, 1e3 AS f FROM input",
            expected_sql: &[
                "CAST(2.50 AS DECIMAL(3, 2)) AS \"d\"",
                "CAST(0.01 AS DECIMAL(2, 2)) AS \"e\"",
                "CAST(-2147483648 AS BIGINT) AS \"n\"",
            ],
            expected_types: &[
                DatabricksType::Decimal {
                    precision: 3,
                    scale: 2,
                },
                DatabricksType::Decimal {
                    precision: 2,
                    scale: 2,
                },
                DatabricksType::BigInt,
                DatabricksType::BigInt,
                DatabricksType::Double,
            ],
        },
        ConvertTestCase {
            description: "integer division is DOUBLE, modulo keeps INT, NULLs last descending",
            query: "SELECT x1 / 2 AS q, x1 % 3 AS m FROM input ORDER BY q DESC",
            expected_sql: &[
                "(CAST(\"x1\" AS DOUBLE) / CAST(2 AS DOUBLE)) AS \"q\"",
                "ORDER BY \"q\" DESC NULLS LAST",
            ],
            expected_types: &[DatabricksType::Double, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "^ is XOR in Databricks, so it becomes xor rather than DuckDB's power",
            query: "SELECT x1 ^ 2 AS r FROM input",
            expected_sql: &["xor(\"x1\", 2) AS \"r\""],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "LIKE ANY is an OR of LIKEs, and a simple CASE compares its operand",
            query: "SELECT s LIKE ANY ('a%', 'b') AS l, CASE x1 WHEN 1 THEN 'one' ELSE 'other' END AS c FROM input",
            expected_sql: &[
                "((\"s\" LIKE 'a%') OR (\"s\" LIKE 'b')) AS \"l\"",
                "CASE WHEN (\"x1\" = 1) THEN 'one' ELSE 'other' END AS \"c\"",
            ],
            expected_types: &[DatabricksType::Boolean, DatabricksType::String],
        },
        ConvertTestCase {
            description: "a literal cast to FLOAT converts only when no rounding happens",
            query: "SELECT CAST(-2.5 AS FLOAT) AS f FROM input",
            expected_sql: &["CAST(CAST(-2.5 AS DECIMAL(2, 1)) AS FLOAT) AS \"f\""],
            expected_types: &[DatabricksType::Float],
        },
        ConvertTestCase {
            description: "NULL cast to VOID is the untyped NULL, which a test or coalesce gives a type",
            query: "SELECT CAST(NULL AS VOID) IS NULL AS a, coalesce(CAST(NULL AS VOID), x1) AS b FROM input",
            expected_sql: &[
                "(CAST(NULL AS \"NULL\") IS NULL) AS \"a\", coalesce(CAST(NULL AS \"NULL\"), \"x1\") AS \"b\"",
            ],
            expected_types: &[DatabricksType::Boolean, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "an integer column cast to a narrow DECIMAL or to FLOAT, and STRING to BINARY as its UTF-8 bytes",
            query: "SELECT CAST(x1 AS DECIMAL(10,2)) AS d, CAST(x1 AS FLOAT) AS f, CAST(s AS BINARY) AS b FROM input",
            expected_sql: &[
                "CAST(\"x1\" AS DECIMAL(10, 2)) AS \"d\"",
                "CAST(\"x1\" AS FLOAT) AS \"f\"",
                "encode(\"s\") AS \"b\"",
            ],
            expected_types: &[
                DatabricksType::Decimal {
                    precision: 10,
                    scale: 2,
                },
                DatabricksType::Float,
                DatabricksType::Binary,
            ],
        },
        ConvertTestCase {
            description: "LEFT of a zero or negative length is '', where DuckDB counts from the end",
            query: "SELECT left(s, x1) AS l FROM input",
            expected_sql: &["WHEN \"x1\" <= 0 THEN ''"],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "TRY_MOD by -1 is 0 and by 0 is NULL, with no try to hide an argument's error",
            query: "SELECT try_mod(x1, x1) AS m, try_add(x1, x1) AS a FROM input",
            expected_sql: &[
                "CASE WHEN \"x1\" = 0 THEN NULL WHEN \"x1\" = -1 THEN \"x1\" * 0 ELSE \"x1\" % \"x1\" END",
                "(CASE WHEN (CAST(\"x1\" AS HUGEINT) + CAST(\"x1\" AS HUGEINT)) BETWEEN -2147483648 AND 2147483647 \
                 THEN CAST((CAST(\"x1\" AS HUGEINT) + CAST(\"x1\" AS HUGEINT)) AS INTEGER) END)",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "TRY_DIVIDE by zero is NULL, where DuckDB's DOUBLE division gives NaN",
            query: "SELECT try_divide(x1, 0) AS q FROM input",
            expected_sql: &["CASE WHEN CAST(0 AS DOUBLE) = 0 THEN NULL ELSE"],
            expected_types: &[DatabricksType::Double],
        },
        ConvertTestCase {
            description: "GET is 0-based and NULL for a negative index, where DuckDB counts from the end",
            query: "SELECT get(array(1, 2147483648), x1) AS g, size(array()) AS n FROM input",
            expected_sql: &[
                "CASE WHEN \"x1\" < 0 THEN NULL ELSE [CAST(1 AS BIGINT), CAST(2147483648 AS BIGINT)][CAST(\"x1\" AS BIGINT) + 1] END AS \"g\"",
                "CAST(len([]) AS INTEGER) AS \"n\"",
            ],
            expected_types: &[DatabricksType::BigInt, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "an array result is written as Databricks's text, each element a string",
            query: "SELECT array(x1, NULL) AS a FROM input",
            expected_sql: &[
                "CAST(to_json(list_transform([\"x1\", NULL], lambda element: CAST(element AS VARCHAR))) AS VARCHAR) AS \"a\"",
            ],
            expected_types: &[DatabricksType::Array(Element::Int)],
        },
        ConvertTestCase {
            description: "text without a digit fails an integer cast in both engines, so it converts",
            query: "SELECT CAST('x' AS INT) AS i FROM input",
            expected_sql: &["CAST('x' AS INTEGER) AS \"i\""],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "division by a column raises on zero, where DuckDB's DOUBLE division gives infinity",
            query: "SELECT x1 / x1 AS q, x1 % -3 AS m FROM input",
            expected_sql: &[
                "WHEN CAST(\"x1\" AS DOUBLE) = 0 THEN CAST(0 % CAST(CAST(\"x1\" AS DOUBLE) AS INTEGER) AS DOUBLE)",
                "CASE WHEN -3 = -1 THEN \"x1\" * 0 ELSE \"x1\" % -3 END AS \"m\"",
            ],
            expected_types: &[DatabricksType::Double, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "MOD of a decimal stays an exact decimal, typed as Databricks types it",
            query: "SELECT mod(CAST(x1 AS DECIMAL(12,2)), 3) AS m FROM input",
            expected_sql: &[
                "CAST(CAST(\"x1\" AS DECIMAL(12, 2)) % CAST(3 AS DECIMAL(10, 0)) AS DECIMAL(12, 2))",
            ],
            expected_types: &[DatabricksType::Decimal {
                precision: 12,
                scale: 2,
            }],
        },
        ConvertTestCase {
            description: "DAYOFWEEK counts Sunday as 1, one more than DuckDB's dayofweek",
            query: "SELECT dayofweek(DATE'2016-07-30') AS d FROM input",
            expected_sql: &["CAST(dayofweek(DATE '2016-07-30') + 1 AS INTEGER) AS \"d\""],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "COUNT_IF over only NULLs is 0, where DuckDB gives NULL; SUM of INT is BIGINT",
            query: "SELECT count_if(x1 > 0) AS c, sum(x1) AS t FROM input",
            expected_sql: &[
                "CAST(coalesce(count_if((\"x1\" > 0)), 0) AS BIGINT) AS \"c\"",
                "CAST(sum(\"x1\") AS BIGINT) AS \"t\"",
            ],
            expected_types: &[DatabricksType::BigInt, DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "DATE_ADD wraps its day count as an INT, as Databricks does",
            query: "SELECT date_add(DATE'2016-07-30', x1) AS d FROM input",
            expected_sql: &["% 4294967296 + 4294967296) % 4294967296 - 2147483648"],
            expected_types: &[DatabricksType::Date],
        },
        ConvertTestCase {
            description: "a left shift wraps through BIGINT with its count masked, where DuckDB raises",
            query: "SELECT x1 << 31 AS l, substr(s, -2) AS t FROM input",
            expected_sql: &[
                "(((CAST(\"x1\" AS BIGINT) & CAST('4294967295' AS BIGINT)) << (CAST(31 AS INTEGER) & 31))",
                "WHEN -2 < 0 THEN length(\"s\") + -2 ELSE 0 END",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::String],
        },
        ConvertTestCase {
            description: "TYPEOF is the type's lower-case name, and TRY_MAKE_TIMESTAMP checks the hour DuckDB would roll over",
            query: "SELECT typeof(x1) AS t, try_make_timestamp(x1, 1, 1, x1, 0, 0) AS m FROM input",
            expected_sql: &[
                "'int' AS \"t\"",
                "NOT (\"x1\" BETWEEN 0 AND 23 AND 0 BETWEEN 0 AND 59",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::Timestamp],
        },
        ConvertTestCase {
            description: "PMOD wraps its INT sum as Java does, and UNIX_SECONDS rounds before 1970 down",
            query: "SELECT pmod(x1, x1) AS p, unix_seconds(TIMESTAMP'1969-12-31 23:59:59.5') AS u FROM input",
            expected_sql: &[
                "% CAST('4294967296' AS BIGINT) - CAST('2147483648' AS BIGINT))",
                "% 1000000) + 1000000) % 1000000) // 1000000)",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "DEGREES reads its number as DOUBLE, and a STRING argument to SQRT reads as DOUBLE, raising for digitless text",
            query: "SELECT degrees(x1) AS d, sqrt(s) AS q FROM input",
            expected_sql: &[
                "degrees(CAST(\"x1\" AS DOUBLE)) AS \"d\"",
                "WHEN NOT regexp_matches(\"s\", '(?i)[0-9]|inf|nan') THEN CAST(error('text rejected as a number: the text cast to DOUBLE holds no number') AS DOUBLE)",
            ],
            expected_types: &[DatabricksType::Double, DatabricksType::Double],
        },
        ConvertTestCase {
            description: "RINT rounds the DOUBLE half to even, LN and LOG give NULL at or below zero, POW gives Java's NaN where C gives 1",
            query: "SELECT rint(x1) AS i, ln(x1) AS l, log(s) AS g, pow(x1, 2) AS p FROM input",
            expected_sql: &[
                "round_even(CAST(\"x1\" AS DOUBLE), 0) AS \"i\"",
                "(CASE WHEN CAST(\"x1\" AS DOUBLE) <= 0 THEN NULL ELSE ln(CAST(\"x1\" AS DOUBLE)) END) AS \"l\"",
                "THEN NULL ELSE ln(",
                "(CASE WHEN CAST(\"x1\" AS DOUBLE) IS NULL THEN NULL WHEN isnan(CAST(2 AS DOUBLE)) OR (abs(CAST(\"x1\" AS DOUBLE)) = 1 AND isinf(CAST(2 AS DOUBLE))) THEN CAST('NaN' AS DOUBLE) ELSE pow(CAST(\"x1\" AS DOUBLE), CAST(2 AS DOUBLE)) END) AS \"p\"",
            ],
            expected_types: &[
                DatabricksType::Double,
                DatabricksType::Double,
                DatabricksType::Double,
                DatabricksType::Double,
            ],
        },
        ConvertTestCase {
            description: "a STRING argument to HOUR reads as a timestamp only with an hour below 24, raising where DuckDB cannot read the fields",
            query: "SELECT hour(s) AS h FROM input",
            expected_sql: &[
                "([01][0-9]|2[0-3]):[0-9]{2}:[0-9]{2}",
                "THEN coalesce(TRY_CAST(\"s\" AS TIMESTAMPTZ), CAST(error('invalid timestamp field format: the text is no valid timestamp') AS TIMESTAMPTZ))",
            ],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a STRING argument to a date field reads as DATE from year 0001, raising for digitless text as Databricks does",
            query: "SELECT year(s) AS y FROM input",
            expected_sql: &[
                "WHEN regexp_full_match(\"s\", '([1-9][0-9]{3}|0[1-9][0-9]{2}|00[1-9][0-9]|000[1-9])-[0-9]{2}-[0-9]{2}') THEN CAST(\"s\" AS DATE)",
                "THEN CAST(error('invalid date field format: the text read as a date holds no date') AS DATE)",
            ],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "TIME_FROM_MILLIS reads one day of milliseconds, raising for a negative count or one past the day",
            query: "SELECT time_from_millis(x1) AS t FROM input",
            expected_sql: &[
                "WHEN \"x1\" BETWEEN 0 AND 86399999 THEN CAST(make_timestamp(CAST(\"x1\" AS BIGINT) * 1000) AS TIME)",
                "ELSE CAST(error('argument rejected: a date or time field is out of bounds') AS TIME)",
            ],
            expected_types: &[DatabricksType::Time],
        },
        ConvertTestCase {
            description: "TO_TIME raises time text for text without a colon, and loudly for other text outside HH:MM:SS[.ffffff]",
            query: "SELECT to_time(s) AS t FROM input",
            expected_sql: &[
                "WHEN regexp_full_match(\"s\", '([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\\.[0-9]{6})?') THEN CAST(\"s\" AS TIME)",
                "WHEN strpos(\"s\", ':') = 0 THEN CAST(error('the text holds no time to cast to TIME') AS TIME)",
                "ELSE CAST(error('no rule reads this text as Databricks reads a time') AS TIME)",
            ],
            expected_types: &[DatabricksType::Time],
        },
        ConvertTestCase {
            description: "TO_UNIX_TIMESTAMP reads only the default format's text, and raises timestamp text for text without a time",
            query: "SELECT to_unix_timestamp(s) AS u FROM input",
            expected_sql: &[
                "WHEN regexp_full_match(\"s\", '[1-9][0-9]{3}-[0-9]{2}-[0-9]{2} ([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]')",
                "WHEN strpos(\"s\", ':') = 0 THEN CAST(error('invalid timestamp field format: the text holds no time of the format yyyy-MM-dd HH:mm:ss') AS BIGINT)",
            ],
            expected_types: &[DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "MAKE_DT_INTERVAL adds microseconds in Databricks's order and writes the result as its DAY TO SECOND text",
            query: "SELECT make_dt_interval(x1, 2, 30, 1.5) AS i FROM input",
            expected_sql: &[
                "CAST(CAST(CAST(1.5 AS DECIMAL(2, 1)) AS DECIMAL(38, 6)) * 1000000 AS BIGINT) + CAST(\"x1\" AS BIGINT) * 86400000000 + CAST(2 AS BIGINT) * 3600000000",
                "lpad(CAST((abs(element) % 86400000000) // 3600000000 AS VARCHAR), 2, '0')",
                "''' DAY TO SECOND'",
            ],
            expected_types: &[DAY_TO_SECOND],
        },
        ConvertTestCase {
            description: "TIME_FROM_SECONDS of a DOUBLE truncates it to nanoseconds as Databricks does, converting only whole microseconds",
            query: "SELECT time_from_seconds(CAST(x1 AS DOUBLE)) AS t FROM input",
            expected_sql: &[
                "WHEN trunc(CAST(\"x1\" AS DOUBLE) * 1000000000) < 0 OR trunc(CAST(\"x1\" AS DOUBLE) * 1000000000) >= 86400000000000 THEN",
                "% 1000 = 0 THEN CAST(make_timestamp(CAST(trunc(CAST(\"x1\" AS DOUBLE) * 1000000000) AS BIGINT) // 1000) AS TIME)",
            ],
            expected_types: &[DatabricksType::Time],
        },
        ConvertTestCase {
            description: "PARSE_TIMESTAMP of a DECIMAL widens it before counting microseconds, so DECIMAL(18,6) seconds do not overflow",
            query: "SELECT parse_timestamp(CAST(x1 AS DECIMAL(18, 6))) AS t FROM input",
            expected_sql: &[
                "CAST(CAST(CAST(\"x1\" AS DECIMAL(18, 6)) AS DECIMAL(38, 6)) * 1000000 AS BIGINT)",
            ],
            expected_types: &[DatabricksType::Timestamp],
        },
        ConvertTestCase {
            description: "MAKE_YM_INTERVAL raises when the years' months leave INT, before adding the months",
            query: "SELECT make_ym_interval(x1, 2) AS i FROM input",
            expected_sql: &[
                "WHEN CAST(\"x1\" AS BIGINT) * 12 NOT BETWEEN -2147483648 AND 2147483647 OR",
                "THEN CAST(error('the months or days of the interval are out of range of INT') AS INTEGER)",
                "''' YEAR TO MONTH'",
            ],
            expected_types: &[YEAR_TO_MONTH],
        },
        ConvertTestCase {
            description: "TRY_MAKE_INTERVAL is NULL when the months or days leave INT, and writes 0 seconds for an empty interval",
            query: "SELECT try_make_interval(x1) AS i FROM input",
            expected_sql: &[
                "THEN CAST(NULL AS INTERVAL) ELSE to_months(",
                "'0 seconds')",
            ],
            expected_types: &[DatabricksType::CalendarInterval],
        },
        ConvertTestCase {
            description: "the function in(x, ...) is IN, and IFF casts a STRING result beside a BOOLEAN one to BOOLEAN",
            query: "SELECT in(x1, 3, -7) AS a, iff(x1 > 0, s, x1 = 1) AS b FROM input",
            expected_sql: &[
                "(\"x1\" IN (3, -7)) AS \"a\"",
                "(CASE WHEN (\"x1\" > 0) THEN (CASE WHEN \"s\" IS NULL THEN CAST(NULL AS BOOLEAN)",
                "ELSE (\"x1\" = 1) END) AS \"b\"",
            ],
            expected_types: &[DatabricksType::Boolean, DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "a decimal and an integer column type as Databricks's decimal arithmetic does, BIGINT as DECIMAL(20,0)",
            query: "SELECT 2.50 * x1 AS m, 2.50 / x1 AS q, 2.50 + CAST(x1 AS BIGINT) AS a, try_divide(2.50, x1) AS t FROM input",
            expected_sql: &["CAST(0.0000000000001 AS DECIMAL(13, 13)) AS DECIMAL(14, 13))"],
            expected_types: &[
                DatabricksType::Decimal {
                    precision: 14,
                    scale: 2,
                },
                DatabricksType::Decimal {
                    precision: 14,
                    scale: 13,
                },
                DatabricksType::Decimal {
                    precision: 23,
                    scale: 2,
                },
                DatabricksType::Decimal {
                    precision: 14,
                    scale: 13,
                },
            ],
        },
        ConvertTestCase {
            description: "AVG of a decimal widens by four digits, TRY_SUM keeps SUM's types, and MEDIAN of a decimal is DOUBLE",
            query: "SELECT avg(CAST(x1 AS DECIMAL(12,2))) AS a, try_sum(x1) AS t, try_sum(CAST(x1 AS DECIMAL(12,2))) AS d, median(CAST(x1 AS DECIMAL(12,2))) AS m FROM input",
            expected_sql: &["TRY_CAST(sum(\"x1\") AS BIGINT) AS \"t\""],
            expected_types: &[
                DatabricksType::Decimal {
                    precision: 16,
                    scale: 6,
                },
                DatabricksType::BigInt,
                DatabricksType::Decimal {
                    precision: 22,
                    scale: 2,
                },
                DatabricksType::Double,
            ],
        },
        ConvertTestCase {
            description: "an integer beside a DOUBLE widens to DOUBLE, in GREATEST and in CASE",
            query: "SELECT greatest(x1, CAST(1.5 AS DOUBLE)) AS g, CASE WHEN x1 > 0 THEN x1 ELSE CAST(0.5 AS DOUBLE) END AS c FROM input",
            expected_sql: &["greatest(CAST(\"x1\" AS DOUBLE), "],
            expected_types: &[DatabricksType::Double, DatabricksType::Double],
        },
        ConvertTestCase {
            description: "a date plus or minus an INT column is DATE_ADD or DATE_SUB, either way round for plus",
            query: "SELECT DATE'2016-07-30' + x1 AS a, x1 + DATE'2016-07-30' AS b, DATE'2016-07-30' - x1 AS c FROM input",
            expected_sql: &["DATE '1970-01-01' + CAST("],
            expected_types: &[
                DatabricksType::Date,
                DatabricksType::Date,
                DatabricksType::Date,
            ],
        },
        ConvertTestCase {
            description: "an interval divided by an integer rounds half up as microseconds, raising on a zero divisor",
            query: "SELECT INTERVAL '1 02:03:04.5' DAY TO SECOND / x1 AS q FROM input",
            expected_sql: &[
                "WHEN CAST(\"x1\" AS HUGEINT) = 0 THEN CAST(0 % CAST(CAST(\"x1\" AS HUGEINT) AS INTEGER) AS BIGINT)",
                "THEN sign(CAST(CAST(93784500000 AS BIGINT) AS HUGEINT)) * sign(CAST(\"x1\" AS HUGEINT)) ELSE 0 END) AS BIGINT)",
            ],
            expected_types: &[DAY_TO_SECOND],
        },
        ConvertTestCase {
            description: "TRY_MULTIPLY of an interval is NULL past INT months, and the smallest YEAR TO MONTH literal reads",
            query: "SELECT try_multiply(INTERVAL '-1-2' YEAR TO MONTH, x1) AS p, \
                    INTERVAL '-178956970-8' YEAR TO MONTH AS m FROM input",
            expected_sql: &[
                "TRY_CAST((CAST(CAST(-14 AS INTEGER) AS HUGEINT) * CAST(\"x1\" AS HUGEINT)) AS INTEGER)",
                "CAST(-2147483648 AS INTEGER)",
            ],
            expected_types: &[YEAR_TO_MONTH, YEAR_TO_MONTH],
        },
        ConvertTestCase {
            description: "a cast between day-time intervals drops the fields past the target's end toward zero",
            query: "SELECT CAST(INTERVAL '-1 02:03:04.5' DAY TO SECOND AS INTERVAL HOUR) AS c FROM input",
            expected_sql: &[
                "(CAST(-93784500000 AS BIGINT) - CAST(-93784500000 AS BIGINT) % 3600000000)",
                "''' HOUR'",
            ],
            expected_types: &[DatabricksType::DayTimeInterval {
                start: IntervalField::Hour,
                end: IntervalField::Hour,
            }],
        },
        ConvertTestCase {
            description: "a date plus a year-month interval adds months as ADD_MONTHS does",
            query: "SELECT DATE'2024-01-31' + INTERVAL '1' MONTH AS d FROM input",
            expected_sql: &["CAST(DATE '2024-01-31' + to_months(CAST(1 AS INTEGER)) AS DATE)"],
            expected_types: &[DatabricksType::Date],
        },
        ConvertTestCase {
            description: "SUM keeps an interval's qualifier, AVG and MEDIAN give the widest, and MEDIAN interpolates as Spark does",
            query: "SELECT sum(INTERVAL '3' DAY) AS s, avg(INTERVAL '3' DAY) AS a, \
                    median(INTERVAL '-0-3' YEAR TO MONTH) AS m FROM input",
            expected_sql: &[
                "THEN CAST(error('the partial sums of the intervals may leave their range, in an order no rule shows Databricks summing in') AS BIGINT)",
                "list_sort(list(CAST(CAST(-3 AS INTEGER) AS DOUBLE))",
            ],
            expected_types: &[
                DatabricksType::DayTimeInterval {
                    start: IntervalField::Day,
                    end: IntervalField::Day,
                },
                DAY_TO_SECOND,
                YEAR_TO_MONTH,
            ],
        },
        ConvertTestCase {
            description: "FROM_UTC_TIMESTAMP keeps the instant only for a zone at offset zero; text no zone ID can be raises, other zones loudly",
            query: "SELECT from_utc_timestamp(CAST(s AS TIMESTAMP), s) AS t FROM input",
            expected_sql: &[
                "NOT IN ('UTC', 'GMT', 'UT', 'Z', 'Etc/UTC', 'Etc/GMT') THEN CASE WHEN NOT regexp_full_match(\"s\", '[\\x00-\\x20]*([A-Za-z][A-Za-z0-9~/._+-]+|(UTC|GMT|UT)[+-][0-9:]+|[+-][0-9:]+|Z)[\\x00-\\x20]*')",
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
            description: "PARSE_TIMESTAMP of a number reads seconds from the epoch and raises timestamp text for a negative count",
            query: "SELECT parse_timestamp(x1) AS t FROM input",
            expected_sql: &[
                "WHEN \"x1\" < 0 THEN CAST(error('invalid timestamp field format: a Unix timestamp must not be negative') AS TIMESTAMPTZ)",
                "THEN (make_timestamp(CAST(\"x1\" AS BIGINT) * 1000000) AT TIME ZONE 'UTC')",
            ],
            expected_types: &[DatabricksType::Timestamp],
        },
        ConvertTestCase {
            description: "TRY_PARSE_TIMESTAMP of text is NULL for text without a digit, but not for a special datetime word",
            query: "SELECT try_parse_timestamp(s) AS t FROM input",
            expected_sql: &[
                "WHEN NOT regexp_matches(\"s\", '[0-9]') AND lower(trim(\"s\")) NOT IN ('epoch', 'now', 'today', 'yesterday', 'tomorrow') THEN CAST(NULL AS TIMESTAMPTZ)",
                "ELSE CAST(error('no rule reads this text as Databricks reads a timestamp') AS TIMESTAMPTZ) END",
            ],
            expected_types: &[DatabricksType::Timestamp],
        },
        ConvertTestCase {
            description: "PMOD of TINYINT adds in INT before narrowing, so pmod(-1Y, -128Y) stays -1",
            query: "SELECT pmod(CAST(x1 AS TINYINT), CAST(x1 AS TINYINT)) AS p FROM input",
            expected_sql: &[
                "AS INTEGER) + CAST(\"x1\" AS TINYINT)) % CAST(\"x1\" AS TINYINT) AS TINYINT) ELSE",
            ],
            expected_types: &[DatabricksType::TinyInt],
        },
        ConvertTestCase {
            description: "a hex literal is a BLOB, whose LENGTH counts bytes and ARRAY_REPEAT of a NULL count is NULL",
            query: "SELECT md5(X'0102') AS m, length(X'0102') AS n, array_repeat(x1, x1) AS a FROM input",
            expected_sql: &[
                "md5(from_hex('0102')) AS \"m\"",
                "CAST(octet_length(from_hex('0102')) AS INTEGER) AS \"n\"",
                "CASE WHEN \"x1\" IS NULL THEN NULL WHEN \"x1\" > 2147483632 THEN",
                "ELSE list_transform(range(",
            ],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::Int,
                DatabricksType::Array(Element::Int),
            ],
        },
        ConvertTestCase {
            description: "a column pattern raises on an escape Databricks rejects; OVERLAY's p - 1 never wraps",
            query: "SELECT s LIKE s AS l, overlay(s PLACING s FROM x1) AS o FROM input",
            expected_sql: &[
                "THEN error('argument rejected: the LIKE pattern has an escape Databricks rejects') ELSE (\"s\" LIKE \"s\" ESCAPE '\\')",
                "ELSE 0 END) + (CAST(\"x1\" AS BIGINT) - 1)) THEN ''",
            ],
            expected_types: &[DatabricksType::Boolean, DatabricksType::String],
        },
        ConvertTestCase {
            description: "a string array is DuckDB's JSON, raising on a control character no recording shows",
            query: "SELECT array(s) AS a FROM input",
            expected_sql: &["regexp_matches(element, '[\\x00\\x08\\x0c\\x0d]'))) THEN error("],
            expected_types: &[DatabricksType::Array(Element::String)],
        },
        ConvertTestCase {
            description: "an index of 0 raises; SPLIT_PART is empty and TRY_ELEMENT_AT NULL out of bounds",
            query: "SELECT split_part(s, s, x1) AS p, element_at(array(x1), x1) AS e, \
                    try_element_at(array(s), x1) AS t FROM input",
            expected_sql: &[
                "WHEN \"x1\" = 0 THEN error('argument rejected: the index 0 is invalid",
                "coalesce(list_extract(CASE WHEN \"s\" = '' THEN [\"s\"] ELSE string_split(\"s\", \"s\") END, \"x1\"), '')",
                "THEN error('argument rejected: the index is outside the array')",
                "> len([\"s\"]) THEN NULL ELSE list_extract([\"s\"], \"x1\") END",
            ],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::Int,
                DatabricksType::String,
            ],
        },
        ConvertTestCase {
            description: "MONTHS_BETWEEN counts whole seconds over 31-day months, rounded half up to 8 places",
            query: "SELECT months_between(DATE'1997-02-28', DATE'1996-10-30') AS m, \
                    months_between(DATE'1997-02-28', DATE'1996-10-30', false) AS u FROM input",
            expected_sql: &[
                "AS DOUBLE) / 2.6784e6) * 1e8)) + CASE WHEN",
                ">= 0.5 THEN 1 ELSE 0 END) / 1e8)",
                "AS DATE) = last_day(CAST(CAST(",
            ],
            expected_types: &[DatabricksType::Double, DatabricksType::Double],
        },
        ConvertTestCase {
            description: "WIDTH_BUCKET is NULL for BIGINT's largest count and wraps a saturated bucket to BIGINT's smallest",
            query: "SELECT width_bucket(x1, 0, 10, x1) AS w FROM input",
            expected_sql: &[
                "= 9223372036854775807 OR isnan(CAST(\"x1\" AS DOUBLE))",
                ">= 9.223372036854775808e18 THEN CAST(-9223372036854775808 AS BIGINT)",
            ],
            expected_types: &[DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "ILIKE lowers both sides, raising on a character whose case no rule folds",
            query: "SELECT s ILIKE 'A\\\\%' AS c, s NOT ILIKE ANY (s, 'b_') AS a FROM input",
            expected_sql: &[
                "(CASE WHEN regexp_matches(\"s\", '[^\\x{0}-\\x{7f}]') AND regexp_matches(\"s\", '[^\\x{0}-\\x{12f}\\x{131}-",
                "THEN error('the text holds a character whose case no rule maps as Databricks does') ELSE lower(\"s\") END)",
                "LIKE lower('A\\%') ESCAPE",
                "ESCAPE '\\')",
                "THEN error('argument rejected: the LIKE pattern has an escape Databricks rejects')",
            ],
            expected_types: &[DatabricksType::Boolean, DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "UPPER and LCASE map case, raising on a character DuckDB was not seen to map as Java does; a literal is checked as it converts",
            query: "SELECT upper(s) AS u, lcase(s) AS l, upper('straße') AS t, upper('ab') AS a FROM input",
            expected_sql: &[
                "ELSE upper(\"s\") END) AS \"u\"",
                "ELSE lower(\"s\") END) AS \"l\"",
                "[^\\x{0}-\\x{de}\\x{e0}-\\x{148}\\x{14a}-",
                "CAST(error('the text holds a character whose case no rule maps as Databricks does') AS VARCHAR) AS \"t\"",
                "upper('ab') AS \"a\"",
            ],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::String,
                DatabricksType::String,
                DatabricksType::String,
            ],
        },
        ConvertTestCase {
            description: "RLIKE of text finds it; a column pattern raises for a metacharacter",
            query: "SELECT rlike(s, 'a,b') AS t, s RLIKE s AS c FROM input",
            expected_sql: &[
                "contains(\"s\", 'a,b') AS \"t\"",
                "WHEN regexp_matches(\"s\", '[\\\\.^$|?*+()\\[\\]{}]') THEN error(",
            ],
            expected_types: &[DatabricksType::Boolean, DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "REGEXP_REPLACE writes Java's . without its line terminators and $1 as \\1",
            query: "SELECT regexp_replace(s, 'a.(b)', '[$1]') AS r, regexp_like(s, '[\\\\s]x$') AS e FROM input",
            expected_sql: &[
                "regexp_replace(\"s\", 'a[^\\n\\r\\x{85}\\x{2028}\\x{2029}](b)', '[\\1]', 'g') AS \"r\"",
                "WHEN suffix(\"s\", chr(13) || chr(10)) THEN error(",
                "regexp_matches(\"s\", '[ \\t\\n\\x0B\\f\\r]x(?:\\r\\n|[\\n\\r\\x{85}\\x{2028}\\x{2029}])?$')",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "REGEXP_EXTRACT raises for a match with too few groups; EXTRACT_ALL gives '' for an idle group",
            query: "SELECT regexp_extract(s, 'a+') AS e, regexp_extract_all(s, '(a)|b', 1) AS l FROM input",
            expected_sql: &[
                "WHEN regexp_matches(\"s\", 'a+') THEN error('argument rejected: the group index is outside the pattern''s groups')",
                "list_transform(regexp_extract_all(\"s\", '(a)|b', 1), lambda element: coalesce(element, ''))",
            ],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::Array(Element::String),
            ],
        },
        ConvertTestCase {
            description: "REGEXP_COUNT of '' counts UTF-16 units as Java does; REGEXP_INSTR counts characters",
            query: "SELECT regexp_count(s, '') AS c, regexp_instr(s, '[0-9]+') AS i FROM input",
            expected_sql: &[
                "CAST(length(\"s\") + length(regexp_replace(\"s\", '[^\\x{10000}-\\x{10FFFF}]', '', 'g')) + 1 AS INTEGER) AS \"c\"",
                "regexp_extract(\"s\", '^((?s:.*?))(?:[0-9]+)', 1)",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "CONV reads digits up to the first invalid one in unsigned 64 bits, NULL for a base outside 2 to 36",
            query: "SELECT conv(s, 16, x1) AS r FROM input",
            expected_sql: &[
                "WHEN 16 NOT BETWEEN 2 AND 36 OR (\"x1\" NOT BETWEEN 2 AND 36 AND \"x1\" NOT BETWEEN -36 AND -2) THEN NULL",
                "AS UBIGINT) AS HUGEINT)",
                "starts_with(trim(\"s\", ' '), '-')",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "DATE_FORMAT writes Java's pattern letters and quoted text with strftime",
            query: "SELECT date_format(CAST(s AS DATE), 'MMM d, yyyy \\'at\\' h a') AS r FROM input",
            expected_sql: &[
                "THEN strftime((CASE WHEN \"s\" IS NULL",
                "'%b %-d, %Y at %-I %p')",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "DATE_FORMAT of a TIME writes it on a date its time-of-day pattern never shows",
            query: "SELECT date_format(TIME'23:59:59.999999', 'hh:mm:ss.SSS a') AS r FROM input",
            expected_sql: &[
                "strftime((DATE '1970-01-01' + TIME '23:59:59.999999'), '%I:%M:%S.%g %p')",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "URL_DECODE raises for an escape Java reads with a sign or non-ASCII digits",
            query: "SELECT try_url_decode(s) AS r FROM input",
            expected_sql: &[
                "THEN CAST(error('the text holds a URL escape whose digits no rule reads as Java does') AS VARCHAR)",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "SHA2 of a column length: SHA-256 for 256 or 0, raising for a length DuckDB lacks, else NULL",
            query: "SELECT sha2(s, x1) AS h FROM input",
            expected_sql: &[
                "WHEN \"x1\" IN (256, 0) THEN sha256(\"s\")",
                "WHEN \"x1\" IN (224, 384, 512) THEN error('the SHA2 digest length has no DuckDB function') END",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "MAKE_DATE and MAKE_TIMESTAMP raise for a field out of bounds or a day the month lacks",
            query: "SELECT make_date(x1, x1, x1) AS d, make_timestamp(x1, x1, x1, x1, x1, x1) AS t FROM input",
            expected_sql: &[
                "CASE WHEN (\"x1\" IS NULL OR \"x1\" IS NULL OR \"x1\" IS NULL) THEN NULL",
                "abs(CAST(\"x1\" AS BIGINT)) > 999999999 THEN error('argument rejected: a date or time field is out of bounds')",
                "least(greatest(CAST(\"x1\" AS BIGINT), 1), 12), 1))) \
                 THEN error('argument rejected: a date or time field is out of bounds') ELSE make_date(",
                "ELSE make_timestamp(CAST(\"x1\" AS BIGINT)",
            ],
            expected_types: &[DatabricksType::Date, DatabricksType::Timestamp],
        },
        ConvertTestCase {
            description: "a NULL result column, VOID in Databricks, is written as text NULLs",
            query: "SELECT NULL AS r FROM input",
            expected_sql: &["SELECT CAST(NULL AS VARCHAR) AS \"r\""],
            expected_types: &[DatabricksType::Null],
        },
        ConvertTestCase {
            description: "EXTRACT reads its field as DATE_PART does",
            query: "SELECT EXTRACT(DOW FROM CAST(s AS DATE)) AS d FROM input",
            expected_sql: &["AS \"d\""],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "SEQUENCE of an INT start and a BIGINT stop widens to ARRAY<BIGINT>",
            query: "SELECT sequence(x1, CAST(x1 AS BIGINT)) AS r FROM input",
            expected_sql: &["THEN [CAST(\"x1\" AS BIGINT)]", "AS BIGINT)) END"],
            expected_types: &[DatabricksType::Array(Element::BigInt)],
        },
        ConvertTestCase {
            description: "a MAP of a NULL value takes the other values' type",
            query: "SELECT map(s, x1, 'b', NULL) AS m FROM input",
            expected_sql: &["map([\"s\", 'b'], [\"x1\", NULL])"],
            expected_types: &[DatabricksType::Map(Element::String, Element::Int)],
        },
        ConvertTestCase {
            description: "PERCENTILE_DISC WITHIN GROUP in descending order of an INT as DOUBLE",
            query: "SELECT percentile_disc(0.875) WITHIN GROUP (ORDER BY x1 DESC) AS r FROM input",
            expected_sql: &[
                "CAST(percentile_disc(0.875) WITHIN GROUP (ORDER BY CAST(\"x1\" AS DOUBLE) DESC) AS DOUBLE)",
            ],
            expected_types: &[DatabricksType::Double],
        },
        ConvertTestCase {
            description: "DECODE of bytes in UTF-8 writes U+FFFD for each sequence Java reads as malformed",
            query: "SELECT decode(unhex(s), 'UTF-8') AS r FROM input",
            expected_sql: &[
                "ELSE chr(65533) END), '') END)",
                "WHEN lower('UTF-8') = 'utf-8' THEN",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "MASK of empty text stays empty rather than masking one empty character",
            query: "SELECT mask(s, 'U', 'l', 'D', '*') AS r FROM input",
            expected_sql: &[
                "WHEN \"s\" = '' THEN '' ELSE array_to_string(",
                "ELSE '*' END), '')",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "INITCAP breaks words at spaces only, raising where Java's title case is not DuckDB's upper",
            query: "SELECT initcap(s) AS r FROM input",
            expected_sql: &[
                "'(^| )[\\x{df}\\x{1c4}-\\x{1cc}\\x{1f1}-\\x{1f3}]'",
                "string_split((CASE WHEN regexp_matches(\"s\"",
                "lambda element: upper(left(element, 1)) || substr(element, 2)), ' ')",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "LEVENSHTEIN counts code points by writing each distinct one as its own ASCII character",
            query: "SELECT levenshtein(s, 'é') AS r FROM input",
            expected_sql: &[
                "translate(\"s\" || 'é', array_to_string(list_sort(list_distinct(string_split(\"s\" || 'é', ''))), '')",
                "THEN CAST(error('the two texts hold more distinct characters than a rule counts edits between') AS INTEGER)",
            ],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "SPLIT by a column reads the pattern as text, raising for a metacharacter, and keeps empty ends",
            query: "SELECT split(s, s) AS r FROM input",
            expected_sql: &["THEN error(", "ELSE string_split(\"s\", \"s\") END)"],
            expected_types: &[DatabricksType::Array(Element::String)],
        },
        ConvertTestCase {
            description: "IS TRUE of text reads it as Databricks casts text to BOOLEAN, and & of text reads BIGINT",
            query: "SELECT s IS TRUE AS t, s & x1 AS b, x1 || s AS c FROM input",
            expected_sql: &[
                "WHEN lower(trim(\"s\", ' ')) IN (",
                "CAST(\"x1\" AS VARCHAR) || \"s\"",
            ],
            expected_types: &[
                DatabricksType::Boolean,
                DatabricksType::BigInt,
                DatabricksType::String,
            ],
        },
        ConvertTestCase {
            description: "TRY_MAKE_TIMESTAMP over an expression that may raise, checking the month's end without DuckDB's try",
            query: "SELECT try_make_timestamp(x1 + 1, 2, 30, 0, 0, 0) AS m FROM input",
            expected_sql: &[
                "OR NOT (2 BETWEEN 1 AND 12 AND 30 BETWEEN 1 AND 31)",
                "THEN CASE WHEN 30 > day(last_day(make_date(least(greatest(CAST((\"x1\" + 1) AS BIGINT), -290307), 294246), \
                 least(greatest(CAST(2 AS BIGINT), 1), 12), 1))) THEN NULL",
            ],
            expected_types: &[DatabricksType::Timestamp],
        },
        ConvertTestCase {
            description: "ELT picks an argument as a string, raising for an index outside them",
            query: "SELECT elt(x1, x1, s) AS e FROM input",
            expected_sql: &[
                "WHEN \"x1\" < 1 OR \"x1\" > 2 THEN error('argument rejected: the index is outside the array')",
                "WHEN \"x1\" = 1 THEN CAST(\"x1\" AS VARCHAR) WHEN \"x1\" = 2 THEN \"s\" END",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "a string compared with an INT reads as BIGINT, raising for text that is not signed digits",
            query: "SELECT s = x1 AS e, x1 BETWEEN s AND 3 AS b FROM input",
            expected_sql: &[
                "(CASE WHEN \"s\" IS NULL THEN CAST(NULL AS BIGINT) \
                 WHEN regexp_full_match(\"s\", ' *[+-]?[0-9]{1,18} *') THEN CAST(trim(\"s\", ' ') AS BIGINT)",
                "OR regexp_full_match(\"s\", ' *[+-]?([0-9]+\\.[0-9]+|0*[1-9][0-9]{19,}) *')",
                "THEN CAST(error('text rejected as a number: the text compared with an integer is not a number') AS BIGINT)",
                "= CAST(\"x1\" AS BIGINT)",
            ],
            expected_types: &[DatabricksType::Boolean, DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "BIT_GET raises outside the width; NEXT_DAY reads weekday names without case",
            query: "SELECT bit_get(x1, x1) AS b, next_day(DATE'2016-07-30', s) AS n FROM input",
            expected_sql: &[
                "WHEN \"x1\" < 0 OR \"x1\" >= 32 THEN CAST(error('argument rejected: the bit position is outside the value') AS TINYINT)",
                "ELSE CAST((\"x1\" >> CAST(\"x1\" AS INTEGER)) & 1 AS TINYINT) END",
                "WHEN 'SU' THEN 7 WHEN 'SUN' THEN 7 WHEN 'SUNDAY' THEN 7 END",
                "THEN CAST(error('argument rejected: the text names no day of the week') AS DATE)",
            ],
            expected_types: &[DatabricksType::TinyInt, DatabricksType::Date],
        },
        ConvertTestCase {
            description: "ARRAY_JOIN of integers by a column delimiter; FROM_UNIXTIME writes Databricks's default format",
            query: "SELECT array_join(array(x1), s) AS j, from_unixtime(x1) AS u FROM input",
            expected_sql: &[
                "ELSE substr(list_reduce(list_prepend('', list_filter(list_transform([\"x1\"], lambda element: CAST(element AS VARCHAR))",
                "lambda joined, element: joined || \"s\" || element), length(\"s\") + 1) END",
                "THEN strftime((make_timestamp(CAST(\"x1\" AS BIGINT) * 1000000) AT TIME ZONE 'UTC'), '%Y-%m-%d %H:%M:%S')",
                "ELSE CAST(error('the year of the time is outside those no rule shows Databricks writing') AS VARCHAR) END",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::String],
        },
        ConvertTestCase {
            description: "AVG of integers is the exact sum over the count, raising past 2^53; MEDIAN of INT interpolates exactly",
            query: "SELECT avg(x1) AS a, median(x1) AS m FROM input",
            expected_sql: &[
                "WHEN sum(abs(CAST(\"x1\" AS HUGEINT))) >= 9007199254740992",
                "ELSE CAST(sum(CAST(\"x1\" AS BIGINT)) AS DOUBLE) / CAST(count(\"x1\") AS DOUBLE) END",
                "CAST(quantile_cont(CAST(\"x1\" AS DOUBLE), 0.5) AS DOUBLE)",
            ],
            expected_types: &[DatabricksType::Double, DatabricksType::Double],
        },
        ConvertTestCase {
            description: "trim is told to trim only spaces, as Databricks does",
            query: "SELECT trim(s) AS t FROM input",
            expected_sql: &["trim(\"s\", ' ') AS \"t\""],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "NULLIF keeps its first argument's type, comparing text with an integer as BIGINT",
            query: "SELECT nullif(s, x1) AS t, nullif(x1, CAST(x1 AS BIGINT)) AS n FROM input",
            expected_sql: &["ELSE \"s\" END) AS \"t\""],
            expected_types: &[DatabricksType::String, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a BIGINT shift count narrows to INT, as Databricks's implicit cast does",
            query: "SELECT shiftleft(x1, CAST(x1 AS BIGINT)) AS r FROM input",
            expected_sql: &["CAST(CAST(\"x1\" AS BIGINT) AS INTEGER)"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "text read as a DATE for MONTH and as a BOOLEAN for BOOLEAN, by Databricks's words",
            query: "SELECT month(s) AS m, boolean(s) AS b FROM input",
            expected_sql: &["lower(trim(\"s\", ' ')) IN ('t', 'true', 'y', 'yes', '1') THEN TRUE"],
            expected_types: &[DatabricksType::Int, DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "REVERSE of a string reverses code points, not DuckDB's grapheme clusters",
            query: "SELECT reverse(s) AS r FROM input",
            expected_sql: &["list_reverse(regexp_extract_all(\"s\", '(?s).'))"],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "ZEROIFNULL widens a decimal to hold an INT 0, PMOD keeps the remainder's type",
            query: "SELECT zeroifnull(CAST(x1 AS DECIMAL(12,2))) AS z, pmod(CAST(x1 AS DECIMAL(12,2)), 7) AS p FROM input",
            expected_sql: &["< 0 THEN CAST((CAST("],
            expected_types: &[
                DatabricksType::Decimal {
                    precision: 12,
                    scale: 2,
                },
                DatabricksType::Decimal {
                    precision: 12,
                    scale: 2,
                },
            ],
        },
        ConvertTestCase {
            description: "ranking as INT with the null ordering written out, unaliased ones named as Databricks names them",
            query: "SELECT x1, row_number() OVER (PARTITION BY s ORDER BY x1 DESC) AS r, cume_dist() OVER (ORDER BY x1) FROM input",
            expected_sql: &[
                "CAST(row_number() OVER (PARTITION BY \"s\" ORDER BY \"x1\" DESC NULLS LAST) AS INTEGER) AS \"r\"",
                "AS \"cume_dist() OVER (ORDER BY x1 ASC NULLS FIRST RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)\"",
            ],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::Int,
                DatabricksType::Double,
            ],
        },
        ConvertTestCase {
            description: "value functions over Databricks's default frame or a written one, IGNORE NULLS inside the call",
            query: "SELECT first_value(x1, true) OVER (ORDER BY ordinal) AS f, lag(s, 1, 'z') OVER (ORDER BY ordinal) AS l, \
                    sum(x1) OVER (ORDER BY ordinal ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS t FROM input",
            expected_sql: &[
                "first_value(\"x1\" IGNORE NULLS) OVER (ORDER BY \"ordinal\" ASC NULLS FIRST RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW)",
                "lag(\"s\", 1, 'z') OVER (ORDER BY \"ordinal\" ASC NULLS FIRST)",
                "CAST(sum(\"x1\") OVER (ORDER BY \"ordinal\" ASC NULLS FIRST ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS BIGINT)",
            ],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::String,
                DatabricksType::BigInt,
            ],
        },
        ConvertTestCase {
            description: "QUALIFY over a projected window column and over a window it holds itself",
            query: "SELECT x1, rank() OVER (ORDER BY x1) AS r FROM input QUALIFY r = 1 AND row_number() OVER (ORDER BY ordinal) > 0",
            expected_sql: &[
                " QUALIFY ((\"r\" = 1) AND (CAST(row_number() OVER (ORDER BY \"ordinal\" ASC NULLS FIRST) AS INTEGER) > 0))",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::Int],
        },
        ConvertTestCase {
            description: "a BIGINT count reads as INT inside INT's range and raises outside it",
            query: "SELECT lpad(s, CAST(x1 AS BIGINT)) AS l, repeat(s, CAST(x1 AS BIGINT)) AS r, \
                    space(CAST(x1 AS BIGINT)) AS p FROM input",
            expected_sql: &[
                "CASE WHEN CAST(\"x1\" AS BIGINT) IS NULL OR CAST(\"x1\" AS BIGINT) BETWEEN -2147483648 AND 2147483647 \
                 THEN CAST(CAST(\"x1\" AS BIGINT) AS INTEGER) ELSE CAST(error('the BIGINT count is outside INT''s range",
                "repeat(\"s\", (CASE WHEN CAST(\"x1\" AS BIGINT) IS NULL",
                "repeat(' ', (CASE WHEN CAST(\"x1\" AS BIGINT) IS NULL",
            ],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::String,
                DatabricksType::String,
            ],
        },
        ConvertTestCase {
            description: "SUBSTR and LPAD of a BINARY count bytes, padding with zero bytes",
            query: "SELECT substr(X'537061726B', x1) AS t, lpad(X'537061726B', x1) AS l, \
                    rpad(X'537061726B', x1) AS r FROM input",
            expected_sql: &[
                "WHEN \"x1\" < 0 THEN octet_length(from_hex('537061726B')) + \"x1\" ELSE 0 END",
                "unhex(substring(hex(from_hex('537061726B')), 2 * greatest(",
                "WHEN \"x1\" <= 0 THEN unhex('') ELSE unhex(lpad(hex(from_hex('537061726B')), CAST(2 * CAST(\"x1\" AS BIGINT) AS INTEGER), '0'))",
                "ELSE unhex(rpad(hex(from_hex('537061726B')), CAST(2 * CAST(\"x1\" AS BIGINT) AS INTEGER), '0'))",
            ],
            expected_types: &[
                DatabricksType::Binary,
                DatabricksType::Binary,
                DatabricksType::Binary,
            ],
        },
        ConvertTestCase {
            description: "TO_CHAR of a number writes its format without a sign, raising where Spark writes #; a NULL format gives NULL",
            query: "SELECT to_char(x1, '$9,999.99') AS c, to_varchar(x1, CAST(NULL AS INT)) AS n FROM input",
            expected_sql: &[
                "'$' || substring(lpad(",
                "(CASE WHEN length((CASE WHEN element['b'] = '' THEN '0' ELSE element['b'] END)) > 3 THEN ',' ELSE ' ' END)",
                "'.' || rpad(element['a'], 2, '0')",
                "THEN CAST(error('the value has more digits than the number format",
                "CAST(NULL AS VARCHAR) AS \"n\"",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::String],
        },
        ConvertTestCase {
            description: "TO_NUMBER reads its format as a DECIMAL of the format's digits, raising on a mismatch where TRY_TO_NUMBER is NULL",
            query: "SELECT to_number(s, '$9,999.99') AS t, try_to_number(s, '0999') AS y, \
                    to_number(s, CAST(NULL AS STRING)) AS n FROM input",
            expected_sql: &[
                "WHEN NOT regexp_matches(\"s\", '^\\$[0-9,\\t\\n\\x0B\\f\\r\\x1C-\\x1F ]*(\\.[0-9\\t\\n\\x0B\\f\\r\\x1C-\\x1F ]*)?$') \
                 THEN CAST(error('argument rejected: the text does not match the number format') AS DECIMAL(6, 2))",
                "(CASE WHEN len(element['g']) > 0 THEN length(element['g'][len(element['g']) - 0]) ELSE 0 END) = 4",
                "ELSE CAST(NULL AS DECIMAL(4, 0)) END)[1] END) AS \"y\"",
                "CAST(NULL AS DECIMAL(10, 0)) AS \"n\"",
            ],
            expected_types: &[
                DatabricksType::Decimal {
                    precision: 6,
                    scale: 2,
                },
                DatabricksType::Decimal {
                    precision: 4,
                    scale: 0,
                },
                DatabricksType::Decimal {
                    precision: 10,
                    scale: 0,
                },
            ],
        },
        ConvertTestCase {
            description: "a lambda parameter hides the column it is named after, as in Databricks",
            query: "SELECT transform(array(x1), x1 -> x1 + 1) AS t FROM input",
            expected_sql: &["lambda lambda_0_x1: (lambda_0_x1 + 1)"],
            expected_types: &[DatabricksType::Array(Element::Int)],
        },
        ConvertTestCase {
            description: "an inner lambda reads the outer one's parameter under its own numbered name",
            query: "SELECT filter(array(x1), x -> forall(array(1, 2), y -> y < x)) AS f FROM input",
            expected_sql: &[
                "lambda lambda_1, lambda_1_y: CASE WHEN lambda_1 = 2 THEN 2 ELSE CASE ((lambda_1_y < lambda_0_x))",
            ],
            expected_types: &[DatabricksType::Array(Element::Int)],
        },
        ConvertTestCase {
            description: "FORALL stops at the first FALSE, else is NULL on any NULL, and its index is 0-based",
            query: "SELECT forall(array(x1), x -> x > 0) AS a, transform(array(x1), (x, i) -> i) AS i FROM input",
            expected_sql: &[
                "WHEN FALSE THEN 2 WHEN TRUE THEN lambda_0 ELSE 1 END END, 0) WHEN 2 THEN FALSE WHEN 1 THEN NULL ELSE TRUE END",
                "lambda lambda_0_x, lambda_0_i: CAST(lambda_0_i - 1 AS INTEGER)",
            ],
            expected_types: &[DatabricksType::Boolean, DatabricksType::Array(Element::Int)],
        },
        ConvertTestCase {
            description: "ARRAY_CONTAINS is NULL for a NULL argument, else TRUE when found, else NULL when the array holds a NULL",
            query: "SELECT array_contains(array(x1), 2) AS c, binary(s) AS b FROM input",
            expected_sql: &[
                "CASE WHEN [\"x1\"] IS NULL OR 2 IS NULL THEN NULL WHEN list_contains([\"x1\"], 2) THEN TRUE \
                 WHEN list_position([\"x1\"], NULL) IS NOT NULL THEN NULL ELSE FALSE END",
                "encode(\"s\") AS \"b\"",
            ],
            expected_types: &[DatabricksType::Boolean, DatabricksType::Binary],
        },
        ConvertTestCase {
            description: "PERCENTILE of an integer by a fraction in steps of 1/1024 is DuckDB's interpolating quantile",
            query: "SELECT percentile(x1, 0.25) AS p FROM input",
            expected_sql: &["CAST(quantile_cont(CAST(\"x1\" AS DOUBLE), 0.25) AS DOUBLE) AS \"p\""],
            expected_types: &[DatabricksType::Double],
        },
        ConvertTestCase {
            description: "MAX_BY skips NULL orderings and raises on a tie at the largest; MIN_BY of a count keeps the first rows smallest first",
            query: "SELECT max_by(s, x1) AS m, min_by(s, x1, 2) AS n FROM input",
            expected_sql: &[
                "list({'y': \"x1\", 'x': \"s\"}) FILTER (WHERE \"x1\" IS NOT NULL)",
                "r['y'] = list_max(list_transform(element, lambda s: s['y']))",
                "list_sort(list({'y': \"x1\", 'x': \"s\"}) FILTER (WHERE \"x1\" IS NOT NULL), 'ASC')",
                "list_transform(element[1:2], lambda r: r['x'])",
            ],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::Array(Element::String),
            ],
        },
        ConvertTestCase {
            description: "BIT_REVERSE reverses the bits within the argument's own width, and BITMAP_COUNT counts an empty bitmap's bits as 0",
            query: "SELECT bit_reverse(x1) AS r, bitmap_count(CAST(s AS BINARY)) AS c FROM input",
            expected_sql: &[
                "CAST(CAST(reverse(CAST(CAST(\"x1\" AS BIT) AS VARCHAR)) AS BIT) AS INTEGER)",
                "WHEN octet_length(encode(\"s\")) = 0 THEN CAST(0 AS BIGINT)",
            ],
            expected_types: &[DatabricksType::Int, DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "BITMAP_AND_AGG pads each bitmap with zero bits to 32768 and is all one bits over only NULLs",
            query: "SELECT bitmap_and_agg(CAST(s AS BINARY)) AS a FROM input",
            expected_sql: &[
                "bit_and(CAST(rpad(CASE WHEN octet_length(encode(\"s\")) = 0 THEN ''",
                "32768, '0') AS BIT)), CAST(repeat('1', 32768) AS BIT)) AS BLOB)",
            ],
            expected_types: &[DatabricksType::Binary],
        },
        ConvertTestCase {
            description: "EXISTS stops at the first TRUE, so later elements never raise, else is NULL on any NULL, else FALSE",
            query: "SELECT exists(array(x1), x -> x > 0) AS e FROM input",
            expected_sql: &[
                "WHEN TRUE THEN 2 WHEN FALSE THEN lambda_0 ELSE 1 END END, 0) WHEN 2 THEN TRUE WHEN 1 THEN NULL ELSE FALSE END",
            ],
            expected_types: &[DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "AGGREGATE folds from its start and applies the finish lambda, NULL for a NULL array",
            query: "SELECT aggregate(array(x1), 0, (acc, x) -> acc + x, acc -> acc * 10) AS g FROM input",
            expected_sql: &[
                "CASE WHEN [\"x1\"] IS NULL THEN NULL ELSE ((list_reduce([\"x1\"], lambda lambda_0_acc, lambda_0_x: (lambda_0_acc + lambda_0_x), 0)) * 10) END",
            ],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "FORMAT_STRING of a constant format writes each %s and %d itself, a NULL argument as null",
            query: "SELECT format_string('%s=%d 100%%', s, x1) AS f, printf(s) AS p FROM input",
            expected_sql: &[
                "('' || coalesce(\"s\", 'null') || '=' || coalesce(CAST(\"x1\" AS VARCHAR), 'null') || ' 100%') AS \"f\"",
                "WHEN contains(\"s\", '%') THEN error(",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::String],
        },
        ConvertTestCase {
            description: "JARO_WINKLER_SIMILARITY counts UTF-16 units, halves transpositions without rounding and is 1.0 for equal texts",
            query: "SELECT jaro_winkler_similarity(s, 'abc') AS j FROM input",
            expected_sql: &[
                "WHEN \"s\" = 'abc' THEN CAST(1 AS DOUBLE)",
                "[55296 + ((unicode(",
                "CAST(total_counts[2] AS DOUBLE) / 2",
            ],
            expected_types: &[DatabricksType::Double],
        },
        ConvertTestCase {
            description: "a map result is Databricks's JSON object of texts, and map() raises on a NULL or repeated key",
            query: "SELECT map(s, x1) AS m FROM input",
            expected_sql: &[
                "WHEN list_position([\"s\"], NULL) IS NOT NULL THEN CAST(error('argument rejected: a map key is NULL')",
                "'{' || array_to_string(list_transform(map_entries(",
            ],
            expected_types: &[DatabricksType::Map(Element::String, Element::Int)],
        },
        ConvertTestCase {
            description: "MAP_ZIP_WITH takes the first map's keys, then the second's others",
            query: "SELECT map_zip_with(map(s, x1), map(s, x1), (k, a, b) -> a) AS z FROM input",
            expected_sql: &["lambda element: NOT list_contains(map_keys("],
            expected_types: &[DatabricksType::Map(Element::String, Element::Int)],
        },
        ConvertTestCase {
            description: "CONCAT_WS casts an INT and DATE_PART's DECIMAL(8,6) seconds to STRING as CAST writes them",
            query: "SELECT concat_ws(',', x1, date_part('sec', TIMESTAMP'2016-07-30 12:34:56')) AS c FROM input",
            expected_sql: &[
                "concat_ws(',', CAST(\"x1\" AS VARCHAR), CAST(CAST(CAST(microsecond(",
                "AS DECIMAL(8, 6)) AS VARCHAR))",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "DATE_PART's DOW counts from Sunday = 1, its field matched ignoring case",
            query: "SELECT date_part('dow', TIMESTAMP'2016-07-30 12:34:56') AS d FROM input",
            expected_sql: &["dayofweek(", ") + 1 AS INTEGER)"],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "TIME_BUCKET counts buckets from 1970, not DuckDB's default origin, and raises before it",
            query: "SELECT time_bucket(INTERVAL '1' HOUR, TIMESTAMP'2016-07-30 12:34:56') AS b FROM input",
            expected_sql: &[
                "time_bucket(to_microseconds(3600000000), CAST('2016-07-30 12:34:56' AS TIMESTAMPTZ), TIMESTAMPTZ '1970-01-01 00:00:00+00')",
                "TIME_BUCKET of a time before 1970-01-01",
            ],
            expected_types: &[DatabricksType::Timestamp],
        },
        ConvertTestCase {
            description: "TIMESTAMPADD of months adds to a DATE's midnight, clamped to the month's end, and raises past the years 1 to 9999",
            query: "SELECT timestampadd(MONTH, x1, DATE'2024-01-31') AS r FROM input",
            expected_sql: &[
                "(CAST(DATE '2024-01-31' AS TIMESTAMP) + to_months(CAST(CAST(\"x1\" AS BIGINT) * 1 AS INTEGER)))",
                "WHEN abs(CAST(\"x1\" AS BIGINT)) > 120000 THEN error('no rule reads datetime unit arithmetic outside the years 1 to 9999')",
            ],
            expected_types: &[DatabricksType::Timestamp],
        },
        ConvertTestCase {
            description: "DATEADD of hours to a TIMESTAMP_NTZ counts microseconds and keeps the type",
            query: "SELECT dateadd(HOUR, x1, TIMESTAMP_NTZ'2016-07-30 12:34:56') AS r FROM input",
            expected_sql: &["to_microseconds(CAST(\"x1\" AS BIGINT) * 3600000000)"],
            expected_types: &[DatabricksType::TimestampNtz],
        },
        ConvertTestCase {
            description: "TIMESTAMPDIFF in weeks truncates the microseconds between toward zero, as Java's long division does",
            query: "SELECT timestampdiff(WEEK, DATE'2016-07-30', DATE'2016-08-02') AS r FROM input",
            expected_sql: &[
                "(abs((epoch_us(CAST(DATE '2016-08-02' AS TIMESTAMP)) - epoch_us(CAST(DATE '2016-07-30' AS TIMESTAMP)))) // 604800000000)",
            ],
            expected_types: &[DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "DATEDIFF in quarters counts whole months as LocalDateTime.until does, a day earlier when the end's clock is before the start's",
            query: "SELECT datediff(QUARTER, DATE'2024-01-31', DATE'2024-02-29') AS r FROM input",
            expected_sql: &[" - 1 WHEN ", " * 32 + day(", ") // 32)", ") // 3)"],
            expected_types: &[DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "a STRING cast to TIME, and TIME(x) alike, reads one- or two-digit fields and up to six fraction digits, and raises on text without a colon",
            query: "SELECT CAST(s AS TIME) AS a, time(s) AS b FROM input",
            expected_sql: &[
                "WHEN regexp_full_match(\"s\", '([01]?[0-9]|2[0-3]):[0-5]?[0-9]:[0-5]?[0-9](\\.[0-9]{1,6})?') THEN CAST(\"s\" AS TIME)",
                "WHEN strpos(\"s\", ':') = 0 THEN CAST(error('the text holds no time to cast to TIME') AS TIME)",
            ],
            expected_types: &[DatabricksType::Time, DatabricksType::Time],
        },
        ConvertTestCase {
            description: "a cast to TIME(3) drops the digits past milliseconds and is typed TIME(3), as Databricks truncates and records it",
            query: "SELECT CAST(TIME'01:02:03.456789' AS TIME(3)) AS r FROM input",
            expected_sql: &["% 1000) AS TIME) AS \"r\""],
            expected_types: &[DatabricksType::CoarseTime(3)],
        },
        ConvertTestCase {
            description: "TIMESTAMP_LTZ, in a cast or a literal, is TIMESTAMP, and TIMESTAMP WITHOUT TIME ZONE is TIMESTAMP_NTZ",
            query: "SELECT CAST(s AS TIMESTAMP_LTZ) AS a, TIMESTAMP_LTZ'2016-07-30 12:34:56' AS b, CAST(s AS TIMESTAMP WITHOUT TIME ZONE) AS c FROM input",
            expected_sql: &[
                "TRY_CAST(\"s\" AS TIMESTAMPTZ)",
                "CAST('2016-07-30 12:34:56' AS TIMESTAMPTZ) AS \"b\"",
                "TRY_CAST(\"s\" AS TIMESTAMP)",
            ],
            expected_types: &[
                DatabricksType::Timestamp,
                DatabricksType::Timestamp,
                DatabricksType::TimestampNtz,
            ],
        },
        ConvertTestCase {
            description: "a DATE literal with a one-digit month and day is written with two digits each",
            query: "SELECT DATE'2016-7-3' AS r FROM input",
            expected_sql: &["DATE '2016-07-03' AS \"r\""],
            expected_types: &[DatabricksType::Date],
        },
        ConvertTestCase {
            description: "TIMESTAMP of an INT reads it as epoch seconds, as recorded",
            query: "SELECT timestamp(x1) AS r FROM input",
            expected_sql: &[
                "(make_timestamp(CAST(\"x1\" AS BIGINT) * 1000000) AT TIME ZONE 'UTC') AS \"r\"",
            ],
            expected_types: &[DatabricksType::Timestamp],
        },
        ConvertTestCase {
            description: "UNIX_TIMESTAMP of a TIMESTAMP truncates toward zero, so half a second before 1970 is 0, as recorded",
            query: "SELECT unix_timestamp(TIMESTAMP'1969-12-31 23:59:59.5') AS r FROM input",
            expected_sql: &[
                "(epoch_us(CAST('1969-12-31 23:59:59.5' AS TIMESTAMPTZ)) // 1000000) AS \"r\"",
            ],
            expected_types: &[DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "UNIX_TIMESTAMP of text in the format yyyy-MM-dd counts the seconds to its date's midnight",
            query: "SELECT unix_timestamp(s, 'yyyy-MM-dd') AS r FROM input",
            expected_sql: &[
                "TRY_CAST(\"s\" AS DATE)",
                "- DATE '1970-01-01' AS BIGINT) * 86400",
                "ELSE CAST(error('no rule reads this text as Databricks reads a timestamp') AS BIGINT)",
            ],
            expected_types: &[DatabricksType::BigInt],
        },
        ConvertTestCase {
            description: "MAKE_TIME of DECIMAL seconds adds their exact microseconds, not a DOUBLE, below 60",
            query: "SELECT make_time(x1, x1, CAST(59.999999 AS DECIMAL(8, 6))) AS r FROM input",
            expected_sql: &[
                "BETWEEN 0 AND 59.999999",
                "+ to_microseconds(CAST(CAST(CAST(59.999999 AS DECIMAL(8, 6)) AS DECIMAL(8, 6)) * 1000000 AS BIGINT)) AS TIME)",
            ],
            expected_types: &[DatabricksType::Time],
        },
        ConvertTestCase {
            description: "DATE_PART of a TIME's hour is INT and of its second DECIMAL(8,6)",
            query: "SELECT date_part('HOUR', TIME'12:34:56.5') AS h, date_part('SECOND', TIME'12:34:56.5') AS s FROM input",
            expected_sql: &[
                "CAST(hour(TIME '12:34:56.5') AS INTEGER) AS \"h\"",
                "CAST(microsecond(TIME '12:34:56.5') AS DECIMAL(18, 0))",
            ],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::Decimal {
                    precision: 8,
                    scale: 6,
                },
            ],
        },
        ConvertTestCase {
            description: "TIME_TO_MILLIS truncates a TIME's microseconds since midnight, and TIME_TO_SECONDS keeps them as DECIMAL(14,6)",
            query: "SELECT time_to_millis(TIME'23:59:59.999999') AS a, time_to_seconds(TIME'23:59:59.999999') AS b FROM input",
            expected_sql: &[
                "+ microsecond(TIME '23:59:59.999999')) // 1000) AS \"a\"",
                "* CAST(0.000001 AS DECIMAL(7, 6)) AS DECIMAL(14, 6)) AS \"b\"",
            ],
            expected_types: &[
                DatabricksType::BigInt,
                DatabricksType::Decimal {
                    precision: 14,
                    scale: 6,
                },
            ],
        },
        ConvertTestCase {
            description: "a TIME literal of hours and minutes reads as zero seconds",
            query: "SELECT TIME'23:59' AS r FROM input",
            expected_sql: &["TIME '23:59:00' AS \"r\""],
            expected_types: &[DatabricksType::Time],
        },
        ConvertTestCase {
            description: "OVER a name the WINDOW clause defines takes its definition in every window function",
            query: "SELECT sum(x1) OVER w AS r, count(x1) OVER w AS c FROM input WINDOW w AS (ORDER BY ordinal)",
            expected_sql: &[
                "CAST(sum(\"x1\") OVER (ORDER BY \"ordinal\" ASC NULLS FIRST RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS BIGINT) AS \"r\"",
                "count(\"x1\") OVER (ORDER BY \"ordinal\" ASC NULLS FIRST RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS \"c\"",
            ],
            expected_types: &[DatabricksType::BigInt, DatabricksType::BigInt],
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
fn given_a_hazard_or_unknown_construct_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "a JSON path read of a number, which Databricks rejects",
            query: "SELECT x1:a AS r FROM input",
            expected_reason: "no rule reads a JSON path of INT",
        },
        RefuseTestCase {
            description: "[*] before another step, which Databricks flattens",
            query: "SELECT s:a[*].b AS r FROM input",
            expected_reason: "no rule reads this JSON path step",
        },
        RefuseTestCase {
            description: "a JSON path field holding a quote, which no rule writes into DuckDB's path",
            query: "SELECT s:['a\"b'] AS r FROM input",
            expected_reason: "holding a quote or backslash",
        },
        RefuseTestCase {
            description: "an interval literal with a fraction of days, which no rule reads as Databricks does",
            query: "SELECT INTERVAL '1.5' DAY AS r FROM input",
            expected_reason: "no rule reads this interval literal",
        },
        RefuseTestCase {
            description: "an interval plus an integer, which Databricks rejects",
            query: "SELECT INTERVAL '1-2' YEAR TO MONTH + x1 AS r FROM input",
            expected_reason: "INTERVAL YEAR TO MONTH add INT",
        },
        RefuseTestCase {
            description: "IF with a test that is not BOOLEAN, which Databricks rejects",
            query: "SELECT if(CAST(s AS DATE), 1, 2) AS r FROM input",
            expected_reason: "only a BOOLEAN test",
        },
        RefuseTestCase {
            description: "a cast from a day-time to a year-month interval",
            query: "SELECT CAST(INTERVAL '1' DAY AS INTERVAL YEAR) AS r FROM input",
            expected_reason: "no rule shows DuckDB casts",
        },
        RefuseTestCase {
            description: "a date field of an integer, which Databricks would read as text",
            query: "SELECT dayofweek(x1) AS r FROM input",
            expected_reason: "DAYOFWEEK of (INT)",
        },
        RefuseTestCase {
            description: "a regular expression with an inline flag, whose Java meaning no rule shows RE2 sharing",
            query: "SELECT regexp_like(s, '(?i)ab') AS r FROM input",
            expected_reason: "REGEXP_LIKE",
        },
        RefuseTestCase {
            description: "a replacement after a pattern that can match empty, where Java and RE2 step on differently",
            query: "SELECT regexp_replace(s, 'a*', '-') AS r FROM input",
            expected_reason: "REGEXP_REPLACE",
        },
        RefuseTestCase {
            description: "a word boundary, which Java and RE2 draw differently",
            query: "SELECT regexp_substr(s, '\\\\bab') AS r FROM input",
            expected_reason: "REGEXP_SUBSTR",
        },
        RefuseTestCase {
            description: "DATE_FORMAT of a TIME with a date letter, which no recording shows Databricks writing",
            query: "SELECT date_format(TIME'12:00:00', 'yyyy HH') AS r FROM input",
            expected_reason: "DATE_FORMAT",
        },
        RefuseTestCase {
            description: "a week-based year, which Spark rejects and strftime would write",
            query: "SELECT date_format(CAST(s AS DATE), 'YYYY') AS r FROM input",
            expected_reason: "DATE_FORMAT",
        },
        RefuseTestCase {
            description: "TIME_DIFF of a unit keyword written as a name, which Databricks reads as a column it cannot resolve",
            query: "SELECT time_diff(SECOND, x1, x1) AS r FROM input",
            expected_reason: "TIME_DIFF",
        },
        RefuseTestCase {
            description: "a FLOAT number for CONV, whose text Java writes differently",
            query: "SELECT conv(CAST(x1 AS FLOAT), 10, 2) AS r FROM input",
            expected_reason: "CONV",
        },
        RefuseTestCase {
            description: "a DOUBLE number for CONV, which Java writes as 9.999999999999999E22 for 1e23",
            query: "SELECT conv(CAST(x1 AS DOUBLE), 10, 36) AS r FROM input",
            expected_reason: "CONV",
        },
        RefuseTestCase {
            description: "FORMAT_NUMBER of a DOUBLE, whose digits Databricks takes from Java's text",
            query: "SELECT format_number(CAST(x1 AS DOUBLE), 2) AS r FROM input",
            expected_reason: "FORMAT_NUMBER",
        },
        RefuseTestCase {
            description: "TO_CHAR of text, which Databricks formats as a number",
            query: "SELECT to_char(s, 'yyyy') AS r FROM input",
            expected_reason: "TO_CHAR",
        },
        RefuseTestCase {
            description: "a number format with a sign token, which no rule writes",
            query: "SELECT to_char(x1, 'S999') AS r FROM input",
            expected_reason: "TO_CHAR",
        },
        RefuseTestCase {
            description: "a number format TO_NUMBER reads with a trailing dollar, which no rule reads",
            query: "SELECT to_number(s, '999$') AS r FROM input",
            expected_reason: "TO_NUMBER",
        },
        RefuseTestCase {
            description: "a NULL format of a type no recording shows, which Databricks may reject",
            query: "SELECT to_number(s, CAST(NULL AS ARRAY<INT>)) AS r FROM input",
            expected_reason: "TO_NUMBER",
        },
        RefuseTestCase {
            description: "a text operand IN text and a number, which Databricks compares as numbers",
            query: "SELECT s IN ('1', 2) AS r FROM input",
            expected_reason: "as numbers",
        },
        RefuseTestCase {
            description: "an integer IN text and a DOUBLE, which Databricks compares as DOUBLE",
            query: "SELECT x1 IN ('5', 0.5D) AS r FROM input",
            expected_reason: "as DOUBLE",
        },
        RefuseTestCase {
            description: "nested repeat counts whose product RE2 rejects",
            query: "SELECT regexp_like(s, '(?:a{1000}){2}') AS r FROM input",
            expected_reason: "REGEXP_LIKE",
        },
        RefuseTestCase {
            description: "EXTRACT of a field DATE_PART does not read",
            query: "SELECT EXTRACT(FORTNIGHT FROM CAST(s AS DATE)) AS r FROM input",
            expected_reason: "no rule extracts FORTNIGHT from DATE",
        },
        RefuseTestCase {
            description: "PERCENTILE_CONT of a fraction in steps both engines need not interpolate alike",
            query: "SELECT percentile_cont(0.3) WITHIN GROUP (ORDER BY x1) AS r FROM input",
            expected_reason: "steps of 1/1024",
        },
        RefuseTestCase {
            description: "PERCENTILE_CONT of a DOUBLE, whose interpolation may round differently",
            query: "SELECT percentile_cont(0.5) WITHIN GROUP (ORDER BY CAST(x1 AS DOUBLE)) AS r FROM input",
            expected_reason: "DOUBLE",
        },
        RefuseTestCase {
            description: "~ of text, which Databricks rejects as no integer",
            query: "SELECT ~s AS r FROM input",
            expected_reason: "Databricks requires",
        },
        RefuseTestCase {
            description: "SPLIT by a constant pattern that can match empty, where Java and RE2 step on differently",
            query: "SELECT split(s, 'a*') AS r FROM input",
            expected_reason: "SPLIT",
        },
        RefuseTestCase {
            description: "a decimal quotient past 38 digits, whose scale Databricks adjusts",
            query: "SELECT CAST(x1 AS DECIMAL(30,2)) / x1 AS r FROM input",
            expected_reason: "DECIMAL(30,2) div INT",
        },
        RefuseTestCase {
            description: "a LIKE pattern holding Databricks's escape",
            query: "SELECT s LIKE 'a\\\\b' AS r FROM input",
            expected_reason: "backslash",
        },
        RefuseTestCase {
            description: "an unaliased call, whose name Databricks generates",
            query: "SELECT abs(x1) FROM input",
            expected_reason: "unaliased",
        },
        RefuseTestCase {
            description: "a column spelled in another case, which names the result differently",
            query: "SELECT X1 FROM input",
            expected_reason: "spelled unlike",
        },
        RefuseTestCase {
            description: "a string compared with a DOUBLE, whose reading of the text no rule shows",
            query: "SELECT s = CAST(x1 AS DOUBLE) AS r FROM input",
            expected_reason: "compares",
        },
        RefuseTestCase {
            description: "0.1 is no binary fraction, so engines may round its FLOAT differently",
            query: "SELECT CAST(0.1 AS FLOAT) AS f FROM input",
            expected_reason: "FLOAT",
        },
        RefuseTestCase {
            description: "seconds finer than a microsecond, which Databricks's exact conversion rejects",
            query: "SELECT timestamp_seconds(CAST(x1 AS DECIMAL(17,7))) AS r FROM input",
            expected_reason: "TIMESTAMP_SECONDS",
        },
        RefuseTestCase {
            description: "SHA2 of a length DuckDB has no digest for",
            query: "SELECT sha2(s, 384) AS h FROM input",
            expected_reason: "SHA2",
        },
        RefuseTestCase {
            description: "text DuckDB reads as an infinite date, where Databricks raises",
            query: "SELECT CAST('inf' AS DATE) AS d FROM input",
            expected_reason: "DATE",
        },
        RefuseTestCase {
            description: "MAX of arrays, whose NULL elements DuckDB orders above values",
            query: "SELECT max(array(x1)) AS m FROM input",
            expected_reason: "MAX",
        },
        RefuseTestCase {
            description: "GREATEST of arrays, whose NULL elements DuckDB orders above values",
            query: "SELECT greatest(array(x1), array(1)) AS g FROM input",
            expected_reason: "GREATEST of arrays",
        },
        RefuseTestCase {
            description: "an exponent literal beyond DOUBLE, which Databricks rejects",
            query: "SELECT 1e400 AS f FROM input",
            expected_reason: "1e400",
        },
        RefuseTestCase {
            description: "an exponent literal just above DOUBLE's largest, which rounds to it but Databricks rejects",
            query: "SELECT 1.7976931348623158e308 AS f FROM input",
            expected_reason: "1.7976931348623158e308",
        },
        RefuseTestCase {
            description: "TAN, whose libm error Table 3 puts above 1 ulp, so its last bit may differ by more",
            query: "SELECT tan(x1) AS r FROM input",
            expected_reason: "TAN",
        },
        RefuseTestCase {
            description: "two-argument LOG, a quotient of two logarithms whose rounding can add up beyond 1 ulp",
            query: "SELECT log(x1, x1) AS r FROM input",
            expected_reason: "LOG",
        },
        RefuseTestCase {
            description: "EXP, whose last bit Databricks's StrictMath rounds unlike DuckDB",
            query: "SELECT exp(x1) AS r FROM input",
            expected_reason: "EXP",
        },
        RefuseTestCase {
            description: "MOD of text and a decimal, which Databricks reads as DOUBLE, not BIGINT",
            query: "SELECT mod(s, 2.5) AS r FROM input",
            expected_reason: "MOD",
        },
        RefuseTestCase {
            description: "a ranking over a window without ORDER BY, whose row order neither engine fixes",
            query: "SELECT row_number() OVER (PARTITION BY s) AS r FROM input",
            expected_reason: "without ORDER BY",
        },
        RefuseTestCase {
            description: "a window function in a grouped block, which reads the groups rather than the rows",
            query: "SELECT rank() OVER (ORDER BY s) AS r FROM input GROUP BY s",
            expected_reason: "outside the projection",
        },
        RefuseTestCase {
            description: "a frame running backwards, which Databricks rejects",
            query: "SELECT last_value(x1) OVER (ORDER BY ordinal ROWS BETWEEN CURRENT ROW AND 1 PRECEDING) AS r FROM input",
            expected_reason: "over a frame other than",
        },
        RefuseTestCase {
            description: "an average over a window, which converts as several DuckDB aggregates",
            query: "SELECT avg(x1) OVER (ORDER BY ordinal) AS r FROM input",
            expected_reason: "AVG as a window function",
        },
        RefuseTestCase {
            description: "a window in QUALIFY ordered by a SELECT alias, which no recording shows Databricks resolving",
            query: "SELECT x1 AS y FROM input QUALIFY row_number() OVER (ORDER BY y) = 1",
            expected_reason: "`y` names no column",
        },
        RefuseTestCase {
            description: "QUALIFY without a window function, which Databricks rejects",
            query: "SELECT x1 FROM input QUALIFY x1 > 1",
            expected_reason: "QUALIFY without a window function",
        },
        RefuseTestCase {
            description: "ORDER BY a calendar interval, which Databricks does not order",
            query: "SELECT x1 FROM input ORDER BY make_interval(x1)",
            expected_reason: "does not order an INTERVAL",
        },
        RefuseTestCase {
            description: "GREATEST of calendar intervals, which Databricks does not order",
            query: "SELECT greatest(make_interval(x1), make_interval(1)) AS r FROM input",
            expected_reason: "does not order an INTERVAL",
        },
        RefuseTestCase {
            description: "GROUP BY a calendar interval, where DuckDB counts 30 days equal to a month",
            query: "SELECT count(*) AS n FROM input GROUP BY make_interval(0, 0, 0, x1)",
            expected_reason: "30 days equal to a month",
        },
        RefuseTestCase {
            description: "DISTINCT calendar intervals, where DuckDB counts 30 days equal to a month",
            query: "SELECT DISTINCT make_interval(0, x1) AS i FROM input",
            expected_reason: "30 days equal to a month",
        },
        RefuseTestCase {
            description: "calendar intervals compared, which Databricks rejects and DuckDB normalises",
            query: "SELECT make_interval(0, 1) = make_interval(0, 0, 0, 30) AS r FROM input",
            expected_reason: "INTERVAL",
        },
        RefuseTestCase {
            description: "MAX of a calendar interval, which Databricks does not order",
            query: "SELECT max(make_interval(x1)) AS r FROM input",
            expected_reason: "MAX",
        },
        RefuseTestCase {
            description: "calendar intervals in an IN list, which Databricks rejects and DuckDB normalises",
            query: "SELECT make_interval(0, 1) IN (make_interval(0, 0, 0, 30)) AS r FROM input",
            expected_reason: "30 days equal to a month",
        },
        RefuseTestCase {
            description: "ORDER BY an interval output, which the query returns as Databricks's text",
            query: "SELECT make_dt_interval(x1) AS a FROM input ORDER BY a",
            expected_reason: "names an interval output",
        },
        RefuseTestCase {
            description: "a zone given as a number, whose text no rule reads as Databricks does",
            query: "SELECT to_utc_timestamp(CAST(s AS TIMESTAMP), x1) AS r FROM input",
            expected_reason: "TO_UTC_TIMESTAMP",
        },
        RefuseTestCase {
            description: "seconds as a DOUBLE, which Databricks rounds into DECIMAL(18,6)",
            query: "SELECT make_dt_interval(1, 0, 0, CAST(x1 AS DOUBLE)) AS r FROM input",
            expected_reason: "MAKE_DT_INTERVAL",
        },
        RefuseTestCase {
            description: "a FORMAT_STRING conversion other than %s, %d and %%, which no rule writes as Java does",
            query: "SELECT format_string('%5.2f', x1) AS f FROM input",
            expected_reason: "outside its rewrite",
        },
        RefuseTestCase {
            description: "ordering by a map, which Databricks rejects",
            query: "SELECT x1 FROM input ORDER BY map(s, x1)",
            expected_reason: "Databricks rejects ordering by a map",
        },
        RefuseTestCase {
            description: "STR_TO_MAP with a delimiter Databricks reads as a regular expression",
            query: "SELECT str_to_map(s, '.', ':') AS m FROM input",
            expected_reason: "outside its rewrite",
        },
        RefuseTestCase {
            description: "an AGGREGATE whose merge widens the start's type, which Databricks rejects",
            query: "SELECT aggregate(array(x1), 0, (acc, x) -> acc + CAST(x AS BIGINT)) AS g FROM input",
            expected_reason: "a merge of type BIGINT from a INT start",
        },
        RefuseTestCase {
            description: "a ZIP_WITH lambda of one parameter",
            query: "SELECT zip_with(array(x1), array(x1), x -> x) AS z FROM input",
            expected_reason: "a lambda with other than two parameters",
        },
        RefuseTestCase {
            description: "CONCAT_WS of an array, whose elements Databricks joins rather than writing the array",
            query: "SELECT concat_ws(',', array(s)) AS c FROM input",
            expected_reason: "CONCAT_WS of (STRING, ARRAY<STRING>)",
        },
        RefuseTestCase {
            description: "CONCAT_WS of a DECIMAL whose scale lets Java write an exponent",
            query: "SELECT concat_ws(',', CAST(x1 AS DECIMAL(17, 7))) AS c FROM input",
            expected_reason: "CONCAT_WS of (STRING, DECIMAL(17,7))",
        },
        RefuseTestCase {
            description: "TIMESTAMPDIFF in DAYOFYEAR, which Spark has no difference for",
            query: "SELECT timestampdiff(DAYOFYEAR, DATE'2024-01-31', DATE'2024-02-29') AS r FROM input",
            expected_reason: "TIMESTAMPDIFF(DAYOFYEAR, DATE, DATE)",
        },
        RefuseTestCase {
            description: "TIMESTAMPADD of a BIGINT count, which Spark adds without INT's overflow",
            query: "SELECT timestampadd(DAY, CAST(x1 AS BIGINT), DATE'2024-01-31') AS r FROM input",
            expected_reason: "TIMESTAMPADD(DAY, BIGINT, DATE)",
        },
        RefuseTestCase {
            description: "TIMESTAMPDIFF of a TIMESTAMP_NTZ and a TIMESTAMP, which Spark casts apart",
            query: "SELECT timestampdiff(DAY, TIMESTAMP_NTZ'2024-01-31 00:00:00', TIMESTAMP'2024-02-29 00:00:00') AS r FROM input",
            expected_reason: "TIMESTAMPDIFF(DAY, TIMESTAMP_NTZ, TIMESTAMP)",
        },
        RefuseTestCase {
            description: "a TIME literal of 24:00:00, which only DuckDB reads",
            query: "SELECT TIME'24:00:00' AS r FROM input",
            expected_reason: "no rule reads the time literal `24:00:00`",
        },
        RefuseTestCase {
            description: "a TIME literal of one-digit hours without seconds, which no recording shows Databricks reading",
            query: "SELECT TIME'1:30' AS r FROM input",
            expected_reason: "no rule reads the time literal `1:30`",
        },
        RefuseTestCase {
            description: "TIME of a BIGINT, which no recording shows Databricks casting or rejecting",
            query: "SELECT time(CAST(x1 AS BIGINT)) AS r FROM input",
            expected_reason: "no rule shows DuckDB casts BIGINT to TIME(6) as Databricks does",
        },
        RefuseTestCase {
            description: "a DATE literal of a year and month alone, whose reading no recording shows",
            query: "SELECT DATE'2016-7' AS r FROM input",
            expected_reason: "no rule reads the date literal `2016-7`",
        },
        RefuseTestCase {
            description: "UNIX_TIMESTAMP with a format other than the default and yyyy-MM-dd",
            query: "SELECT unix_timestamp(s, 'dd/MM/yyyy') AS r FROM input",
            expected_reason: "UNIX_TIMESTAMP of (STRING, STRING)",
        },
        RefuseTestCase {
            description: "MAKE_TIME of DOUBLE seconds, which may not hold their microseconds",
            query: "SELECT make_time(x1, x1, CAST(1.5 AS DOUBLE)) AS r FROM input",
            expected_reason: "MAKE_TIME of (INT, INT, DOUBLE)",
        },
        RefuseTestCase {
            description: "DATE_PART of a date field of a TIME",
            query: "SELECT date_part('DAY', TIME'12:34:56') AS r FROM input",
            expected_reason: "DATE_PART of (STRING, TIME(6))",
        },
        RefuseTestCase {
            description: "OVER a window name in another case than its WINDOW definition, which no recording shows Databricks matching",
            query: "SELECT sum(x1) OVER W AS r FROM input WINDOW w AS (ORDER BY ordinal)",
            expected_reason: "matches the window name `W` in another case",
        },
        RefuseTestCase {
            description: "TIME_BUCKET of a zero interval, whose buckets no recording shows",
            query: "SELECT time_bucket(INTERVAL '0' HOUR, TIMESTAMP'2016-07-30 12:34:56') AS b FROM input",
            expected_reason: "TIME_BUCKET of (INTERVAL HOUR, TIMESTAMP)",
        },
        RefuseTestCase {
            description: "FIRST of a DOUBLE, whose -0.0 and 0.0 count as one value but print apart",
            query: "SELECT first(CAST(x1 AS DOUBLE)) AS r FROM input",
            expected_reason: "no rule converts FIRST of a DOUBLE",
        },
        RefuseTestCase {
            description: "DATE_PART of a column field, which Databricks rejects as not foldable",
            query: "SELECT date_part(s, TIMESTAMP'2016-07-30 12:34:56') AS p FROM input",
            expected_reason: "DATE_PART of (STRING, TIMESTAMP)",
        },
        RefuseTestCase {
            description: "ordering by a VARIANT, which Databricks rejects and DuckDB orders by its JSON",
            query: "SELECT x1 FROM input ORDER BY parse_json(s)",
            expected_reason: "orders by a struct or VARIANT",
        },
        RefuseTestCase {
            description: "a STRING cast to VARIANT, which Databricks keeps as a string and DuckDB parses as JSON",
            query: "SELECT CAST(s AS VARIANT) AS r FROM input",
            expected_reason: "casts",
        },
        RefuseTestCase {
            description: "a window function in WHERE, which Databricks rejects",
            query: "SELECT x1 FROM input WHERE rank() OVER (ORDER BY x1) = 1",
            expected_reason: "outside the projection",
        },
        RefuseTestCase {
            description: "an unaliased LAG, whose column name Databricks spells with its offset frame",
            query: "SELECT lag(x1) OVER (ORDER BY ordinal) FROM input",
            expected_reason: "unaliased window column",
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
fn given_a_function_with_a_known_difference_when_converted_then_it_relies_on_that_divergence() {
    let test_cases = [
        DivergenceTestCase {
            description: "SIN and COS each rely on their own divergence",
            query: "SELECT sin(x1) AS a, cos(x1) AS b FROM input",
            expected_divergences: &["cos_last_place", "sin_last_place"],
        },
        DivergenceTestCase {
            description: "ASIN and ATAN each rely on their own divergence",
            query: "SELECT asin(x1) AS a, atan(x1) AS b FROM input",
            expected_divergences: &["asin_last_place", "atan_last_place"],
        },
        DivergenceTestCase {
            description: "POW and POWER share one divergence",
            query: "SELECT pow(x1, 2) AS a, power(x1, 3) AS b FROM input",
            expected_divergences: &["pow_last_place"],
        },
        DivergenceTestCase {
            description: "LN and one-argument LOG share one divergence",
            query: "SELECT ln(x1) AS a, log(x1) AS b FROM input",
            expected_divergences: &["ln_last_place"],
        },
        DivergenceTestCase {
            description: "AVG of integers adds them as DOUBLE, as SUM of DOUBLE does",
            query: "SELECT avg(x1) AS a FROM input",
            expected_divergences: &["float_sum_order"],
        },
        DivergenceTestCase {
            description: "VAR_POP relies on the divergence on row order",
            query: "SELECT var_pop(x1) AS a FROM input",
            expected_divergences: &["central_moment_order"],
        },
        DivergenceTestCase {
            description: "CORR, KURTOSIS and REGR_SLOPE rely on the divergence on row order, as VAR_POP does",
            query: "SELECT corr(x1, x1) AS a, kurtosis(x1) AS b, regr_slope(x1, x1) AS c FROM input",
            expected_divergences: &["central_moment_order"],
        },
        DivergenceTestCase {
            description: "REGR_AVGY of integers averages them as AVG does",
            query: "SELECT regr_avgy(x1, x1) AS a FROM input",
            expected_divergences: &["float_sum_order"],
        },
        DivergenceTestCase {
            description: "VAR_SAMP, STDDEV_SAMP, STDDEV_POP and their aliases share the divergence on Databricks's spread",
            query: "SELECT var_samp(x1) AS a, variance(x1) AS b, stddev_samp(x1) AS c, stddev(x1) AS d, std(x1) AS e, stddev_pop(x1) AS f FROM input",
            expected_divergences: &["moment_spread"],
        },
        DivergenceTestCase {
            description: "URL_DECODE and TRY_URL_DECODE share one divergence",
            query: "SELECT url_decode(s) AS a, try_url_decode(s) AS b FROM input",
            expected_divergences: &["url_decode_invalid_utf8"],
        },
        DivergenceTestCase {
            description: "a regular-expression function of a column pattern relies on its runtime guard",
            query: "SELECT rlike(s, s) AS a, split(s, s) AS b FROM input",
            expected_divergences: &["regex_column_pattern"],
        },
        DivergenceTestCase {
            description: "a constant pattern is settled when converted, relying on none",
            query: "SELECT rlike(s, 'a.b') AS a, regexp_extract(s, 'a', 0) AS b FROM input",
            expected_divergences: &[],
        },
        DivergenceTestCase {
            description: "MAX_BY and MIN_BY share one divergence for their ties",
            query: "SELECT max_by(s, x1) AS a, min_by(s, x1, 2) AS b FROM input",
            expected_divergences: &["max_by_ties"],
        },
        DivergenceTestCase {
            description: "PARSE_JSON and TRY_PARSE_JSON share the JSON reading divergence; IS_VARIANT_NULL relies on none",
            query: "SELECT parse_json(s) AS a, try_parse_json(s) AS b, is_variant_null(CAST(NULL AS VARIANT)) AS c FROM input",
            expected_divergences: &["json_fidelity"],
        },
        DivergenceTestCase {
            description: "a JSON path read of text shares PARSE_JSON's JSON reading divergence",
            query: "SELECT s:a AS a, s:['b'][0] AS b, s:c[*] AS c FROM input",
            expected_divergences: &["json_fidelity"],
        },
        DivergenceTestCase {
            description: "RINT and DEGREES are exact, relying on none",
            query: "SELECT rint(x1) AS a, degrees(x1) AS b FROM input",
            expected_divergences: &[],
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect("the query converts");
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
    }
}

#[test]
fn given_collect_list_when_its_order_could_show_then_it_relies_on_collect_list_order() {
    let test_cases = [
        DivergenceTestCase {
            description: "a bare COLLECT_LIST shows its order",
            query: "SELECT collect_list(x1) AS r FROM input",
            expected_divergences: &["collect_list_order"],
        },
        DivergenceTestCase {
            description: "SIZE, ARRAY_SORT and SORT_ARRAY of COLLECT_LIST or ARRAY_AGG cannot show it",
            query: "SELECT size(collect_list(x1)) AS a, array_sort((array_agg(x1))) AS b, \
                    sort_array(collect_list(x1), false) AS c FROM input",
            expected_divergences: &[],
        },
        DivergenceTestCase {
            description: "ARRAY_DISTINCT keeps the order, so SIZE around it does not free it",
            query: "SELECT size(array_distinct(collect_list(x1))) AS r FROM input",
            expected_divergences: &["collect_list_order"],
        },
        DivergenceTestCase {
            description: "ARRAY_SORT by a length keeps elements whose lengths tie in their order",
            query: "SELECT array_sort(collect_list(s), (l, r) -> CASE WHEN l IS NULL AND r IS NULL THEN 0 \
                    WHEN l IS NULL THEN -1 WHEN r IS NULL THEN 1 WHEN length(l) < length(r) THEN -1 \
                    WHEN length(l) > length(r) THEN 1 ELSE 0 END) AS r FROM input",
            expected_divergences: &["collect_list_order"],
        },
    ];
    for test_case in test_cases {
        let Ok(converted) = analyze(&format!("{FIXTURE}{}", test_case.query)) else {
            assert!(
                !test_case.expected_divergences.is_empty(),
                "{} converts",
                test_case.description
            );
            continue;
        };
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
    }
}

#[test]
fn given_float_array_elements_when_a_function_compares_them_then_it_is_refused_by_name() {
    let test_cases = [
        RefuseTestCase {
            description: "ARRAY_SORT of DOUBLE elements, whose NaN and -0.0 order is unrecorded",
            query: "SELECT array_sort(array(CAST(x1 AS DOUBLE))) AS r FROM input",
            expected_reason: "no rule compares, sorts, dedups or writes FLOAT, DOUBLE, STRUCT or ARRAY array elements",
        },
        RefuseTestCase {
            description: "SORT_ARRAY of DOUBLE elements",
            query: "SELECT size(sort_array(array(CAST(x1 AS DOUBLE)))) AS r FROM input",
            expected_reason: "no rule compares, sorts, dedups or writes FLOAT, DOUBLE, STRUCT or ARRAY array elements",
        },
        RefuseTestCase {
            description: "ARRAY_DISTINCT of DOUBLE elements, which dedups by comparing them",
            query: "SELECT size(array_distinct(array(CAST(x1 AS DOUBLE)))) AS r FROM input",
            expected_reason: "no rule compares, sorts, dedups or writes FLOAT, DOUBLE, STRUCT or ARRAY array elements",
        },
        RefuseTestCase {
            description: "ARRAY_MAX of DOUBLE elements",
            query: "SELECT array_max(array(CAST(x1 AS DOUBLE))) AS r FROM input",
            expected_reason: "no rule compares, sorts, dedups or writes FLOAT, DOUBLE, STRUCT or ARRAY array elements",
        },
        RefuseTestCase {
            description: "ARRAY_MIN of FLOAT elements",
            query: "SELECT array_min(array(CAST(CAST(x1 AS DOUBLE) AS FLOAT))) AS r FROM input",
            expected_reason: "no rule compares, sorts, dedups or writes FLOAT, DOUBLE, STRUCT or ARRAY array elements",
        },
        RefuseTestCase {
            description: "ARRAYS_OVERLAP of DOUBLE elements, which matches them",
            query: "SELECT arrays_overlap(array(CAST(x1 AS DOUBLE)), array(1.5D)) AS r FROM input",
            expected_reason: "no rule compares, sorts, dedups or writes FLOAT, DOUBLE, STRUCT or ARRAY array elements",
        },
        RefuseTestCase {
            description: "GROUP BY an array of DOUBLE elements",
            query: "SELECT count(*) AS r FROM input GROUP BY array(CAST(x1 AS DOUBLE))",
            expected_reason: "no rule compares, sorts, dedups or writes FLOAT, DOUBLE, STRUCT or ARRAY array elements",
        },
        RefuseTestCase {
            description: "COUNT(DISTINCT) of an array of DOUBLE elements",
            query: "SELECT count(DISTINCT array(CAST(x1 AS DOUBLE))) AS r FROM input",
            expected_reason: "no rule compares, sorts, dedups or writes FLOAT, DOUBLE, STRUCT or ARRAY array elements",
        },
        RefuseTestCase {
            description: "a DOUBLE array as a result column, whose text no recording shows",
            query: "SELECT array(CAST(x1 AS DOUBLE)) AS r FROM input",
            expected_reason: "no rule writes the ARRAY<DOUBLE> result column",
        },
        RefuseTestCase {
            description: "a DOUBLE array cast to STRING, whose text no recording shows",
            query: "SELECT CAST(array(CAST(x1 AS DOUBLE)) AS STRING) AS r FROM input",
            expected_reason: "to VARCHAR as Databricks does",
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
fn given_float_array_elements_when_no_function_compares_them_then_the_array_converts() {
    let test_cases = [
        ConvertTestCase {
            description: "SIZE of a DOUBLE array",
            query: "SELECT size(array(CAST(x1 AS DOUBLE))) AS r FROM input",
            expected_sql: &[],
            expected_types: &[DatabricksType::Int],
        },
        ConvertTestCase {
            description: "an element of a FLOAT array keeps FLOAT",
            query: "SELECT get(array(CAST(CAST(x1 AS DOUBLE) AS FLOAT)), 0) AS r FROM input",
            expected_sql: &[],
            expected_types: &[DatabricksType::Float],
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect(test_case.description);
        let types: Vec<DatabricksType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_an_array_sort_comparator_ordering_by_a_key_when_converted_then_it_sorts_by_nulls_key_and_position()
 {
    let test_cases = [
        ConvertTestCase {
            description: "ascending by the element, NULLs first: a NULL's flag sorts below, ties by position",
            query: "SELECT array_sort(array(x1, 3), (l, r) -> CASE WHEN l IS NULL AND r IS NULL THEN 0 \
                    WHEN l IS NULL THEN -1 WHEN r IS NULL THEN 1 WHEN l < r THEN -1 WHEN l > r THEN 1 \
                    ELSE 0 END) AS r FROM input",
            expected_sql: &[
                "{'n': (lambda_0_l IS NOT NULL), 'k': lambda_0_l, 'i': lambda_0_l__position, 'v': lambda_0_l}), 'ASC', 'NULLS LAST')",
            ],
            expected_types: &[DatabricksType::Array(Element::Int)],
        },
        ConvertTestCase {
            description: "descending, NULLs last, written from r with the comparisons the other way round",
            query: "SELECT array_sort(array(x1, 3), (l, r) -> CASE WHEN (r IS NULL AND l IS NULL) THEN 0 \
                    WHEN r IS NULL THEN -1 WHEN l IS NULL THEN 1 WHEN r < l THEN -1 WHEN r > l THEN 1 \
                    ELSE 0 END) AS r FROM input",
            expected_sql: &[
                "{'n': (lambda_0_l IS NOT NULL), 'k': lambda_0_l, 'i': -lambda_0_l__position, 'v': lambda_0_l}), 'DESC', 'NULLS LAST')",
            ],
            expected_types: &[DatabricksType::Array(Element::Int)],
        },
        ConvertTestCase {
            description: "ascending by the length, NULLs last: a NULL's flag sorts above",
            query: "SELECT array_sort(array(s, 'bb'), (l, r) -> CASE WHEN l IS NULL AND r IS NULL THEN 0 \
                    WHEN l IS NULL THEN 1 WHEN r IS NULL THEN -1 WHEN length(l) > length(r) THEN 1 \
                    WHEN length(l) < length(r) THEN -1 ELSE 0 END) AS r FROM input",
            expected_sql: &["{'n': (lambda_0_l IS NULL), 'k': ", "'ASC', 'NULLS LAST')"],
            expected_types: &[DatabricksType::Array(Element::String)],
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
fn given_an_array_sort_comparator_other_than_an_ordering_by_a_key_when_converted_then_it_is_refused()
 {
    let unrecognised = "no rule converts an ARRAY_SORT comparator other than";
    let test_cases = [
        RefuseTestCase {
            description: "a subtraction, which can overflow and returns NULL for a NULL element",
            query: "SELECT array_sort(array(x1, 3), (l, r) -> l - r) AS r FROM input",
            expected_reason: unrecognised,
        },
        RefuseTestCase {
            description: "a comparison without NULL arms, which leaves a NULL element equal to every other",
            query: "SELECT array_sort(array(x1, 3), (l, r) -> CASE WHEN l < r THEN -1 WHEN l > r THEN 1 \
                    ELSE 0 END) AS r FROM input",
            expected_reason: unrecognised,
        },
        RefuseTestCase {
            description: "NULL arms of one sign, which place a NULL both before and after",
            query: "SELECT array_sort(array(x1, 3), (l, r) -> CASE WHEN l IS NULL AND r IS NULL THEN 0 \
                    WHEN l IS NULL THEN -1 WHEN r IS NULL THEN -1 WHEN l < r THEN -1 WHEN l > r THEN 1 \
                    ELSE 0 END) AS r FROM input",
            expected_reason: unrecognised,
        },
        RefuseTestCase {
            description: "comparison arms that both put the smaller first and the larger first",
            query: "SELECT array_sort(array(x1, 3), (l, r) -> CASE WHEN l IS NULL AND r IS NULL THEN 0 \
                    WHEN l IS NULL THEN -1 WHEN r IS NULL THEN 1 WHEN l < r THEN -1 WHEN l > r THEN -1 \
                    ELSE 0 END) AS r FROM input",
            expected_reason: unrecognised,
        },
        RefuseTestCase {
            description: "a key read on one side only",
            query: "SELECT array_sort(array(s, 'bb'), (l, r) -> CASE WHEN l IS NULL AND r IS NULL THEN 0 \
                    WHEN l IS NULL THEN -1 WHEN r IS NULL THEN 1 WHEN length(l) < r THEN -1 \
                    WHEN length(l) > length(r) THEN 1 ELSE 0 END) AS r FROM input",
            expected_reason: unrecognised,
        },
        RefuseTestCase {
            description: "a key function outside the lengths",
            query: "SELECT array_sort(array(x1, 3), (l, r) -> CASE WHEN l IS NULL AND r IS NULL THEN 0 \
                    WHEN l IS NULL THEN -1 WHEN r IS NULL THEN 1 WHEN abs(l) < abs(r) THEN -1 \
                    WHEN abs(l) > abs(r) THEN 1 ELSE 0 END) AS r FROM input",
            expected_reason: unrecognised,
        },
        RefuseTestCase {
            description: "a DOUBLE key, whose NaN and zeros no recording shows DuckDB ordering alike",
            query: "SELECT array_sort(array(CAST(x1 AS DOUBLE)), (l, r) -> CASE WHEN l IS NULL AND r IS NULL \
                    THEN 0 WHEN l IS NULL THEN -1 WHEN r IS NULL THEN 1 WHEN l < r THEN -1 WHEN l > r \
                    THEN 1 ELSE 0 END) AS r FROM input",
            expected_reason: "no rule sorts by a DOUBLE key",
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
fn given_collect_set_when_converted_then_it_relies_on_collect_set_order_only_as_a_result_column_of_its_own()
 {
    let test_cases = [
        DivergenceTestCase {
            description: "a bare COLLECT_SET in the result returns the same elements in any order",
            query: "SELECT collect_set(x1) AS r FROM input",
            expected_divergences: &["collect_set_order"],
        },
        DivergenceTestCase {
            description: "SIZE, ARRAY_SORT and SORT_ARRAY of COLLECT_SET cannot show its order",
            query: "SELECT size(collect_set(x1)) AS a, array_sort(collect_set(s)) AS b, \
                    sort_array(collect_set(x1), false) AS c FROM input",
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
            .collect();
        assert_eq!(
            relied, test_case.expected_divergences,
            "{}",
            test_case.description
        );
    }
    let converted = analyze(&format!(
        "{FIXTURE}SELECT s, collect_set(x1) AS r FROM input GROUP BY s"
    ))
    .expect("a grouped COLLECT_SET converts");
    assert!(
        converted.sql.contains(
            "coalesce(list(DISTINCT \"x1\") FILTER (WHERE \"x1\" IS NOT NULL), CAST([] AS INTEGER[]))"
        ),
        "{}",
        converted.sql
    );
    assert_eq!(
        converted
            .provenance
            .column_divergences
            .get("collect_set_order"),
        Some(&std::collections::BTreeSet::from([1])),
        "only the COLLECT_SET column compares its elements in any order"
    );
}

#[test]
fn given_collect_set_where_its_order_could_show_then_it_is_refused() {
    let refused = "no rule converts COLLECT_SET where the order of its elements could show";
    let test_cases = [
        RefuseTestCase {
            description: "ELEMENT_AT reads one position",
            query: "SELECT element_at(collect_set(x1), 1) AS r FROM input",
            expected_reason: refused,
        },
        RefuseTestCase {
            description: "ARRAY_JOIN writes the elements in order",
            query: "SELECT array_join(collect_set(s), ',') AS r FROM input",
            expected_reason: refused,
        },
        RefuseTestCase {
            description: "a subscript reads one position",
            query: "SELECT collect_set(x1)[0] AS r FROM input",
            expected_reason: refused,
        },
        RefuseTestCase {
            description: "ARRAY_SORT with a comparator, whose lambda takes no aggregate as its array",
            query: "SELECT array_sort(collect_set(s), (l, r) -> CASE WHEN l IS NULL AND r IS NULL THEN 0 \
                    WHEN l IS NULL THEN -1 WHEN r IS NULL THEN 1 WHEN length(l) < length(r) THEN -1 \
                    WHEN length(l) > length(r) THEN 1 ELSE 0 END) AS r FROM input",
            expected_reason: "where an aggregate cannot appear",
        },
        RefuseTestCase {
            description: "a subquery's COLLECT_SET, which the outer query can read in order",
            query: "SELECT r FROM (SELECT collect_set(x1) AS r FROM input)",
            expected_reason: refused,
        },
        RefuseTestCase {
            description: "SELECT DISTINCT, which compares the arrays in order",
            query: "SELECT DISTINCT collect_set(x1) AS r FROM input GROUP BY s",
            expected_reason: refused,
        },
        RefuseTestCase {
            description: "a UNION that removes duplicates, which compares the arrays in order",
            query: "SELECT collect_set(x1) AS r FROM input UNION SELECT collect_set(x1) AS r FROM input",
            expected_reason: refused,
        },
        RefuseTestCase {
            description: "a DOUBLE, whose NaN and zeros no recording shows deduplicated alike",
            query: "SELECT collect_set(CAST(x1 AS DOUBLE)) AS r FROM input",
            expected_reason: "",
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

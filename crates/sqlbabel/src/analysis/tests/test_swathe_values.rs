use crate::analysis::tests::helpers::shop_first_outcome;
use crate::analysis::tests::test_types::FirstValueTestCase;

#[test]
fn given_swathe_shapes_when_converting_then_proven_values_return_and_the_rest_raise() {
    let test_cases = [
        FirstValueTestCase {
            description: "an unordered empty group returns the empty string",
            sql: "SELECT LISTAGG(customer_id, ',') AS v FROM orders WHERE customer_id < 0",
            expected_outcome: Ok(""),
        },
        FirstValueTestCase {
            description: "equal unordered values retain duplicates",
            sql: "SELECT LISTAGG(customer_id, ':') AS v FROM orders WHERE customer_id = 2",
            expected_outcome: Ok("2:2"),
        },
        FirstValueTestCase {
            description: "different unordered values raise rather than taking input order",
            sql: "SELECT LISTAGG(customer_id, ',') AS v FROM orders",
            expected_outcome: Err("unordered LISTAGG of different values"),
        },
        FirstValueTestCase {
            description: "the southern centroid follows the curved edges even when the ring is reversed",
            sql: "SELECT ST_Y(ST_CENTROID(TO_GEOGRAPHY('POLYGON((-2 -10,8 -10,8 -20,-2 -20,-2 -10))'))) < -15 AS v",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "geohash containment guards a point on the western edge",
            sql: "SELECT ST_CONTAINS(ST_GEOGFROMGEOHASH('s'), ST_MAKEPOINT(0,1)) AS v",
            expected_outcome: Err("Geohash point near a cell edge or pole"),
        },
        FirstValueTestCase {
            description: "two changed diamond tips need more than the axial distance rule",
            sql: "SELECT ST_HAUSDORFFDISTANCE(TO_GEOGRAPHY('POLYGON((-2 0,0 1,1 0,0 -1,-2 0))'), TO_GEOGRAPHY('POLYGON((-1 0,0 2,1 0,0 -1,-1 0))')) AS v",
            expected_outcome: Err("Expected two points or axial diamonds"),
        },
        FirstValueTestCase {
            description: "an explicit INITCAP delimiter replaces the default punctuation",
            sql: "SELECT INITCAP('ONE.two-THREE', '-') AS v",
            expected_outcome: Ok("One.two-Three"),
        },
        FirstValueTestCase {
            description: "a missing key does not shift the next array value",
            sql: "SELECT GET(ARRAYS_TO_OBJECT(ARRAY_CONSTRUCT('a', NULL::VARCHAR, 'c'), ARRAY_CONSTRUCT(7, 11, 13)), 'c')::VARCHAR AS v",
            expected_outcome: Ok("13"),
        },
        FirstValueTestCase {
            description: "unrecorded webhook placeholders do not pass through as message text",
            sql: "SELECT SNOWFLAKE.NOTIFICATION.SANITIZE_WEBHOOK_CONTENT('SNOWFLAKE_WEBHOOK_OTHER') AS v",
            expected_outcome: Err("Unsupported webhook placeholder"),
        },
        FirstValueTestCase {
            description: "a constant CASE alternative preserves whole values beyond DOUBLE precision",
            sql: "SELECT CASE WHEN FALSE THEN 1::NUMBER(38,0) ELSE '-9007199254740993' END AS n",
            expected_outcome: Ok("-9007199254740993"),
        },
        FirstValueTestCase {
            description: "a whole dividend does not round a fractional divisor",
            sql: "SELECT x % y AS r FROM (SELECT -7::NUMBER(38,0) AS x, 2.5::FLOAT AS y) AS t",
            expected_outcome: Ok("-2.0"),
        },
        FirstValueTestCase {
            description: "a text dividend keeps its fractional remainder and sign",
            sql: "SELECT x % y = -1.25 AS r FROM (SELECT '-7.25' AS x, 3::NUMBER(38,0) AS y) AS t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "IS_DECIMAL accepts a whole scaled number after JSON drops its zeros",
            sql: "SELECT IS_DECIMAL(OBJECT_CONSTRUCT('k', 1.00::NUMBER(5,2)):k) AS v",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "IS_INTEGER still requires the original kind",
            sql: "SELECT IS_INTEGER(OBJECT_CONSTRUCT('k', 1.00::NUMBER(5,2)):k) AS v",
            expected_outcome: Err("whole NUMBER with a scale"),
        },
        FirstValueTestCase {
            description: "a fractional scale rounds to whole places without dropping the final zero",
            sql: "SELECT CEIL(1.231, 1.5) AS n",
            expected_outcome: Ok("1.240"),
        },
        FirstValueTestCase {
            description: "DATE subtraction counts leap day and preserves direction",
            sql: "SELECT '2024-02-28'::DATE - '2024-03-01'::DATE AS days",
            expected_outcome: Ok("-2"),
        },
        FirstValueTestCase {
            description: "a clock has no day to truncate",
            sql: "SELECT DATE_TRUNC(day, '02:03:04'::TIME) AS t",
            expected_outcome: Err("DAY is not a valid date/time component"),
        },
        FirstValueTestCase {
            description: "a running COUNT_IF includes later peers at the first key",
            sql: "SELECT COUNT_IF(b) OVER (ORDER BY k RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS n FROM (SELECT 1 AS k, TRUE AS b UNION ALL SELECT 1, TRUE UNION ALL SELECT 2, TRUE) AS t ORDER BY k",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "GETDATE rejects precision even when only testing for NULL",
            sql: "SELECT GETDATE(3) IS NULL AS n",
            expected_outcome: Err("Too many arguments for statement clock"),
        },
        FirstValueTestCase {
            description: "a single reader sees the original bytes through the projection",
            sql: "WITH t AS (SELECT TO_VARIANT('00ff'::BINARY) AS v) SELECT TO_VARCHAR(v) AS r FROM t",
            expected_outcome: Ok("00FF"),
        },
        FirstValueTestCase {
            description: "mixed variant kinds cannot share a projected scalar type",
            sql: "WITH t AS (SELECT TO_VARIANT('41'::BINARY) AS v UNION ALL SELECT TO_VARIANT('12:00:00'::TIME) AS v) SELECT TYPEOF(v) AS r FROM t",
            expected_outcome: Err("a BINARY value in a VARIANT"),
        },
        FirstValueTestCase {
            description: "ordering by the wrapped value requires the original variant",
            sql: "WITH t AS (SELECT TO_VARIANT('41'::BINARY) AS v) SELECT TYPEOF(v) AS r FROM t ORDER BY v",
            expected_outcome: Err("a BINARY value in a VARIANT"),
        },
        FirstValueTestCase {
            description: "NULL flags take precedence over a start beyond the text",
            sql: "SELECT REGEXP_SUBSTR_ALL('x','x',5,1,f) IS NULL AS v FROM (SELECT NULL::VARCHAR AS f) t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "an absent group is NULL even beyond the text",
            sql: "SELECT REGEXP_SUBSTR_ALL('x','(x)',p,1,'e',2) IS NULL AS v FROM (SELECT 5 AS p) t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a valid search beyond the text returns an empty array",
            sql: "SELECT REGEXP_SUBSTR_ALL('x','x',5,1,f)::VARCHAR AS v FROM (SELECT 'c' AS f) t",
            expected_outcome: Ok("[]"),
        },
        FirstValueTestCase {
            description: "a wrapped clock prints seconds but compares nanoseconds",
            sql: "WITH v AS (SELECT '13:45:01.123456789'::TIME(9) AS x, '13:45:01.123456788'::TIME(9) AS y) \
                  SELECT TO_JSON(x::VARIANT) || ':' || IFF(TO_VARIANT(x) = y, 'same', 'different') AS r FROM v",
            expected_outcome: Ok("\"13:45:01\":different"),
        },
        FirstValueTestCase {
            description: "the descending rank advances only above fourteen twenty-fifths",
            sql: "SELECT PERCENTILE_DISC(0.559) WITHIN GROUP (ORDER BY column1 DESC)::VARCHAR || ',' || \
                  PERCENTILE_DISC(0.560) WITHIN GROUP (ORDER BY column1 DESC)::VARCHAR || ',' || \
                  PERCENTILE_DISC(0.561) WITHIN GROUP (ORDER BY column1 DESC)::VARCHAR AS q \
                  FROM VALUES (1),(2),(3),(4),(5),(6),(7),(8),(9),(10),(11),(12),(13),(14),(15),\
                  (16),(17),(18),(19),(20),(21),(22),(23),(24),(25)",
            expected_outcome: Ok("12,12,11"),
        },
        FirstValueTestCase {
            description: "the first descending quartile picks the largest of four values",
            sql: "SELECT PERCENTILE_DISC(0.25) WITHIN GROUP (ORDER BY column1 DESC) AS q FROM VALUES (-3),(2),(4),(8),(NULL)",
            expected_outcome: Ok("8"),
        },
        FirstValueTestCase {
            description: "a continuous percentile on an exact rank keeps all integer digits",
            sql: "SELECT PERCENTILE_CONT(0.5) WITHIN GROUP (ORDER BY column1::NUMBER(20,0) DESC) OVER () AS q FROM VALUES (1),(9007199254740993),(9007199254740995),(NULL)",
            expected_outcome: Ok("9007199254740993.000"),
        },
        FirstValueTestCase {
            description: "a wide integer quartile uses its two neighbors, not the unused extreme",
            sql: "SELECT PERCENTILE_CONT(0.25) WITHIN GROUP (ORDER BY column1::NUMBER(38,0)) AS q FROM VALUES (-4),(1),(3),(99999999999999999999999999999999999999)",
            expected_outcome: Ok("-0.250"),
        },
        FirstValueTestCase {
            description: "a fractional rank between equal wide decimals adds three places",
            sql: "SELECT PERCENTILE_CONT(0.333) WITHIN GROUP (ORDER BY column1::NUMBER(38,10)) AS q FROM VALUES (NULL),(2.0000000001),(2.0000000001)",
            expected_outcome: Ok("2.0000000001000"),
        },
        FirstValueTestCase {
            description: "a continuous percentile between distinct values still raises",
            sql: "SELECT PERCENTILE_CONT(0.501) WITHIN GROUP (ORDER BY column1::NUMBER(20,0)) AS q FROM VALUES (1),(9007199254740993),(9007199254740995)",
            expected_outcome: Err("percentile_interpolation"),
        },
        FirstValueTestCase {
            description: "an odd wide MEDIAN keeps the exact middle integer",
            sql: "SELECT MEDIAN(column1::NUMBER(38,0)) AS m FROM VALUES (0),(9007199254740993),(9007199254740995),(NULL)",
            expected_outcome: Ok("9007199254740993.000"),
        },
        FirstValueTestCase {
            description: "an even wide MEDIAN averages scaled integers in double precision",
            sql: "SELECT MEDIAN(column1::NUMBER(38,0)) AS m FROM VALUES (-9007199254740993),(-9007199254740994)",
            expected_outcome: Ok("-9007199254740994.048"),
        },
        FirstValueTestCase {
            description: "wide MEDIAN still raises beyond the recorded range",
            sql: "SELECT MEDIAN(column1::NUMBER(38,0)) AS m FROM VALUES (99999999999999999999999999999999999998),(99999999999999999999999999999999999999)",
            expected_outcome: Err("percentile_interpolation"),
        },
        FirstValueTestCase {
            description: "FLOAT rounds its decimal spelling before the final digit",
            sql: "SELECT TO_CHAR('1.005'::FLOAT,'FM990.00') AS v",
            expected_outcome: Ok("1.01"),
        },
        FirstValueTestCase {
            description: "the next FLOAT below a decimal tie may share its spelling",
            sql: "SELECT TO_VARCHAR('12.449999999999998'::FLOAT,'FM9990.0') AS v",
            expected_outcome: Ok("12.5"),
        },
        FirstValueTestCase {
            description: "a finite FLOAT below the tie rounds down",
            sql: "SELECT TO_VARCHAR('12.449999999999994'::FLOAT,'FM9990.0') AS v",
            expected_outcome: Ok("12.4"),
        },
        FirstValueTestCase {
            description: "negative zero retains its sign",
            sql: "SELECT TO_CHAR('-0.0'::FLOAT,'FM9999990.0000') AS v",
            expected_outcome: Ok("-0.0000"),
        },
        FirstValueTestCase {
            description: "NUMBER rounding can carry into the first unavailable digit",
            sql: "SELECT TO_CHAR(-9999.95::NUMBER(25,15),'FM9990.0') AS v",
            expected_outcome: Ok("-####.#"),
        },
        FirstValueTestCase {
            description: "NaN uses the overflow picture",
            sql: "SELECT TO_CHAR('NaN'::FLOAT,'FM9990.0') AS v",
            expected_outcome: Ok("####.#"),
        },
        FirstValueTestCase {
            description: "positive infinity uses the overflow picture",
            sql: "SELECT TO_VARCHAR('inf'::FLOAT,'FM9990.0') AS v",
            expected_outcome: Ok("####.#"),
        },
        FirstValueTestCase {
            description: "negative infinity keeps the minus before the overflow picture",
            sql: "SELECT TO_CHAR('-inf'::FLOAT,'FM9990.0') AS v",
            expected_outcome: Ok("-####.#"),
        },
        FirstValueTestCase {
            description: "AVG skips NULLs in both the exact sum and the count",
            sql: "SELECT AVG(column1::FLOAT) AS a FROM VALUES (1),(NULL),(3)",
            expected_outcome: Ok("2.0"),
        },
        FirstValueTestCase {
            description: "AVG casts numeric text to FLOAT before counting non-NULL values",
            sql: "SELECT AVG(column1) AS a FROM VALUES ('1.25'),(NULL),('-0.5')",
            expected_outcome: Ok("0.375"),
        },
        FirstValueTestCase {
            description: "an order-dependent average cannot decide a threshold predicate",
            sql: "SELECT AVG(column1::FLOAT) > 0.2::FLOAT AS a FROM VALUES (0.1),(0.2),(0.3)",
            expected_outcome: Err("float_sum_order"),
        },
        FirstValueTestCase {
            description: "a regression mean drops the fractional x whose y is NULL",
            sql: "SELECT REGR_AVGX(y, x::FLOAT) AS a FROM VALUES (2,1),(3,2),(5,6),(NULL,0.1) AS t(y,x)",
            expected_outcome: Ok("3.0"),
        },
        FirstValueTestCase {
            description: "a regression mean refuses an order-dependent sum of complete pairs",
            sql: "SELECT REGR_AVGX(y, x::FLOAT) AS s FROM VALUES (2,0.1),(3,0.2),(5,0.3) AS t(y,x)",
            expected_outcome: Err("float_sum_order"),
        },
        FirstValueTestCase {
            description: "distinct y values round to the same double",
            sql: "SELECT CORR(column1,column2) AS r FROM VALUES
                (1.000000000000000001,1),(1.000000000000000002,2)",
            expected_outcome: Err("correlation_range"),
        },
        FirstValueTestCase {
            description: "distinct x values round to the same double",
            sql: "SELECT REGR_R2(column2,column1) AS r FROM VALUES
                (1.000000000000000001,1),(1.000000000000000002,2)",
            expected_outcome: Err("correlation_range"),
        },
        FirstValueTestCase {
            description: "a tenth is not a quarter unit",
            sql: "SELECT CORR(column1,column2) AS r FROM VALUES (0.1,1),(0.5,2)",
            expected_outcome: Err("correlation_range"),
        },
        FirstValueTestCase {
            description: "off-grid y has no partner",
            sql: "SELECT CORR(column1,column2) AS r FROM VALUES
                (1.000000000000000001,NULL),(-1.25,1),(1.50,2)",
            expected_outcome: Ok("1.0"),
        },
        FirstValueTestCase {
            description: "a regression sum checks the unrounded dependent coordinate",
            sql: "SELECT REGR_SXY(column1,column2) AS r FROM VALUES
                (1.000000000000000001,1),(1.000000000000000002,2)",
            expected_outcome: Err("correlation_range"),
        },
        FirstValueTestCase {
            description: "a single complete pair has zero centered sum",
            sql: "SELECT REGR_SYY(column1,column2) AS r FROM VALUES (1.01,1),(2,NULL)",
            expected_outcome: Ok("0.0"),
        },
        FirstValueTestCase {
            description: "an incomplete pair does not move the intercept",
            sql: "SELECT REGR_INTERCEPT(column1,column2) AS r FROM VALUES (5,1),(11,4),(30,NULL)",
            expected_outcome: Ok("3.0"),
        },
        FirstValueTestCase {
            description: "a fractional predictor lacks a recorded rounding rule",
            sql: "SELECT REGR_SLOPE(column1,column2) AS r FROM VALUES (5,1.25),(11,4.5)",
            expected_outcome: Err("whole NUMBER x coordinate"),
        },
        FirstValueTestCase {
            description: "a running average counts only rows in its frame",
            sql: "SELECT AVG(column1::FLOAT) OVER (ORDER BY column1 ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS a FROM VALUES (1),(2),(4) ORDER BY column1 DESC",
            expected_outcome: Ok("3.0"),
        },
        FirstValueTestCase {
            description: "SUM of FLOAT multiples of a power of two adds exactly in any order",
            sql: "SELECT SUM(x) AS s FROM (SELECT 1.5::FLOAT AS x UNION ALL SELECT 2.25::FLOAT \
                  UNION ALL SELECT -0.5::FLOAT) AS t",
            expected_outcome: Ok("3.25"),
        },
        FirstValueTestCase {
            description: "SUM of two FLOAT values is one commutative addition",
            sql: "SELECT SUM(x) AS s FROM (SELECT 0.1::FLOAT AS x UNION ALL SELECT 0.2::FLOAT) AS t",
            expected_outcome: Ok("0.30000000000000004"),
        },
        FirstValueTestCase {
            description: "all first pairs of three equal fractions give the same binary sum",
            sql: "SELECT SUM(x) AS s FROM (SELECT 0.1::FLOAT AS x UNION ALL SELECT 0.1::FLOAT \
                  UNION ALL SELECT 0.1::FLOAT) AS t",
            expected_outcome: Ok("0.30000000000000004"),
        },
        FirstValueTestCase {
            description: "SUM of three FLOAT fractions depends on order, so it raises",
            sql: "SELECT SUM(x) AS s FROM (SELECT 0.1::FLOAT AS x UNION ALL SELECT 0.2::FLOAT \
                  UNION ALL SELECT 0.3::FLOAT) AS t",
            expected_outcome: Err("float_sum_order"),
        },
        FirstValueTestCase {
            description: "VARIANCE of text read as FLOAT, its values listed once, sums exactly",
            sql: "SELECT VARIANCE(x) AS v FROM (SELECT '1.5' AS x UNION ALL SELECT '2.5' \
                  UNION ALL SELECT '4') AS t",
            expected_outcome: Ok("1.5833333333333333"),
        },
        FirstValueTestCase {
            description: "VARIANCE of text read as FLOAT raises where its sum depends on order",
            sql: "SELECT VARIANCE(x) AS v FROM (SELECT '0.1' AS x UNION ALL SELECT '0.2' \
                  UNION ALL SELECT '0.3') AS t",
            expected_outcome: Err("float_sum_order"),
        },
        FirstValueTestCase {
            description: "TRY_HEX_DECODE_STRING decodes pairs of hexadecimal digits",
            sql: "SELECT TRY_HEX_DECODE_STRING('4a4B') AS s",
            expected_outcome: Ok("JK"),
        },
        FirstValueTestCase {
            description: "a valid digest size missing from DuckDB names the requested function",
            sql: "SELECT SHA2('a', 224) AS s",
            expected_outcome: Err("SHA2 requests 224 bits; DuckDB supports SHA2-256 and SHA1"),
        },
        FirstValueTestCase {
            description: "the hex alias keeps its name",
            sql: "SELECT SHA2_HEX('a', 384) AS s",
            expected_outcome: Err("SHA2_HEX requests 384 bits"),
        },
        FirstValueTestCase {
            description: "the binary form does not report its internal hex alias",
            sql: "SELECT SHA2_BINARY('a', 512) AS s",
            expected_outcome: Err("SHA2_BINARY requests 512 bits"),
        },
        FirstValueTestCase {
            description: "a NULL digest size raises the Snowflake parameter error",
            sql: "SELECT SHA2('a', NULL) AS s",
            expected_outcome: Err("sqlbabel:100050#"),
        },
        FirstValueTestCase {
            description: "a NULL hex digest size is invalid zero",
            sql: "SELECT SHA2_HEX('a', NULL) AS s",
            expected_outcome: Err("Invalid parameter value: 0. Reason: invalid SHA2 digest size"),
        },
        FirstValueTestCase {
            description: "the binary decoder propagates the digest size error",
            sql: "SELECT SHA2_BINARY('a', NULL) AS s",
            expected_outcome: Err("sqlbabel:100050#"),
        },
        FirstValueTestCase {
            description: "REGEXP_LIKE with a pattern column in the recorded syntax runs",
            sql: "SELECT REGEXP_LIKE(s, p) AS m FROM (SELECT 'yielding' AS s, '[a-z]+ing' AS p) AS t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a computed last case flag wins before a dot-all flag",
            sql: "SELECT REGEXP_LIKE('A' || CHR(10), 'a.', f) AS m FROM (SELECT 'cis' AS f) AS t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "the end of the second match counts characters and both match lengths",
            sql: "SELECT REGEXP_INSTR('éaabbbaaa', 'a+', 1, n, 1) AS m FROM (SELECT 2 AS n) AS t",
            expected_outcome: Ok("10"),
        },
        FirstValueTestCase {
            description: "a repeated capture starts after the first identical text",
            sql: "SELECT REGEXP_INSTR('é12:12', '([0-9]+):([0-9]+)', 1, 1, 0, 'e', g) AS m \
                  FROM (SELECT 2 AS g) AS t",
            expected_outcome: Ok("5"),
        },
        FirstValueTestCase {
            description: "replacement counts occurrences from the supplied position",
            sql: "SELECT REGEXP_REPLACE('xéxx', 'x', 'ab', n, 2) AS m FROM (SELECT 2 AS n) AS t",
            expected_outcome: Ok("xéxab"),
        },
        FirstValueTestCase {
            description: "REGEXP_LIKE with a NULL pattern from a column is NULL",
            sql: "SELECT CAST(REGEXP_LIKE(s, p) AS VARCHAR) IS NULL AS m FROM \
                  (SELECT 'x' AS s, CAST(NULL AS VARCHAR) AS p) AS t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "REGEXP_LIKE with a pattern column outside the recorded syntax raises",
            sql: "SELECT REGEXP_LIKE(s, p) AS m FROM (SELECT 'aa' AS s, 'a{2}' AS p) AS t",
            expected_outcome: Err("regexp_pattern_syntax"),
        },
        FirstValueTestCase {
            description: "a trailing word boundary is read from the pattern column",
            sql: r"SELECT REGEXP_LIKE(s, p) AS m FROM (SELECT 'a9' AS s, 'a9\\b' AS p) AS t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a repeated letter counts the empty matches beside the run",
            sql: "SELECT REGEXP_COUNT('baa', 'a*') AS n",
            expected_outcome: Ok("3"),
        },
        FirstValueTestCase {
            description: "an end anchor has no position in empty text",
            sql: "SELECT REGEXP_INSTR('', '$') AS n",
            expected_outcome: Ok("0"),
        },
        FirstValueTestCase {
            description: "a nonzero start preserves the prefix before the selected match",
            sql: "SELECT REGEXP_REPLACE('aabac', 'a', '-', 2, 2) AS r",
            expected_outcome: Ok("aab-c"),
        },
        FirstValueTestCase {
            description: "geohash interleaves longitude first at a non-default precision",
            sql: "SELECT ST_GEOHASH(TO_GEOGRAPHY('POINT(-5.6 42.6)'), 5) AS r",
            expected_outcome: Ok("ezs42"),
        },
        FirstValueTestCase {
            description: "a FLOAT remainder keeps the sign of the dividend",
            sql: "SELECT MOD(x, y) AS r FROM (SELECT -5.5::FLOAT AS x, 2::FLOAT AS y) AS t",
            expected_outcome: Ok("-1.5"),
        },
        FirstValueTestCase {
            description: "multiple COUNT arguments retain duplicates but skip incomplete rows",
            sql: "SELECT COUNT(x, y) AS n FROM (SELECT 1 AS x, 'a' AS y UNION ALL SELECT 1, 'a' UNION ALL SELECT 2, NULL) AS t",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "a short UUID is not padded by the text reader",
            sql: "SELECT TO_UUID('01234567-89AB-CDEF-0123-456789ABCDE')::VARCHAR AS u",
            expected_outcome: Ok("01234567-89ab-cdef-0123-456789abcde"),
        },
        FirstValueTestCase {
            description: "the same short group makes TRY_TO_UUID null",
            sql: "SELECT TRY_TO_UUID('01234567-89AB-CDEF-0123-456789ABCDE') IS NULL AS n",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "MAX_BY refuses ties across the requested cutoff",
            sql: "SELECT MAX_BY(x, k, 1) AS r FROM (SELECT 'a' AS x, 1 AS k UNION ALL SELECT 'b', 1) AS t",
            expected_outcome: Err("extreme_key_ties"),
        },
        FirstValueTestCase {
            description: "MAX_BY skips NULL keys and keeps the top row's value",
            sql: "SELECT MAX_BY(x, k) AS r FROM (SELECT 'low' AS x, 1 AS k UNION ALL \
                  SELECT 'top' AS x, 3 AS k UNION ALL SELECT 'none' AS x, NULL AS k) AS t",
            expected_outcome: Ok("top"),
        },
        FirstValueTestCase {
            description: "MIN_BY over keys tied with different values raises",
            sql: "SELECT MIN_BY(x, k) AS r FROM (SELECT 'one' AS x, 1 AS k UNION ALL \
                  SELECT 'two' AS x, 1 AS k) AS t",
            expected_outcome: Err("extreme_key_ties"),
        },
        FirstValueTestCase {
            description: "ARRAY_AGG without WITHIN GROUP of one distinct value converts",
            sql: "SELECT ARRAY_AGG(x) AS a FROM (SELECT 'k' AS x UNION ALL SELECT 'k' AS x \
                  UNION ALL SELECT NULL AS x) AS t",
            expected_outcome: Ok("[\"k\",\"k\"]"),
        },
        FirstValueTestCase {
            description: "ARRAY_AGG without WITHIN GROUP of several values raises",
            sql: "SELECT ARRAY_AGG(x) AS a FROM (SELECT 'a' AS x UNION ALL SELECT 'b' AS x) AS t",
            expected_outcome: Err("array_agg_order"),
        },
        FirstValueTestCase {
            description: "ARRAY_SIZE of ARRAY_AGG DISTINCT counts the distinct non-NULL values",
            sql: "SELECT ARRAY_SIZE(ARRAY_AGG(DISTINCT x)) AS n FROM (SELECT 'a' AS x \
                  UNION ALL SELECT 'b' AS x UNION ALL SELECT 'a' AS x) AS t",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "ARRAY_SORT of ARRAY_AGG DISTINCT orders the values ascending",
            sql: "SELECT ARRAY_SORT(ARRAY_AGG(DISTINCT x)) AS a FROM (SELECT 'b' AS x \
                  UNION ALL SELECT 'a' AS x UNION ALL SELECT 'b' AS x) AS t",
            expected_outcome: Ok("[\"a\",\"b\"]"),
        },
        FirstValueTestCase {
            description: "VARIANT = VARIANT ignores key order",
            sql: "SELECT PARSE_JSON('{\"a\":1,\"b\":2}') = PARSE_JSON('{\"b\":2,\"a\":1}') AS e",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "VARIANT = VARIANT tells a number from its text",
            sql: "SELECT PARSE_JSON('1') = PARSE_JSON('\"1\"') AS e",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "PARTITION BY a VARIANT groups values Snowflake writes alike",
            sql: "SELECT MAX(n) AS m FROM (SELECT ROW_NUMBER() OVER (PARTITION BY v ORDER BY o) \
                  AS n FROM (SELECT 1 AS o, PARSE_JSON('{\"a\":1,\"b\":2}') AS v UNION ALL \
                  SELECT 2 AS o, PARSE_JSON('{\"b\":2,\"a\":1}') AS v) AS t) AS u",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "text compared with a NUMBER reads spaces, signs and zeros as Snowflake does",
            sql: "SELECT ' +007.0' = 7 AND '1.50' = 1.5 AS e",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "text is compared unrounded, so a fraction differs from an integer",
            sql: "SELECT '7.4' = 7 AS e",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "text with more fraction digits than the widest scale raises",
            sql: "SELECT '7.4' = CAST(7 AS NUMBER(38,0)) AS e",
            expected_outcome: Err("text_number_scale"),
        },
        FirstValueTestCase {
            description: "a scaled NUMBER past 20 whole digits compared with text raises text_number_scale",
            sql: "SELECT '7' = CAST(120000000000000000000 AS NUMBER(30,9)) AS e",
            expected_outcome: Err("text_number_scale"),
        },
        FirstValueTestCase {
            description: "a scaled NUMBER of a wide type within 20 whole digits compares with text",
            sql: "SELECT '7.5' = CAST(7.5 AS NUMBER(30,9)) AS e",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a 38-digit NUMBER compared with text fails as error 100046",
            sql: "SELECT '7' = CAST(99999999999999999999999999999999999999 AS NUMBER(38,0)) AS e",
            expected_outcome: Err("100046"),
        },
        FirstValueTestCase {
            description: "text Snowflake cannot read as a number fails as error 100038",
            sql: "SELECT 'x' = 7 AS e",
            expected_outcome: Err("100038"),
        },
        FirstValueTestCase {
            description: "a bracket array literal builds as ARRAY_CONSTRUCT does",
            sql: "SELECT TO_JSON(['a', 2]) AS j",
            expected_outcome: Ok("[\"a\",2]"),
        },
        FirstValueTestCase {
            description: "an empty bracket array literal has no elements",
            sql: "SELECT ARRAY_SIZE([]) AS n",
            expected_outcome: Ok("0"),
        },
        FirstValueTestCase {
            description: "REDUCE folds a FLOAT accumulator over the elements in order",
            sql: "SELECT REDUCE(PARSE_JSON('[{\"amount\":\"1.5\"},{\"amount\":\"x\"},\
                  {\"amount\":\"2\"}]'), NULL::DOUBLE, (total, item) -> \
                  IFF(TRY_TO_DOUBLE(item:amount::VARCHAR) IS NULL, total, \
                  COALESCE(total, 0) + TRY_TO_DOUBLE(item:amount::VARCHAR))) AS s",
            expected_outcome: Ok("3.5"),
        },
        FirstValueTestCase {
            description: "a FLOAT between NUMBER bounds compares them as doubles past 2^53",
            sql: "SELECT 9007199254740992::FLOAT BETWEEN 9007199254740993 AND 9007199254740993 AS b",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a NUMBER between a FLOAT and a NUMBER bound compares each as the pair does",
            sql: "SELECT CAST(9007199254740993 AS NUMBER(20,0)) NOT BETWEEN 9007199254740992::FLOAT \
                  AND CAST(9007199254740993 AS NUMBER(20,0)) AS b",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "MAX_BY with tied keys holding -0 and 0 raises extreme_key_ties",
            sql: "SELECT MAX_BY(v, k) AS m FROM (SELECT 1 AS k, -0.0::FLOAT AS v \
                  UNION ALL SELECT 1 AS k, 0.0::FLOAT AS v) AS t",
            expected_outcome: Err("extreme_key_ties"),
        },
        FirstValueTestCase {
            description: "MIN_BY with tied keys holding the same zero converts",
            sql: "SELECT MIN_BY(v, k) AS m FROM (SELECT 1 AS k, 0.0::FLOAT AS v \
                  UNION ALL SELECT 1 AS k, 0.0::FLOAT AS v) AS t",
            expected_outcome: Ok("0.0"),
        },
        FirstValueTestCase {
            description: "ANY_VALUE of a FLOAT group holding -0 and 0 raises any_value_float_zero",
            sql: "SELECT ANY_VALUE(v) AS a FROM (SELECT -0.0::FLOAT AS v UNION ALL SELECT 0.0::FLOAT AS v) AS t",
            expected_outcome: Err("any_value_float_zero"),
        },
        FirstValueTestCase {
            description: "ANY_VALUE of a FLOAT group holding only positive zeros still raises",
            sql: "SELECT ANY_VALUE(v) AS a FROM (SELECT 0.0::FLOAT AS v UNION ALL SELECT 0.0::FLOAT AS v) AS t",
            expected_outcome: Err("any_value_float_zero"),
        },
        FirstValueTestCase {
            description: "ANY_VALUE of a FLOAT group holding one non-zero value returns it",
            sql: "SELECT ANY_VALUE(v) AS a FROM (SELECT 2.25::FLOAT AS v UNION ALL SELECT 2.25::FLOAT AS v) AS t",
            expected_outcome: Ok("2.25"),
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

//! DuckDB query semantics that need explicit Databricks spellings.

use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::conversion::tests::test_types::{
    ConvertTestCase, MetricTestCase, RefuseTestCase,
};
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::temporal::main::truncate_timestamp_to_date::truncate_timestamp_to_date;
use sqlbabel_blocks::text::main::guarded_pattern::guarded_pattern;
use sqlbabel_blocks::weekdays::main::weekday_shift::weekday_shift;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

#[test]
fn given_a_typed_query_when_converting_then_databricks_preserves_types_and_nulls() {
    let test_cases = [
        ConvertTestCase {
            description: "explicit session setting",
            query: "SET SESSION timezone TO 'America/New_York'",
            expected_sql: "SET TIME ZONE 'America/New_York'",
        },
        ConvertTestCase {
            description: "time zone spelling",
            query: "SET TIME ZONE 'UTC'",
            expected_sql: "SET TIME ZONE 'UTC'",
        },
        ConvertTestCase {
            description: "session reset",
            query: "RESET timezone",
            expected_sql: "RESET TIMEZONE",
        },
        ConvertTestCase {
            description: "pragma assignment",
            query: "PRAGMA timezone='Asia/Kolkata'",
            expected_sql: "SET TIME ZONE 'Asia/Kolkata'",
        },
        ConvertTestCase {
            description: "explicit catalog and schema",
            query: "USE inventory.sales",
            expected_sql: "USE SCHEMA `inventory`.`sales`",
        },
        ConvertTestCase {
            description: "any_value skips NULLs",
            query: "WITH t AS (SELECT 2 AS x1) SELECT any_value(x1) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('2' AS INT) AS `x1`) SELECT FIRST(`x1`, true) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "an estimated percentile keeps the fractional argument",
            query: "WITH t AS (SELECT 2 AS i) SELECT approx_quantile(i,0.25) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('2' AS INT) AS `i`) SELECT PERCENTILE_APPROX(`i`, CAST('0.25' AS DOUBLE)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "inline full-match flags preserve both case folding and newlines",
            query: "SELECT regexp_full_match('A\nb', '(?is)a.b') AS r",
            expected_sql: "SELECT ('A\nb' RLIKE DECODE(UNHEX('5C41283F3A283F6929283F7329283F6429612E62295C7A'), 'UTF-8')) AS `r`",
        },
        ConvertTestCase {
            description: "a singleton transform binds any scalar value its body reads",
            query: "WITH t AS (SELECT 'ab' AS s) SELECT list_transform([length(s)], lambda n: n + 1)[1] AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT 'ab' AS `s`) SELECT TRY_ELEMENT_AT(TRANSFORM(ARRAY(CAST(LENGTH(`s`) AS BIGINT)), n -> (`n` + CAST('1' AS INT))), CASE WHEN CAST('1' AS INT) BETWEEN -2147483647 AND 2147483647 THEN NULLIF(CAST(CAST('1' AS INT) AS INT), 0) END) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "RE2 whitespace leaves out the vertical tab that Java's class includes",
            query: r"SELECT regexp_matches('a'||chr(11)||'b', 'a\sb') AS r",
            expected_sql: "SELECT ((('a' || DECODE(UNHEX('0B'), 'UTF-8')) || 'b') RLIKE DECODE(UNHEX('615B5C745C6E5C665C72205D62'), 'UTF-8')) AS `r`",
        },
        ConvertTestCase {
            description: "a final dollar matches only at the end, not before a trailing newline",
            query: "SELECT regexp_matches('ab'||chr(10), '(b|c)$') AS r",
            expected_sql: "SELECT (('ab' || DECODE(UNHEX('0A'), 'UTF-8')) RLIKE DECODE(UNHEX('28627C63295C7A'), 'UTF-8')) AS `r`",
        },
        ConvertTestCase {
            description: "an optional prefix group keeps its capture numbering",
            query: r"SELECT regexp_extract('SRID=4;POINT', '^\s*(?:SRID=(\d+);)?([^;]*)$', 1) AS r",
            expected_sql: "SELECT REGEXP_EXTRACT('SRID=4;POINT', DECODE(UNHEX('5E5B5C745C6E5C665C72205D2A283F3A535249443D285C642B293B293F285B5E5C3B5D2A295C7A'), 'UTF-8'), 1) AS `r`",
        },
        ConvertTestCase {
            description: "an open RE2 quote matches the entire remaining text literally",
            query: "WITH t AS (SELECT 'a' AS x, '\\Qa' AS p) SELECT regexp_full_match(x, p) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT 'a' AS `x`, DECODE(UNHEX('5C5161'), 'UTF-8') AS `p`) SELECT (`x` = SUBSTRING(`p`, 3)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "an unsigned tolerant cast rejects negative fractions before rounding",
            query: "WITH t AS (SELECT '-0.2' AS s) SELECT TRY_CAST(s AS UTINYINT) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '-0.2' AS `s`) SELECT CASE WHEN `s` NOT LIKE '-0.%' AND CAST(`s` AS DECIMAL(38,0)) BETWEEN 0 AND 255 THEN CAST(`s` AS DECIMAL(38,0)) END AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a missing list still pads to the other list's length",
            query: "WITH t AS (SELECT [2] AS a, NULL::INT[] AS b) SELECT list_zip(a,b) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(ARRAY(CAST('2' AS INT)) AS ARRAY<INT>) AS `a`, CAST(NULL AS ARRAY<INT>) AS `b`) SELECT ZIP_WITH(COALESCE(`a`, ARRAY()), COALESCE(`b`, ARRAY()), (x, y) -> NAMED_STRUCT('element1', x, 'element2', y)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a capture pair retains its field names and order",
            query: "SELECT regexp_extract_all('ab', '(a)(b)', ['z','a']) AS r",
            expected_sql: "SELECT ZIP_WITH(REGEXP_EXTRACT_ALL('ab', '(a)(b)', 1), REGEXP_EXTRACT_ALL('ab', '(a)(b)', 2), (x, y) -> NAMED_STRUCT('z', x, 'a', y)) AS `r`",
        },
        ConvertTestCase {
            description: "binary units use powers of 1024",
            query: "WITH t AS (SELECT '3 KiB' AS s) SELECT parse_formatted_bytes(s) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '3 KiB' AS `s`) SELECT CAST(CASE `s` WHEN '3 KiB' THEN 3072L END AS BIGINT) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "hexadecimal digests have only ASCII letters to uppercase",
            query: "WITH t AS (SELECT 'é' AS s) SELECT upper(md5(s)) AS m, upper(sha1(s)) AS h, upper(sha256(s)) AS d FROM t",
            expected_sql: "WITH `t` AS (SELECT 'é' AS `s`) SELECT UPPER(MD5(`s`)) AS `m`, UPPER(SHA1(`s`)) AS `h`, UPPER(SHA2(`s`, 256)) AS `d` FROM `t`",
        },
        ConvertTestCase {
            description: "the lower hash half reads the last eight bytes in little-endian order",
            query: "WITH t AS (SELECT 'apple' AS s) SELECT md5_number_lower(s) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT 'apple' AS `s`) SELECT CAST(CONV(ARRAY_JOIN(REVERSE(REGEXP_EXTRACT_ALL(SUBSTRING(MD5(`s`), 17, 16), '..', 0)), ''), 16, 10) AS DECIMAL(38,0)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "last includes NULL rows",
            query: "WITH t AS (SELECT 2 AS x1) SELECT last(x1) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('2' AS INT) AS `x1`) SELECT LAST(`x1`, false) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "exclude current row leaves an empty frame at the last row",
            query: "WITH t AS (SELECT 1 AS n, 7 AS v) SELECT min(v) OVER (ORDER BY n ROWS BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING EXCLUDE CURRENT ROW) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `n`, CAST('7' AS INT) AS `v`) SELECT MIN(`v`) OVER (ORDER BY `n` ASC NULLS LAST ROWS BETWEEN 1 FOLLOWING AND UNBOUNDED FOLLOWING) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "grouped JSON normalizes nested integer negative zero only",
            query: r#"WITH t AS (SELECT '{"x":[-0],"y":-1,"z":-0.0}'::JSON AS x) SELECT json_group_structure(x) AS r FROM t"#,
            expected_sql: r#"WITH `t` AS (SELECT '{"x":[-0],"y":-1,"z":-0.0}' AS `x`) SELECT IF(COUNT(*) = 0, NULL, '{"x":["UBIGINT"],"y":"BIGINT","z":"DOUBLE"}') AS `r` FROM `t`"#,
        },
        ConvertTestCase {
            description: "a negative exponent cannot rescue excess whole digits",
            query: "WITH t AS (SELECT '123e-2' AS x) SELECT TRY_CAST(x AS DECIMAL(4,2)) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '123e-2' AS `x`) SELECT CAST(NULL AS DECIMAL(4,2)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "adding a positive interval at the calendar floor stays in range",
            query: "WITH t AS (SELECT '0001-01-01 00:00:00+00'::TIMESTAMPTZ AS d, '1 day'::INTERVAL AS i) SELECT d + i AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT TIMESTAMP_MICROS(-62135596800000000) AS `d`, ARRAY(0L, 1L, 0L) AS `i`) SELECT TIMESTAMPADD(MICROSECOND, `i`[2], TIMESTAMPADD(DAY, `i`[1], TIMESTAMPADD(MONTH, `i`[0], `d`))) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "the first overflowing factorial keeps its final checked product",
            query: "WITH t AS (SELECT 34 AS x) SELECT factorial(x) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('34' AS INT) AS `x`) SELECT CASE WHEN `x` = 34 THEN CAST('8683317618811886495518194401280000000' AS DECIMAL(38,0)) * `x` ELSE CAST(NULL AS DECIMAL(38,0)) END AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "asymmetric binomial coefficients preserve argument order and integer precision",
            query: "WITH t AS (SELECT 67 AS n, 33 AS k) SELECT binom(n,k) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('67' AS INT) AS `n`, CAST('33' AS INT) AS `k`) SELECT CASE WHEN `n` = 67 AND `k` = 33 THEN CAST('14226520737620288370' AS DECIMAL(38,0)) ELSE CAST(NULL AS DECIMAL(38,0)) END AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "alias reads the output label rather than the input name",
            query: "WITH t AS (SELECT 1 AS n) SELECT alias(n) AS a FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `n`) SELECT 'a' AS `a` FROM `t`",
        },
        ConvertTestCase {
            description: "typed column metadata survives null values and narrowing casts",
            query: "WITH t AS (SELECT NULL::BIGINT AS n, 1 AS i) SELECT typeof(n) AS b, pg_typeof(i) AS c, can_cast_implicitly(n, i) AS d FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(NULL AS BIGINT) AS `n`, CAST('1' AS INT) AS `i`) SELECT 'BIGINT' AS `b`, 'integer' AS `c`, false AS `d` FROM `t`",
        },
        ConvertTestCase {
            description: "the first file metadata record counts rows including nulls",
            query: "SELECT parquet_file_metadata[1].num_rows AS n FROM parquet_full_metadata('/Volumes/sample/public/items/data.parquet')",
            expected_sql: "SELECT COUNT(*) AS `n` FROM read_files('/Volumes/sample/public/items/data.parquet', format => 'parquet')",
        },
        ConvertTestCase {
            description: "one volume file preserves whole text including line endings",
            query: "SELECT content AS r FROM read_text('/Volumes/sample/public/items/lines.txt')",
            expected_sql: "SELECT VALIDATE_UTF8(CAST(`content` AS STRING)) AS `r` FROM read_files('/Volumes/sample/public/items/lines.txt', format => 'binaryFile')",
        },
        ConvertTestCase {
            description: "explicit signed histogram counts preserve missing bins as null",
            query: "WITH t AS (SELECT 7 AS n) SELECT CAST(map_extract_value(histogram(n), 2) AS BIGINT) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('7' AS INT) AS `n`) SELECT NULLIF(COUNT_IF(`n` = 2), 0) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "bit positions count from the highest bit of the requested range",
            query: "WITH t AS (SELECT 4 AS n) SELECT bitstring_agg(n, 2, 9)::VARCHAR AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('4' AS INT) AS `n`) SELECT LPAD(BIN(BIT_OR(SHIFTLEFT(1L, 9 - `n`))), 8, '0') AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a variant null has its own type tag",
            query: "WITH t AS (SELECT NULL::INTEGER AS x) SELECT variant_typeof(CAST(x AS VARIANT)) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(NULL AS INT) AS `x`) SELECT IF(`x` IS NULL, 'VARIANT_NULL', 'INT32') AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "point WKB keeps the coordinate order and little-endian sign bit",
            query: "SELECT st_aswkb(CAST('POINT (-1 2)' AS GEOMETRY)) AS r",
            expected_sql: "SELECT CASE 'POINT (-1 2)' WHEN 'POINT (-1 2)' THEN UNHEX('0101000000000000000000f0bf0000000000000040') END AS `r`",
        },
        ConvertTestCase {
            description: "complement flips each digit without dropping leading zeroes",
            query: "WITH t AS (SELECT '10001' AS x) SELECT CAST(~CAST(x AS BIT) AS VARCHAR) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '10001' AS `x`) SELECT TRANSLATE(`x`, '01', '10') AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "bit strings count set digits and return BIGINT rather than TINYINT",
            query: "WITH t AS (SELECT '01001' AS x) SELECT bit_count(CAST(x AS BIT)) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '01001' AS `x`) SELECT CAST(LENGTH(REPLACE(`x`, '0', '')) AS BIGINT) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a tuple search skips integer fields but counts their positions",
            query: "WITH t AS (SELECT 3 AS n, '3' AS s) SELECT struct_position(row(n,s,s), '3') AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('3' AS INT) AS `n`, '3' AS `s`) SELECT CASE WHEN `s` = '3' THEN 2 WHEN `s` = '3' THEN 3 END AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "the right map replaces a value without changing its key's position",
            query: "WITH t AS (SELECT 7 AS x) SELECT map_values(map_concat(MAP {'b': 1, 'a': 2}, MAP {'b': x})) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('7' AS INT) AS `x`) SELECT ARRAY(`x`, CAST('2' AS INT)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "group by all excludes aggregate outputs",
            query: "WITH t AS (SELECT 1 AS k) SELECT k, count(*) AS n FROM t GROUP BY ALL",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `k`) SELECT `k` AS `k`, COUNT(*) AS `n` FROM `t` GROUP BY `k`",
        },
        ConvertTestCase {
            description: "distinct on uses the final ordering to pick the first row per key",
            query: "WITH t AS (SELECT 1 AS k, 2 AS i UNION ALL SELECT 1 AS k, 3 AS i) SELECT DISTINCT ON (k) k, i FROM t ORDER BY i DESC NULLS LAST",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `k`, CAST('2' AS INT) AS `i` UNION ALL SELECT CAST('1' AS INT) AS `k`, CAST('3' AS INT) AS `i`) SELECT `k` AS `k`, `i` AS `i` FROM `t` QUALIFY ROW_NUMBER() OVER (PARTITION BY `k` ORDER BY `i` DESC NULLS LAST) = 1 ORDER BY `i` DESC NULLS LAST",
        },
        ConvertTestCase {
            description: "excluded and renamed columns keep input order",
            query: "WITH t AS (SELECT 1 AS x, 2 AS y, 3 AS z) SELECT t.* EXCLUDE (y) RENAME (z AS a) FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `x`, CAST('2' AS INT) AS `y`, CAST('3' AS INT) AS `z`) SELECT `x` AS `x`, `z` AS `a` FROM `t`",
        },
        ConvertTestCase {
            description: "unpacked columns follow the input rather than alphabetical order",
            query: "WITH t AS (SELECT 1 AS x2, 2 AS y, 3 AS x1) SELECT coalesce(UNPACK(COLUMNS('x'))) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `x2`, CAST('2' AS INT) AS `y`, CAST('3' AS INT) AS `x1`) SELECT COALESCE(`x2`, `x1`) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a keyed maximum retains only the terminal value for the same key",
            query: "WITH RECURSIVE seq(k,i) USING KEY (k, max(i)) AS (SELECT 9,2 UNION ALL SELECT k,i+1 FROM seq WHERE i < 7) SELECT i FROM seq",
            expected_sql: "WITH `seq` AS (SELECT 9 AS `k`, CAST(7 AS INT) AS `i`) SELECT `i` AS `i` FROM `seq`",
        },
        ConvertTestCase {
            description: "recursion keeps the seed when the first test is false",
            query: "WITH RECURSIVE seq(i) AS (SELECT 7 UNION ALL SELECT i+1 FROM seq WHERE i < 2) SELECT i FROM seq",
            expected_sql: "WITH `seq` AS (SELECT CAST(id + 7L AS INT) AS `i` FROM RANGE(1)) SELECT `i` AS `i` FROM `seq`",
        },
        ConvertTestCase {
            description: "an anti join keeps both qualifiers in the condition",
            query: "WITH t AS (SELECT 1 AS x) SELECT a.x FROM t a ANTI JOIN t b ON a.x=b.x",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `x`) SELECT `a`.`x` AS `x` FROM `t` AS `a` LEFT ANTI JOIN `t` AS `b` ON (`a`.`x` = `b`.`x`)",
        },
        ConvertTestCase {
            description: "pivoting a sum preserves empty categories as null",
            query: "WITH t AS (SELECT 1 AS k, 'v' AS g, 3 AS x) SELECT * FROM (SELECT k,g,x FROM t) PIVOT (sum(x) FOR g IN ('z')) ORDER BY k",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `k`, 'v' AS `g`, CAST('3' AS INT) AS `x`) SELECT * FROM (SELECT `k`, CAST(SUM(IF(`g` = 'z', `x`, NULL)) AS DECIMAL(38,0)) AS `z` FROM `t` GROUP BY `k`) AS `v` ORDER BY `k` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "a finite date wins over positive infinity in every row",
            query: "WITH t AS (SELECT 'infinity'::DATE AS x, '2020-02-29'::DATE AS y) SELECT least(y,x) AS d FROM t",
            expected_sql: "WITH `t` AS (SELECT NULL AS `x`, DATE '2020-02-29' AS `y`) SELECT `y` AS `d` FROM `t`",
        },
        ConvertTestCase {
            description: "except all removes only as many copies as the right side supplies",
            query: "WITH t AS (SELECT 3 AS x UNION ALL SELECT 3 AS x) SELECT x FROM t EXCEPT ALL SELECT 3 ORDER BY ALL",
            expected_sql: "WITH `t` AS (SELECT CAST('3' AS INT) AS `x` UNION ALL SELECT CAST('3' AS INT) AS `x`) SELECT `x` AS `x` FROM `t` EXCEPT ALL SELECT CAST('3' AS INT) ORDER BY `x` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "a missing IN member leaves a nonmatch unknown",
            query: "SELECT DISTINCT 7 IN (1, NULL) AS r",
            expected_sql: "SELECT DISTINCT (CAST('7' AS INT) IN (CAST('1' AS INT), NULL)) AS `r`",
        },
        ConvertTestCase {
            description: "different decimal widths preserve a shared scale and a nullable member",
            query: "SELECT 5::DECIMAL(38,0) IN (2::DECIMAL(1,0), NULL) AS r",
            expected_sql: "SELECT (CAST(CAST('5' AS INT) AS DECIMAL(38,0)) IN (CAST(CAST('2' AS INT) AS DECIMAL(1,0)), NULL)) AS `r`",
        },
        ConvertTestCase {
            description: "date membership keeps leap day distinct from March",
            query: "SELECT DATE '2024-02-29' IN (DATE '2024-03-01', NULL) AS r",
            expected_sql: "SELECT (DATE '2024-02-29' IN (DATE '2024-03-01', NULL)) AS `r`",
        },
        ConvertTestCase {
            description: "the last possible character position fits in a single decimal digit",
            query: "SELECT CAST(strpos('123456789', '9') AS DECIMAL(1,0)) AS r",
            expected_sql: "SELECT CAST(CAST(INSTR('123456789', '9') AS BIGINT) AS DECIMAL(1,0)) AS `r`",
        },
        ConvertTestCase {
            description: "leading spaces are allowed before a radix prefix but trailing spaces invalidate the integer",
            query: "WITH t AS (SELECT ' 0x1F' AS x UNION ALL SELECT '0b11 ' AS x) SELECT TRY_CAST(x AS INT) AS i FROM t",
            expected_sql: "WITH `t` AS (SELECT ' 0x1F' AS `x` UNION ALL SELECT '0b11 ' AS `x`) SELECT CASE `x` WHEN ' 0x1F' THEN 31 WHEN '0b11 ' THEN CAST(NULL AS INT) END AS `i` FROM `t`",
        },
        ConvertTestCase {
            description: "an invalid integer becomes null only for a tolerant cast",
            query: "WITH t AS (SELECT 'abc' AS x) SELECT TRY_CAST(x AS INTEGER) AS i FROM t",
            expected_sql: "WITH `t` AS (SELECT 'abc' AS `x`) SELECT TRY_CAST(`x` AS INT) AS `i` FROM `t`",
        },
        ConvertTestCase {
            description: "a fractional string rounds rather than truncating toward zero",
            query: "WITH t AS (SELECT '2' AS x UNION ALL SELECT '-1.5' AS x) SELECT x::INT AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '2' AS `x` UNION ALL SELECT '-1.5' AS `x`) SELECT CAST(CAST(`x` AS DECIMAL(38,0)) AS INT) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a missing value stays in its record when written as JSON",
            query: "SELECT row_to_json({'a': NULL::INT}) AS j",
            expected_sql: "SELECT TO_JSON(NAMED_STRUCT('a', CAST(NULL AS INT)), MAP('ignoreNullFields', 'false')) AS `j`",
        },
        ConvertTestCase {
            description: "formatting an infinite date preserves its sign",
            query: "SELECT strftime(DATE '-infinity', '%Y-%m-%d') AS d",
            expected_sql: "SELECT '-infinity' AS `d`",
        },
        ConvertTestCase {
            description: "the reserved microsecond count overflows before timestamp construction",
            query: "WITH t AS (SELECT 9223372036854775807 AS x) SELECT make_timestamptz(x) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('9223372036854775807' AS BIGINT) AS `x`) SELECT TIMESTAMP_MICROS(IF(ABS(`x`) = 9223372036854775807L, ABS(`x`) + 1L, `x`)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "millisecond overflow stays in the checked BIGINT product",
            query: "WITH t AS (SELECT 9223372036854775807 AS x) SELECT make_timestamp_ms(x) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('9223372036854775807' AS BIGINT) AS `x`) SELECT CAST(TIMESTAMP_MICROS(CAST(`x` * 1000L AS BIGINT)) AS TIMESTAMP_NTZ) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "non-finite epoch seconds narrow to a checked integer before making a timestamp",
            query: "WITH t AS (SELECT 'NaN'::DOUBLE AS x) SELECT to_timestamp(x) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('NaN' AS DOUBLE) AS `x`) SELECT TIMESTAMP_MICROS(CAST(`x` * 1000000L AS BIGINT)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "subtracting an infinite date returns a signed day count wider than INT",
            query: "WITH t AS (SELECT CAST('-infinity' AS DATE) AS x, DATE '2020-02-29' AS y) SELECT x - y AS a, y - x AS b FROM t",
            expected_sql: "WITH `t` AS (SELECT NULL AS `x`, DATE '2020-02-29' AS `y`) SELECT (CAST(-2147483647L AS BIGINT) - UNIX_DATE(`y`)) AS `a`, (CAST(UNIX_DATE(`y`) AS BIGINT) - -2147483647L) AS `b` FROM `t`",
        },
        ConvertTestCase {
            description: "reverse splits CRLF only in an all-ASCII value",
            query: "SELECT reverse('a\r\n') AS a, reverse('é\r\n') AS b",
            expected_sql: "SELECT CASE 'a\r\n' WHEN 'a\r\n' THEN '\n\ra' END AS `a`, CASE 'é\r\n' WHEN 'é\r\n' THEN '\r\né' END AS `b`",
        },
        ConvertTestCase {
            description: "reverse keeps the combining accent attached and edit distances count characters",
            query: "SELECT reverse('e\u{301}x') AS r, levenshtein('🐦', 'a') AS d, upper('ß') AS s, hamming('é', 'a') AS h",
            expected_sql: "SELECT CASE 'e\u{301}x' WHEN 'e\u{301}x' THEN 'xe\u{301}' END AS `r`, CASE '🐦' WHEN '🐦' THEN CASE 'a' WHEN 'a' THEN 1L ELSE CAST(NULL AS BIGINT) END END AS `d`, CASE 'ß' WHEN 'ß' THEN 'ẞ' END AS `s`, CASE 'é' WHEN 'é' THEN CASE 'a' WHEN 'a' THEN 1L ELSE CAST(NULL AS BIGINT) END END AS `h`",
        },
        ConvertTestCase {
            description: "a closed decimal cast checks its input before using the source cosine",
            query: "WITH t AS (SELECT 0.5::DECIMAL(4,1) AS x) SELECT cos(x::DOUBLE) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('0.5' AS DECIMAL(2,1)) AS DECIMAL(4,1)) AS `x`) SELECT CASE WHEN `x` IS NULL THEN CAST(NULL AS DOUBLE) WHEN CAST(`x` AS DOUBLE) = CAST('0.5' AS DOUBLE) THEN CAST('0.8775825618903728' AS DOUBLE) ELSE RAISE_ERROR('Unexpected DOUBLE input') END AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "the negative square root guard remains inside the singleton transform",
            query: r#"WITH t AS (SELECT 4::DOUBLE AS x) SELECT list_transform([x::DOUBLE], lambda v: CASE WHEN v < 0 THEN CAST(CAST(CAST('negative input' AS INTEGER) AS "NULL") AS DOUBLE) ELSE sqrt(v) END) AS r FROM t"#,
            expected_sql: "WITH `t` AS (SELECT CAST(CAST('4' AS INT) AS DOUBLE) AS `x`) SELECT TRANSFORM(ARRAY(CAST(`x` AS DOUBLE)), v -> CASE WHEN (`v` < CAST('0' AS INT)) THEN CAST(RAISE_ERROR('negative input') AS DOUBLE) ELSE SQRT(CAST(`v` AS DOUBLE)) END) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a last-bit difference in an exponential cannot flip a comparison",
            query: "WITH t AS (SELECT 1 AS x, '2.718281828459045'::DOUBLE AS y) SELECT exp(x) = y AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `x`, CAST('2.718281828459045' AS DOUBLE) AS `y`) SELECT (IF(`x` IS NULL OR (EXP(CAST(`x` AS DOUBLE))) = CASE WHEN CAST(`x` AS DOUBLE) = CAST('1.0' AS DOUBLE) THEN CAST('2.718281828459045' AS DOUBLE) END, EXP(CAST(`x` AS DOUBLE)), RAISE_ERROR('Math result differs from DuckDB')) = `y`) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a small integer sum still needs the wide result type",
            query: "WITH t AS (SELECT 1 AS x UNION ALL SELECT 2 AS x) SELECT sum(x) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `x` UNION ALL SELECT CAST('2' AS INT) AS `x`) SELECT CAST(SUM(`x`) AS DECIMAL(38,0)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "the descending sequence includes an aligned endpoint only for generate_series",
            query: "SELECT * FROM generate_series(5,1,-2)",
            expected_sql: "SELECT * FROM (SELECT 5L + id * (-2L) AS `generate_series` FROM RANGE(3))",
        },
        ConvertTestCase {
            description: "a percentage is applied after sorting and uses floating point division",
            query: "SELECT r FROM range(100) AS s(r) ORDER BY r LIMIT 29 PERCENT",
            expected_sql: "SELECT `r` AS `r` FROM (SELECT 0L + id * (1L) AS `range` FROM RANGE(100)) AS `s`(`r`) QUALIFY ROW_NUMBER() OVER (ORDER BY `r` ASC NULLS LAST) <= FLOOR((29D / 100D) * COUNT(*) OVER ()) ORDER BY `r` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "list_sum accumulates integers in a wider type and returns null for no values",
            query: "SELECT list_sum([1,2]) AS n",
            expected_sql: "SELECT CAST(IF(ARRAY_SIZE(ARRAY_COMPACT(CAST(ARRAY(CAST('1' AS INT), CAST('2' AS INT)) AS ARRAY<INT>))) = 0, NULL, AGGREGATE(ARRAY_COMPACT(CAST(ARRAY(CAST('1' AS INT), CAST('2' AS INT)) AS ARRAY<INT>)), 0L, (a, x) -> a + x)) AS DECIMAL(38,0)) AS `n`",
        },
        ConvertTestCase {
            description: "scientific zero retains its negative sign when printed",
            query: "WITH t AS (SELECT -0e0 AS x) SELECT printf('%.2f',x) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('-0.0' AS DOUBLE) AS `x`) SELECT CONCAT(CASE `x` WHEN CAST('-0.0' AS DOUBLE) THEN '-0.00' ELSE IF(`x` IS NULL, NULL, RAISE_ERROR('Unexpected numeric value')) END) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "printf writes signed integers as text",
            query: "SELECT printf('%s=%d','k',7) AS r",
            expected_sql: "SELECT CONCAT('k', '=', CAST(CAST('7' AS INT) AS STRING)) AS `r`",
        },
        ConvertTestCase {
            description: "the position from posexplode starts at zero",
            query: "SELECT * FROM unnest([7]) WITH ORDINALITY",
            expected_sql: "SELECT * FROM (SELECT col AS `unnest`, pos + 1L AS `ordinality` FROM POSEXPLODE(CAST(ARRAY(CAST('7' AS INT)) AS ARRAY<INT>)))",
        },
        ConvertTestCase {
            description: "ordered list preserves a leading null even after distributed collection",
            query: "WITH t AS (SELECT 1 AS i, NULL::INT AS v UNION ALL SELECT 2 AS i, 7 AS v) SELECT list(v ORDER BY i) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `i`, CAST(NULL AS INT) AS `v` UNION ALL SELECT CAST('2' AS INT) AS `i`, CAST('7' AS INT) AS `v`) SELECT IF(COUNT(*) = 0, NULL, TRANSFORM(ARRAY_SORT(COLLECT_LIST(NAMED_STRUCT('k', `i` IS NULL, 'i', `i`, 'v', `v`))), r -> r.v)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "repeat takes its column name from the value, even for zero rows",
            query: "SELECT * FROM repeat('item', 0)",
            expected_sql: "SELECT * FROM (SELECT 'item' AS `item` FROM RANGE(0))",
        },
        ConvertTestCase {
            description: "repeat_row numbers the output columns, excluding the count",
            query: "SELECT * FROM repeat_row(7, 'a', num_rows := 2)",
            expected_sql: "SELECT * FROM (SELECT CAST('7' AS INT) AS `column0`, 'a' AS `column1` FROM RANGE(2))",
        },
        ConvertTestCase {
            description: "fetch puts the count before the offset",
            query: "WITH t AS (SELECT 1 AS n) SELECT n FROM t ORDER BY n OFFSET 1 ROW FETCH NEXT 3 ROWS ONLY",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `n`) SELECT `n` AS `n` FROM `t` ORDER BY `n` ASC NULLS LAST LIMIT 3 OFFSET 1",
        },
        ConvertTestCase {
            description: "dollar strings keep quotes and hex strings keep zero bytes",
            query: "SELECT $$a'b$$ AS a, X'00ff' AS b",
            expected_sql: "SELECT DECODE(UNHEX('612762'), 'UTF-8') AS `a`, UNHEX('00ff') AS `b`",
        },
        ConvertTestCase {
            description: "case insensitive search and negated LIKE use different wildcards",
            query: "SELECT 'Item' ~* 'i.*m' AS a, 'Item' !~~* '%EM' AS b",
            expected_sql: "SELECT ('Item' RLIKE '(?id)i.*m') AS `a`, (LOWER('Item') NOT LIKE '%em') AS `b`",
        },
        ConvertTestCase {
            description: "a zoned instant needs a local timestamp before extracting its time",
            query: "SELECT now()::TIMESTAMP::TIME = localtime AS r",
            expected_sql: "SELECT (PMOD(UNIX_MICROS(CURRENT_TIMESTAMP()), 86400000000L) = PMOD(UNIX_MICROS(CURRENT_TIMESTAMP()), 86400000000L)) AS `r`",
        },
        ConvertTestCase {
            description: "a zoned time can drop its offset directly in UTC",
            query: "SELECT get_current_time()::TIME = localtime AS r",
            expected_sql: "SELECT (PMOD(UNIX_MICROS(CURRENT_TIMESTAMP()), 86400000000L) = PMOD(UNIX_MICROS(CURRENT_TIMESTAMP()), 86400000000L)) AS `r`",
        },
        ConvertTestCase {
            description: "a column shadows a clock keyword regardless of case",
            query: "WITH t AS (SELECT 3 AS localtime) SELECT LOCALTIME = 4 AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('3' AS INT) AS `localtime`) SELECT (`localtime` = CAST('4' AS INT)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a UTC time comparison retains microseconds",
            query: "SELECT localtime > TIME '12:00:00.000001' AS r",
            expected_sql: "SELECT (PMOD(UNIX_MICROS(CURRENT_TIMESTAMP()), 86400000000L) > 43200000001L) AS `r`",
        },
        ConvertTestCase {
            description: "a false ALL comparison takes precedence over a null input",
            query: "WITH t AS (SELECT 3 AS n UNION ALL SELECT NULL::INT AS n) SELECT n > ALL (SELECT n FROM t) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('3' AS INT) AS `n` UNION ALL SELECT CAST(NULL AS INT) AS `n`) SELECT (`n` > (SELECT MAX(`n`) FROM `t` AS `t`) AND (SELECT IF(COUNT(*) = COUNT(`n`), TRUE, NULL) FROM `t` AS `t`)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "gamma and log gamma disagree at a negative integer pole",
            query: "WITH t AS (SELECT '-3'::DOUBLE AS x) SELECT gamma(x) AS g, lgamma(x) AS l FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('-3' AS DOUBLE) AS `x`) SELECT CASE WHEN CAST(`x` AS DOUBLE) = CAST('-3.0' AS DOUBLE) THEN CAST('NaN' AS DOUBLE) ELSE CAST(NULL AS DOUBLE) END AS `g`, CASE WHEN CAST(`x` AS DOUBLE) = CAST('-3.0' AS DOUBLE) THEN CAST('Infinity' AS DOUBLE) ELSE CAST(NULL AS DOUBLE) END AS `l` FROM `t`",
        },
        ConvertTestCase {
            description: "a single non-null mode survives filtering",
            query: "WITH t AS (SELECT 4 AS a UNION ALL SELECT NULL::INT AS a) SELECT mode(a) AS r FROM t WHERE a IS NOT NULL",
            expected_sql: "WITH `t` AS (SELECT CAST('4' AS INT) AS `a` UNION ALL SELECT CAST(NULL AS INT) AS `a`) SELECT MODE(`a`, TRUE) AS `r` FROM `t` WHERE (`a` IS NOT NULL)",
        },
        ConvertTestCase {
            description: "values in different rows cannot form a regression pair",
            query: "WITH t AS (SELECT 1 AS y, NULL::INT AS x UNION ALL SELECT NULL::INT AS y, 2 AS x) SELECT regr_intercept(y,x) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('1' AS INT) AS `y`, CAST(NULL AS INT) AS `x` UNION ALL SELECT CAST(NULL AS INT) AS `y`, CAST('2' AS INT) AS `x`) SELECT REGR_INTERCEPT(`y`, `x`) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a fixed width includes missing elements and permits a missing list",
            query: "WITH t AS (SELECT [1,NULL] AS a UNION ALL SELECT NULL::INTEGER[] AS a) SELECT CAST(a AS INTEGER[2]) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(ARRAY(CAST('1' AS INT), NULL) AS ARRAY<INT>) AS `a` UNION ALL SELECT CAST(NULL AS ARRAY<INT>) AS `a`) SELECT `a` AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a singleton intersection has only one possible order",
            query: "WITH t AS (SELECT [2,1] AS a, [1,3] AS b) SELECT list_intersect(a,b) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(ARRAY(CAST('2' AS INT), CAST('1' AS INT)) AS ARRAY<INT>) AS `a`, CAST(ARRAY(CAST('1' AS INT), CAST('3' AS INT)) AS ARRAY<INT>) AS `b`) SELECT ARRAY_INTERSECT(ARRAY_COMPACT(`a`), COALESCE(ARRAY_COMPACT(`b`), ARRAY())) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a sorted double set retains the sign of the first zero",
            query: "WITH t AS (SELECT [-0.0::DOUBLE, 0.0::DOUBLE] AS a) SELECT list_sort(list_distinct(a)) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(ARRAY((-CAST(CAST('0.0' AS DECIMAL(2,1)) AS DOUBLE)), CAST(CAST('0.0' AS DECIMAL(2,1)) AS DOUBLE)) AS ARRAY<DOUBLE>) AS `a`) SELECT ARRAY_SORT(AGGREGATE(ARRAY_COMPACT(`a`), CAST(ARRAY() AS ARRAY<DOUBLE>), (seen, v) -> IF(ARRAY_CONTAINS(seen, v), seen, ARRAY_APPEND(seen, v)))) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a missing right list contributes no values to a sorted intersection",
            query: "WITH t AS (SELECT [2] AS a, NULL::INTEGER[] AS b) SELECT list_sort(list_intersect(a, b)) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(ARRAY(CAST('2' AS INT)) AS ARRAY<INT>) AS `a`, CAST(NULL AS ARRAY<INT>) AS `b`) SELECT ARRAY_SORT(ARRAY_INTERSECT(ARRAY_COMPACT(`a`), COALESCE(ARRAY_COMPACT(`b`), ARRAY()))) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "list subscripts include null elements and start at one",
            query: "SELECT generate_subscripts([7, NULL], 1) AS pos",
            expected_sql: "SELECT EXPLODE(TRANSFORM(CAST(ARRAY(CAST('7' AS INT), NULL) AS ARRAY<INT>), (x, i) -> i + 1L)) AS `pos`",
        },
        ConvertTestCase {
            description: "lambda positions start at one and widen integer arithmetic",
            query: "SELECT [v - pos FOR v, pos IN [3, 7]] AS r",
            expected_sql: "SELECT TRANSFORM(CAST(ARRAY(CAST('3' AS INT), CAST('7' AS INT)) AS ARRAY<INT>), (x, i) -> x - (i + 1L)) AS `r`",
        },
        ConvertTestCase {
            description: "the final microsecond remains native time",
            query: "SELECT TIME '23:59:59.999999' AS r",
            expected_sql: "SELECT CAST('23:59:59.999999' AS TIME(6)) AS `r`",
        },
        ConvertTestCase {
            description: "project a typed null clock",
            query: "SELECT NULL::TIME AS r",
            expected_sql: "SELECT CAST(NULL AS TIME(6)) AS `r`",
        },
        ConvertTestCase {
            description: "a binary fraction projects as single precision",
            query: "WITH t AS (SELECT '0.125' AS x) SELECT CAST(x AS REAL) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '0.125' AS `x`) SELECT CAST(`x` AS FLOAT) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "the last single precision width works for both casts",
            query: "WITH t AS (SELECT '1.125' AS x) SELECT CAST(x AS FLOAT(24)) AS a, TRY_CAST(x AS FLOAT(24)) AS b FROM t",
            expected_sql: "WITH `t` AS (SELECT '1.125' AS `x`) SELECT CAST(`x` AS FLOAT) AS `a`, CAST(`x` AS FLOAT) AS `b` FROM `t`",
        },
        ConvertTestCase {
            description: "an impossible calendar day remains null under try cast",
            query: "WITH t AS (SELECT '2024-02-30' AS x) SELECT TRY_CAST(x AS DATE) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '2024-02-30' AS `x`) SELECT TRY_CAST(`x` AS DATE) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "an empty list raises on strict seed access",
            query: "WITH t AS (SELECT []::INTEGER[] AS xs) SELECT list_reduce(xs, lambda a,b: a+b) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(ARRAY() AS ARRAY<INT>) AS `xs`) SELECT AGGREGATE(SLICE(`xs`, 2, ARRAY_SIZE(`xs`)), `xs`[0], (a, b) -> a + b) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a seeded empty fold returns the supplied seed",
            query: "WITH t AS (SELECT []::INTEGER[] AS xs) SELECT list_reduce(xs, lambda a,b: a+b, 42) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(ARRAY() AS ARRAY<INT>) AS `xs`) SELECT AGGREGATE(`xs`, CAST(CAST('42' AS INT) AS INT), (a, b) -> a + b) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "an unseeded fold starts with the first element and consumes only the tail",
            query: "WITH t AS (SELECT NULL::INTEGER[] AS xs) SELECT list_reduce(xs, lambda total, v: total - v) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(NULL AS ARRAY<INT>) AS `xs`) SELECT AGGREGATE(SLICE(`xs`, 2, ARRAY_SIZE(`xs`)), `xs`[0], (a, b) -> a - b) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a null exponent does not shift the following row's reciprocal",
            query: "WITH t AS (SELECT 3 AS x, NULL::INT AS y UNION ALL SELECT 4 AS x, -1 AS y) SELECT x ^ y AS p FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('3' AS INT) AS `x`, CAST(NULL AS INT) AS `y` UNION ALL SELECT CAST('4' AS INT) AS `x`, CAST('-1' AS INT) AS `y`) SELECT CASE WHEN CAST(`x` AS DOUBLE) = CAST('4.0' AS DOUBLE) AND CAST(`y` AS DOUBLE) = CAST('-1.0' AS DOUBLE) THEN CAST('0.25' AS DOUBLE) ELSE CAST(NULL AS DOUBLE) END AS `p` FROM `t`",
        },
        ConvertTestCase {
            description: "a positional read uses the declared field order even on a null record",
            query: "WITH t AS (SELECT CAST(NULL AS STRUCT(z INTEGER, a VARCHAR)) AS s) SELECT struct_extract_at(s, 2) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(NULL AS STRUCT<`z`: INT, `a`: STRING>) AS `s`) SELECT `s`.`a` AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "JSON rows keep duplicate members and distinguish a JSON null from an empty object",
            query: r#"WITH t AS (SELECT '{"k":null,"k":7}'::JSON AS j UNION ALL SELECT '{}'::JSON AS j) SELECT e.key, e.value FROM t, json_each(j) AS e"#,
            expected_sql: r#"WITH `t` AS (SELECT '{"k":null,"k":7}' AS `j` UNION ALL SELECT '{}' AS `j`) SELECT `e`.`key` AS `key`, `e`.`value` AS `value` FROM `t` CROSS JOIN LATERAL INLINE(CASE `j` WHEN '{"k":null,"k":7}' THEN ARRAY(NAMED_STRUCT('key', 'k', 'value', 'null'), NAMED_STRUCT('key', 'k', 'value', '7')) END) AS `e`"#,
        },
        ConvertTestCase {
            description: "a JSON null on the first duplicate key differs from a missing key and SQL null",
            query: r#"WITH t AS (SELECT '{"k":null,"k":7}'::JSON AS j UNION ALL SELECT '{}'::JSON AS j UNION ALL SELECT NULL::JSON AS j) SELECT j -> '$.k' AS r FROM t"#,
            expected_sql: r#"WITH `t` AS (SELECT '{"k":null,"k":7}' AS `j` UNION ALL SELECT '{}' AS `j` UNION ALL SELECT CAST(NULL AS STRING) AS `j`) SELECT CASE `j` WHEN '{"k":null,"k":7}' THEN 'null' WHEN '{}' THEN NULL ELSE CAST(NULL AS STRING) END AS `r` FROM `t`"#,
        },
        ConvertTestCase {
            description: "strip null fields recursively without shifting array elements",
            query: r#"WITH t AS (SELECT '{"k":[null,{"z":null,"a":2}]}'::JSON AS j) SELECT json_strip_nulls(j) AS r FROM t"#,
            expected_sql: r#"WITH `t` AS (SELECT '{"k":[null,{"z":null,"a":2}]}' AS `j`) SELECT CASE `j` WHEN '{"k":[null,{"z":null,"a":2}]}' THEN '{"k":[null,{"a":2}]}' ELSE CAST(NULL AS STRING) END AS `r` FROM `t`"#,
        },
        ConvertTestCase {
            description: "strict JSON lookup requires a matching entry for the requested key",
            query: r#"WITH t AS (SELECT '{}'::JSON AS x) SELECT from_json_strict(x, '{"a":"INTEGER"}') AS r FROM t"#,
            expected_sql: "WITH `t` AS (SELECT '{}' AS `x`) SELECT CASE `x` WHEN NULL THEN NULL WHEN '{}' THEN NAMED_STRUCT('a', CAST(ELEMENT_AT(FILTER(MAP_ENTRIES(FROM_JSON(`x`, 'MAP<STRING,STRING>')), e -> e.key = 'a'), 1).value AS INT)) ELSE CAST(NULL AS STRUCT<`a`: INT>) END AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a nonfinite JSON number has double type even beside a quoted NaN",
            query: r#"WITH t AS (SELECT '{"a":NaN,"b":"NaN"}'::JSON AS j) SELECT json_type(j,'$.a') AS r FROM t"#,
            expected_sql: r#"WITH `t` AS (SELECT '{"a":0.0,"b":"NaN"}' AS `j`) SELECT CASE `j` WHEN '{"a":0.0,"b":"NaN"}' THEN 'DOUBLE' ELSE CAST(NULL AS STRING) END AS `r` FROM `t`"#,
        },
        ConvertTestCase {
            description: "empty text must fail JSON parsing instead of returning null",
            query: "WITH t AS (SELECT '' AS j) SELECT json(j) AS r FROM t",
            expected_sql: r#"WITH `t` AS (SELECT '' AS `j`) SELECT CASE `j` WHEN '' THEN FROM_JSON(CONCAT('{"v":', `j`, '}'), 'v STRING', MAP('mode', 'FAILFAST')).v ELSE CAST(NULL AS STRING) END AS `r` FROM `t`"#,
        },
        ConvertTestCase {
            description: "overflow does not make leading zeros or an empty fraction valid JSON",
            query: "WITH t AS (SELECT '01e999' AS j UNION ALL SELECT '[00.1e999]' AS j UNION ALL SELECT '1.e999' AS j UNION ALL SELECT '-1.0e+999' AS j) SELECT json_valid(j) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '01e999' AS `j` UNION ALL SELECT '[00.1e999]' AS `j` UNION ALL SELECT '1.e999' AS `j` UNION ALL SELECT '-1.0e+999' AS `j`) SELECT CASE `j` WHEN '01e999' THEN false WHEN '[00.1e999]' THEN false WHEN '1.e999' THEN false WHEN '-1.0e+999' THEN true ELSE CAST(NULL AS BOOLEAN) END AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "deep merge ignores a JSON null patch but propagates SQL null",
            query: r#"WITH t AS (SELECT '{"v":2}'::JSON AS j, 'null'::JSON AS p) SELECT json_deep_merge(j, p) AS r FROM t"#,
            expected_sql: r#"WITH `t` AS (SELECT '{"v":2}' AS `j`, 'null' AS `p`) SELECT CASE `p` WHEN 'null' THEN CASE `j` WHEN '{"v":2}' THEN '{"v":2}' ELSE 'null' END ELSE CAST(NULL AS STRING) END AS `r` FROM `t`"#,
        },
        ConvertTestCase {
            description: "an explicit signed length cast checks overflow after computing the unsigned value",
            query: "WITH t AS (SELECT '[1,2]'::JSON AS j) SELECT json_array_length(j)::BIGINT AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '[1,2]' AS `j`) SELECT CAST(CASE `j` WHEN '[1,2]' THEN 2 ELSE CAST(NULL AS DECIMAL(20,0)) END AS BIGINT) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a negative JSON exponent can round to a decimal under TRY_CAST",
            query: r#"WITH t AS (SELECT '{"a":1.005e-7}'::JSON AS x) SELECT TRY_CAST(x ->> '$.a' AS DECIMAL(30,9)) AS r FROM t"#,
            expected_sql: r#"WITH `t` AS (SELECT '{"a":1.005e-7}' AS `x`) SELECT TRY_CAST(CASE `x` WHEN '{"a":1.005e-7}' THEN '1.005e-7' ELSE CAST(NULL AS STRING) END AS DECIMAL(30,9)) AS `r` FROM `t`"#,
        },
        ConvertTestCase {
            description: "a shifted bucket floors a negative instant to the previous boundary",
            query: "WITH t AS (SELECT '1969-12-31 23:59:59.5'::TIMESTAMP AS x) SELECT time_bucket(INTERVAL 15 MINUTE,x,INTERVAL 5 MINUTE) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(TIMESTAMP_MICROS(-500000) AS TIMESTAMP_NTZ) AS `x`) SELECT CAST(TIMESTAMP_MICROS(UNIX_MICROS(CAST(`x` AS TIMESTAMP)) - PMOD(UNIX_MICROS(CAST(`x` AS TIMESTAMP)) - 300000000L, 900000000L)) AS TIMESTAMP_NTZ) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "an instant becomes a local wall clock without a zone",
            query: "WITH t AS (SELECT '1970-01-01 00:00:00+00'::TIMESTAMPTZ AS x) SELECT x AT TIME ZONE 'Asia/Kolkata' AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT TIMESTAMP_MICROS(0) AS `x`) SELECT CAST(FROM_UTC_TIMESTAMP(`x`, 'Asia/Kolkata') AS TIMESTAMP_NTZ) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "an empty zone name reaches the target's time zone validator",
            query: "WITH t AS (SELECT '' AS z, '1970-01-01 00:00:00+00'::TIMESTAMPTZ AS x) SELECT timezone(z,x) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '' AS `z`, TIMESTAMP_MICROS(0) AS `x`) SELECT CAST(FROM_UTC_TIMESTAMP(`x`, CASE `z` WHEN '' THEN '' END) AS TIMESTAMP_NTZ) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "the offset is subtracted before the timestamp reaches the epoch",
            query: "SELECT strptime('1970-01-01 00:00:00+0130', '%Y-%m-%d %H:%M:%S%z') AS r",
            expected_sql: "SELECT TIMESTAMP_MICROS(-5400000000) AS `r`",
        },
        ConvertTestCase {
            description: "strict date parsing requires a first successful format",
            query: "SELECT strptime('', ['%d/%m/%Y','%Y-%m-%d']) AS r",
            expected_sql: "SELECT CAST(ELEMENT_AT(ARRAY_COMPACT(ARRAY(TRY_TO_TIMESTAMP('', 'dd/MM/yyyy'), TRY_TO_TIMESTAMP('', 'yyyy-MM-dd'))), 1) AS TIMESTAMP_NTZ) AS `r`",
        },
        ConvertTestCase {
            description: "invalid calendar days yield a typed null in try_strptime",
            query: "SELECT try_strptime('1900-02-29', '%Y-%m-%d') AS r",
            expected_sql: "SELECT CAST(NULL AS TIMESTAMP_NTZ) AS `r`",
        },
        ConvertTestCase {
            description: "named captures retain source order",
            query: "SELECT regexp_extract('ab', '(a)(b)', ['z','a']) AS r",
            expected_sql: "SELECT IF('ab' IS NULL, NULL, NAMED_STRUCT('z', REGEXP_EXTRACT('ab', '(a)(b)', 1), 'a', REGEXP_EXTRACT('ab', '(a)(b)', 2))) AS `r`",
        },
        ConvertTestCase {
            description: "a literal dot is not a wildcard in string_split",
            query: "SELECT string_split('x.y.', '.') AS r",
            expected_sql: "SELECT SPLIT('x.y.', DECODE(UNHEX('5C512E5C45'), 'UTF-8'), -1) AS `r`",
        },
        ConvertTestCase {
            description: "calendar fields include Gregorian leap days",
            query: "WITH t AS (SELECT 2000 AS y, 2 AS m, 29 AS d) SELECT make_date(y,m,d) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST('2000' AS INT) AS `y`, CAST('2' AS INT) AS `m`, CAST('29' AS INT) AS `d`) SELECT MAKE_DATE(CAST(`y` AS INT), CAST(`m` AS INT), CAST(`d` AS INT)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a boolean disjunction starts from false",
            query: "SELECT list_reduce([true,false],lambda a,b:a OR b) AS r",
            expected_sql: "SELECT AGGREGATE(CAST(ARRAY(true, false) AS ARRAY<BOOLEAN>), false, (a, b) -> a OR b) AS `r`",
        },
        ConvertTestCase {
            description: "a whole word sequence may match the empty string",
            query: "SELECT regexp_full_match('', '([a-z]+( [a-z]+)*)?') AS r",
            expected_sql: "SELECT ('' RLIKE DECODE(UNHEX('5C41283F3A285B612D7A5D2B28205B612D7A5D2B292A293F295C7A'), 'UTF-8')) AS `r`",
        },
        ConvertTestCase {
            description: "trimming ASCII text preserves the case mapping domain",
            query: "WITH t AS (SELECT ' ABC' AS x) SELECT lower(trim(x, ' ')) AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT ' ABC' AS `x`) SELECT LOWER(TRIM(BOTH ' ' FROM `x`)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "an escaped underscore stays literal in every known pattern",
            query: r#"WITH t AS (SELECT 'a_' AS x, 'a!_' AS p UNION ALL SELECT 'b','b') SELECT x LIKE list_transform([p], lambda v: CASE WHEN v IS NULL OR regexp_full_match(v,'([^\x21]|\x21[\x21%_])*') THEN v ELSE CAST(CAST(CAST('invalid escape' AS INTEGER) AS "NULL") AS VARCHAR) END)[1] ESCAPE '!' AS r FROM t"#,
            expected_sql: "WITH `t` AS (SELECT 'a_' AS `x`, 'a!_' AS `p` UNION ALL SELECT 'b' AS `x`, 'b' AS `p`) SELECT (`x` LIKE CASE `p` WHEN 'a!_' THEN DECODE(UNHEX('615C5F'), 'UTF-8') WHEN 'b' THEN 'b' END) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "default extraction returns the entire match even with captures",
            query: "SELECT regexp_extract('x12', 'x([0-9]+)') AS r",
            expected_sql: "SELECT REGEXP_EXTRACT('x12', 'x([0-9]+)', 0) AS `r`",
        },
        ConvertTestCase {
            description: "a split preserves the trailing empty element",
            query: "SELECT regexp_split_to_array(',a,', ',') AS r",
            expected_sql: "SELECT SPLIT(',a,', ',', -1) AS `r`",
        },
        ConvertTestCase {
            description: "a validated integer list can use the target array decoder",
            query: "WITH t AS (SELECT '[-3, 0, 7]' AS x) SELECT x::INTEGER[] AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '[-3, 0, 7]' AS `x`) SELECT FROM_JSON(`x`, 'ARRAY<INT>') AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "an offset in an inline string denotes an instant, not a wall clock",
            query: "WITH t AS (SELECT '1970-01-01 00:00:00+02' AS x UNION ALL SELECT NULL::VARCHAR AS x) SELECT x::TIMESTAMPTZ AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '1970-01-01 00:00:00+02' AS `x` UNION ALL SELECT CAST(NULL AS STRING) AS `x`) SELECT CASE `x` WHEN '1970-01-01 00:00:00+02' THEN TIMESTAMP_MICROS(-7200000000) END AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a narrow integer keeps its overflow boundary",
            query: "WITH t AS (SELECT '128' AS x) SELECT x::TINYINT AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT '128' AS `x`) SELECT CAST(`x` AS TINYINT) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "a missing list contributes no elements but an appended null keeps its position",
            query: "SELECT list_append(NULL::INTEGER[], NULL::INTEGER) AS a",
            expected_sql: "SELECT CONCAT(COALESCE(CAST(NULL AS ARRAY<INT>), ARRAY()), ARRAY(CAST(NULL AS INT))) AS `a`",
        },
        ConvertTestCase {
            description: "descending order places missing elements last",
            query: "SELECT list_sort([1,NULL,2], 'DESC') AS a",
            expected_sql: "SELECT SORT_ARRAY(CAST(ARRAY(CAST('1' AS INT), NULL, CAST('2' AS INT)) AS ARRAY<INT>), FALSE) AS `a`",
        },
        ConvertTestCase {
            description: "integer division truncates toward zero and retains the dividend width",
            query: "SELECT -7 // 3 AS n",
            expected_sql: "SELECT CAST((CAST('-7' AS INT) DIV CAST('3' AS INT)) AS INT) AS `n`",
        },
        ConvertTestCase {
            description: "round decimal ties to even without changing precision",
            query: "SELECT round_even(1.25, 1) AS n",
            expected_sql: "SELECT CAST(BROUND(CAST('1.25' AS DECIMAL(3,2)), 1) AS DECIMAL(3,1)) AS `n`",
        },
        ConvertTestCase {
            description: "TRY keeps integer division and handles the overflowing quotient without a double conversion",
            query: "SELECT TRY(1 // 0) AS n, to_json(CAST('-0.0' AS DOUBLE)) AS j",
            expected_sql: "SELECT IF(CAST('0' AS INT) = 0 OR (CAST('1' AS INT) = -2147483648 AND CAST('0' AS INT) = -1), NULL, CAST(CAST('1' AS INT) DIV CAST('0' AS INT) AS INT)) AS `n`, CAST(CAST('-0.0' AS DOUBLE) AS STRING) AS `j`",
        },
        ConvertTestCase {
            description: "date subtraction counts signed days and chr preserves a zero byte",
            query: "SELECT DATE '2024-02-28' - DATE '2024-03-01' AS d, chr(0) AS z",
            expected_sql: "SELECT (CAST(UNIX_DATE(DATE '2024-02-28') AS BIGINT) - UNIX_DATE(DATE '2024-03-01')) AS `d`, DECODE(UNHEX('00'), 'UTF-8') AS `z`",
        },
        ConvertTestCase {
            description: "a vector pair must supply both coordinates and keep double precision",
            query: "SELECT list_distance([1]::DOUBLE[], [2]::DOUBLE[]) AS d",
            expected_sql: "SELECT SQRT(AGGREGATE(ZIP_WITH(CAST(ARRAY(CAST(CAST('1' AS INT) AS DOUBLE)) AS ARRAY<DOUBLE>), CAST(ARRAY(CAST(CAST('2' AS INT) AS DOUBLE)) AS ARRAY<DOUBLE>), (x, y) -> ARRAY_COMPACT(ARRAY(x, y))), 0D, (s, p) -> s + (p[0] - p[1]) * (p[0] - p[1]))) AS `d`",
        },
        ConvertTestCase {
            description: "the average counts only non-null elements and accumulates integers as BIGINT",
            query: "SELECT list_avg([1,NULL,3]) AS a",
            expected_sql: "SELECT TRY_DIVIDE(AGGREGATE(ARRAY_COMPACT(CAST(ARRAY(CAST('1' AS INT), NULL, CAST('3' AS INT)) AS ARRAY<INT>)), 0L, (a, x) -> a + x), ARRAY_SIZE(ARRAY_COMPACT(CAST(ARRAY(CAST('1' AS INT), NULL, CAST('3' AS INT)) AS ARRAY<INT>)))) AS `a`",
        },
        ConvertTestCase {
            description: "a hex alias uses the strict decoder rather than returning NULL on bad digits",
            query: "SELECT from_hex('é') AS b",
            expected_sql: "SELECT TO_BINARY(IF('é' RLIKE '[^0-9a-fA-F]', '??', CONCAT(REPEAT('0', LENGTH('é') % 2), 'é')), 'HEX') AS `b`",
        },
        ConvertTestCase {
            description: "DuckDB stops at padding in the third position of the final quartet",
            query: "SELECT from_base64('ab=c') AS b",
            expected_sql: "SELECT TO_BINARY(IF(LENGTH('ab=c') % 4 <> 0 OR 'ab=c' RLIKE '[^A-Za-z0-9+/=]', '????', REGEXP_REPLACE('ab=c', r'=[A-Za-z0-9+/]\\z', '==')), 'BASE64') AS `b`",
        },
        ConvertTestCase {
            description: "invalid UTF-8 must not turn into a replacement character",
            query: "SELECT decode(unhex('FF')) AS s",
            expected_sql: "SELECT VALIDATE_UTF8(CAST(TO_BINARY(IF('FF' RLIKE '[^0-9a-fA-F]', '??', CONCAT(REPEAT('0', LENGTH('FF') % 2), 'FF')), 'HEX') AS STRING)) AS `s`",
        },
        ConvertTestCase {
            description: "a null predicate falls through to the next branch",
            query: "SELECT CASE WHEN NULL::BOOLEAN THEN 1 ELSE 2 END AS n",
            expected_sql: "SELECT CASE WHEN CAST(NULL AS BOOLEAN) THEN CAST('1' AS INT) ELSE CAST('2' AS INT) END AS `n`",
        },
        ConvertTestCase {
            description: "a glob question mark consumes one byte rather than a Unicode character",
            query: "SELECT 'é' GLOB '??' AS m",
            expected_sql: "SELECT (HEX('é') RLIKE '^....$') AS `m`",
        },
        ConvertTestCase {
            description: "an escaped comma is literal even though the target rejects that escape",
            query: "SELECT 'a,b' LIKE 'a$,%' ESCAPE '$' AS m",
            expected_sql: "SELECT ('a,b' LIKE DECODE(UNHEX('612C25'), 'UTF-8')) AS `m`",
        },
        ConvertTestCase {
            description: "ignore null elements and fold the first value into XOR only once",
            query: "SELECT list_bit_xor([5, NULL, 3]) AS n",
            expected_sql: "SELECT AGGREGATE(ARRAY_COMPACT(CAST(ARRAY(CAST('5' AS INT), NULL, CAST('3' AS INT)) AS ARRAY<INT>)), CAST(NULL AS INT), (a, b) -> IF(a IS NULL, b, a ^ b)) AS `n`",
        },
        ConvertTestCase {
            description: "return null for zero or out-of-range positions instead of raising",
            query: "SELECT [1, 2][0] AS n",
            expected_sql: "SELECT TRY_ELEMENT_AT(CAST(ARRAY(CAST('1' AS INT), CAST('2' AS INT)) AS ARRAY<INT>), CASE WHEN CAST('0' AS INT) BETWEEN -2147483647 AND 2147483647 THEN NULLIF(CAST(CAST('0' AS INT) AS INT), 0) END) AS `n`",
        },
        ConvertTestCase {
            description: "count rows separately from non-null values within a group",
            query: "SELECT g, count(*) AS n, count(x) AS m FROM (VALUES (1, 2), (1, NULL::INT)) t(g,x) GROUP BY g",
            expected_sql: "SELECT `g` AS `g`, COUNT(*) AS `n`, COUNT(`x`) AS `m` FROM VALUES (CAST('1' AS INT), CAST('2' AS INT)), (CAST('1' AS INT), CAST(NULL AS INT)) AS `v` (`g`, `x`) GROUP BY `g`",
        },
        ConvertTestCase {
            description: "tied values share a rank with DuckDB's null placement and integer width",
            query: "SELECT rank() OVER (ORDER BY x) AS r FROM (VALUES (1), (1)) t(x)",
            expected_sql: "SELECT CAST(RANK() OVER (ORDER BY `x` ASC NULLS LAST) AS BIGINT) AS `r` FROM VALUES (CAST('1' AS INT)), (CAST('1' AS INT)) AS `v` (`x`)",
        },
        ConvertTestCase {
            description: "a date computed in a CTE can cross into the first century BCE",
            query: "WITH t AS (SELECT date_add(DATE '0001-01-01', INTERVAL '-1 day') AS d) SELECT era(d) AS e, century(d) AS c, millennium(d) AS m, yearweek(d) AS w FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(TIMESTAMPADD(MICROSECOND, ARRAY(0L, -1L, 0L)[2], TIMESTAMPADD(DAY, ARRAY(0L, -1L, 0L)[1], TIMESTAMPADD(MONTH, ARRAY(0L, -1L, 0L)[0], DATE '0001-01-01'))) AS TIMESTAMP_NTZ) AS `d`) SELECT CAST(YEAR(`d`) > 0 AS BIGINT) AS `e`, CAST(IF(YEAR(`d`) > 0, ((YEAR(`d`) - 1) DIV 100) + 1, (YEAR(`d`) DIV 100) - 1) AS BIGINT) AS `c`, CAST(IF(YEAR(`d`) > 0, ((YEAR(`d`) - 1) DIV 1000) + 1, (YEAR(`d`) DIV 1000) - 1) AS BIGINT) AS `m`, CAST(EXTRACT(YEAROFWEEK FROM `d`) * 100 + IF(EXTRACT(YEAROFWEEK FROM `d`) > 0, 1, -1) * WEEKOFYEAR(`d`) AS BIGINT) AS `w` FROM `t`",
        },
        ConvertTestCase {
            description: "an interval wraps the end of day before projecting a native clock",
            query: "WITH t AS (SELECT '24:00:00'::TIME AS x, INTERVAL '1 second' AS i) SELECT x - i AS r FROM t",
            expected_sql: "WITH `t` AS (SELECT 86400000000L AS `x`, ARRAY(0L, 0L, 1000000L) AS `i`) SELECT CAST(TIMESTAMP_MICROS(PMOD(`x` - (`i`[2] % 86400000000L), 86400000000L)) AS TIME(6)) AS `r` FROM `t`",
        },
        ConvertTestCase {
            description: "the end of the day is distinct from midnight",
            query: "SELECT hour(TIME '24:00:00') AS n",
            expected_sql: "SELECT CAST(86400000000L DIV 3600000000L AS BIGINT) AS `n`",
        },
        ConvertTestCase {
            description: "negative instants use a nonnegative offset within the minute",
            query: "SELECT microsecond(TIMESTAMP '1969-12-31 23:59:59.999999') AS n",
            expected_sql: "SELECT CAST(PMOD(UNIX_MICROS(CAST(CAST(TIMESTAMP_MICROS(-1) AS TIMESTAMP_NTZ) AS TIMESTAMP)), 60000000L) AS BIGINT) AS `n`",
        },
        ConvertTestCase {
            description: "round timestamp milliseconds away from zero but truncate clock milliseconds",
            query: "SELECT epoch_ms(TIMESTAMP '1969-12-31 23:59:59.999500') AS t, epoch_ms(TIME '00:00:00.000500') AS c",
            expected_sql: "SELECT CAST(ROUND(CAST(UNIX_MICROS(CAST(CAST(TIMESTAMP_MICROS(-500) AS TIMESTAMP_NTZ) AS TIMESTAMP)) AS DECIMAL(20,0)) / 1000, 0) AS BIGINT) AS `t`, CAST(500L DIV 1000L AS BIGINT) AS `c`",
        },
        ConvertTestCase {
            description: "infinite dates are not NULL even though their year is NULL",
            query: "SELECT isinf(DATE '-infinity') AS i, year(DATE 'infinity') AS n",
            expected_sql: "SELECT true AS `i`, CAST(YEAR(CAST(NULL AS DATE)) AS BIGINT) AS `n`",
        },
        ConvertTestCase {
            description: "DuckDB checks the product at 18 digits even when the target allows more",
            query: "SELECT CAST(1 AS DECIMAL(18,3)) * CAST(2 AS DECIMAL(18,3)) AS n",
            expected_sql: "SELECT CAST((CAST(CAST('1' AS INT) AS DECIMAL(18,3)) * CAST(CAST('2' AS INT) AS DECIMAL(18,3))) AS DECIMAL(18,6)) AS `n`",
        },
        ConvertTestCase {
            description: "type names use the source column even when its only value is null",
            query: "WITH t AS (SELECT NULL::INTEGER AS x) SELECT get_type(x)::VARCHAR AS a, make_type('DECIMAL', 12, 4)::VARCHAR AS b FROM t",
            expected_sql: "WITH `t` AS (SELECT CAST(NULL AS INT) AS `x`) SELECT 'INTEGER' AS `a`, 'DECIMAL(12,4)' AS `b` FROM `t`",
        },
        ConvertTestCase {
            description: "a named subtraction keeps operand order",
            query: "SELECT subtract(5, 2) AS n",
            expected_sql: "SELECT (CAST('5' AS INT) - CAST('2' AS INT)) AS `n`",
        },
        ConvertTestCase {
            description: "the concatenation operator propagates NULL, unlike concat",
            query: "SELECT CAST(NULL AS VARCHAR) || 'abc' AS n",
            expected_sql: "SELECT (CAST(NULL AS STRING) || 'abc') AS `n`",
        },
        ConvertTestCase {
            description: "preserve UTF-8 and an apostrophe without target string escapes",
            query: "SELECT 'é''s' AS n",
            expected_sql: "SELECT DECODE(UNHEX('C3A92773'), 'UTF-8') AS `n`",
        },
        ConvertTestCase {
            description: "bit_count counts the source width even after sign extension",
            query: "SELECT bit_count(-1) AS n",
            expected_sql: "SELECT CAST(BIT_COUNT((CAST(CAST('-1' AS INT) AS BIGINT) & 4294967295L)) AS TINYINT) AS `n`",
        },
        ConvertTestCase {
            description: "blob escapes name bytes, not characters",
            query: r"SELECT hex('\x01A'::BLOB) AS n",
            expected_sql: "SELECT HEX(UNHEX('0141')) AS `n`",
        },
        ConvertTestCase {
            description: "apply the explicit zone offset without losing the last microsecond",
            query: "SELECT epoch_us(TIMESTAMPTZ '1970-01-01 02:00:00.000001+02:00') AS n",
            expected_sql: "SELECT UNIX_MICROS(CAST(TIMESTAMP_MICROS(1) AS TIMESTAMP)) AS `n`",
        },
        ConvertTestCase {
            description: "negate null-safe equality for IS DISTINCT FROM",
            query: "SELECT 1 IS DISTINCT FROM CAST(NULL AS INT) AS different",
            expected_sql: "SELECT (NOT (CAST('1' AS INT) <=> CAST(NULL AS INT))) AS `different`",
        },
        ConvertTestCase {
            description: "filter an inline table and make DuckDB's null order explicit",
            query: "SELECT x FROM (VALUES (1), (2)) t(x) WHERE x >= 2 ORDER BY x DESC",
            expected_sql: "SELECT `x` AS `x` FROM VALUES (CAST('1' AS INT)), (CAST('2' AS INT)) AS `v` (`x`) WHERE (`x` >= CAST('2' AS INT)) ORDER BY `x` DESC NULLS LAST",
        },
        ConvertTestCase {
            description: "promote the exact integer operand before adding a double",
            query: "SELECT 1 + CAST(1 AS DOUBLE) AS n",
            expected_sql: "SELECT (CAST(CAST('1' AS INT) AS DOUBLE) + CAST(CAST(CAST('1' AS INT) AS DOUBLE) AS DOUBLE)) AS `n`",
        },
        ConvertTestCase {
            description: "the negative endpoint must not pass through a positive signed integer",
            query: "SELECT -9223372036854775808 AS n",
            expected_sql: "SELECT CAST('-9223372036854775808' AS BIGINT) AS `n`",
        },
    ];
    for test_case in test_cases {
        let converted = analyze_databricks(test_case.query).expect("query converts");
        assert_eq!(
            converted.sql, test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_unproven_query_when_converting_then_databricks_refuses_it_whole() {
    let test_cases = [
        RefuseTestCase {
            description: "the engines advance differently after an empty match",
            query: "SELECT regexp_extract_all('ab', 'x*') AS r",
            expected_reason: "shared nonempty literal pattern",
        },
        RefuseTestCase {
            description: "Java word boundaries also see non-ASCII letters",
            query: r"SELECT regexp_matches('a', '\bx') AS r",
            expected_reason: "shared nonempty literal pattern",
        },
        RefuseTestCase {
            description: "the second haystack can produce a two-digit position",
            query: "WITH t AS (SELECT 'x' AS s UNION ALL SELECT '123456789x') SELECT CAST(strpos(s, 'x') AS DECIMAL(1,0)) AS r FROM t",
            expected_reason: "no Databricks cast",
        },
        RefuseTestCase {
            description: "decimal membership cannot reduce scale to fit a wide integer",
            query: "SELECT 5::DECIMAL(38,0) IN (5.1::DECIMAL(2,1), NULL) AS r",
            expected_reason: "no shared comparison type",
        },
        RefuseTestCase {
            description: "a global change is not session local",
            query: "SET GLOBAL timezone='UTC'",
            expected_reason: "changes the source session",
        },
        RefuseTestCase {
            description: "a database name can also name a schema",
            query: "USE inventory",
            expected_reason: "changes the source session",
        },
        RefuseTestCase {
            description: "an alias can differ historically",
            query: "SET timezone='EST5EDT'",
            expected_reason: "canonical time zone",
        },
        RefuseTestCase {
            description: "quoted queries must not silently drop a second statement",
            query: "SELECT x FROM query('SELECT 1 AS x; SELECT 2 AS x')",
            expected_reason: "expected an inline table name or a single literal SELECT",
        },
        RefuseTestCase {
            description: "a sample cannot discard one of two candidate rows deterministically",
            query: "WITH t AS (SELECT 1 AS x UNION ALL SELECT 2 AS x) SELECT x FROM t USING SAMPLE (1 ROWS)",
            expected_reason: "the sample must include the entire single-row input",
        },
        RefuseTestCase {
            description: "one wide unscaled numerator prevents a decimal division proof",
            query: "WITH t AS (SELECT 1::DECIMAL(18,3) AS x UNION ALL SELECT 9007199254740.993::DECIMAL(18,3) AS x) SELECT x / 2 AS r FROM t",
            expected_reason: "no Databricks cast from Decimal",
        },
        RefuseTestCase {
            description: "a projected interval array cannot determine the ordering",
            query: "WITH t AS (SELECT '22 hours'::INTERVAL AS a, '-2 hours'::INTERVAL AS b) SELECT a - b AS r FROM t ORDER BY r",
            expected_reason: "order by input columns",
        },
        RefuseTestCase {
            description: "subtracting a day from year one loses the era in the result transport",
            query: "WITH t AS (SELECT DATE '0001-01-01' AS d, '1 day'::INTERVAL AS i) SELECT d - i AS r FROM t",
            expected_reason: "no exact Databricks arithmetic",
        },
        RefuseTestCase {
            description: "a physical window needs a unique ordering key",
            query: "WITH t AS (SELECT 1 AS n, 7 AS v UNION ALL SELECT 1 AS n, 9 AS v) SELECT sum(v) OVER (ORDER BY n ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS r FROM t",
            expected_reason: "unsupported aggregate window or frame",
        },
        RefuseTestCase {
            description: "strict JSON conversion cannot choose between duplicate keys",
            query: r#"WITH t AS (SELECT '{"a":1,"a":2}'::JSON AS x) SELECT from_json_strict(x, '{"a":"INTEGER"}') AS r FROM t"#,
            expected_reason: "expected a flat record",
        },
        RefuseTestCase {
            description: "a local file is not visible to the remote warehouse",
            query: "SELECT CAST(id AS BIGINT) AS r FROM read_csv('items.csv', header = true)",
            expected_reason: "Databricks cannot read local files",
        },
        RefuseTestCase {
            description: "a second metadata record is not the row count of the input file",
            query: "SELECT parquet_file_metadata[2].num_rows AS n FROM parquet_full_metadata('/Volumes/sample/public/items/data.parquet')",
            expected_reason: "one volume file",
        },
        RefuseTestCase {
            description: "an additional predicate cannot be dropped when reading a file",
            query: "SELECT content AS r FROM read_blob('/Volumes/sample/public/items/b.bin') WHERE false",
            expected_reason: "where",
        },
        RefuseTestCase {
            description: "a signed count requires a sole projection",
            query: "WITH t AS (SELECT 3 AS n) SELECT cardinality(MAP {'a': n}) AS r, n AS k FROM t",
            expected_reason: "Databricks has no UBIGINT",
        },
        RefuseTestCase {
            description: "a signed enum code requires a sole projection",
            query: "SELECT enum_code(CAST('a' AS ENUM('a', 'b'))) AS r, 2 AS n",
            expected_reason: "Databricks has no UTINYINT",
        },
        RefuseTestCase {
            description: "a missing neighbour would change the extrapolation slope",
            query: "WITH t AS (SELECT 1 AS i, 2::BIGINT AS v UNION ALL SELECT 3 AS i, 7::BIGINT AS v UNION ALL SELECT 4 AS i, NULL::BIGINT AS v) SELECT fill(v) OVER (ORDER BY i) AS r FROM t",
            expected_reason: "evenly spaced integer keys",
        },
        RefuseTestCase {
            description: "point equality cannot compare alternate spellings as text",
            query: "SELECT st_intersects_extent('POINT (01 2)'::GEOMETRY, 'POINT (1 2)'::GEOMETRY) AS r",
            expected_reason: "canonical two-dimensional integer points",
        },
        RefuseTestCase {
            description: "the integer variant tag cannot stand in for a string",
            query: "SELECT variant_typeof(CAST('a' AS VARIANT)) AS r",
            expected_reason: "VARIANT projection needs",
        },
        RefuseTestCase {
            description: "bitwise operations cannot silently pad unequal widths",
            query: "WITH t AS (SELECT '101' AS x) SELECT CAST((CAST(x AS BIT) & CAST('10' AS BIT)) AS VARCHAR) AS r FROM t",
            expected_reason: "equal, proven widths",
        },
        RefuseTestCase {
            description: "a dictionary cannot silently absorb an unknown enum label",
            query: "WITH t AS (SELECT 'other' AS x) SELECT enum_code(CAST(x AS ENUM('first', 'last'))) AS r FROM t",
            expected_reason: "known input labels",
        },
        RefuseTestCase {
            description: "duplicate map keys fail before looking up a key",
            query: "WITH t AS (SELECT 7 AS x) SELECT map_extract_value(MAP {'b': 1, 'b': x}, 'b') AS r FROM t",
            expected_reason: "unique literal text keys",
        },
        RefuseTestCase {
            description: "the local column catalog belongs to the source engine",
            query: "SELECT count(*) AS r FROM duckdb_columns()",
            expected_reason: "duckdb_columns: Databricks cannot inspect DuckDB's local catalog",
        },
        RefuseTestCase {
            description: "a nearest join cannot choose between equally distant rows",
            query: "WITH t AS (SELECT 1 AS i, 3::BIGINT AS x, 2::BIGINT AS y UNION ALL SELECT 2 AS i, 5::BIGINT AS x, 4::BIGINT AS y) SELECT a.i AS l, b.i AS r FROM t a JOIN t b NEAREST 1 BY DISTANCE abs(a.x - b.y)",
            expected_reason: "unique nearest row",
        },
        RefuseTestCase {
            description: "distinct on refuses tied ordering keys",
            query: "WITH t AS (SELECT 1 AS k, 2 AS i UNION ALL SELECT 1 AS k, 3 AS i) SELECT DISTINCT ON (k) k, i FROM t ORDER BY k",
            expected_reason: "unique input key",
        },
        RefuseTestCase {
            description: "a byte count beyond exact DOUBLE integers needs a separate rounding proof",
            query: "WITH t AS (SELECT '9007199254740993 bytes' AS s) SELECT parse_formatted_bytes(s) AS r FROM t",
            expected_reason: "no Databricks rule for these arguments",
        },
        RefuseTestCase {
            description: "capture fields must remain distinct under case folding",
            query: "SELECT regexp_extract_all('ab', '(a)(b)', ['a','A']) AS r",
            expected_reason: "shared nonempty literal pattern",
        },
        RefuseTestCase {
            description: "ordering by the zipped output would compare nested NULLs",
            query: "SELECT list_zip([1],[2]) AS r ORDER BY r",
            expected_reason: "cannot order intervals or infinite temporal values or collections",
        },
        RefuseTestCase {
            description: "a quoted prefix followed by regex syntax is not literal equality",
            query: "WITH t AS (SELECT 'a' AS x, '\\Qa\\E.*' AS p) SELECT regexp_full_match(x, p) AS r FROM t",
            expected_reason: "shared nonempty literal pattern",
        },
        RefuseTestCase {
            description: "a qualified star cannot read a hidden relation",
            query: "WITH t AS (SELECT 1 AS x, 2 AS y) SELECT t.* EXCLUDE (x) FROM t AS u",
            expected_reason: "visible input columns",
        },
        RefuseTestCase {
            description: "DuckDB can reorder equal values in a long grade",
            query: "SELECT list_grade_up([0,1,2,0,1,2,0,1,2,0,1,2,0,1,2,0,1,2,0,1,2,0,1,2,0,1,2,0,1,2,0,1]) AS r",
            expected_reason: "cannot prove stable list tie order",
        },
        RefuseTestCase {
            description: "lists in separate rows can reach the unstable sort threshold together",
            query: "WITH t AS (SELECT [1,2,1,2,1,2,1,2,1,2,1,2] AS xs UNION ALL SELECT [2,1,2,1,2,1,2,1,2,1,2,1] AS xs) SELECT list_grade_up(xs, 'DESC') AS r FROM t",
            expected_reason: "cannot prove stable list tie order",
        },
        RefuseTestCase {
            description: "a bare null has no integer result type",
            query: "SELECT NULL AS r",
            expected_reason: "expected distinct names and typed output columns",
        },
        RefuseTestCase {
            description: "a record cannot assign a type to a bare null field",
            query: "SELECT {'k': NULL} AS r",
            expected_reason: "expected a flat record with known scalar fields",
        },
        RefuseTestCase {
            description: "negative inputs require an invalid argument error rather than unsigned digits",
            query: "WITH t AS (SELECT -1 AS x) SELECT to_base(x,16) AS r FROM t",
            expected_reason: "no Databricks rule for these arguments to to_base",
        },
        RefuseTestCase {
            description: "a negative factorial with a representable magnitude must not return a value",
            query: "WITH t AS (SELECT CAST(-2147483647 AS INTEGER) AS x) SELECT factorial(x) AS r FROM t",
            expected_reason: "no Databricks rule for these arguments to factorial",
        },
        RefuseTestCase {
            description: "a surrogate is not a Unicode scalar",
            query: "WITH t AS (SELECT 55296 AS x) SELECT chr(x) AS r FROM t",
            expected_reason: "no Databricks rule for these arguments to chr",
        },
        RefuseTestCase {
            description: "a non-v7 UUID does not encode an epoch millisecond timestamp",
            query: "WITH t AS (SELECT '00000000-0000-4000-8000-000000000000'::UUID AS x) SELECT uuid_extract_timestamp(x) AS r FROM t",
            expected_reason: "expected version 7 UUIDs",
        },
        RefuseTestCase {
            description: "a hexadecimal separator cannot rely on decimal TRY_CAST semantics",
            query: "WITH t AS (SELECT '0x1_F' AS x) SELECT TRY_CAST(x AS INT) AS i FROM t",
            expected_reason: "no Databricks rule for try_cast",
        },
        RefuseTestCase {
            description: "an exponent outside decimal precision has no proven target rounding",
            query: "WITH t AS (SELECT '{\"a\":8.08174890787967e24}'::JSON AS x) SELECT TRY_CAST(x ->> '$.a' AS DECIMAL(30,9)) AS r FROM t",
            expected_reason: "no Databricks rule for try_cast",
        },
        RefuseTestCase {
            description: "a text array must have exactly the declared length",
            query: "WITH t AS (SELECT '[1,2]' AS x) SELECT CAST(x AS INTEGER[3]) AS a FROM t",
            expected_reason: "no Databricks cast",
        },
        RefuseTestCase {
            description: "rounding a discrete rank up can select the next row",
            query: "WITH t AS (SELECT 1 AS i UNION ALL SELECT 2 AS i) SELECT quantile_disc(i,0.28) AS r FROM t",
            expected_reason: "ordered reduction",
        },
        RefuseTestCase {
            description: "each discrete rank in a list must be exact",
            query: "WITH t AS (SELECT 1 AS i UNION ALL SELECT 2 AS i) SELECT quantile(i,[0.25,0.56]) AS r FROM t",
            expected_reason: "ordered reduction",
        },
        RefuseTestCase {
            description: "descending percentiles have the same rank precision requirement",
            query: "WITH t AS (SELECT 1 AS i UNION ALL SELECT 2 AS i) SELECT percentile_disc(0.28) WITHIN GROUP (ORDER BY i DESC) AS r FROM t",
            expected_reason: "ordered reduction",
        },
        RefuseTestCase {
            description: "a signed regression count cannot change the type of downstream arithmetic",
            query: "WITH t AS (SELECT 1 AS x, NULL::INT AS y UNION ALL SELECT 2 AS x, 7 AS y) SELECT regr_count(y,x) + 1 AS r FROM t",
            expected_reason: "no Databricks rule for these arguments to regr_count",
        },
        RefuseTestCase {
            description: "the frequency sketch needs a positive size",
            query: "WITH t AS (SELECT 1 AS x) SELECT approx_top_k(x,0) AS r FROM t",
            expected_reason: "expected a top-k size",
        },
        RefuseTestCase {
            description: "a reservoir smaller than the group can sample different rows",
            query: "WITH t AS (SELECT 1 AS i UNION ALL SELECT 2 AS i) SELECT reservoir_quantile(i,0.5,1) AS r FROM t",
            expected_reason: "ordered reduction",
        },
        RefuseTestCase {
            description: "exact integer weights and values can have an inexact product",
            query: "WITH t AS (SELECT 1 AS i, 9007199254740991::BIGINT AS y, 3::BIGINT AS x) SELECT weighted_avg(y,x) AS r FROM t",
            expected_reason: "ordered reduction",
        },
        RefuseTestCase {
            description: "one invalid fraction invalidates the entire output array",
            query: "WITH t AS (SELECT 1 AS i UNION ALL SELECT 2 AS i) SELECT quantile(i,[0.25,1.5]) AS r FROM t",
            expected_reason: "ordered reduction",
        },
        RefuseTestCase {
            description: "a small average can conceal a lost unit before cancellation",
            query: "WITH t AS (SELECT 1 AS i, 9007199254740992::BIGINT AS v UNION ALL SELECT 2 AS i, 1::BIGINT AS v UNION ALL SELECT 3 AS i, CAST(-9007199254740992 AS BIGINT) AS v) SELECT avg(v) AS r FROM t",
            expected_reason: "integer sum may lose precision",
        },
        RefuseTestCase {
            description: "individually exact integers can accumulate beyond the DOUBLE precision boundary",
            query: "WITH t AS (SELECT 1 AS i, 4503599627370496::BIGINT AS v UNION ALL SELECT 2 AS i, 4503599627370496::BIGINT AS v UNION ALL SELECT 3 AS i, 1::BIGINT AS v) SELECT avg(v) AS r FROM t",
            expected_reason: "integer sum may lose precision",
        },
        RefuseTestCase {
            description: "the generated alias cannot qualify an input column",
            query: "WITH t AS (SELECT 1 AS i) SELECT s.i FROM t, range(2) AS s",
            expected_reason: "no input named s",
        },
        RefuseTestCase {
            description: "a numeric CASE cannot distinguish the two signs of scientific zero",
            query: "WITH t AS (SELECT 0e0 AS x UNION ALL SELECT -0E0 AS x) SELECT printf('%.2f',x) AS r FROM t",
            expected_reason: "no Databricks rule for these arguments to printf",
        },
        RefuseTestCase {
            description: "a zero step is not an empty range",
            query: "SELECT * FROM range(1,2,0)",
            expected_reason: "nonzero fixed step",
        },
        RefuseTestCase {
            description: "a grouping position names the construct it refuses",
            query: "WITH t AS (SELECT 1 AS x, 'a' AS name) SELECT count(*) AS n, upper(name) AS u FROM t WHERE x IS NOT NULL GROUP BY 2",
            expected_reason: "not a select-list position",
        },
        RefuseTestCase {
            description: "a grouping expression names the construct it refuses",
            query: "WITH t AS (SELECT 'a' AS name) SELECT upper(name) AS u FROM t GROUP BY upper(name)",
            expected_reason: "must name a column, not a",
        },
        RefuseTestCase {
            description: "an unordered pick must not determine group order",
            query: "WITH t AS (SELECT 2 AS i, 1 AS g) SELECT g, first(i) AS i FROM t GROUP BY g ORDER BY i",
            expected_reason: "no Databricks rule for these arguments to first",
        },
        RefuseTestCase {
            description: "a map cannot preserve duplicate JSON object keys",
            query: "WITH t AS (SELECT 'a' AS k, 1 AS v UNION ALL SELECT 'a' AS k, 2 AS v) SELECT json_group_object(k,v) AS r FROM t",
            expected_reason: "ordered reduction",
        },
        RefuseTestCase {
            description: "top results with tied values need a tie policy",
            query: "WITH t AS (SELECT 1 AS i, 4 AS v UNION ALL SELECT 2 AS i, 4 AS v) SELECT arg_max(i,v,2) AS r FROM t",
            expected_reason: "ordered reduction",
        },
        RefuseTestCase {
            description: "a Kelvin sign folds into the ASCII alphabet in DuckDB",
            query: "SELECT 'K' ~* 'k' AS r",
            expected_reason: "known ASCII input",
        },
        RefuseTestCase {
            description: "a limit cannot choose among unordered inputs",
            query: "WITH t AS (SELECT 1 AS n UNION ALL SELECT 2 AS n) SELECT n FROM t LIMIT 1",
            expected_reason: "deterministic row selection",
        },
        RefuseTestCase {
            description: "a repeat label cannot inject an identifier delimiter",
            query: "SELECT * FROM repeat('a`b', 2)",
            expected_reason: "simple text column label",
        },
        RefuseTestCase {
            description: "case folding requires proven input characters",
            query: "SELECT 'İ' ILIKE 'i' AS r",
            expected_reason: "known ASCII input",
        },
        RefuseTestCase {
            description: "DuckDB cannot cast a zoned timestamp directly to time",
            query: "SELECT now()::TIME = localtime AS r",
            expected_reason: "no Databricks rule for these arguments to now",
        },
        RefuseTestCase {
            description: "a subquery cannot read an unrelated table",
            query: "WITH t AS (SELECT 1 AS n) SELECT EXISTS (SELECT 1 FROM orders) AS r FROM t",
            expected_reason: "same inline relation",
        },
        RefuseTestCase {
            description: "a table alias hides the original qualifier",
            query: "WITH t AS (SELECT 1 AS n) SELECT t.n AS r FROM t AS other",
            expected_reason: "no input named t",
        },
        RefuseTestCase {
            description: "a QUALIFY row number cannot break ties arbitrarily",
            query: "WITH t AS (SELECT 1 AS n UNION ALL SELECT 1 AS n) SELECT n FROM t QUALIFY row_number() OVER (ORDER BY n) = 1",
            expected_reason: "ordering may leave ties",
        },
        RefuseTestCase {
            description: "two generators must not replace a zip with a cross product",
            query: "SELECT unnest([1]) AS a, unnest([2,3]) AS b",
            expected_reason: "expected one list generator alongside plain columns",
        },
        RefuseTestCase {
            description: "carrying a minute cannot wrap to the following day",
            query: "WITH t AS (SELECT 23 AS h, 59 AS m, '60'::DOUBLE AS s) SELECT make_time(h,m,s) AS r FROM t",
            expected_reason: "expected known in-range calendar fields",
        },
        RefuseTestCase {
            description: "a fractional gamma value needs a proven rounding bound",
            query: "WITH t AS (SELECT '0.5'::DOUBLE AS x) SELECT gamma(x) AS r FROM t",
            expected_reason: "expected exact numeric results",
        },
        RefuseTestCase {
            description: "a tied mode cannot depend on execution order",
            query: "WITH t AS (SELECT 1 AS a UNION ALL SELECT 2 AS a) SELECT mode(a) AS r FROM t",
            expected_reason: "expected at most one distinct non-null mode candidate",
        },
        RefuseTestCase {
            description: "grouping can change the point order even with an increasing input index",
            query: "WITH t AS (SELECT 1 AS i, 3::DOUBLE AS x, 2::DOUBLE AS y, 'a' AS g UNION ALL SELECT 2 AS i, 1::DOUBLE AS x, 4::DOUBLE AS y, 'a' AS g) SELECT g, lttb(x,y,3) AS r FROM t GROUP BY g",
            expected_reason: "expected an ordered reduction",
        },
        RefuseTestCase {
            description: "a split slope that rounds differently cannot replace fused subtraction",
            query: "WITH t AS (SELECT 1 AS i, 3 AS y, 5 AS x UNION ALL SELECT 2 AS i, -7 AS y, 2 AS x UNION ALL SELECT 3 AS i, 0 AS y, 4 AS x) SELECT regr_intercept(y,x) AS r FROM t",
            expected_reason: "cannot guarantee intercept rounding for complete pairs",
        },
        RefuseTestCase {
            description: "a later complete regression pair requires numerical agreement",
            query: "WITH t AS (SELECT 1 AS y, NULL::INT AS x UNION ALL SELECT 3 AS y, 2 AS x) SELECT regr_intercept(y,x) AS r FROM t",
            expected_reason: "cannot guarantee intercept rounding for complete pairs",
        },
        RefuseTestCase {
            description: "a later row may violate the fixed array length",
            query: "WITH t AS (SELECT [1,2] AS a UNION ALL SELECT [3] AS a) SELECT CAST(a AS INTEGER[2]) AS r FROM t",
            expected_reason: "no Databricks cast from List",
        },
        RefuseTestCase {
            description: "a later row exposes intersection order",
            query: "WITH t AS (SELECT [1] AS a, [1] AS b UNION ALL SELECT [1,2] AS a, [2,1] AS b) SELECT list_intersect(a,b) AS r FROM t",
            expected_reason: "no Databricks list rule for these arguments to list_intersect",
        },
        RefuseTestCase {
            description: "an unsorted projection exposes distinct element order",
            query: "SELECT list_distinct([2,1,2]) AS r",
            expected_reason: "no Databricks list rule for these arguments to list_distinct",
        },
        RefuseTestCase {
            description: "a lambda must not capture an unrelated outer column as its position",
            query: "WITH t AS (SELECT 7 AS i) SELECT list_transform([1], lambda v, pos: v + i) AS r FROM t",
            expected_reason: "expected a numeric list and a binary expression over its parameters",
        },
        RefuseTestCase {
            description: "equality cannot separate both signs of zero in one column",
            query: "WITH t AS (SELECT '-0'::DOUBLE AS x UNION ALL SELECT '0'::DOUBLE AS x) SELECT signbit(x) AS s FROM t",
            expected_reason: "expected exact numeric results over literal columns",
        },
        RefuseTestCase {
            description: "an inexact reciprocal needs a rounding guarantee",
            query: "WITH t AS (SELECT 3 AS x, -1 AS y) SELECT pow(x, y) AS p FROM t",
            expected_reason: "expected exact numeric results over literal columns",
        },
        RefuseTestCase {
            description: "a computed row invalidates the entire power domain",
            query: "WITH t AS (SELECT 3 AS x UNION ALL SELECT 2 + 2 AS x) SELECT x ** x AS p FROM t",
            expected_reason: "expected exact numeric results over literal columns",
        },
        RefuseTestCase {
            description: "an overflowing list entry must not be decoded as a null element",
            query: "WITH t AS (SELECT '[1,2147483648]' AS x) SELECT x::INTEGER[] AS r FROM t",
            expected_reason: "no Databricks cast from Varchar to List",
        },
        RefuseTestCase {
            description: "a valid first row cannot prove a later computed date",
            query: "WITH t AS (SELECT '2024-02-29' AS x UNION ALL SELECT '2024-' || '02-28' AS x) SELECT x::DATE AS r FROM t",
            expected_reason: "no Databricks cast from Varchar to Date",
        },
        RefuseTestCase {
            description: "rounding a fractional string can overflow the target integer",
            query: "WITH t AS (SELECT '2' AS x UNION ALL SELECT '2147483647.5' AS x) SELECT x::INT AS r FROM t",
            expected_reason: "no Databricks cast from Varchar to Signed",
        },
        RefuseTestCase {
            description: "fixed arrays retain nested null ordering under ORDER BY ALL",
            query: "WITH t AS (SELECT [1,NULL] AS a UNION ALL SELECT [1,2] AS a) SELECT CAST(a AS INTEGER[2]) AS r FROM t ORDER BY ALL",
            expected_reason: "cannot order collections",
        },
        RefuseTestCase {
            description: "ORDER BY ALL cannot use Spark's ordering of lists with null elements",
            query: "SELECT [1, NULL] AS a ORDER BY ALL",
            expected_reason: "cannot order collections",
        },
        RefuseTestCase {
            description: "a reverse slice cannot use forward clipping",
            query: "SELECT [1, 2, 3][3:1:-1] AS a",
            expected_reason: "positive literal stride",
        },
        RefuseTestCase {
            description: "a varying decimal scale has no single result type",
            query: "SELECT round(1.25, n) AS r FROM (VALUES (1), (2)) t(n)",
            expected_reason: "nonnegative literal scale",
        },
        RefuseTestCase {
            description: "integer sums return HUGEINT, not DOUBLE",
            query: "SELECT list_sum([1::BIGINT,2::BIGINT]) AS n",
            expected_reason: "no Databricks list rule",
        },
        RefuseTestCase {
            description: "a numeric digest can exceed maximum decimal precision",
            query: "SELECT md5_number('abc') AS n",
            expected_reason: "39 decimal digits",
        },
        RefuseTestCase {
            description: "half a digest can exceed the signed BIGINT range",
            query: "SELECT md5_number_upper('abc') AS n",
            expected_reason: "unsigned 64-bit",
        },
        RefuseTestCase {
            description: "a null separator defaults to a comma only in DuckDB",
            query: "SELECT array_to_string([1,2], NULL::VARCHAR) AS v",
            expected_reason: "string literal separator",
        },
        RefuseTestCase {
            description: "a constant branch can also yield a null separator",
            query: "SELECT array_to_string([1,2], CASE WHEN true THEN NULL::VARCHAR ELSE 'x' END) AS v",
            expected_reason: "string literal separator",
        },
        RefuseTestCase {
            description: "DuckDB cannot bind a separator supplied by the input rows",
            query: "SELECT array_to_string([1,2],s) AS v FROM (VALUES ('+'),('-')) t(s)",
            expected_reason: "string literal separator",
        },
        RefuseTestCase {
            description: "the target cannot choose a common branch type on DuckDB's behalf",
            query: "SELECT CASE WHEN true THEN 1 ELSE 'x' END AS n",
            expected_reason: "CASE branches need a shared type",
        },
        RefuseTestCase {
            description: "a fixed-length cast cannot silently change the required length",
            query: "SELECT len([1, 2]::INT[3]) AS n",
            expected_reason: "fixed array length does not match",
        },
        RefuseTestCase {
            description: "a duplicate sort key cannot determine which row supplies the preceding value",
            query: "WITH t AS (SELECT 1 AS k, 3 AS x UNION ALL SELECT 1 AS k, 4 AS x) SELECT lag(x) OVER (ORDER BY k) AS r FROM t",
            expected_reason: "ordering may leave ties",
        },
        RefuseTestCase {
            description: "floating-point extrema can depend on the sign of a tied zero",
            query: "SELECT min(CAST(0 AS DOUBLE)) AS r",
            expected_reason: "unsupported arguments to MIN",
        },
        RefuseTestCase {
            description: "midnight after the end of day is not midnight at its start",
            query: "SELECT TIME '24:00:00' AS r",
            expected_reason: "no native Databricks result",
        },
        RefuseTestCase {
            description: "do not truncate a submicrosecond time",
            query: "SELECT TIME '00:00:00.0000001' AS r",
            expected_reason: "unsupported time literal",
        },
        RefuseTestCase {
            description: "a zoned clock must keep its offset",
            query: "SELECT TIMETZ '12:34:56+02' AS r",
            expected_reason: "no Databricks conversion for this DuckDB time cast",
        },
        RefuseTestCase {
            description: "a nanosecond clock cannot carry into the following day",
            query: "SELECT CAST('24:00:00' AS TIME_NS) AS r",
            expected_reason: "finite literal clock readings in range",
        },
        RefuseTestCase {
            description: "the source timestamp must fit in signed nanoseconds",
            query: "SELECT TIMESTAMP_NS '2400-01-01 00:00:00' AS r",
            expected_reason: "finite literal clock readings in range",
        },
        RefuseTestCase {
            description: "calendar shifts cannot turn negative infinity into a missing date",
            query: "WITH t AS (SELECT '-infinity'::DATE AS d) SELECT date_add(d, INTERVAL 1 MONTH) AS r FROM t",
            expected_reason: "cannot represent an infinite date",
        },
        RefuseTestCase {
            description: "digest digits do not have numeric ordering",
            query: "WITH t AS (SELECT 'abc' AS x) SELECT md5_number(x) AS r FROM t ORDER BY r",
            expected_reason: "order by input columns",
        },
        RefuseTestCase {
            description: "a valid DuckDB day count may overflow the target microsecond field",
            query: "WITH t AS (SELECT 106751992 AS x) SELECT to_days(x) AS r FROM t",
            expected_reason: "without carrying hours into days",
        },
        RefuseTestCase {
            description: "a signed month field cannot hold every number of years",
            query: "WITH t AS (SELECT 178956971 AS x) SELECT to_years(x) AS r FROM t",
            expected_reason: "single interval family in range",
        },
        RefuseTestCase {
            description: "DuckDB rejects an explicit plus in interval text",
            query: "SELECT INTERVAL '+2 days' AS r",
            expected_reason: "one in-range integer and unit",
        },
        RefuseTestCase {
            description: "DuckDB stops reading the cast operand after the clock",
            query: "WITH t AS (SELECT '1 day 00:00:01 2 hours'::INTERVAL AS a, '1 day'::INTERVAL AS b) SELECT a+b AS r FROM t",
            expected_reason: "no Databricks cast from Varchar to Interval",
        },
        RefuseTestCase {
            description: "a cast operand with a leading plus errors before addition",
            query: "WITH t AS (SELECT '+1 day'::INTERVAL AS a, '1 day'::INTERVAL AS b) SELECT a+b AS r FROM t",
            expected_reason: "no Databricks cast from Varchar to Interval",
        },
        RefuseTestCase {
            description: "a typed operand cannot add a second clock",
            query: "WITH t AS (SELECT INTERVAL '1 day 00:00:01 00:00:02' AS a, INTERVAL '1 day' AS b) SELECT a+b AS r FROM t",
            expected_reason: "unsupported interval literal",
        },
        RefuseTestCase {
            description: "DuckDB reads at most two digits of clock seconds",
            query: "WITH t AS (SELECT INTERVAL '1 day 02:03:001' AS a, INTERVAL '1 day' AS b) SELECT a+b AS r FROM t",
            expected_reason: "unsupported interval literal",
        },
        RefuseTestCase {
            description: "leading zeroes count toward DuckDB's ten clock hour digits",
            query: "WITH t AS (SELECT INTERVAL '1 day 00000000001:02:03' AS a, INTERVAL '1 day' AS b) SELECT a+b AS r FROM t",
            expected_reason: "unsupported interval literal",
        },
        RefuseTestCase {
            description: "two clocks cannot be folded into one interval",
            query: "SELECT INTERVAL '1:02 0:03' AS r",
            expected_reason: "one in-range integer and unit",
        },
        RefuseTestCase {
            description: "cancellation cannot rescue an overflowing month field",
            query: "SELECT INTERVAL '2147483648 months -1 month' AS r",
            expected_reason: "one in-range integer and unit",
        },
        RefuseTestCase {
            description: "calendar days must fit the same signed nanosecond range as durations",
            query: "WITH t AS (SELECT 106752 AS x) SELECT to_days(x) AS r FROM t",
            expected_reason: "single interval family in range",
        },
        RefuseTestCase {
            description: "a duration beyond signed nanoseconds would silently saturate",
            query: "WITH t AS (SELECT CAST('0001-01-01 00:00:00+00' AS TIMESTAMPTZ) AS a, CAST('2016-07-01 00:00:00+00' AS TIMESTAMPTZ) AS b) SELECT a - b AS r FROM t",
            expected_reason: "no exact Databricks arithmetic for TimestampTz and TimestampTz",
        },
        RefuseTestCase {
            description: "distinct intervals cannot compare the three fields independently",
            query: "SELECT DISTINCT INTERVAL '1 month -30 days 01:00:00' AS span",
            expected_reason: "expected exact scalar keys",
        },
        RefuseTestCase {
            description: "a star must not expose an internal interval array",
            query: "WITH t AS (SELECT INTERVAL 1 MONTH AS x) SELECT * FROM t",
            expected_reason: "no native Databricks result",
        },
        RefuseTestCase {
            description: "count alone leaves the value column in the implicit pivot groups",
            query: "WITH t AS (SELECT 1 AS k, 'v' AS g, 3 AS x UNION ALL SELECT 1 AS k, 'v' AS g, 4 AS x) SELECT * FROM (SELECT k,g,x FROM t) PIVOT (count(*) FOR g IN ('v')) ORDER BY k",
            expected_reason: "implicit grouping key",
        },
        RefuseTestCase {
            description: "percentages count distinct rows after duplicate elimination",
            query: "WITH t AS (SELECT 1 AS x UNION ALL SELECT 2 AS x UNION ALL SELECT 2 AS x UNION ALL SELECT 2 AS x) SELECT DISTINCT x FROM t ORDER BY x LIMIT 50 PERCENT",
            expected_reason: "percent selection must follow deduplication",
        },
        RefuseTestCase {
            description: "a keyed minimum cannot use the terminal maximum",
            query: "WITH RECURSIVE seq(k,i) USING KEY (k, min(i)) AS (SELECT 9,2 UNION ALL SELECT k,i+1 FROM seq WHERE i < 7) SELECT i FROM seq",
            expected_reason: "expected a bounded unit-step counter",
        },
        RefuseTestCase {
            description: "a recursive stride cannot be dropped",
            query: "WITH RECURSIVE seq(i) AS (SELECT 1 UNION ALL SELECT i+2 FROM seq WHERE i < 8) SELECT i FROM seq",
            expected_reason: "expected a bounded unit-step counter",
        },
        RefuseTestCase {
            description: "a semi join cannot expose columns of the right relation",
            query: "WITH t AS (SELECT 1 AS x) SELECT b.x FROM t a SEMI JOIN t b ON a.x=b.x",
            expected_reason: "no input named b",
        },
        RefuseTestCase {
            description: "least returns infinity if its finite peer is missing in any row",
            query: "WITH t AS (SELECT 'infinity'::DATE AS x, '2020-02-29'::DATE AS y UNION ALL SELECT 'infinity'::DATE AS x, NULL::DATE AS y) SELECT least(x, y) AS d FROM t",
            expected_reason: "cannot represent an infinite date",
        },
        RefuseTestCase {
            description: "a name-based union must not silently pair columns by position",
            query: "WITH t AS (SELECT 1 AS x, 2 AS y) SELECT x,y FROM t UNION BY NAME SELECT y,x FROM t",
            expected_reason: "expected compatible scalar columns",
        },
        RefuseTestCase {
            description: "infinite input columns cannot silently become NULL",
            query: "WITH t AS (SELECT DATE 'infinity' AS x) SELECT x IS NULL AS n FROM t",
            expected_reason: "cannot represent an infinite date",
        },
        RefuseTestCase {
            description: "the minimum signed count is finite but rounding down crosses the nanosecond limit",
            query: "WITH t AS (SELECT CAST(-9223372036854775808 AS BIGINT) AS x) SELECT make_timestamp_ns(x) AS r FROM t",
            expected_reason: "no Databricks rule for these arguments to make_timestamp_ns",
        },
        RefuseTestCase {
            description: "the minimum signed count is not DuckDB's negative infinity sentinel",
            query: "WITH t AS (SELECT CAST(-9223372036854775808 AS BIGINT) AS x) SELECT make_timestamp(x) AS r FROM t",
            expected_reason: "expected an exact finite epoch column",
        },
        RefuseTestCase {
            description: "the microsecond count adjacent to infinity is finite but outside the target calendar",
            query: "WITH t AS (SELECT 9223372036854775806 AS x) SELECT make_timestamp(x) AS r FROM t",
            expected_reason: "expected an exact finite epoch column",
        },
        RefuseTestCase {
            description: "the largest millisecond count still fitting BIGINT microseconds is not overflow",
            query: "WITH t AS (SELECT 9223372036854775 AS x) SELECT make_timestamp_ms(x) AS r FROM t",
            expected_reason: "expected an exact finite epoch column",
        },
        RefuseTestCase {
            description: "opposite infinite dates cannot share a constant day number",
            query: "WITH t AS (SELECT CAST('infinity' AS DATE) AS x, DATE '2020-02-29' AS y UNION ALL SELECT CAST('-infinity' AS DATE) AS x, DATE '2020-02-29' AS y) SELECT x - y AS d FROM t",
            expected_reason: "cannot represent an infinite date",
        },
        RefuseTestCase {
            description: "ordering by infinity would lose the sign",
            query: "WITH t AS (SELECT DATE 'infinity' AS x UNION ALL SELECT DATE '-infinity' AS x) SELECT year(x) AS n FROM t ORDER BY x",
            expected_reason: "cannot order intervals or infinite temporal values",
        },
        RefuseTestCase {
            description: "a field read must not resolve to a column of the same relation",
            query: "WITH t AS (SELECT {'x':1}::STRUCT(x INT) AS T, 2 AS x) SELECT struct_extract(t,'x') AS r FROM t",
            expected_reason: "a record name cannot also qualify the input relation",
        },
        RefuseTestCase {
            description: "matching record widths do not prove that branch fields agree",
            query: "WITH t AS (SELECT CAST(NULL AS STRUCT(a INTEGER)) AS s UNION ALL SELECT CAST(NULL AS STRUCT(b INTEGER)) AS s) SELECT s.a AS r FROM t",
            expected_reason: "equal column types and names",
        },
        RefuseTestCase {
            description: "invalid JSON cannot silently become a text column",
            query: "SELECT 'bad'::JSON AS j",
            expected_reason: "expected a validated JSON literal",
        },
        RefuseTestCase {
            description: "numeric object keys need quotes in parent paths",
            query: r#"WITH t AS (SELECT '{"0":[1]}'::JSON AS j) SELECT e.path FROM t, json_tree(j) AS e"#,
            expected_reason: "expected unquoted JSON tree keys beginning with a letter",
        },
        RefuseTestCase {
            description: "leading underscores need quotes in parent paths",
            query: r#"WITH t AS (SELECT '{"a":{"_item":[1]}}'::JSON AS j) SELECT e.path FROM t, json_tree(j) AS e"#,
            expected_reason: "expected unquoted JSON tree keys beginning with a letter",
        },
        RefuseTestCase {
            description: "a path containing a literal dot needs quoted JSON tree segments",
            query: r#"WITH t AS (SELECT '{"a.b":[1]}'::JSON AS j) SELECT e.path FROM t, json_tree(j) AS e"#,
            expected_reason: "expected unquoted JSON tree keys beginning with a letter",
        },
        RefuseTestCase {
            description: "a wildcard can return multiple values",
            query: "WITH t AS (SELECT '{}'::JSON AS j) SELECT json_extract(j, '$.*') AS r FROM t",
            expected_reason: "supported constant path",
        },
        RefuseTestCase {
            description: "duplicate merge keys require a separate ordering rule",
            query: r#"WITH t AS (SELECT '{"v":1,"v":2}'::JSON AS j, '{}'::JSON AS p) SELECT json_merge_patch(j, p) AS r FROM t"#,
            expected_reason: "supported constant path",
        },
        RefuseTestCase {
            description: "a Tuesday origin can floor the first Monday into BCE",
            query: "WITH t AS (SELECT '0001-01-01'::DATE AS d) SELECT time_bucket(INTERVAL 7 DAY, d, DATE '2000-01-04') AS r FROM t",
            expected_reason: "flooring can cross into BC",
        },
        RefuseTestCase {
            description: "a bucket must not turn infinity into a NULL",
            query: "WITH t AS (SELECT 'infinity'::DATE AS d) SELECT time_bucket(INTERVAL 1 MONTH, d) AS r FROM t",
            expected_reason: "cannot represent an infinite date or timestamp bucket",
        },
        RefuseTestCase {
            description: "EST5EDT lacked New York summer time in 1965",
            query: "WITH t AS (SELECT '1965-07-01 00:00:00'::TIMESTAMP AS x) SELECT timezone('EST5EDT',x) AS r FROM t",
            expected_reason: "expected a supported zone",
        },
        RefuseTestCase {
            description: "a historical instant cannot use a modern alias supplied by a column",
            query: "WITH t AS (SELECT 'est5edt' AS z, '1960-07-01 00:00:00+00'::TIMESTAMPTZ AS x) SELECT timezone(z,x) AS r FROM t",
            expected_reason: "expected a supported zone",
        },
        RefuseTestCase {
            description: "unknown zones must not silently select UTC",
            query: "WITH t AS (SELECT '1970-01-01 00:00:00'::TIMESTAMP AS x) SELECT timezone('Not/AZone',x) AS r FROM t",
            expected_reason: "expected a supported zone",
        },
        RefuseTestCase {
            description: "a special timestamp without digits need not fail to parse",
            query: "SELECT strptime('epoch', '%Y-%m-%d') AS r",
            expected_reason: "expected a known timestamp",
        },
        RefuseTestCase {
            description: "an unproven pattern cannot be treated as a Java expression",
            query: "WITH t AS (SELECT 'a' AS p) SELECT regexp_matches('abc',p) AS r FROM t",
            expected_reason: "expected a constant string",
        },
        RefuseTestCase {
            description: "a repeated wall clock hour has two possible instants",
            query: "WITH t AS (SELECT 2024 AS y, 11 AS m, 3 AS d, 1 AS h, 30 AS i, 0 AS s) SELECT make_timestamptz(y,m,d,h,i,s,'America/New_York') AS r FROM t",
            expected_reason: "in-range calendar fields",
        },
        RefuseTestCase {
            description: "array length remains unsigned when used as an operand",
            query: "WITH t AS (SELECT '[1]'::JSON AS j) SELECT json_array_length(j) + 1 AS r FROM t",
            expected_reason: "unsigned BIGINT",
        },
        RefuseTestCase {
            description: "a century divisible by 100 but not 400 has no leap day",
            query: "WITH t AS (SELECT 1900 AS y, 2 AS m, 29 AS d) SELECT make_date(y,m,d) AS r FROM t",
            expected_reason: "in-range calendar fields",
        },
        RefuseTestCase {
            description: "a computed DOUBLE cannot borrow a column's known input set",
            query: "WITH t AS (SELECT 0.5::DECIMAL(4,1) AS x) SELECT cos((x+x)::DOUBLE) AS r FROM t",
            expected_reason: "expected literal numeric columns",
        },
        RefuseTestCase {
            description: "inline case folding must also guard the long s in a column",
            query: "WITH t AS (SELECT 'ſ' AS x) SELECT regexp_full_match(x, '(?i)s') AS r FROM t",
            expected_reason: "shared nonempty literal pattern",
        },
        RefuseTestCase {
            description: "case-insensitive matching would miss the Kelvin sign",
            query: "SELECT regexp_matches('K', 'k', 'i') AS r",
            expected_reason: "shared nonempty literal pattern",
        },
        RefuseTestCase {
            description: "a trailing escape in the second row must still trigger the guard",
            query: r#"WITH t AS (SELECT 'a_' AS x, 'a!_' AS p UNION ALL SELECT 'b','b!') SELECT x LIKE list_transform([p], lambda v: CASE WHEN v IS NULL OR regexp_full_match(v,'([^\x21]|\x21[\x21%_])*') THEN v ELSE CAST(CAST(CAST('invalid escape' AS INTEGER) AS "NULL") AS VARCHAR) END)[1] ESCAPE '!' AS r FROM t"#,
            expected_reason: "guarded pattern with a valid escape",
        },
        RefuseTestCase {
            description: "an empty match advances differently on the target",
            query: "SELECT regexp_extract_all('abc', 'a*') AS r",
            expected_reason: "shared nonempty literal pattern",
        },
        RefuseTestCase {
            description: "a bigint beyond the exact double range must not use integer promotion",
            query: "SELECT 9007199254740993 + CAST(1 AS DOUBLE) AS n",
            expected_reason: "no exact Databricks arithmetic",
        },
        RefuseTestCase {
            description: "a computed string may contain graphemes spanning multiple code points",
            query: "SELECT reverse(concat('e', '\u{301}x')) AS r",
            expected_reason: "no Databricks rule for these arguments to reverse",
        },
        RefuseTestCase {
            description: "computed values do not establish a closed set of byte strings",
            query: "SELECT levenshtein(repeat('🐦', 2), 'a') AS r",
            expected_reason: "no Databricks rule for these arguments to levenshtein",
        },
        RefuseTestCase {
            description: "fusing the Winkler prefix boost can flip equality",
            query: "SELECT jaro_winkler_similarity('ccca', 'ccccbcb') = '0.8083333333333335'::DOUBLE AS r",
            expected_reason: "no Databricks rule for these arguments to jaro_winkler_similarity",
        },
        RefuseTestCase {
            description: "the adjusted Jaro cutoff can exclude a score equal to the final threshold",
            query: "WITH t AS (SELECT '0.8222222222222222'::DOUBLE AS c) SELECT jaro_winkler_similarity('bbaaaa', 'bb', c) AS r FROM t",
            expected_reason: "no Databricks rule for these arguments to jaro_winkler_similarity",
        },
        RefuseTestCase {
            description: "hamming raises for texts of different lengths in characters",
            query: "SELECT hamming('é', 'ab') AS r",
            expected_reason: "no Databricks rule for these arguments to hamming",
        },
        RefuseTestCase {
            description: "jaccard rejects an empty operand",
            query: "SELECT jaccard('a', '') AS r",
            expected_reason: "no Databricks rule for these arguments to jaccard",
        },
        RefuseTestCase {
            description: "reject an impossible calendar date",
            query: "SELECT CAST('2023-02-29' AS DATE) AS r",
            expected_reason: "no Databricks cast from Varchar to Date",
        },
        RefuseTestCase {
            description: "single precision would round the adjacent integer",
            query: "WITH t AS (SELECT '16777217' AS x) SELECT CAST(x AS FLOAT) AS r FROM t",
            expected_reason: "no Databricks conversion for this DuckDB float cast",
        },
        RefuseTestCase {
            description: "25 bits require a double even for an exact binary fraction",
            query: "WITH t AS (SELECT '1.125' AS x) SELECT CAST(x AS FLOAT(25)) AS r FROM t",
            expected_reason: "no Databricks conversion for this DuckDB float cast",
        },
        RefuseTestCase {
            description: "a tolerant cast also widens at 25 bits",
            query: "WITH t AS (SELECT '1.125' AS x) SELECT TRY_CAST(x AS FLOAT(25)) AS r FROM t",
            expected_reason: "no Databricks rule for try_cast",
        },
        RefuseTestCase {
            description: "a multiline JSON array is not a stream of JSON Lines",
            query: "SELECT json AS r FROM read_json_objects('/Volumes/data/docs/files/items.json', format = 'array')",
            expected_reason: "explicit supported projection",
        },
        RefuseTestCase {
            description: "the decimal limit belongs to the conversion rule",
            query: "SELECT 0.0000000001 AS r",
            expected_reason: "no exact Databricks conversion for numeric literal",
        },
        RefuseTestCase {
            description: "a large integer must not round silently in a comparison",
            query: "SELECT 9007199254740993 = CAST(9007199254740992 AS DOUBLE) AS r",
            expected_reason: "no shared comparison type",
        },
        RefuseTestCase {
            description: "a later row would widen the first row's type",
            query: "SELECT x FROM (VALUES (1), (2.1)) t(x)",
            expected_reason: "mixed VALUES types",
        },
        RefuseTestCase {
            description: "an unsupported clause cannot be dropped",
            query: "SELECT 1 AS r LIMIT 0",
            expected_reason: "limit",
        },
        RefuseTestCase {
            description: "colons cannot replace offset hours in a time key",
            query: "SELECT timetz_byte_comparable(TIMETZ '00:00:00+:::00') AS r",
            expected_reason: "explicit fixed-offset TIME literal",
        },
        RefuseTestCase {
            description: "colons cannot replace offset minutes in a time key",
            query: "SELECT timetz_byte_comparable(TIMETZ '00:00:00+01:::') AS r",
            expected_reason: "explicit fixed-offset TIME literal",
        },
        RefuseTestCase {
            description: "a grouped pair count cannot order by its converted result",
            query: "WITH t AS (SELECT 'A' AS g, 1 AS x, 2 AS y) SELECT g, regr_count(y,x) AS r FROM t GROUP BY g ORDER BY r",
            expected_reason: "projected grouping key",
        },
        RefuseTestCase {
            description: "a grouped pair count cannot order by an ungrouped input",
            query: "WITH t AS (SELECT 'A' AS g, 1 AS x, 2 AS y) SELECT g, regr_count(y,x) AS r FROM t GROUP BY g ORDER BY x",
            expected_reason: "projected grouping key",
        },
        RefuseTestCase {
            description: "an external table has no declared column types",
            query: "SELECT amount FROM orders",
            expected_reason: "orders is not defined",
        },
        RefuseTestCase {
            description: "Java and RE2 capture differently in a repeated group that can match empty",
            query: "SELECT regexp_extract('aab', '(a?)*b', 1) AS r",
            expected_reason: "expected a shared nonempty literal pattern and constant options",
        },
    ];
    for test_case in test_cases {
        let refused = analyze_databricks(test_case.query).expect_err("query refuses");
        assert!(
            refused.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refused.reason
        );
    }
}

#[test]
fn given_the_readers_h3_setup_when_converting_h3_reads_then_databricks_calls_native_h3() {
    let load = || Some("SET autoinstall_known_extensions = false; LOAD h3;\n".to_owned());
    let pair = "list_transform([[CAST(37.5 AS DOUBLE), CAST(-200.0 AS DOUBLE)]], \
                lambda p: h3_latlng_to_cell(p[1], p[2], 9)::DECIMAL(18,0))[1]";
    let test_cases = [
        MetricTestCase {
            description: "the setup is dropped and the longitude comes first",
            setup: load(),
            query: format!("SELECT {pair} AS r"),
            expected_sql: Some(
                "H3_LONGLATASH3(CASE WHEN ABS(TRY_ELEMENT_AT(`p`, CASE WHEN CAST('2' AS INT) BETWEEN",
            ),
        },
        MetricTestCase {
            description: "a longitude outside [-180, 180] is wrapped onto the globe",
            setup: load(),
            query: format!("SELECT {pair} AS r"),
            expected_sql: Some("- 360 * ROUND("),
        },
        MetricTestCase {
            description: "the resolution reads the index bits, which an invalid cell also carries",
            setup: None,
            query: "SELECT h3_get_resolution(CAST(1 AS BIGINT)) AS r".to_owned(),
            expected_sql: Some(
                "CAST(SHIFTRIGHT(CAST(CAST('1' AS INT) AS BIGINT), 52) & 15 AS INT)",
            ),
        },
        MetricTestCase {
            description: "a whole decimal reads as BIGINT or NULL",
            setup: None,
            query: "SELECT try_cast(CAST(5 AS DECIMAL(38,0)) AS BIGINT) AS r".to_owned(),
            expected_sql: Some("TRY_CAST(CAST(CAST('5' AS INT) AS DECIMAL(38,0)) AS BIGINT)"),
        },
        MetricTestCase {
            description: "a fractional decimal is not a whole value",
            setup: None,
            query: "SELECT try_cast(CAST(5 AS DECIMAL(9,2)) AS BIGINT) AS r".to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "grid distances fit eighteen digits",
            setup: None,
            query:
                "SELECT h3_grid_distance(CAST(1 AS BIGINT), CAST(2 AS BIGINT))::DECIMAL(18,0) AS r"
                    .to_owned(),
            expected_sql: Some("AS DECIMAL(18,0))"),
        },
        MetricTestCase {
            description: "any other BIGINT may not",
            setup: None,
            query: "SELECT CAST(1 AS BIGINT)::DECIMAL(18,0) AS r".to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "only plain numerals parse to the same doubles",
            setup: None,
            query: "SELECT regexp_extract_all('1 2', '[0-9a-z.]+')::DOUBLE[] AS r".to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a checked integer VARIANT is searched among the cells as an exact decimal",
            setup: Some(format!("{};\n", helper_statements(&["sqlbabel.json_checked_v7("]).join(";\n"))),
            query: r#"WITH "INPUT" AS ( SELECT CAST(1 AS DECIMAL(1, 0)) AS "ORDINAL", CAST(617700169957507071 AS DECIMAL(38, 0)) AS "C" ) SELECT list_transform( [ struct_pack( v := CAST( sqlbabel.json_checked_v7( '#228eb311b2cd', CAST(CAST("INPUT"."C" AS VARCHAR) AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'] ) AS JSON ), a := CAST( list_transform( [ [ list_transform( [ list_transform( ["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST( CAST( 'sqlbabel:100046#22a1720313ac: H3 index outside signed 64-bit range' AS INTEGER ) AS "NULL" ) ELSE try_cast(n AS BIGINT) END )[1] ], lambda c: IF( c IS NULL OR h3_is_valid_cell(c), c, CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") ) )[1], CAST(2 AS DECIMAL(1, 0)) ] ], lambda p: CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL WHEN p[2] < 0 THEN CAST( CAST( 'sqlbabel:100412#44d0ac0326e7: Negative H3 radius' AS INTEGER ) AS "NULL" ) WHEN p[2] > 2 THEN CAST( CAST('Unproven H3 grid traversal' AS INTEGER) AS "NULL" ) ELSE to_json( h3_grid_disk(p[1]::BIGINT, p[2]::INTEGER) ) END )[1] AS JSON ) ) ], lambda p: ( CASE WHEN p['a'] IS NULL OR p['v'] IS NULL THEN NULL WHEN json_type(p['a']) <> 'ARRAY' THEN CAST( CAST( CAST( 'json_fidelity#612699347e08: ARRAY_CONTAINS of a value other than an array' AS INTEGER ) AS "NULL" ) AS BOOLEAN ) WHEN json_type(p['v']) IN ('OBJECT', 'ARRAY', 'DOUBLE') OR list_bool_or( list_transform( json_extract(p['a'], '$[*]'), lambda e: json_type(e) = 'DOUBLE' AND NOT regexp_full_match(CAST(e AS VARCHAR), '-?[0-9]+\.[0-9]*[1-9]') ) ) THEN CAST( CAST( CAST( 'json_fidelity#612699347e08: ARRAY_CONTAINS comparing decimal or nested values' AS INTEGER ) AS "NULL" ) AS BOOLEAN ) ELSE list_contains( CAST(json_extract(p['a'], '$[*]') AS VARCHAR[]), CAST(p['v'] AS VARCHAR) ) END ) )[1] AS "SELF" FROM "INPUT""#.to_owned(),
            expected_sql: Some(
                "WHEN p.v < -9223372036854775808 OR p.v > 18446744073709551615 THEN CAST(RAISE_ERROR('json_fidelity#612699347e08: ARRAY_CONTAINS comparing decimal or nested values') AS BOOLEAN) ELSE ARRAY_CONTAINS(p.a, p.v) END)[0]",
            ),
        },
        MetricTestCase {
            description: "a parent read is Databricks' H3_TOPARENT behind the reader's guards",
            setup: None,
            query: r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", CAST(617700169957507071 AS DECIMAL(38,0)) AS "C") SELECT list_transform([list_transform(["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST(CAST('sqlbabel:100046#6b8ef89241c2: H3 index outside signed 64-bit range' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 7 > ((c >> 52) & 15) THEN CAST(CAST('sqlbabel:100415#8db7299254f7: Invalid H3 target resolution' AS INTEGER) AS "NULL") ELSE ((c & ~(15::BIGINT << 52)) | (7::BIGINT << 52) | ((1::BIGINT << (45 - 3*7)) - 1))::DECIMAL(18,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "P" FROM "INPUT""#.to_owned(),
            expected_sql: Some(
                "WHEN 7 > H3_RESOLUTION(c) THEN RAISE_ERROR('sqlbabel:100415#",
            ),
        },
        MetricTestCase {
            description: "a text parent beyond the finest level raises before reading the parent",
            setup: None,
            query: r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '89283082803ffff' AS "C") SELECT list_transform([list_transform(["INPUT"."C"], lambda s: CASE WHEN s IS NULL THEN NULL WHEN length(s) < 15 THEN 0 WHEN regexp_full_match(s,'[0-9a-fA-F]{15}') THEN ('0x' || s)::BIGINT ELSE CAST(CAST('Expected a canonical H3 cell spelling' AS INTEGER) AS "NULL") END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 16 > ((c >> 52) & 15) THEN CAST(CAST('sqlbabel:100415#1cc757593376: Invalid H3 target resolution' AS INTEGER) AS "NULL") ELSE lower(hex(((c & ~(15::BIGINT << 52)) | (15::BIGINT << 52) | ((1::BIGINT << (45 - 3*15)) - 1)))) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "P" FROM "INPUT""#.to_owned(),
            expected_sql: Some(
                ": Invalid H3 target resolution') ELSE LOWER(HEX(H3_TOPARENT(c, 15))) END)[0]",
            ),
        },
        MetricTestCase {
            description: "a child count is the size of Databricks' H3_TOCHILDREN behind the reader's guards",
            setup: None,
            query: r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", CAST(617700169957507071 AS DECIMAL(38,0)) AS "C") SELECT list_transform([list_transform(["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST(CAST('sqlbabel:100046#2d4255c05b3e: H3 index outside signed 64-bit range' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 9 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#4f8c88c06e90: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 9-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE (CASE 9-((c >> 52) & 15) WHEN 0 THEN 1 WHEN 1 THEN IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R9", list_transform([list_transform(["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST(CAST('sqlbabel:100046#7fbf29e8a039: H3 index outside signed 64-bit range' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 10 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#a25ac0e8b3d0: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 10-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE (CASE 10-((c >> 52) & 15) WHEN 0 THEN 1 WHEN 1 THEN IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R10", list_transform([list_transform(["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST(CAST('sqlbabel:100046#a9dd950a607d: H3 index outside signed 64-bit range' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 11 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#cc05aa0a73b2: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 11-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE (CASE 11-((c >> 52) & 15) WHEN 0 THEN 1 WHEN 1 THEN IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R11", list_transform([list_transform(["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST(CAST('sqlbabel:100046#90ee88b23520: H3 index outside signed 64-bit range' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 10 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#6ec677b221eb: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 10-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE list_transform([622203769584648191::BIGINT], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) AND ((c >> 52) & 15) = 10 END)[1])[1] AND ((622203769584648191::BIGINT & ~(15::BIGINT << 52)) | (((c >> 52) & 15)::BIGINT << 52) | ((1::BIGINT << (45 - 3*((c >> 52) & 15))) - 1)) = c END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "CENTRE" FROM "INPUT""#.to_owned(),
            expected_sql: Some("ELSE CAST(SIZE(H3_TOCHILDREN(c, 11)) AS DECIMAL(9,0)) END)[0]"),
        },
        MetricTestCase {
            description: "a child membership test searches H3_TOCHILDREN for the literal cell",
            setup: None,
            query: r#"WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", '89283082803ffff' AS "C") SELECT list_transform([list_transform(["INPUT"."C"], lambda s: CASE WHEN s IS NULL THEN NULL WHEN length(s) < 15 THEN 0 WHEN regexp_full_match(s,'[0-9a-fA-F]{15}') THEN ('0x' || s)::BIGINT ELSE CAST(CAST('Expected a canonical H3 cell spelling' AS INTEGER) AS "NULL") END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 9 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#6ebb05ef8da8: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 9-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE (CASE 9-((c >> 52) & 15) WHEN 0 THEN 1 WHEN 1 THEN IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R9", list_transform([list_transform(["INPUT"."C"], lambda s: CASE WHEN s IS NULL THEN NULL WHEN length(s) < 15 THEN 0 WHEN regexp_full_match(s,'[0-9a-fA-F]{15}') THEN ('0x' || s)::BIGINT ELSE CAST(CAST('Expected a canonical H3 cell spelling' AS INTEGER) AS "NULL") END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 10 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#cc130823ea02: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 10-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE (CASE 10-((c >> 52) & 15) WHEN 0 THEN 1 WHEN 1 THEN IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R10", list_transform([list_transform(["INPUT"."C"], lambda s: CASE WHEN s IS NULL THEN NULL WHEN length(s) < 15 THEN 0 WHEN regexp_full_match(s,'[0-9a-fA-F]{15}') THEN ('0x' || s)::BIGINT ELSE CAST(CAST('Expected a canonical H3 cell spelling' AS INTEGER) AS "NULL") END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 11 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#1adace7ada99: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 11-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE (CASE 11-((c >> 52) & 15) WHEN 0 THEN 1 WHEN 1 THEN IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),6,7) ELSE IF(((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND NOT regexp_matches(d,'[1-6]'),41,49) END)::DECIMAL(9,0) END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R11", list_transform([list_transform(["INPUT"."C"], lambda s: CASE WHEN s IS NULL THEN NULL WHEN length(s) < 15 THEN 0 WHEN regexp_full_match(s,'[0-9a-fA-F]{15}') THEN ('0x' || s)::BIGINT ELSE CAST(CAST('Expected a canonical H3 cell spelling' AS INTEGER) AS "NULL") END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CASE WHEN 10 NOT BETWEEN ((c >> 52) & 15) AND 15 THEN CAST(CAST('sqlbabel:100415#ba438d4585fe: Invalid H3 target resolution' AS INTEGER) AS "NULL") WHEN 10-((c >> 52) & 15) > 2 THEN CAST(CAST('Expected at most two H3 child levels' AS INTEGER) AS "NULL") ELSE list_transform([622203769584648191::BIGINT], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) AND ((c >> 52) & 15) = 10 END)[1])[1] AND ((622203769584648191::BIGINT & ~(15::BIGINT << 52)) | (((c >> 52) & 15)::BIGINT << 52) | ((1::BIGINT << (45 - 3*((c >> 52) & 15))) - 1)) = c END ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "CENTRE" FROM "INPUT""#.to_owned(),
            expected_sql: Some("ELSE ARRAY_CONTAINS(H3_TOCHILDREN(c, 10), "),
        },
        MetricTestCase {
            description: "children beyond every level are a VARIANT that only raises",
            setup: None,
            query: r#"CREATE SCHEMA IF NOT EXISTS sqlbabel;
CREATE OR REPLACE MACRO sqlbabel.json_escaped_v1(babel_text) AS (CASE WHEN strpos(babel_text, '\u00') = 0 AND strpos(babel_text, chr(127)) = 0 THEN babel_text ELSE replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(babel_text, chr(127), '\u007f'), '\\', chr(1)), '\u000A', '\u000a'), '\u000B', '\u000b'), '\u000C', '\u000c'), '\u000D', '\u000d'), '\u000E', '\u000e'), '\u000F', '\u000f'), '\u001A', '\u001a'), '\u001B', '\u001b'), '\u001C', '\u001c'), '\u001D', '\u001d'), '\u001E', '\u001e'), '\u001F', '\u001f'), chr(1), '\\') END);
CREATE OR REPLACE MACRO sqlbabel.variant_json_text_v2(babel_site, babel_value) AS list_transform([CAST(babel_value AS JSON)], lambda json_value: (CASE WHEN json_value IS NULL THEN NULL WHEN json_type(json_value) NOT IN ('OBJECT', 'ARRAY', 'VARCHAR') THEN CAST(json_value AS VARCHAR) ELSE list_transform([list_transform([struct_pack(text := CAST(json_value AS VARCHAR), unsorted := list_transform([CAST(json_value AS JSON)], lambda json_root: coalesce(len(list_filter(list_prepend(json_root, json_extract(json_root, '$..*')), lambda o: json_type(o) = 'OBJECT' AND json_keys(o) <> list_sort(json_keys(o)))) > 0, false))[1])], lambda json_written: (CASE WHEN NOT json_written['unsorted'] THEN json_written['text'] ELSE list_transform([CAST(CAST(CAST(json_value AS VARIANT) AS JSON) AS VARCHAR)], lambda json_resorted: (CASE WHEN list_sort(regexp_extract_all(regexp_replace(json_resorted, '"(?:[^"\\]|\\.)*"', '""', 'g'), '-?[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?')) <> list_sort(regexp_extract_all(regexp_replace(json_written['text'], '"(?:[^"\\]|\\.)*"', '""', 'g'), '-?[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?')) THEN CAST(CAST(CAST('json_fidelity' || babel_site || ': an object whose keys DuckDB could sort only by rewriting a number' AS INTEGER) AS "NULL") AS VARCHAR) ELSE json_resorted END))[1] END))[1]], lambda json_chosen: sqlbabel.json_escaped_v1(json_chosen))[1] END))[1];
SELECT * REPLACE (CAST(sqlbabel.variant_json_text_v2('#baf86beebbda', "R") AS JSON) AS "R") FROM (WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL", CAST(617700169957507071 AS DECIMAL(38,0)) AS "C") SELECT list_transform([list_transform(["INPUT"."C"], lambda n: CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN CAST(CAST('sqlbabel:100046#77b506133b1e: H3 index outside signed 64-bit range' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]], lambda c: list_transform([right(printf('%o',c),15)], lambda d: CASE WHEN c IS NULL THEN NULL ELSE CASE WHEN (c >> 56) = 8 AND ((c >> 45) & 127) < 122 AND NOT contains(left(d,((c >> 52) & 15)),'7') AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15)) AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117) AND regexp_matches(d,'^0*1')) THEN CAST(CAST(CAST('sqlbabel:100415#99dd1b134e53: Invalid H3 target resolution' AS INTEGER) AS "NULL") AS JSON) ELSE CAST(CAST('Expected a valid H3 cell' AS INTEGER) AS "NULL") END END)[1])[1] AS "R" FROM "INPUT") AS "_sqlbabel_output""#.to_owned(),
            expected_sql: Some("ELSE CAST(RAISE_ERROR('sqlbabel:100415#"),
        },
    ];
    for test_case in test_cases {
        let program = format!("{}{}", test_case.setup.unwrap_or_default(), test_case.query);
        let actual = analyze_databricks(&program).ok().map(|result| result.sql);
        assert_eq!(
            actual.as_deref().map(|sql| test_case
                .expected_sql
                .is_some_and(|expected| sql.contains(expected))),
            test_case.expected_sql.map(|_| true),
            "{}: {:?}",
            test_case.description,
            actual
        );
    }
}

#[test]
fn given_a_guarded_pattern_column_when_matching_then_databricks_reads_it_as_re2() {
    let guarded = |flags: &str| {
        let pattern = identify_raises(&guarded_pattern(
            r#""t"."p""#,
            flags,
            &ProvenanceLog::default(),
        ))
        .0;
        format!(
            "WITH t AS (SELECT CAST(NULL AS VARCHAR) AS a, '+x' AS p) \
             SELECT regexp_full_match(\"t\".\"a\", {pattern}) AS r FROM t"
        )
    };
    let test_cases = [
        MetricTestCase {
            description: "the pattern is evaluated even beside a NULL subject",
            setup: None,
            query: guarded(""),
            expected_sql: Some("TRANSFORM(ARRAY(CONCAT("),
        },
        MetricTestCase {
            description: "the match reads the evaluated pattern",
            setup: None,
            query: guarded(""),
            expected_sql: Some("q -> `t`.`a` RLIKE q)[0]"),
        },
        MetricTestCase {
            description: "the reader's syntax guard runs on every pattern",
            setup: None,
            query: guarded(""),
            expected_sql: Some("REPLACE(TRANSFORM(ARRAY(`p`), p -> CASE WHEN p IS NULL OR p RLIKE"),
        },
        MetricTestCase {
            description: "a literal flag prefix is not the reader's parameter column",
            setup: None,
            query: guarded("(?i)"),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let actual = analyze_databricks(&test_case.query)
            .ok()
            .map(|result| result.sql);
        assert_eq!(
            actual.as_deref().map(|sql| test_case
                .expected_sql
                .is_some_and(|expected| sql.contains(expected))),
            test_case.expected_sql.map(|_| true),
            "{}: {:?}",
            test_case.description,
            actual
        );
    }
}

#[test]
fn given_the_readers_weekday_shift_when_converting_then_databricks_calls_next_day() {
    let invalid = "CAST(CAST('sqlbabel:100059#df29545b5bc5: Weekday is not recognized' AS INTEGER) AS \"NULL\")";
    let shifted = |direction: &str, day: &str| {
        format!(
            "WITH t AS (SELECT CAST('2024-03-01' AS DATE) AS d, 'Friday' AS w) SELECT {} AS r FROM t",
            weekday_shift("t.d", day, direction, invalid)
        )
    };
    let test_cases = [
        MetricTestCase {
            description: "a following weekday is Databricks' NEXT_DAY behind the reader's guard",
            setup: None,
            query: shifted("+", "t.w"),
            expected_sql: Some(
                "THEN CAST(RAISE_ERROR('sqlbabel:100059#df29545b5bc5: Weekday is not recognized') AS DATE) ELSE NEXT_DAY(a.d, a.w) END)[0]",
            ),
        },
        MetricTestCase {
            description: "a preceding weekday starts NEXT_DAY eight days earlier",
            setup: None,
            query: shifted("-", "t.w"),
            expected_sql: Some("NEXT_DAY(DATE_SUB(a.d, 8), a.w)"),
        },
        MetricTestCase {
            description: "a day that is not text has no weekday prefix",
            setup: None,
            query: shifted("+", "CAST(1 AS INTEGER)"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "a nanosecond timestamp shifts from its Databricks DATE",
            setup: None,
            query: format!(
                "WITH \"INPUT\" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS \"ORDINAL\", CAST('2024-02-29 23:59:00' AS TIMESTAMP_NS) AS \"T\") SELECT {} AS \"R\" FROM \"INPUT\"",
                weekday_shift(
                    &truncate_timestamp_to_date("\"INPUT\".\"T\"", 9, &ProvenanceLog::default()),
                    "'th'",
                    "+",
                    invalid
                )
            ),
            expected_sql: Some("NAMED_STRUCT('d', CAST("),
        },
    ];
    for test_case in test_cases {
        let actual = analyze_databricks(&test_case.query)
            .ok()
            .map(|result| result.sql);
        assert_eq!(
            actual.as_deref().map(|sql| test_case
                .expected_sql
                .is_some_and(|expected| sql.contains(expected))),
            test_case.expected_sql.map(|_| true),
            "{}: {:?}",
            test_case.description,
            actual
        );
    }
}

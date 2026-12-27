use crate::duckdb::analysis::main::analyze::analyze;
use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::analysis::main::analyze_project::analyze_project;
use crate::duckdb::analysis::main::closed_query::closed_query;
use crate::duckdb::conversion::models::DuckdbOptions;
use crate::duckdb::conversion::tests::test_types::{
    ConvertTestCase, DirectTestCase, GammaTestCase, HelperRefusalTestCase, JavascriptTestCase,
    MetricTestCase, PrecisionTestCase, RefuseTestCase, SessionZoneTestCase, StepCallTestCase,
};
use serde_json::Map;
use sqlbabel_syntax::tokens::models::Dialect;

/// An INTEGER, a DOUBLE and a BIGINT column that may be NULL, as recorded cases write their input.
const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST(5 AS INTEGER) AS i, CAST(2.5 AS DOUBLE) AS d, CAST(NULL AS BIGINT) AS b) ";
/// The fixture as BigQuery SQL.
const BIGQUERY_FIXTURE: &str =
    "WITH input AS (SELECT 1 AS ordinal, 5 AS i, 2.5 AS d, CAST(NULL AS INT64) AS b) ";
/// A text, a JSON and a DECIMAL wider than INT64, for the TRY forms.
const TRY_FIXTURE: &str = r#"WITH input AS (SELECT 1 AS ordinal, CAST('nope' AS VARCHAR) AS t, CAST('{"a": "x"}' AS JSON) AS j, CAST(1 AS DECIMAL(25, 0)) AS d) "#;
/// The TRY fixture as BigQuery SQL.
const BIGQUERY_TRY_FIXTURE: &str =
    r#"WITH input AS (SELECT 1 AS ordinal, 'nope' AS t, '{"a": "x"}' AS j, NUMERIC '1' AS d) "#;

/// A placed VARIANT ::VARCHAR call with its guard message.
const TEXT_QUERY: &str = "WITH t AS (SELECT CAST('\"a\"' AS JSON) AS v) SELECT sqlbabel_step('snowflake.variant_text', v, 'g#?: a') AS r FROM t";

/// A placed VARIANT output call with its guard message.
const OUTPUT_QUERY: &str = "WITH t AS (SELECT CAST('{\"b\":1}' AS JSON) AS v) SELECT sqlbabel_step('snowflake.json_output', v, 'g#?: a') AS r FROM t";

/// A placed ARRAY_CONTAINS call whose needle's text spells the array's placeholder, with two guard messages.
const CONTAINS_QUERY: &str = "WITH t AS (SELECT CAST('[1]' AS JSON) AS a) SELECT sqlbabel_step('snowflake.array_contains', CAST('\"{array}\"' AS JSON), a, 'g#?: a', 'g#?: b') AS r FROM t";

#[test]
fn given_duckdb_sql_when_converted_to_bigquery_then_it_keeps_duckdbs_results() {
    let test_cases = [
        ConvertTestCase {
            description: "DOUBLE text rounds shortest decimal ties to even in both directions",
            query: "SELECT CAST(1000000000000000.25e0 AS VARCHAR) AS r, CAST(CAST(1000000000000000.75e0 AS DOUBLE) AS VARCHAR) AS s FROM input",
            expected_sql: "SELECT '1000000000000000.2' AS r, '1000000000000000.8' AS s FROM input",
        },
        ConvertTestCase {
            description: "a power of two has a narrower rounding interval on its lower side",
            query: "SELECT CAST(5.426657103235053e-166 AS VARCHAR) AS r FROM input",
            expected_sql: "SELECT '5.426657103235053e-166' AS r FROM input",
        },
        ConvertTestCase {
            description: "a distinct tuple with a nullable member counts through the inner projection",
            query: "SELECT COUNT(DISTINCT (i,b)) AS r FROM input",
            expected_sql: "SELECT COUNT(pair) AS r FROM (SELECT DISTINCT (i, b) AS pair FROM input)",
        },
        ConvertTestCase {
            description: "a known whole value and a typed NULL fit even when the declared decimal is wider",
            query: "SELECT CAST(-2 AS DECIMAL(38,0)) < i AS r, CAST(NULL AS DECIMAL(38,0)) IS NULL AS s FROM input",
            expected_sql: "SELECT BIGNUMERIC '-2' < i AS r, TRUE AS s FROM input",
        },
        ConvertTestCase {
            description: "the largest whole NUMERIC remains exact in a wider decimal",
            query: "SELECT CAST('99999999999999999999999999999' AS DECIMAL(38,0)) > i AS r FROM input",
            expected_sql: "SELECT BIGNUMERIC '99999999999999999999999999999' > i AS r FROM input",
        },
        ConvertTestCase {
            description: "rounding can carry past NUMERIC before the wider result is cast",
            query: "SELECT CAST(x AS DECIMAL(38,0)) > 0 AS r FROM (SELECT CAST('99999999999999999999999999999.999999999' AS DECIMAL(38,9)) AS x FROM input) AS t",
            expected_sql: "SELECT ROUND(CAST(t.x AS BIGNUMERIC), 0) > 0 AS r FROM (SELECT NUMERIC '99999999999999999999999999999.999999999' AS x FROM input) AS t",
        },
        ConvertTestCase {
            description: "a wide whole value and a tenth fractional digit both require BIGNUMERIC",
            query: "SELECT TRY_CAST('-99999999999999999999999999999999999999' AS DECIMAL(38,0)) < i AS r, CAST('0.0000000001' AS DECIMAL(12,10)) > b AS s FROM input",
            expected_sql: "SELECT BIGNUMERIC '-99999999999999999999999999999999999999' < i AS r, BIGNUMERIC '0.0000000001' > b AS s FROM input",
        },
        ConvertTestCase {
            description: "a wide predicate preserves the full NUMERIC range and a typed NULL",
            query: "SELECT CAST('99999999999999999999999999999.999999999' AS DECIMAL(38,9)) AS r, CAST(NULL AS DECIMAL(38,9)) AS s FROM input WHERE i > CAST(1 AS DECIMAL(38,0))",
            expected_sql: "SELECT NUMERIC '99999999999999999999999999999.999999999' AS r, CAST(NULL AS NUMERIC) AS s FROM input WHERE i > BIGNUMERIC '1'",
        },
        ConvertTestCase {
            description: "a filter without an input starts with one row in DuckDB",
            query: "SELECT i IN (SELECT 1 WHERE FALSE) AS r FROM input",
            expected_sql: "SELECT i IN (SELECT 1 FROM (SELECT 1) WHERE FALSE) AS r FROM input",
        },
        ConvertTestCase {
            description: "an omitted scale defaults to zero and an explicit scale survives",
            query: "SELECT CAST(1.23 AS DECIMAL(8)) AS r, CAST(1.23 AS DECIMAL(8,2)) AS s FROM input",
            expected_sql: "SELECT NUMERIC '1' AS r, NUMERIC '1.23' AS s FROM input",
        },
        ConvertTestCase {
            description: "negated integer zero remains a valid decimal scale",
            query: "SELECT CAST(1 AS DECIMAL(8,-0)) AS r FROM input",
            expected_sql: "SELECT NUMERIC '1' AS r FROM input",
        },
        ConvertTestCase {
            description: "equi_width_bins over known integers folds to DuckDB's boundaries, each integer",
            query: "SELECT equi_width_bins(1, 100, 7, false) AS r FROM input",
            expected_sql: "SELECT [15, 29, 43, 57, 71, 85, 100] AS r FROM input",
        },
        ConvertTestCase {
            description: "equi_width_bins with nice rounding takes a nice step and may end past max",
            query: "SELECT equi_width_bins(0, 101, 5, true) AS r FROM input",
            expected_sql: "SELECT [20, 40, 60, 80, 100, 120] AS r FROM input",
        },
        ConvertTestCase {
            description: "TRY of a cast reads as TRY_CAST",
            query: "SELECT TRY(CAST(b AS INTEGER)) AS r FROM input",
            expected_sql: "SELECT IF(b NOT BETWEEN -2147483648 AND 2147483647, NULL, b) AS r FROM input",
        },
        ConvertTestCase {
            description: "TRY of a known integer division by zero is NULL",
            query: "SELECT TRY(1 // 0) AS r FROM input",
            expected_sql: "SELECT CAST(NULL AS INT64) AS r FROM input",
        },
        ConvertTestCase {
            description: "TRY of a BIGINT division is SAFE.DIV, NULL for a zero divisor and the one overflowing quotient",
            query: "SELECT TRY(b // b) AS r FROM input",
            expected_sql: "SELECT SAFE.DIV(b, b) AS r FROM input",
        },
        ConvertTestCase {
            description: "regexp_extract of the second of two groups makes the first non-capturing, as BigQuery's REGEXP_EXTRACT returns its one group",
            query: "SELECT regexp_extract(CAST(i AS VARCHAR), '(a)(b)', 2) AS r FROM input",
            expected_sql: "SELECT IFNULL(REGEXP_EXTRACT(CAST(i AS STRING), '(?:a)(b)'), LEFT(CAST(i AS STRING), 0)) AS r FROM input",
        },
        ConvertTestCase {
            description: "regexp_extract of a group past the pattern's groups is empty text, where the parentheses stand in a class",
            query: "SELECT regexp_extract(CAST(i AS VARCHAR), '[[:alpha:]()]', 1) AS r FROM input",
            expected_sql: "SELECT LEFT(CAST(i AS STRING), 0) AS r FROM input",
        },
        ConvertTestCase {
            description: "-2147483648 is a BIGINT, as DuckDB types it, so subtracting 1 fits; -2147483647 - 2 still overflows INTEGER",
            query: "SELECT -2147483648 - 1 AS a, -2147483647 - 2 AS b FROM input",
            expected_sql: "SELECT -2147483649 AS a, ERROR('Integer Overflow in INT32 subtraction') AS b FROM input",
        },
        ConvertTestCase {
            description: "INTEGER addition raises where DuckDB's INT32 overflows, though BigQuery computes in INT64",
            query: "SELECT i + 1 AS r FROM input",
            expected_sql: "SELECT WITH(v AS i + 1, IF(v NOT BETWEEN -2147483648 AND 2147483647, ERROR('Integer Overflow in INT32 addition'), v)) AS r FROM input",
        },
        ConvertTestCase {
            description: "lower of a column raises on the characters the engines lowercase differently",
            query: "SELECT lower(CAST(i AS VARCHAR)) AS r FROM input",
            expected_sql: r"SELECT IF(REGEXP_CONTAINS(CAST(i AS STRING), r'[\x{130}\x{3a3}\x{1c89}\x{a7cb}-\x{a7dc}\x{10d50}-\x{10d65}\x{16ea0}-\x{16eb8}]'), ERROR('DuckDB and BigQuery lowercase this character differently; set case_mapping = true under [allow] in sqlbabel.toml to accept BigQuery\'s result'), LOWER(CAST(i AS STRING))) AS r FROM input",
        },
        ConvertTestCase {
            description: "reverse of a column raises where the text may join a grapheme cluster, and length_grapheme of ASCII text counts characters with no guard",
            query: "SELECT reverse(CAST(i AS VARCHAR)) AS r, length_grapheme('DuckDB') AS s FROM input",
            expected_sql: r"SELECT IF(REGEXP_CONTAINS(CAST(i AS STRING), r'[^\p{L}\p{N}\p{P}\p{S}\p{Z}\p{Cc}\p{Co}]|[\x{1100}-\x{11FF}\x{A960}-\x{A97F}\x{D7B0}-\x{D7FF}\x{1F1E6}-\x{1F1FF}\x{1F3FB}-\x{1F3FF}\x{FF9E}\x{FF9F}\x{E33}\x{EB3}\x{D4E}\x{11000}-\x{11FFF}]'), ERROR('DuckDB counts this text by grapheme clusters, which join characters BigQuery counts apart'), REVERSE(CAST(i AS STRING))) AS r, LENGTH('DuckDB') AS s FROM input",
        },
        ConvertTestCase {
            description: "strip_accents of a column strips marks after NFD and raises on characters added after DuckDB's Unicode; nfc_normalize of known text holding none needs no guard, and of ASCII text is the text",
            query: "SELECT strip_accents(CAST(i AS VARCHAR)) AS r, nfc_normalize('été') AS s, nfc_normalize('DuckDB') AS t FROM input",
            expected_sql: r"SELECT IF(REGEXP_CONTAINS(CAST(i AS STRING), r'[\x{5c8}-\x{5c9}\x{897}\x{b53}-\x{b54}\x{1acf}-\x{1af0}\x{105c9}\x{105d2}\x{105da}\x{105e4}\x{10d69}-\x{10d6d}\x{10ecb}-\x{10ecf}\x{10ef0}-\x{10efc}\x{11382}-\x{11385}\x{1138b}\x{1138e}\x{11390}-\x{11391}\x{113b8}-\x{113c0}\x{113c2}\x{113c5}\x{113c7}-\x{113ca}\x{113cc}-\x{113d0}\x{113d2}\x{113e1}-\x{113e2}\x{11b60}-\x{11b67}\x{11df0}\x{11f5a}\x{1611e}-\x{1612f}\x{16d63}\x{16d67}-\x{16d6a}\x{1d127}-\x{1d128}\x{1d250}-\x{1d252}\x{1d25b}-\x{1d25c}\x{1d25f}\x{1d280}-\x{1d281}\x{1e5ee}-\x{1e5ef}\x{1e6e3}\x{1e6e6}\x{1e6ee}-\x{1e6ef}\x{1e6f5}]'), ERROR('DuckDB\'s Unicode tables predate a character of this text, which BigQuery normalizes'), NORMALIZE(REGEXP_REPLACE(NORMALIZE(CAST(i AS STRING), NFD), r'\pM', ''), NFC)) AS r, NORMALIZE('été', NFC) AS s, 'DuckDB' AS t FROM input",
        },
        ConvertTestCase {
            description: "md5_number_lower reads the digest's last 8 bytes and md5_number_upper its first 8, each little-endian, raising past INT64",
            query: "SELECT md5_number_lower(CAST(i AS VARCHAR)) AS r, md5_number_upper(CAST(i AS VARCHAR)) AS s FROM input",
            expected_sql: r"SELECT WITH(b AS REVERSE(SUBSTR(MD5(CAST(i AS STRING)), 9, 8)), IF(b >= b'\x80', ERROR('Integer Overflow in md5_number_lower'), CAST(CONCAT('0x', TO_HEX(b)) AS INT64))) AS r, WITH(b AS REVERSE(SUBSTR(MD5(CAST(i AS STRING)), 1, 8)), IF(b >= b'\x80', ERROR('Integer Overflow in md5_number_upper'), CAST(CONCAT('0x', TO_HEX(b)) AS INT64))) AS s FROM input",
        },
        ConvertTestCase {
            description: "upper of plain text folds to BigQuery's UPPER, with no guard",
            query: "SELECT upper('DuckDB') AS r FROM input",
            expected_sql: "SELECT UPPER('DuckDB') AS r FROM input",
        },
        ConvertTestCase {
            description: "upper of text holding a sharp s folds to the error",
            query: "SELECT upper('straße') AS r FROM input",
            expected_sql: "SELECT ERROR('DuckDB and BigQuery uppercase this character differently; set case_mapping = true under [allow] in sqlbabel.toml to accept BigQuery\\'s result') AS r FROM input",
        },
        ConvertTestCase {
            description: "known numbers fold to DuckDB's own results: a DOUBLE's text as Python's repr writes it, even, round_even, factorial, shifts and signbit",
            query: "SELECT CAST(12.0 AS DOUBLE)::VARCHAR AS r, CAST(1e16 AS DOUBLE)::VARCHAR AS s, CAST(0.0001 AS DOUBLE)::VARCHAR AS t, CAST(1e-5 AS DOUBLE)::VARCHAR AS u, even(-2.5) AS v, round_even(CAST(2.675 AS DOUBLE), 2) AS w, factorial(20) AS x, 3 << 3 AS y, (-8) >> 1 AS z, signbit(CAST('-0.0' AS DOUBLE)) AS q FROM input",
            expected_sql: "SELECT '12.0' AS r, '1e+16' AS s, '0.0001' AS t, '1e-05' AS u, -4.0 AS v, 2.68 AS w, 2432902008176640000 AS x, 24 AS y, -4 AS z, TRUE AS q FROM input",
        },
        ConvertTestCase {
            description: "a left shift by a known amount raises for a negative value and an overflow of the INTEGER; a right shift is arithmetic, and 0 past the width",
            query: "SELECT i << 2 AS r, b >> 1 AS s, b >> 70 AS t FROM input",
            expected_sql: "SELECT IF(i < 0, ERROR('Out of Range Error: Cannot left-shift negative number'), IF(i > 536870911, ERROR('Out of Range Error: Overflow in left shift'), i << 2)) AS r, IF(b < 0, ~(~b >> 1), b >> 1) AS s, IF(b IS NULL, NULL, 0) AS t FROM input",
        },
        ConvertTestCase {
            description: "least of DOUBLEs skips NaN and keeps the first of tied values, and nullif treats NaN as equal to NaN, as DuckDB does",
            query: "SELECT least(d, CAST(i AS DOUBLE)) AS r, nullif(d, d) AS s FROM input",
            expected_sql: "SELECT WITH(a AS IFNULL(d, CAST(i AS FLOAT64)), b AS IFNULL(CAST(i AS FLOAT64), d), IF(IS_NAN(a) OR b < a, b, a)) AS r, WITH(a AS d, b AS d, IF(a = b OR IS_NAN(a) AND IS_NAN(b), NULL, a)) AS s FROM input",
        },
        ConvertTestCase {
            description: "unicode of empty text is -1, as DuckDB gives it",
            query: "SELECT unicode(CAST(i AS VARCHAR)) AS r FROM input",
            expected_sql: "SELECT IF(CAST(i AS STRING) = '', -1, UNICODE(CAST(i AS STRING))) AS r FROM input",
        },
        ConvertTestCase {
            description: "an overflow of two literals folds to the error",
            query: "SELECT 2147483647::INTEGER + 1 AS r FROM input",
            expected_sql: "SELECT ERROR('Integer Overflow in INT32 addition') AS r FROM input",
        },
        ConvertTestCase {
            description: "/ divides as doubles, so a zero divisor gives an infinity as in DuckDB",
            query: "SELECT i / b AS r FROM input",
            expected_sql: "SELECT IEEE_DIVIDE(CAST(i AS FLOAT64), CAST(b AS FLOAT64)) AS r FROM input",
        },
        ConvertTestCase {
            description: "NaN equals itself, as in DuckDB",
            query: "SELECT d = d AS r FROM input",
            expected_sql: "SELECT d = d OR IS_NAN(d) AND IS_NAN(d) AS r FROM input",
        },
        ConvertTestCase {
            description: "a nullable column orders its NULLs last, as DuckDB does",
            query: "SELECT b AS r FROM input ORDER BY b",
            expected_sql: "SELECT b AS r FROM input ORDER BY b NULLS LAST",
        },
        ConvertTestCase {
            description: "an alias of the input qualifies its columns, and unary plus is the number",
            query: "SELECT +i AS r, x.i AS s FROM input AS x ORDER BY x.ordinal",
            expected_sql: "SELECT i AS r, i AS s FROM input ORDER BY ordinal",
        },
        ConvertTestCase {
            description: "a DOUBLE rounded to tenths scales, rounds and scales back",
            query: "SELECT round(d, 1) AS r FROM input",
            expected_sql: "SELECT ROUND(d * 10.0) / 10.0 AS r FROM input",
        },
        ConvertTestCase {
            description: "the postfix ISNULL is IS NULL",
            query: "SELECT b ISNULL AS r FROM input",
            expected_sql: "SELECT b IS NULL AS r FROM input",
        },
        ConvertTestCase {
            description: "concat skips a NULL argument, as BigQuery's CONCAT does not",
            query: "SELECT concat(CAST(i AS VARCHAR), NULL, 'x') AS r FROM input",
            expected_sql: "SELECT ARRAY_TO_STRING([CAST(i AS STRING), 'x'], '') AS r FROM input",
        },
        ConvertTestCase {
            description: "position(needle IN text) searches the text for the needle",
            query: "SELECT position('5' IN CAST(i AS VARCHAR)) AS r FROM input",
            expected_sql: "SELECT STRPOS(CAST(i AS STRING), '5') AS r FROM input",
        },
        ConvertTestCase {
            description: "a negative left count keeps all but that many characters, where BigQuery raises",
            query: "SELECT left(CAST(i AS VARCHAR), -2) AS r FROM input",
            expected_sql: "SELECT LEFT(CAST(i AS STRING), GREATEST(LENGTH(CAST(i AS STRING)) - 2, 0)) AS r FROM input",
        },
        ConvertTestCase {
            description: "substr from 0 takes one character fewer, as DuckDB's window starts before the string",
            query: "SELECT substr(CAST(i AS VARCHAR), 0, 3) AS r FROM input",
            expected_sql: "SELECT SUBSTR(CAST(i AS STRING), 1, 2) AS r FROM input",
        },
        ConvertTestCase {
            description: "a negative substring length takes the characters before the start",
            query: "SELECT substring(CAST(i AS VARCHAR), 4, -2) AS r FROM input",
            expected_sql: "SELECT SUBSTR(CAST(i AS STRING), 2, 2) AS r FROM input",
        },
        ConvertTestCase {
            description: "split_part past the last part is empty text, where BigQuery's SAFE_ORDINAL gives NULL",
            query: "SELECT split_part(CAST(i AS VARCHAR), ',', -5) AS r FROM input",
            expected_sql: "SELECT IFNULL(ARRAY_REVERSE(SPLIT(CAST(i AS STRING), ','))[SAFE_ORDINAL(5)], LEFT(CAST(i AS STRING), 0)) AS r FROM input",
        },
        ConvertTestCase {
            description: "string_split of empty text by an empty separator is no part, where BigQuery's SPLIT gives one empty part",
            query: "SELECT string_split(CAST(i AS VARCHAR), '') AS r FROM input",
            expected_sql: "SELECT IFNULL(IF(CAST(i AS STRING) = '', ARRAY<STRING>[], SPLIT(CAST(i AS STRING), '')), ERROR('BigQuery returns a NULL array as an empty one, so a NULL list cannot be returned')) AS r FROM input",
        },
        ConvertTestCase {
            description: "translate keeps only the first mapping of a character listed twice, which BigQuery rejects",
            query: "SELECT translate(CAST(i AS VARCHAR), 'aab', 'xyz') AS r FROM input",
            expected_sql: "SELECT TRANSLATE(CAST(i AS STRING), 'ab', 'xz') AS r FROM input",
        },
        ConvertTestCase {
            description: "repeat known to pass DuckDB's 4 GB limit folds to DuckDB's own Out of Range error",
            query: "SELECT repeat('abc', 2000000000) AS r FROM input",
            expected_sql: "SELECT ERROR('Out of Range Error: Cannot create a string of size: \\'6000000000\\', the maximum supported string size is: \\'4294967295\\'') AS r FROM input",
        },
        ConvertTestCase {
            description: "hex of a negative integer literal folds to its 64-bit two's complement",
            query: "SELECT hex(-7) AS r FROM input",
            expected_sql: "SELECT 'FFFFFFFFFFFFFFF9' AS r FROM input",
        },
        ConvertTestCase {
            description: "hex of an integer column writes a negative one's two halves, as BigQuery's FORMAT signs it",
            query: "SELECT hex(i) AS r FROM input",
            expected_sql: "SELECT IF(i < 0, FORMAT('%08X%08X', i >> 32, i & 0xFFFFFFFF), FORMAT('%X', i)) AS r FROM input",
        },
        ConvertTestCase {
            description: "to_hex of text is its bytes in uppercase",
            query: "SELECT to_hex(CAST(i AS VARCHAR)) AS r FROM input",
            expected_sql: "SELECT UPPER(TO_HEX(CAST(CAST(i AS STRING) AS BYTES))) AS r FROM input",
        },
        ConvertTestCase {
            description: "from_base64 of valid literal text needs no guard",
            query: "SELECT from_base64('YWJj') AS r FROM input",
            expected_sql: "SELECT FROM_BASE64('YWJj') AS r FROM input",
        },
        ConvertTestCase {
            description: "from_base64 of unpadded literal text folds to DuckDB's error, where BigQuery decodes it",
            query: "SELECT from_base64('YWJ') AS r FROM input",
            expected_sql: "SELECT ERROR('Conversion Error: Could not decode string as base64') AS r FROM input",
        },
        ConvertTestCase {
            description: "from_base64 of a column raises where DuckDB rejects the text, and a NULL one stays NULL",
            query: "SELECT from_base64(CAST(i AS VARCHAR)) AS r FROM input",
            expected_sql: r"SELECT IF(NOT REGEXP_CONTAINS(CAST(i AS STRING), r'\A(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?\z'), ERROR('Conversion Error: Could not decode string as base64'), FROM_BASE64(CAST(i AS STRING))) AS r FROM input",
        },
        ConvertTestCase {
            description: "regexp_escape escapes what RE2 quotes: every ASCII character but letters, digits and _, and NUL as \\x00",
            query: "SELECT regexp_escape(CAST(i AS VARCHAR)) AS r FROM input",
            expected_sql: r"SELECT REPLACE(REGEXP_REPLACE(CAST(i AS STRING), r'([^0-9A-Za-z_\x{80}-\x{10FFFF}\x00])', r'\\\1'), '\x00', r'\x00') AS r FROM input",
        },
        ConvertTestCase {
            description: "a cast of a JSON literal keeps its text, even a spelling only DuckDB reads",
            query: "SELECT CAST(' [1, 2,] ' AS JSON) AS r FROM input",
            expected_sql: "SELECT ' [1, 2,] ' AS r FROM input",
        },
        ConvertTestCase {
            description: "a cast of text to JSON raises DuckDB's error where neither engine reads it, and the guard's where only DuckDB may",
            query: "SELECT CAST(CAST(i AS VARCHAR) AS JSON) AS r FROM input",
            expected_sql: r"SELECT IF(CAST(i AS STRING) IS NULL OR SAFE.PARSE_JSON(CAST(i AS STRING), wide_number_mode => 'round') IS NOT NULL, CAST(i AS STRING), ERROR(IF(REGEXP_CONTAINS(CAST(i AS STRING), r'(?i),\s*[\]}]|\b(?:nan|inf|infinity)\b|\de\+?0*[1-9]\d{2,}|\d{210}|(?:[\[{][^\[{]*){501}'), 'BigQuery cannot parse this JSON, which DuckDB reads: it holds a trailing comma, NaN, Infinity, a number past the double range or nesting past 500 levels', 'Conversion Error: Malformed JSON'))) AS r FROM input",
        },
        ConvertTestCase {
            description: "json_valid of literal text folds, true for a spelling only DuckDB reads",
            query: "SELECT json_valid('{\"a\": NaN}') AS r, json_valid('[1 2]') AS s FROM input",
            expected_sql: "SELECT TRUE AS r, FALSE AS s FROM input",
        },
        ConvertTestCase {
            description: "json_exists of a literal only DuckDB reads folds to the guard's error",
            query: "SELECT json_exists(CAST('{\"a\": 1e400}' AS JSON), '$.a') AS r FROM input",
            expected_sql: "SELECT ERROR('BigQuery cannot parse this JSON, which DuckDB reads: it holds a trailing comma, NaN, Infinity, a number past the double range or nesting past 500 levels') AS r FROM input",
        },
        ConvertTestCase {
            description: "json_array_length is 0 for a value other than an array, NULL where the path names none",
            query: "SELECT json_array_length(CAST('{\"b\": [1, 2]}' AS JSON), 'b') AS r FROM input",
            expected_sql: "SELECT IFNULL(ARRAY_LENGTH(JSON_QUERY_ARRAY(JSON_QUERY(PARSE_JSON('{\"b\": [1, 2]}', wide_number_mode => 'round'), '$.b'))), IF(JSON_QUERY(PARSE_JSON('{\"b\": [1, 2]}', wide_number_mode => 'round'), '$.b') IS NULL, NULL, 0)) AS r FROM input",
        },
        ConvertTestCase {
            description: "a JSON path reads an index only from an array and an all-digit key only from an object, which BigQuery's paths would also read from the other",
            query: r#"SELECT j -> '$.b[0]' AS r, json_exists(j, '$.b."0"') AS s, json_array_length(j, '$[1]') AS t, json_type(j, '$.b.0') AS u FROM (SELECT CAST(CAST(i AS VARCHAR) AS JSON) AS j FROM input)"#,
            expected_sql: r#"SELECT IF(JSON_TYPE(JSON_QUERY(PARSE_JSON(j, wide_number_mode => 'round'), '$.b')) = 'array', IF(REGEXP_CONTAINS(j, r'(?:^|[^\\])(?:\\\\)*\\u[dD][89a-fA-F]'), ERROR('BigQuery reads an escaped surrogate in this JSON as a replacement character, where DuckDB reads the character a pair escapes and rejects a lone one'), WITH(q AS IFNULL(JSON_QUERY(IF(j IS NULL OR PARSE_JSON(j, wide_number_mode => 'round') IS NOT NULL, j, NULL), '$.b[0]'), IF(JSON_QUERY(PARSE_JSON(j, wide_number_mode => 'round'), '$.b[0]') IS NULL, NULL, 'null')), IF(q IS NULL, NULL, ARRAY_TO_STRING(ARRAY(SELECT CASE WHEN REGEXP_CONTAINS(p, r'^-?[0-9]') THEN WITH(t AS p, x AS SAFE_CAST(t AS FLOAT64), g AS CAST(ABS(x) AS STRING), i AS REGEXP_EXTRACT(g, r'^([0-9]+)'), f AS IFNULL(REGEXP_EXTRACT(g, r'\.([0-9]+)'), ''), d AS RTRIM(LTRIM(CONCAT(i, f), '0'), '0'), e AS LENGTH(i) - 1 - (LENGTH(CONCAT(i, f)) - LENGTH(LTRIM(CONCAT(i, f), '0'))) + IFNULL(CAST(REGEXP_EXTRACT(g, r'e([+-][0-9]+)') AS INT64), 0), CASE WHEN NOT REGEXP_CONTAINS(t, r'[.eE]') THEN IF(t = '-0', '0', t) WHEN x = 0 THEN IF(STARTS_WITH(t, '-'), '-0.0', '0.0') WHEN ABS(x) < 2.2250738585072014e-308 OR LENGTH(d) = 16 OR LENGTH(d) = 17 AND (CAST(CONCAT(SUBSTR(d, 1, 16), 'e', e - 15) AS FLOAT64) = ABS(x) OR CAST(CONCAT(CAST(CAST(SUBSTR(d, 1, 16) AS INT64) + 1 AS STRING), 'e', e - 15) AS FLOAT64) = ABS(x)) THEN ERROR('DuckDB prints this JSON number in a form BigQuery cannot write: its shortest form has 16 significant digits or it is below 2.2e-308; set json_number_text = true under [allow] in sqlbabel.toml to keep the number as stored') WHEN e BETWEEN -6 AND 20 THEN CONCAT(IF(x < 0, '-', ''), IF(e >= 0, CONCAT(RPAD(SUBSTR(d, 1, e + 1), e + 1, '0'), '.', IFNULL(NULLIF(SUBSTR(d, e + 2), ''), '0')), CONCAT('0.', REPEAT('0', -e - 1), d))) ELSE CONCAT(IF(x < 0, '-', ''), SUBSTR(d, 1, 1), IF(LENGTH(d) > 1, CONCAT('.', SUBSTR(d, 2)), ''), 'e', e) END) WHEN STARTS_WITH(p, '"') AND STRPOS(p, r'\u') > 0 THEN ARRAY_TO_STRING(ARRAY(SELECT IF(STARTS_WITH(s, r'\u'), IF(s IN (r'\u2028', r'\u2029'), CODE_POINTS_TO_STRING([IF(s = r'\u2028', 8232, 8233)]), CONCAT(r'\u', UPPER(SUBSTR(s, 3)))), s) FROM UNNEST(REGEXP_EXTRACT_ALL(p, r'\\u[0-9a-fA-F]{4}|\\.|[^\\]+')) AS s WITH OFFSET AS m ORDER BY m), '') ELSE p END FROM UNNEST(REGEXP_EXTRACT_ALL(q, r'"(?:[^"\\]|\\.)*"|-?[0-9][0-9.eE+-]*|[^"0-9-]+')) AS p WITH OFFSET AS k ORDER BY k), '')))), NULL) AS r, IF(j IS NULL, NULL, IFNULL(JSON_TYPE(JSON_QUERY(PARSE_JSON(j, wide_number_mode => 'round'), '$.b')) = 'object', FALSE) AND JSON_QUERY(PARSE_JSON(j, wide_number_mode => 'round'), '$.b."0"') IS NOT NULL) AS s, IF(JSON_TYPE(PARSE_JSON(j, wide_number_mode => 'round')) = 'array', IFNULL(ARRAY_LENGTH(JSON_QUERY_ARRAY(JSON_QUERY(PARSE_JSON(j, wide_number_mode => 'round'), '$[1]'))), IF(JSON_QUERY(PARSE_JSON(j, wide_number_mode => 'round'), '$[1]') IS NULL, NULL, 0)), NULL) AS t, IF(JSON_TYPE(JSON_QUERY(PARSE_JSON(j, wide_number_mode => 'round'), '$.b')) = 'object', CASE JSON_TYPE(JSON_QUERY(PARSE_JSON(j, wide_number_mode => 'round'), '$.b.0')) WHEN 'number' THEN CASE WHEN REGEXP_CONTAINS(JSON_QUERY(j, '$.b.0'), r'[.eE]') THEN 'DOUBLE' WHEN STARTS_WITH(JSON_QUERY(j, '$.b.0'), '-') THEN IF(SAFE_CAST(JSON_QUERY(j, '$.b.0') AS INT64) IS NULL, 'DOUBLE', 'BIGINT') WHEN SAFE_CAST(JSON_QUERY(j, '$.b.0') AS BIGNUMERIC) <= BIGNUMERIC '18446744073709551615' THEN 'UBIGINT' ELSE 'DOUBLE' END WHEN 'string' THEN 'VARCHAR' ELSE UPPER(JSON_TYPE(JSON_QUERY(PARSE_JSON(j, wide_number_mode => 'round'), '$.b.0'))) END, NULL) AS u FROM (SELECT IF(CAST(i AS STRING) IS NULL OR SAFE.PARSE_JSON(CAST(i AS STRING), wide_number_mode => 'round') IS NOT NULL, CAST(i AS STRING), ERROR(IF(REGEXP_CONTAINS(CAST(i AS STRING), r'(?i),\s*[\]}]|\b(?:nan|inf|infinity)\b|\de\+?0*[1-9]\d{2,}|\d{210}|(?:[\[{][^\[{]*){501}'), 'BigQuery cannot parse this JSON, which DuckDB reads: it holds a trailing comma, NaN, Infinity, a number past the double range or nesting past 500 levels', 'Conversion Error: Malformed JSON'))) AS j FROM input)"#,
        },
        ConvertTestCase {
            description: "a real in a JSON literal folds to DuckDB's shortest round-trip digits, 16 of them included",
            query: r#"SELECT CAST('{"a": 0.30000000000000001}' AS JSON) ->> '$.a' AS r, CAST('[3.14159265358979323846, 12345678901234567.0]' AS JSON) ->> '$[1]' AS s, json_value(CAST('[3.14159265358979323846]' AS JSON), '$[0]') AS t FROM input"#,
            expected_sql: r#"SELECT '0.3' AS r, '12345678901234568.0' AS s, '3.141592653589793' AS t FROM input"#,
        },
        ConvertTestCase {
            description: "an integer in a JSON literal keeps its digits, -0 aside, and a whole real gets .0",
            query: r#"SELECT CAST('[-0, 18446744073709551616, 1E2, -0.0]' AS JSON) ->> '$[0]' AS r, CAST('[18446744073709551616]' AS JSON) ->> '$[0]' AS s, CAST('[1E2]' AS JSON) ->> '$[0]' AS t, CAST('[-0.0]' AS JSON) ->> '$[0]' AS u FROM input"#,
            expected_sql: r#"SELECT '0' AS r, '18446744073709551616' AS s, '100.0' AS t, '-0.0' AS u FROM input"#,
        },
        ConvertTestCase {
            description: "a JSON subtree folds minified with its numbers re-printed, fixed from 1e-6 to below 1e21; a JSON null read as JSON is null",
            query: r#"SELECT CAST('{"o": {"k": [10.50, 1e21, 1.5e-7, 0.000001, "x", true, null]}, "n": null}' AS JSON) -> '$.o' AS r, (CAST('{"n": null}' AS JSON) -> '$.n')::VARCHAR AS s, CAST('{"n": null}' AS JSON) ->> 'n' AS t, json_value(CAST('{"o": [1]}' AS JSON), '$.o') AS u, CAST('{"a": 1}' AS JSON) ->> '$.b' AS v FROM input"#,
            expected_sql: r#"SELECT '{"k":[10.5,1e21,1.5e-7,0.000001,"x",true,null]}' AS r, 'null' AS s, CAST(NULL AS STRING) AS t, CAST(NULL AS STRING) AS u, CAST(NULL AS STRING) AS v FROM input"#,
        },
        ConvertTestCase {
            description: "a JSON literal's number cast to DECIMAL rounds the text DuckDB prints",
            query: r#"SELECT CAST(CAST('{"a": 2.675}' AS JSON) ->> '$.a' AS DECIMAL(10, 2)) AS r, CAST(CAST('{"a": 2.50}' AS JSON) -> '$.a' AS DOUBLE) AS s FROM input"#,
            expected_sql: r#"SELECT NUMERIC '2.68' AS r, 2.5 AS s FROM input"#,
        },
        ConvertTestCase {
            description: "a read of a JSON literal escaping a surrogate folds to the guard's error, where BigQuery reads a replacement character",
            query: r#"SELECT CAST('{"s": "\ud83d\ude00"}' AS JSON) ->> '$.s' AS r FROM input"#,
            expected_sql: "SELECT ERROR('BigQuery reads an escaped surrogate in this JSON as a replacement character, where DuckDB reads the character a pair escapes and rejects a lone one') AS r FROM input",
        },
        ConvertTestCase {
            description: "one-argument trim strips spaces only, where BigQuery's strips all whitespace",
            query: "SELECT trim(CAST(i AS VARCHAR)) AS r FROM input",
            expected_sql: "SELECT TRIM(CAST(i AS STRING), ' ') AS r FROM input",
        },
        ConvertTestCase {
            description: "a LIKE pattern's backslash is literal, as DuckDB has no default escape",
            query: r"SELECT CAST(i AS VARCHAR) LIKE 'a\b%' AS r FROM input",
            expected_sql: r"SELECT CAST(i AS STRING) LIKE 'a\\\\b%' AS r FROM input",
        },
        ConvertTestCase {
            description: "an ESCAPE character becomes BigQuery's backslash",
            query: "SELECT CAST(i AS VARCHAR) LIKE 'a$%' ESCAPE '$' AS r FROM input",
            expected_sql: r"SELECT CAST(i AS STRING) LIKE 'a\\%' AS r FROM input",
        },
        ConvertTestCase {
            description: "a pattern known only when it runs doubles its backslashes",
            query: "SELECT 'abc' NOT LIKE CAST(i AS VARCHAR) AS r FROM input",
            expected_sql: r"SELECT 'abc' NOT LIKE REPLACE(CAST(i AS STRING), '\\', '\\\\') AS r FROM input",
        },
        ConvertTestCase {
            description: "GLOB matches bytes, as DuckDB's ? and * do, and [!b] negates",
            query: "SELECT CAST(i AS VARCHAR) GLOB 'a?[!b]*' AS r FROM input",
            expected_sql: r"SELECT REGEXP_CONTAINS(CAST(CAST(i AS STRING) AS BYTES), rb'\Aa(?s:.)[^b](?s:.*)\z') AS r FROM input",
        },
        ConvertTestCase {
            description: "regexp_replace without g replaces the first match, its groups moved past the prefix",
            query: r"SELECT regexp_replace(CAST(i AS VARCHAR), '(b)c', '\1') AS r FROM input",
            expected_sql: r"SELECT REGEXP_REPLACE(CAST(i AS STRING), r'\A(?s:(.*?))((b)c)', r'\1\3') AS r FROM input",
        },
        ConvertTestCase {
            description: "regexp_replace with g replaces every match, as BigQuery's REGEXP_REPLACE does",
            query: "SELECT regexp_replace(CAST(i AS VARCHAR), 'b', 'X', 'g') AS r FROM input",
            expected_sql: "SELECT REGEXP_REPLACE(CAST(i AS STRING), 'b', 'X') AS r FROM input",
        },
        ConvertTestCase {
            description: "a full match anchors the pattern at both ends",
            query: "SELECT regexp_full_match(CAST(i AS VARCHAR), 'a|b') AS r FROM input",
            expected_sql: r"SELECT REGEXP_CONTAINS(CAST(i AS STRING), r'\A(?:a|b)\z') AS r FROM input",
        },
        ConvertTestCase {
            description: "~* ignores case",
            query: "SELECT CAST(i AS VARCHAR) ~* 'b' AS r FROM input",
            expected_sql: "SELECT REGEXP_CONTAINS(CAST(i AS STRING), '(?i)b') AS r FROM input",
        },
        ConvertTestCase {
            description: "regexp_extract gives empty text where nothing matches, where BigQuery gives NULL",
            query: "SELECT regexp_extract(CAST(i AS VARCHAR), 'b') AS r FROM input",
            expected_sql: "SELECT IFNULL(REGEXP_EXTRACT(CAST(i AS STRING), 'b'), LEFT(CAST(i AS STRING), 0)) AS r FROM input",
        },
        ConvertTestCase {
            description: "a text slice is 1-based and inclusive",
            query: "SELECT CAST(i AS VARCHAR)[2:4] AS r FROM input",
            expected_sql: "SELECT SUBSTR(CAST(i AS STRING), 2, 3) AS r FROM input",
        },
        ConvertTestCase {
            description: "a slice of the last characters counts from the end",
            query: "SELECT CAST(i AS VARCHAR)[-3:-1] AS r FROM input",
            expected_sql: "SELECT RIGHT(CAST(i AS STRING), 3) AS r FROM input",
        },
        ConvertTestCase {
            description: "a negative subscript past the start is empty text, where BigQuery's SUBSTR would clamp it",
            query: "SELECT CAST(i AS VARCHAR)[-2] AS r FROM input",
            expected_sql: "SELECT IF(LENGTH(CAST(i AS STRING)) < 2, '', SUBSTR(CAST(i AS STRING), -2, 1)) AS r FROM input",
        },
        ConvertTestCase {
            description: "a tagged dollar string is its body as text",
            query: "SELECT $tag$a$b$tag$ AS r FROM input",
            expected_sql: "SELECT 'a$b' AS r FROM input",
        },
        ConvertTestCase {
            description: "known bits, bases and byte sizes fold: unbin pads the first byte, sizes truncate their decimal",
            query: "SELECT unbin('101010101') AS a, bin(-7) AS b, to_base(255, 16, 4) AS c, format_bytes(1048575) AS d, formatReadableDecimalSize(1995) AS e FROM input",
            expected_sql: r"SELECT b'\x01U' AS a, '1111111111111111111111111111111111111111111111111111111111111001' AS b, '00FF' AS c, '1023.9 KiB' AS d, '1.9 kB' AS e FROM input",
        },
        ConvertTestCase {
            description: "printf of text and integers is FORMAT with the same specifiers",
            query: "SELECT printf('%s=%5d%%|%-5d|%+05d', CAST(i AS VARCHAR), i, i, i) AS r FROM input",
            expected_sql: "SELECT FORMAT('%s=%5d%%|%-5d|%+05d', CAST(i AS STRING), i, i, i) AS r FROM input",
        },
        ConvertTestCase {
            description: "format's numbered fields repeat their values, text aligns left and integers right",
            query: "SELECT format('{1}{0:>4}|{1:4}|{0:+05}', i, CAST(i AS VARCHAR)) AS r FROM input",
            expected_sql: "SELECT FORMAT('%s%4d|%-4s|%+05d', CAST(i AS STRING), i, CAST(i AS STRING), i) AS r FROM input",
        },
        ConvertTestCase {
            description: "to_base in octal is FORMAT's, raising DuckDB's error on a negative number",
            query: "SELECT to_base(i, 8) AS r FROM input",
            expected_sql: r"SELECT CASE WHEN i < 0 THEN ERROR('Invalid Input Error: \'to_base\' number must be greater than or equal to 0') ELSE FORMAT('%o', i) END AS r FROM input",
        },
        ConvertTestCase {
            description: "a known bad radix raises only once the number DuckDB checks first passes",
            query: "SELECT to_base(i, 37) AS r FROM input",
            expected_sql: r"SELECT CASE WHEN i IS NULL THEN CAST(NULL AS STRING) WHEN i < 0 THEN ERROR('Invalid Input Error: \'to_base\' number must be greater than or equal to 0') ELSE ERROR('Invalid Input Error: \'to_base\' radix must be between 2 and 36') END AS r FROM input",
        },
        ConvertTestCase {
            description: "a known bad radix returns NULL where the length DuckDB reads is NULL",
            query: "SELECT to_base(5, 1, i) AS r FROM input",
            expected_sql: r"SELECT CASE WHEN i IS NULL THEN CAST(NULL AS STRING) ELSE ERROR('Invalid Input Error: \'to_base\' radix must be between 2 and 36') END AS r FROM input",
        },
        ConvertTestCase {
            description: "a NULL number skips the radix check, and a NULL radix the number's",
            query: "SELECT to_base(i, ordinal) AS r FROM input",
            expected_sql: r"SELECT CASE WHEN i IS NULL OR ordinal IS NULL THEN NULL WHEN i < 0 THEN ERROR('Invalid Input Error: \'to_base\' number must be greater than or equal to 0') WHEN ordinal NOT BETWEEN 2 AND 36 THEN ERROR('Invalid Input Error: \'to_base\' radix must be between 2 and 36') ELSE (SELECT STRING_AGG(SUBSTR('0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ', CAST(MOD(DIV(a.x, p), a.r) AS INT64) + 1, 1), '' ORDER BY e DESC) FROM UNNEST([STRUCT(i AS x, ordinal AS r)]) AS a, UNNEST(GENERATE_ARRAY(0, 63)) AS e, UNNEST([SAFE.POW(CAST(a.r AS BIGNUMERIC), e)]) AS p WHERE e = 0 OR p <= a.x) END AS r FROM input",
        },
        ConvertTestCase {
            description: "isodow counts Monday as 1 and Sunday as 7, from BigQuery's Sunday-first DAYOFWEEK",
            query: "SELECT isodow(DATE '2016-07-31') AS r FROM input",
            expected_sql: "SELECT MOD(EXTRACT(DAYOFWEEK FROM DATE '2016-07-31') + 5, 7) + 1 AS r FROM input",
        },
        ConvertTestCase {
            description: "a date plus an integer adds days",
            query: "SELECT DATE '2016-07-30' + i AS r FROM input",
            expected_sql: "SELECT DATE_ADD(DATE '2016-07-30', INTERVAL i DAY) AS r FROM input",
        },
        ConvertTestCase {
            description: "interval text keeps each part's own sign",
            query: "SELECT INTERVAL '1 day -25:00:00' AS r FROM input",
            expected_sql: "SELECT INTERVAL '0-0 1 -25:0:0' YEAR TO SECOND AS r FROM input",
        },
        ConvertTestCase {
            description: "normalized_interval rounds down, so a negative microsecond borrows a month and a day",
            query: "SELECT normalized_interval(INTERVAL '-0.000001 seconds') AS r FROM input",
            expected_sql: "SELECT INTERVAL '-0-1 29 23:59:59.999999' YEAR TO SECOND AS r FROM input",
        },
        ConvertTestCase {
            description: "to_seconds rounds half to even, as DuckDB does",
            query: "SELECT to_seconds(0.0000025) AS r FROM input",
            expected_sql: "SELECT INTERVAL 2 MICROSECOND AS r FROM input",
        },
        ConvertTestCase {
            description: "an interval of 10,000 years is BigQuery's largest",
            query: "SELECT INTERVAL '120000 months' AS r FROM input",
            expected_sql: "SELECT INTERVAL 10000 YEAR AS r FROM input",
        },
        ConvertTestCase {
            description: "an interval one month past 10,000 years folds to the range guard",
            query: "SELECT INTERVAL '120001 months' AS r FROM input",
            expected_sql: "SELECT CAST(ERROR('BigQuery holds no date, time or interval outside its range, which DuckDB returns here: an infinity, a year outside 1 to 9999, 24:00:00 or an interval past 10,000 years') AS INTERVAL) AS r FROM input",
        },
        ConvertTestCase {
            description: "an infinite date folds to the range guard",
            query: "SELECT DATE 'infinity' AS r FROM input",
            expected_sql: "SELECT CAST(ERROR('BigQuery holds no date, time or interval outside its range, which DuckDB returns here: an infinity, a year outside 1 to 9999, 24:00:00 or an interval past 10,000 years') AS DATE) AS r FROM input",
        },
        ConvertTestCase {
            description: "a nanosecond timestamp with digits below a microsecond folds to the guard",
            query: "SELECT TIMESTAMP_NS '2016-07-30 12:34:56.123456789' AS r FROM input",
            expected_sql: "SELECT DATETIME(CAST(ERROR('BigQuery holds no time finer than a microsecond, and this DuckDB nanosecond value has digits below one') AS TIMESTAMP)) AS r FROM input",
        },
        ConvertTestCase {
            description: "a nanosecond timestamp whose digits below a microsecond are zero is its DATETIME",
            query: "SELECT TIMESTAMP_NS '2016-07-30 12:34:56.123456000' AS r FROM input",
            expected_sql: "SELECT DATETIME '2016-07-30 12:34:56.123456' AS r FROM input",
        },
        ConvertTestCase {
            description: "BigQuery must not return a timestamp past DuckDB's last nanosecond",
            query: "SELECT TIMESTAMP_NS '2262-04-11 23:47:16.854776' AS r FROM input",
            expected_sql: "SELECT WITH(ns_value AS DATETIME '2262-04-11 23:47:16.854776', IF(ns_value NOT BETWEEN DATETIME '1677-09-21 00:12:43.145225' AND DATETIME '2262-04-11 23:47:16.854775', DATETIME(CAST(ERROR('Timestamp outside the nanosecond range') AS TIMESTAMP)), ns_value)) AS r FROM input",
        },
        ConvertTestCase {
            description: "a timestamp with a half-hour offset keeps it",
            query: "SELECT TIMESTAMPTZ '2016-07-30 12:34:56+0530' AS r FROM input",
            expected_sql: "SELECT TIMESTAMP '2016-07-30 12:34:56+05:30' AS r FROM input",
        },
        ConvertTestCase {
            description: "a time plus an interval drops its days, as DuckDB's clock wraps",
            query: "SELECT TIME '12:00:00' + INTERVAL '1 day 1 hour' AS r FROM input",
            expected_sql: "SELECT TIME_ADD(TIME '12:00:00', INTERVAL 1 HOUR) AS r FROM input",
        },
        ConvertTestCase {
            description: "the zone of a timestamp is 0 in UTC, reading the value so its guard still raises",
            query: "SELECT timezone(TIMESTAMPTZ '2016-07-30 12:34:56+02') AS r FROM input",
            expected_sql: "SELECT UNIX_MICROS(TIMESTAMP '2016-07-30 12:34:56+02:00') * 0 AS r FROM input",
        },
        ConvertTestCase {
            description: "a wall time in a named zone reads a repeated time as its later instant, looking 25 hours on to cover the longest repeat",
            query: "SELECT TIMESTAMP '2016-11-06 01:30:00' AT TIME ZONE 'America/New_York' AS r FROM input",
            expected_sql: "SELECT WITH(d AS DATETIME '2016-11-06 01:30:00', z AS 'America/New_York', t AS TIMESTAMP(d, z), u AS TIMESTAMP_ADD(LEAST(t, TIMESTAMP '9999-12-30 00:00:00+00'), INTERVAL 25 HOUR), later AS TIMESTAMP_SUB(TIMESTAMP(d), INTERVAL DATETIME_DIFF(DATETIME(u, z), DATETIME(u), SECOND) SECOND), IF(DATETIME(later, z) = d, later, t)) AS r FROM input",
        },
        ConvertTestCase {
            description: "a wall time at the literal zone UTC is plain BigQuery, with no lookup",
            query: "SELECT timezone('UTC', TIMESTAMP '2016-11-06 01:30:00') AS r FROM input",
            expected_sql: "SELECT TIMESTAMP(DATETIME '2016-11-06 01:30:00') AS r FROM input",
        },
        ConvertTestCase {
            description: "a zone named at run time raises on any name but UTC and Area/Place",
            query: "SELECT timezone(CAST(i AS VARCHAR), TIMESTAMPTZ '2016-07-30 12:34:56+00') AS r FROM input",
            expected_sql: "SELECT DATETIME(TIMESTAMP '2016-07-30 12:34:56+00:00', IF(NOT REGEXP_CONTAINS(CAST(i AS STRING), r'^(UTC|[A-Z][a-z]+(/[A-Z][A-Za-z_]+)+)$'), ERROR('Invalid time zone: BigQuery reads only UTC and Area/Place names as DuckDB does, and DuckDB may read this one otherwise'), CAST(i AS STRING))) AS r FROM input",
        },
        ConvertTestCase {
            description: "time_bucket of a width known only at run time buckets by its microseconds or its months, NULL for a NULL width, and raises on any other width as DuckDB does",
            query: "SELECT time_bucket(INTERVAL (b) DAY, DATE '2016-07-30') AS r FROM input",
            expected_sql: "SELECT WITH(w AS INTERVAL b DAY, m AS 12 * EXTRACT(YEAR FROM w) + EXTRACT(MONTH FROM w), d1 AS EXTRACT(DAY FROM w), p AS EXTRACT(HOUR FROM w) * 3600000000 + EXTRACT(MINUTE FROM w) * 60000000 + EXTRACT(SECOND FROM w) * 1000000 + EXTRACT(MICROSECOND FROM w), u AS d1 * 86400000000 + p, CASE WHEN w IS NULL THEN NULL WHEN m = 0 AND u > 0 THEN DATE(DATETIME_BUCKET(CAST(DATE '2016-07-30' AS DATETIME), INTERVAL u MICROSECOND, DATETIME '2000-01-03 00:00:00')) WHEN m > 0 AND d1 = 0 AND p = 0 THEN DATE_BUCKET(DATE '2016-07-30', INTERVAL m MONTH, DATE '2000-01-01') WHEN m = 0 OR d1 = 0 AND p = 0 THEN CAST(ERROR('Not implemented Error: Period must be greater than 0') AS DATE) ELSE CAST(ERROR('Not implemented Error: Month intervals cannot have day or time component') AS DATE) END) AS r FROM input",
        },
        ConvertTestCase {
            description: "age counts months, then the earlier value's month's days, then the time of day, borrowing as DuckDB does, negative where the first is earlier; its names avoid the fixture's columns",
            query: "SELECT age(TIMESTAMP '2016-03-31 00:00:00', TIMESTAMP '2016-02-29 00:00:00') AS r FROM input",
            expected_sql: "SELECT WITH(hi AS GREATEST(DATETIME '2016-03-31 00:00:00', DATETIME '2016-02-29 00:00:00'), lo AS LEAST(DATETIME '2016-03-31 00:00:00', DATETIME '2016-02-29 00:00:00'), t AS TIME_DIFF(TIME(hi), TIME(lo), MICROSECOND), d1 AS EXTRACT(DAY FROM hi) - EXTRACT(DAY FROM lo) - IF(t < 0, 1, 0), span AS MAKE_INTERVAL(month => DATE_DIFF(DATE(hi), DATE(lo), MONTH) - IF(d1 < 0, 1, 0), day => IF(d1 < 0, d1 + EXTRACT(DAY FROM LAST_DAY(DATE(lo))), d1)) + INTERVAL IF(t < 0, t + 86400000000, t) MICROSECOND, IF(DATETIME '2016-03-31 00:00:00' < DATETIME '2016-02-29 00:00:00', -span, span)) AS r FROM input",
        },
        ConvertTestCase {
            description: "make_time of known fields folds to the time it builds, its last microsecond rounded from the seconds",
            query: "SELECT make_time(23, 59, 59.999999) AS r FROM input",
            expected_sql: "SELECT TIME '23:59:59.999999' AS r FROM input",
        },
        ConvertTestCase {
            description: "make_time rounding up to 24:00:00, which DuckDB returns and BigQuery's TIME cannot hold, folds to the range raise",
            query: "SELECT make_time(23, 59, 59.9999995) AS r FROM input",
            expected_sql: "SELECT TIME(CAST(ERROR('BigQuery holds no date, time or interval outside its range, which DuckDB returns here: an infinity, a year outside 1 to 9999, 24:00:00 or an interval past 10,000 years') AS TIMESTAMP)) AS r FROM input",
        },
        ConvertTestCase {
            description: "make_time of a column hour adds up the day's microseconds once, checking only the field not known, and raises past 24:00:00 as DuckDB does",
            query: "SELECT make_time(i, 30, 15) AS r, make_time(b, 0, 0) AS s FROM input",
            expected_sql: "SELECT WITH(t AS i * 3600000000 + 30 * 60000000 + 15000000, CASE WHEN NOT (i BETWEEN 0 AND 24) OR t > 86400000000 THEN TIME(CAST(ERROR('Out of Range Error: DuckDB holds no time of day past 24:00:00 or with an hour or minute out of range') AS TIMESTAMP)) WHEN t = 86400000000 THEN TIME(CAST(ERROR('BigQuery holds no date, time or interval outside its range, which DuckDB returns here: an infinity, a year outside 1 to 9999, 24:00:00 or an interval past 10,000 years') AS TIMESTAMP)) ELSE TIME_ADD(TIME '00:00:00', INTERVAL t MICROSECOND) END) AS r, WITH(t AS b * 3600000000, CASE WHEN NOT (b BETWEEN 0 AND 24) OR t > 86400000000 THEN TIME(CAST(ERROR('Out of Range Error: DuckDB holds no time of day past 24:00:00 or with an hour or minute out of range') AS TIMESTAMP)) WHEN t = 86400000000 THEN TIME(CAST(ERROR('BigQuery holds no date, time or interval outside its range, which DuckDB returns here: an infinity, a year outside 1 to 9999, 24:00:00 or an interval past 10,000 years') AS TIMESTAMP)) ELSE TIME_ADD(TIME '00:00:00', INTERVAL t MICROSECOND) END) AS s FROM input",
        },
        ConvertTestCase {
            description: "make_time of a known hour out of range raises, NULL where another field is, as DuckDB skips NULLs first",
            query: "SELECT make_time(25, b, 0) AS r FROM input",
            expected_sql: "SELECT IF(b IS NULL, NULL, TIME(CAST(ERROR('Out of Range Error: DuckDB holds no time of day past 24:00:00 or with an hour or minute out of range') AS TIMESTAMP))) AS r FROM input",
        },
        ConvertTestCase {
            description: "strptime of literal text folds to the timestamp it reads",
            query: "SELECT strptime('2016-07-30 12:34:56', '%Y-%m-%d %H:%M:%S') AS r FROM input",
            expected_sql: "SELECT DATETIME '2016-07-30 12:34:56' AS r FROM input",
        },
        ConvertTestCase {
            description: "strptime of literal text fitting the format but no calendar day folds to DuckDB's raise",
            query: "SELECT strptime('2024-02-30 00:00:00', '%Y-%m-%d %H:%M:%S') AS r FROM input",
            expected_sql: "SELECT DATETIME(CAST(ERROR('Out of Range Error: DuckDB reads no date or time in this text, whose fields fit the format but no calendar day') AS TIMESTAMP)) AS r FROM input",
        },
        ConvertTestCase {
            description: "isinf of a finite literal date folds to false",
            query: "SELECT isinf(DATE '2016-07-30') AS r FROM input",
            expected_sql: "SELECT FALSE AS r FROM input",
        },
        ConvertTestCase {
            description: "epoch_ms rounds half away from zero, as DuckDB does, where UNIX_MILLIS floors",
            query: "SELECT epoch_ms(TIMESTAMP '1969-12-31 23:59:59.9995') AS r FROM input",
            expected_sql: "SELECT CAST(ROUND(UNIX_MICROS(TIMESTAMP(DATETIME '1969-12-31 23:59:59.9995')) / NUMERIC '1000') AS INT64) AS r FROM input",
        },
        ConvertTestCase {
            description: "date_diff counts month boundaries crossed",
            query: "SELECT date_diff('month', DATE '2016-01-31', DATE '2016-02-29') AS r FROM input",
            expected_sql: "SELECT DATE_DIFF(DATE '2016-02-29', DATE '2016-01-31', MONTH) AS r FROM input",
        },
        ConvertTestCase {
            description: "time_bucket of months from DuckDB's origin of 2000-01-01, moved by a literal offset, is BigQuery's DATE_BUCKET",
            query: "SELECT time_bucket(INTERVAL 1 MONTH, DATE '2016-07-30', INTERVAL 3 DAY) AS r FROM input",
            expected_sql: "SELECT DATE_BUCKET(DATE '2016-07-30', INTERVAL 1 MONTH, DATE '2000-01-04') AS r FROM input",
        },
        ConvertTestCase {
            description: "CASE with a column beside a known non-zero DOUBLE and a NULL converts, as only one branch may be zero",
            query: "SELECT CASE WHEN d > 1 THEN d WHEN d > 0 THEN CAST('1.5' AS DOUBLE) ELSE NULL END AS r FROM input",
            expected_sql: "SELECT CASE WHEN 1.0 < d OR IS_NAN(d) THEN d WHEN 0.0 < d OR IS_NAN(d) THEN 1.5 ELSE NULL END AS r FROM input",
        },
        ConvertTestCase {
            description: "CASE whose zeros are both the constant 0.0 converts, as merging them keeps their one sign",
            query: "SELECT CASE WHEN d > 0 THEN CAST('0.0' AS DOUBLE) ELSE CAST('0' AS DOUBLE) END AS r FROM input",
            expected_sql: "SELECT CASE WHEN 0.0 < d OR IS_NAN(d) THEN 0.0 ELSE 0.0 END AS r FROM input",
        },
        ConvertTestCase {
            description: "IF of a constant 1.0 beside a column converts, as a known non-zero DOUBLE is no zero",
            query: "SELECT if(d > 0, CAST('1' AS DOUBLE), d) AS r FROM input",
            expected_sql: "SELECT IF(0.0 < d OR IS_NAN(d), 1.0, d) AS r FROM input",
        },
        ConvertTestCase {
            description: "CASE of lists of DOUBLEs holding 0.0 and -0.0 converts, as BigQuery keeps each list's zero sign across branches",
            query: "SELECT CASE WHEN d > 0 THEN [CAST('0.0' AS DOUBLE)] ELSE [CAST('-0.0' AS DOUBLE)] END AS r FROM input",
            expected_sql: "SELECT IFNULL(CASE WHEN 0.0 < d OR IS_NAN(d) THEN [0.0] ELSE [CAST('-0' AS FLOAT64)] END, ERROR('BigQuery returns a NULL array as an empty one, so a NULL list cannot be returned')) AS r FROM input",
        },
        ConvertTestCase {
            description: "a -0.0 computed when the query runs converts, as only a constant's sign is lost when BigQuery plans the query",
            query: "SELECT -(d * 0) AS r FROM input",
            expected_sql: "SELECT -(d * 0.0) AS r FROM input",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: refused: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_invalid_decimal_modifiers_when_converting_then_both_targets_refuse() {
    let test_cases = [
        RefuseTestCase {
            description: "a negative scale is not an omitted scale",
            query: "SELECT CAST(1.23 AS DECIMAL(8,-1)) AS r",
            expected_reason: "custom",
        },
        RefuseTestCase {
            description: "a third modifier is not a scale",
            query: "SELECT CAST(1.23 AS DECIMAL(8,2,2)) AS r",
            expected_reason: "custom",
        },
        RefuseTestCase {
            description: "a negative precision cannot default to eighteen",
            query: "SELECT CAST(1.23 AS DEC(-1)) AS r",
            expected_reason: "custom",
        },
        RefuseTestCase {
            description: "an outer cast cannot hide an extra decimal modifier",
            query: "SELECT CAST(CAST(1.23 AS NUMERIC(8,2,2)) AS VARCHAR) AS r",
            expected_reason: "custom",
        },
    ];
    for test_case in test_cases {
        for refusal in [
            analyze(test_case.query, DuckdbOptions::default()).expect_err("BigQuery refuses"),
            analyze_databricks(test_case.query).expect_err("Databricks refuses"),
        ] {
            assert!(
                refusal.reason.contains(test_case.expected_reason),
                "{}: {}",
                test_case.description,
                refusal.reason
            );
        }
    }
}

#[test]
fn given_an_unused_metric_column_when_inlining_then_setup_errors_are_not_erased() {
    let sql = "SELECT (SELECT COUNT(*) FROM (SELECT t.x AS x FROM t) AS p) AS r";
    let setup = "CREATE TEMP TABLE t AS SELECT 1 AS x, CAST('2020-01-01' AS DATE) AS y UNION ALL SELECT 2, ";
    let test_cases = [
        MetricTestCase {
            description: "the discarded date column has compatible types",
            setup: Some(format!("{setup}CAST(NULL AS DATE)")),
            query: sql.to_owned(),
            expected_sql: Some("SELECT COUNT(*) AS r FROM (SELECT 1 AS x UNION ALL SELECT 2 AS x) AS p"),
        },
        MetricTestCase {
            description: "the discarded column cannot coerce an integer to a date",
            setup: Some(format!("{setup}5")),
            query: sql.to_owned(),
            expected_sql: None,
        },
        MetricTestCase {
            description: "UNION overflows before the replacement cast",
            setup: Some("CREATE TEMP TABLE t AS SELECT * REPLACE (CAST(y AS DECIMAL(20,0)) AS y) FROM (SELECT 1 AS x, 0.49999999999999999999 AS y UNION ALL SELECT 2, 1000000000000000000)".to_owned()),
            query: sql.to_owned(),
            expected_sql: None,
        },
    ];
    for test_case in test_cases {
        let result = closed_query(
            test_case.setup.as_deref().expect("each metric has a setup"),
            &test_case.query,
            Dialect::BigQuery,
        )
        .expect("BigQuery considers each temporary input");
        assert_eq!(
            result.as_ref().ok().map(|program| program.sql.as_str()),
            test_case.expected_sql,
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_duckdb_sql_no_rule_proves_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "json_each of an all-digit member, which BigQuery would also read as an array item",
            query: "SELECT e.value FROM (SELECT CAST(CAST(i AS VARCHAR) AS JSON) AS j FROM input) AS t, json_each(t.j, '$.0') AS e",
            expected_reason: "member whose name is not all digits",
        },
        RefuseTestCase {
            description: "a bare fractional literal has inferred decimal parameters",
            query: "SELECT 0.0000000001 AS r FROM input",
            expected_reason: "allow numeric_result_precision",
        },
        RefuseTestCase {
            description: "the common decimal comparison type cannot hold one whole digit",
            query: "SELECT CAST(0 AS DECIMAL(38,38)) < 1 AS r FROM input",
            expected_reason: "common decimal type",
        },
        RefuseTestCase {
            description: "the value fits but the result scale would change",
            query: "SELECT CAST(1 AS DECIMAL(38,0)) AS r FROM input",
            expected_reason: "NUMERIC results",
        },
        RefuseTestCase {
            description: "a matching first decimal cannot hide a narrower second result",
            query: "SELECT CAST(1 AS DECIMAL(38,9)) AS r, CAST(1 AS DECIMAL(37,9)) AS s FROM input WHERE i > CAST(1 AS DECIMAL(38,0))",
            expected_reason: "precision of result \"s\"",
        },
        RefuseTestCase {
            description: "a list cannot hide a change to the element scale",
            query: "SELECT [CAST(1 AS DECIMAL(38,0))] AS r FROM input",
            expected_reason: "precision of nested fields or elements",
        },
        RefuseTestCase {
            description: "a struct cannot hide a change to the field scale",
            query: "SELECT struct_pack(x:=CAST(1 AS DECIMAL(38,0))) AS r FROM input",
            expected_reason: "precision of nested fields or elements",
        },
        RefuseTestCase {
            description: "a wide decimal predicate cannot establish the time precision",
            query: "SELECT TIME '12:00:00' AS r FROM input WHERE i > CAST(1 AS DECIMAL(38,0))",
            expected_reason: "microsecond precision",
        },
        RefuseTestCase {
            description: "the nullable subquery cannot prove NOT IN preserves rejection",
            query: "SELECT i NOT IN (SELECT CAST(NULL AS DECIMAL(38,0))) AS r FROM input",
            expected_reason: "NOT IN with a wide decimal",
        },
        RefuseTestCase {
            description: "an ordinary comparison cannot use a bare NULL",
            query: "SELECT i = NULL AS r FROM input",
            expected_reason: "literal NULL operand",
        },
        RefuseTestCase {
            description: "a cube cannot be paired with a plain key",
            query: "SELECT i FROM input GROUP BY i, CUBE(b)",
            expected_reason: "only grouping element",
        },
        RefuseTestCase {
            description: "a decimal point cannot be kept in an output name",
            query: r#"SELECT i AS "1.5" FROM input"#,
            expected_reason: "period",
        },
        RefuseTestCase {
            description: "the projected value would shadow the relation used to sort",
            query: "SELECT a.i AS a FROM input AS a ORDER BY a.i",
            expected_reason: "alias hides the relation",
        },
        RefuseTestCase {
            description: "the guarded cast introduces a local binding in the grouping key",
            query: "SELECT CAST(i AS DECIMAL(5,0)) AS r FROM input GROUP BY CAST(i AS DECIMAL(5,0))",
            expected_reason: "repeated WITH expression",
        },
        RefuseTestCase {
            description: "the first negative integer beyond NUMERIC retains strict metadata checks",
            query: "SELECT TRY_CAST('-100000000000000000000000000000' AS DECIMAL(38,0)) AS r FROM input",
            expected_reason: "allow numeric_result_precision",
        },
        RefuseTestCase {
            description: "a computed cast still requires permission for result metadata",
            query: "SELECT CAST(i AS DECIMAL(38,0)) AS r FROM input",
            expected_reason: "allow numeric_result_precision",
        },
        RefuseTestCase {
            description: "a folded whole value retains its width for arithmetic",
            query: "SELECT CAST(1 AS DECIMAL(38,0)) + CAST(2 AS DECIMAL(38,0)) AS r FROM input",
            expected_reason: "holds values BigQuery's NUMERIC",
        },
        RefuseTestCase {
            description: "DuckDB can print a large binary power as twice its value",
            query: "SELECT CAST(2.4178516392292583e24 AS VARCHAR) AS r FROM input",
            expected_reason: "DOUBLE text",
        },
        RefuseTestCase {
            description: "equi_width_bins over DOUBLE bounds, whose boundaries floating point steps decide",
            query: "SELECT equi_width_bins(0.1, 2.7, 4, false) AS r FROM input",
            expected_reason: "but over integers",
        },
        RefuseTestCase {
            description: "equi_width_bins over a column",
            query: "SELECT equi_width_bins(0, i, 4, false) AS r FROM input",
            expected_reason: "all known when converted",
        },
        RefuseTestCase {
            description: "TRY of an INTEGER division, whose overflow BigQuery's INT64 DIV does not raise",
            query: "SELECT TRY(i // i) AS r FROM input",
            expected_reason: "TRY converts a cast or an integer division",
        },
        RefuseTestCase {
            description: "TRY of a cast to a date",
            query: "SELECT TRY(CAST('x' AS DATE)) AS r FROM input",
            expected_reason: "TRY converts a cast or an integer division",
        },
        RefuseTestCase {
            description: "TRY of a cast to a list, whose bad element makes DuckDB's whole list NULL",
            query: "SELECT TRY(CAST(l AS INTEGER[])) AS r FROM (SELECT ['a', '1'] AS l)",
            expected_reason: "TRY converts a cast or an integer division",
        },
        RefuseTestCase {
            description: "TRY of a cast to a struct, whose bad field makes DuckDB's whole struct NULL",
            query: "SELECT TRY(CAST(s AS STRUCT(a INTEGER))) AS r FROM (SELECT {'a': 'x'} AS s)",
            expected_reason: "TRY converts a cast or an integer division",
        },
        RefuseTestCase {
            description: "TRY of an expression whose own parts may raise",
            query: "SELECT TRY(CAST(i + 1 AS TINYINT)) AS r FROM input",
            expected_reason: "TRY converts a cast or an integer division",
        },
        RefuseTestCase {
            description: "a known factorial past INT64 refuses, as BigQuery holds no such integer",
            query: "SELECT factorial(21) AS r FROM input",
            expected_reason: "outside INT64",
        },
        RefuseTestCase {
            description: "a known left shift that overflows refuses, as DuckDB raises",
            query: "SELECT CAST(9223372036854775807 AS BIGINT) << 1 AS r FROM input",
            expected_reason: "DuckDB raises",
        },
        RefuseTestCase {
            description: "a TIMESTAMPTZ cast to a TIME refuses, as DuckDB casts none",
            query: "SELECT CAST(TIMESTAMPTZ '2016-07-30 12:34:56+02' AS TIME) AS r FROM input",
            expected_reason: "no rule converts a",
        },
        RefuseTestCase {
            description: "the input's own name no longer qualifies a column once it is aliased",
            query: "SELECT input.i AS r FROM input AS x",
            expected_reason: "`input` names no relation the query reads",
        },
        RefuseTestCase {
            description: "translate of characters known only when it runs refuses, as BigQuery raises on a repeated one",
            query: "SELECT translate('ab', CAST(i AS VARCHAR), 'x') AS r FROM input",
            expected_reason: "no rule converts translate of characters known only when it runs",
        },
        RefuseTestCase {
            description: "regexp_extract of a group nested in another refuses, as its other groups cannot all be made non-capturing around it",
            query: "SELECT regexp_extract(CAST(i AS VARCHAR), '((a)b)', 2) AS r FROM input",
            expected_reason: "no rule converts regexp_extract of a group nested in another",
        },
        RefuseTestCase {
            description: "regexp_extract of group 10 refuses, as DuckDB raises past group 9 where BigQuery would read the group",
            query: "SELECT regexp_extract(CAST(i AS VARCHAR), '(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)', 10) AS r FROM input",
            expected_reason: "DuckDB raises for a group number past 9",
        },
        RefuseTestCase {
            description: "json_valid of literal text nested past 128 levels refuses, which DuckDB reads",
            query: "SELECT json_valid('[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]') AS r FROM input",
            expected_reason: "no rule here reads JSON nested past 128 levels",
        },
        RefuseTestCase {
            description: "printf of a double in exponential notation refuses, as BigQuery's FORMAT rounds some differently",
            query: "SELECT printf('%.1e', CAST(i AS DOUBLE)) AS r FROM input",
            expected_reason: "BigQuery's FORMAT rounds some doubles differently",
        },
        RefuseTestCase {
            description: "printf with fewer values than fields refuses, where DuckDB raises",
            query: "SELECT printf('%s %s', CAST(i AS VARCHAR)) AS r FROM input",
            expected_reason: "no rule converts this format string",
        },
        RefuseTestCase {
            description: "printf's %-05d refuses, which DuckDB pads with zeros where C pads with spaces",
            query: "SELECT printf('%-05d|%0-5d', i, i) AS r FROM input",
            expected_reason: "no rule converts this format string",
        },
        RefuseTestCase {
            description: "printf's %+ d refuses, which DuckDB writes with a space where C writes the sign",
            query: "SELECT printf('%+ d', i) AS r FROM input",
            expected_reason: "no rule converts this format string",
        },
        RefuseTestCase {
            description: "format leaving a value unwritten refuses",
            query: "SELECT format('{0}', CAST(i AS VARCHAR), i) AS r FROM input",
            expected_reason: "no rule converts this format string",
        },
        RefuseTestCase {
            description: "printf's %d of text refuses, where DuckDB raises",
            query: "SELECT printf('%d', CAST(i AS VARCHAR)) AS r FROM input",
            expected_reason: "where this format string's field takes another type",
        },
        RefuseTestCase {
            description: "bin of a HUGEINT refuses, whose bits DuckDB writes in 128-bit two's complement",
            query: "SELECT bin(CAST(i AS HUGEINT)) AS r FROM input",
            expected_reason: "128-bit two's complement",
        },
        RefuseTestCase {
            description: "a GLOB pattern known only when it runs refuses",
            query: "SELECT 'a' GLOB CAST(i AS VARCHAR) AS r FROM input",
            expected_reason: "no rule converts a GLOB pattern known only when it runs",
        },
        RefuseTestCase {
            description: "json_keys refuses nested paths",
            query: "SELECT json_keys(CAST('{}' AS JSON), '$.a.b') AS r FROM input",
            expected_reason: "only a constant top-level JSON member path converts",
        },
        RefuseTestCase {
            description: "a negative JSON index refuses, as BigQuery's paths count none back",
            query: "SELECT json_type(CAST('[1]' AS JSON), '$[-1]') AS r FROM input",
            expected_reason: "BigQuery reads no negative, counted-back or wildcard index",
        },
        RefuseTestCase {
            description: "unary plus of text refuses",
            query: "SELECT +'a' AS r FROM input",
            expected_reason: "no rule reads `+` of a VARCHAR",
        },
        RefuseTestCase {
            description: "DOUBLEs do not order, as NaN sorts at the other end",
            query: "SELECT d AS r FROM input ORDER BY d",
            expected_reason: "DuckDB sorts NaN above every DOUBLE and BigQuery below",
        },
        RefuseTestCase {
            description: "a comparison cannot rely on cube root rounding",
            query: "SELECT cbrt(d) > 1 AS r FROM input",
            expected_reason: "CBRT may differ from DuckDB's cbrt in the last place",
        },
        RefuseTestCase {
            description: "a DOUBLE rounded to tens refuses, as the engines sign a rounded zero differently",
            query: "SELECT round(d, -1) AS r FROM input",
            expected_reason: "BigQuery to 0.0 for some, such as ROUND(-0.4, -1)",
        },
        RefuseTestCase {
            description: "a comparison cannot read the text representation of TIMETZ",
            query: "SELECT CAST('12:34:56+02' AS TIMETZ) = TIMETZ '10:34:56+00' AS r FROM input",
            expected_reason: "TIMETZ is a time of day with an offset",
        },
        RefuseTestCase {
            description: "a fallible millisecond cast cannot rely on the text guard",
            query: "SELECT TRY_CAST('2016-07-30 12:34:56.1234' AS TIMESTAMP_MS) AS r FROM input",
            expected_reason: "no rule rounds a VARCHAR to 3 digits",
        },
        RefuseTestCase {
            description: "a literal zone outside UTC and Area/Place refuses, though DuckDB reads it",
            query: "SELECT timezone('EST5EDT', TIMESTAMPTZ '2016-07-30 12:34:56+00') AS r FROM input",
            expected_reason: "no rule shows BigQuery reads the time zone `EST5EDT`",
        },
        RefuseTestCase {
            description: "the literal zone Etc/Unknown refuses, though it has the Area/Place shape, as BigQuery does not read it",
            query: "SELECT timezone('Etc/Unknown', TIMESTAMPTZ '2016-07-30 12:34:56+00') AS r FROM input",
            expected_reason: "no rule shows BigQuery reads the time zone `Etc/Unknown`",
        },
        RefuseTestCase {
            description: "get_current_time refuses, as BigQuery has no TIME WITH TIME ZONE",
            query: "SELECT get_current_time() AS r FROM input",
            expected_reason: "TIME WITH TIME ZONE",
        },
        RefuseTestCase {
            description: "a bucket width known only when the query runs, from an offset, refuses",
            query: "SELECT time_bucket(INTERVAL (i) DAY, DATE '2016-07-30', INTERVAL 1 DAY) AS r FROM input",
            expected_reason: "a width known only when the query runs from an offset or origin",
        },
        RefuseTestCase {
            description: "a strftime specifier no rule writes refuses",
            query: "SELECT strftime(DATE '2016-07-30', '%V') AS r FROM input",
            expected_reason: "the specifier `%V`",
        },
        RefuseTestCase {
            description: "a part named by a column refuses",
            query: "SELECT date_part(CAST(i AS VARCHAR), DATE '2016-07-30') AS r FROM input",
            expected_reason: "a part named by text known only when the query runs",
        },
        RefuseTestCase {
            description: "CASE whose branches are the constants 0.0 and -0.0, which BigQuery merges over two or more rows",
            query: "SELECT CASE WHEN d > 0 THEN CAST('0.0' AS DOUBLE) ELSE CAST('-0.0' AS DOUBLE) END AS r FROM input",
            expected_reason: "merging 0.0 and -0.0",
        },
        RefuseTestCase {
            description: "IF whose branches are the constants -0.0 and 0.0",
            query: "SELECT if(d > 0, CAST('-0.0' AS DOUBLE), CAST('0.0' AS DOUBLE)) AS r FROM input",
            expected_reason: "merging 0.0 and -0.0",
        },
        RefuseTestCase {
            description: "CASE of a column beside a constant -0.0, as BigQuery may fold the column to a constant zero",
            query: "SELECT CASE WHEN d > 0 THEN d ELSE CAST('-0.0' AS DOUBLE) END AS r FROM input",
            expected_reason: "merging 0.0 and -0.0",
        },
        RefuseTestCase {
            description: "CASE of ceil(-0.5) beside a constant 0.0, a -0.0 BigQuery computes when it plans the query",
            query: "SELECT CASE WHEN d > 0 THEN ceil(CAST('-0.5' AS DOUBLE)) ELSE CAST('0.0' AS DOUBLE) END AS r FROM input",
            expected_reason: "merging 0.0 and -0.0",
        },
        RefuseTestCase {
            description: "CASE of a cast of text ' -0' beside a constant 0.0",
            query: "SELECT CASE WHEN d > 0 THEN CAST(' -0' AS DOUBLE) ELSE CAST('0.0' AS DOUBLE) END AS r FROM input",
            expected_reason: "merging 0.0 and -0.0",
        },
        RefuseTestCase {
            description: "CASE of a nested CASE that may be 0.0 beside a constant -0.0",
            query: "SELECT CASE WHEN d > 0 THEN CASE WHEN d > 1 THEN CAST('0.0' AS DOUBLE) ELSE CAST('1.5' AS DOUBLE) END ELSE CAST('-0.0' AS DOUBLE) END AS r FROM input",
            expected_reason: "merging 0.0 and -0.0",
        },
        RefuseTestCase {
            description: "CASE of a one-row subquery's 0.0 beside a constant -0.0",
            query: "SELECT CASE WHEN d > 0 THEN (SELECT CAST('0.0' AS DOUBLE)) ELSE CAST('-0.0' AS DOUBLE) END AS r FROM input",
            expected_reason: "merging 0.0 and -0.0",
        },
        RefuseTestCase {
            description: "CASE of STRUCTs whose DOUBLE members are 0.0 and -0.0",
            query: "SELECT CASE WHEN d > 0 THEN {'a': CAST('0.0' AS DOUBLE)} ELSE {'a': CAST('-0.0' AS DOUBLE)} END AS r FROM input",
            expected_reason: "merging 0.0 and -0.0",
        },
        RefuseTestCase {
            description: "a set operation of a -0.0 literal and a 0.0 literal refuses, as BigQuery merges equal constants across UNION ALL branches",
            query: "SELECT CAST('-0' AS DOUBLE) AS r FROM input UNION ALL SELECT CAST(0 AS DOUBLE) FROM input",
            expected_reason: "holding zeros of both signs",
        },
        RefuseTestCase {
            description: "a set operation of zeros computed from the input refuses, as BigQuery folds them to constants and merges them",
            query: "SELECT d * 0 AS r FROM input UNION ALL SELECT -(d * 0) FROM input",
            expected_reason: "holding zeros of both signs",
        },
        RefuseTestCase {
            description: "a set operation of lists of DOUBLEs refuses, as BigQuery merges equal list constants too",
            query: "SELECT [CAST('-0' AS DOUBLE)] AS r FROM input UNION ALL SELECT [d * 0] FROM input",
            expected_reason: "holding zeros of both signs",
        },
        RefuseTestCase {
            description: "a set operation of STRUCTs holding a DOUBLE refuses, as BigQuery merges equal STRUCT constants too",
            query: "SELECT {'a': CAST('-0' AS DOUBLE)} AS r FROM input UNION ALL SELECT {'a': d * 0} FROM input",
            expected_reason: "holding zeros of both signs",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .expect_err(test_case.description);
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}

#[test]
fn given_rows_of_literals_when_converted_then_they_read_as_unnest_of_structs_which_keeps_each_zero_sign()
 {
    let test_cases = [
        ConvertTestCase {
            description: "input fixture rows of -0.0 and 0.0, which BigQuery would merge as UNION ALL branches",
            query: "WITH input AS (SELECT 1 AS ordinal, CAST('-0.0' AS DOUBLE) AS x1 UNION ALL SELECT 2, CAST('0.0' AS DOUBLE)) SELECT x1 AS r FROM input",
            expected_sql: "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, CAST('-0' AS FLOAT64) AS x1), STRUCT(2, 0.0)])) SELECT x1 AS r FROM input",
        },
        ConvertTestCase {
            description: "an input fixture written as VALUES under a column list, as the PostgreSQL and Databricks conversions write it, reads as the same rows",
            query: r#"WITH "input" AS (SELECT * FROM (VALUES (1, CAST('-0.0' AS DOUBLE)), (2, CAST(NULL AS DOUBLE)), (3, CAST('0.0' AS DOUBLE))) AS "input"("ordinal", "x1")) SELECT "x1" AS "r" FROM "input" ORDER BY "ordinal" ASC NULLS LAST"#,
            expected_sql: "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, CAST('-0' AS FLOAT64) AS x1), STRUCT(2, CAST(NULL AS FLOAT64)), STRUCT(3, 0.0)])) SELECT x1 AS r FROM input ORDER BY ordinal",
        },
        ConvertTestCase {
            description: "VALUES rows of 0.0, NULL and -0.0",
            query: "SELECT r FROM (VALUES (CAST('0.0' AS DOUBLE)), (CAST(NULL AS DOUBLE)), (CAST('-0.0' AS DOUBLE))) AS v(r)",
            expected_sql: "SELECT v.r FROM (SELECT * FROM UNNEST([STRUCT(0.0 AS r), STRUCT(CAST(NULL AS FLOAT64)), STRUCT(CAST('-0' AS FLOAT64))])) AS v",
        },
        ConvertTestCase {
            description: "input fixture rows of STRUCTs whose DOUBLE member holds -0.0 and 0.0",
            query: "WITH input AS (SELECT 1 AS ordinal, {'a': CAST('-0.0' AS DOUBLE)} AS x1 UNION ALL SELECT 2, {'a': CAST('0.0' AS DOUBLE)}) SELECT x1 AS r FROM input",
            expected_sql: "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, STRUCT(CAST('-0' AS FLOAT64) AS a) AS x1), STRUCT(2, STRUCT(0.0 AS a))])) SELECT x1 AS r FROM input",
        },
        ConvertTestCase {
            description: "input fixture rows of lists [-0.0] and [0.0]",
            query: "WITH input AS (SELECT 1 AS ordinal, [CAST('-0.0' AS DOUBLE)] AS x1 UNION ALL SELECT 2, [CAST('0.0' AS DOUBLE)]) SELECT x1 AS r FROM input",
            expected_sql: "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, [CAST('-0' AS FLOAT64)] AS x1), STRUCT(2, [0.0])])) SELECT x1 AS r FROM input",
        },
        ConvertTestCase {
            description: "input fixture rows of lists [-0.0, NaN] and [0.0, NaN]",
            query: "WITH input AS (SELECT 1 AS ordinal, [CAST('-0.0' AS DOUBLE), CAST('nan' AS DOUBLE)] AS x1 UNION ALL SELECT 2, [CAST('0.0' AS DOUBLE), CAST('nan' AS DOUBLE)]) SELECT x1 AS r FROM input",
            expected_sql: "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, [CAST('-0' AS FLOAT64), CAST('nan' AS FLOAT64)] AS x1), STRUCT(2, [0.0, CAST('nan' AS FLOAT64)])])) SELECT x1 AS r FROM input",
        },
        ConvertTestCase {
            description: "zeros computed from input fixture rows of 1.5 and -1.5, which BigQuery would fold in each UNION ALL branch and merge",
            query: "WITH input AS (SELECT 1 AS ordinal, CAST(1.5 AS DOUBLE) AS x1 UNION ALL SELECT 2, CAST(-1.5 AS DOUBLE)) SELECT x1 * 0 AS r FROM input",
            expected_sql: "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, 1.5 AS x1), STRUCT(2, -1.5)])) SELECT x1 * 0.0 AS r FROM input",
        },
        ConvertTestCase {
            description: "a filter keeping input fixture rows of -0.0 and 0.0 beside a dropped 2.0, which BigQuery would push into the UNION ALL branches and merge the zeros left",
            query: "WITH input AS (SELECT 1 AS ordinal, CAST('-0.0' AS DOUBLE) AS x1 UNION ALL SELECT 2, CAST('0.0' AS DOUBLE) UNION ALL SELECT 3, CAST('2.0' AS DOUBLE)) SELECT x1 AS r FROM input WHERE ordinal <= 2",
            expected_sql: "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, CAST('-0' AS FLOAT64) AS x1), STRUCT(2, 0.0), STRUCT(3, 2.0)])) SELECT x1 AS r FROM input WHERE ordinal <= 2",
        },
        ConvertTestCase {
            description: "input fixture rows of -0.0, 0.0 and 2.0",
            query: "WITH input AS (SELECT 1 AS ordinal, CAST('-0.0' AS DOUBLE) AS x1 UNION ALL SELECT 2, CAST('0.0' AS DOUBLE) UNION ALL SELECT 3, CAST('2.0' AS DOUBLE)) SELECT x1 AS r FROM input",
            expected_sql: "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, CAST('-0' AS FLOAT64) AS x1), STRUCT(2, 0.0), STRUCT(3, 2.0)])) SELECT x1 AS r FROM input",
        },
        ConvertTestCase {
            description: "input fixture rows of lists [-0.0] and [0.0, 1.0] of different lengths",
            query: "WITH input AS (SELECT 1 AS ordinal, [CAST('-0.0' AS DOUBLE)] AS x1 UNION ALL SELECT 2, [CAST('0.0' AS DOUBLE), CAST('1.0' AS DOUBLE)]) SELECT x1 AS r FROM input",
            expected_sql: "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, [CAST('-0' AS FLOAT64)] AS x1), STRUCT(2, [0.0, 1.0])])) SELECT x1 AS r FROM input",
        },
        ConvertTestCase {
            description: "input fixture rows of STRUCTs beside a NULL STRUCT, which keeps its STRUCT type",
            query: "WITH input AS (SELECT 1 AS ordinal, {'a': CAST('1.5' AS DOUBLE)} AS x1 UNION ALL SELECT 2, {'a': CAST('2.5' AS DOUBLE)} UNION ALL SELECT 3, CAST(NULL AS STRUCT(a DOUBLE))) SELECT x1 AS r FROM input",
            expected_sql: "WITH input AS (SELECT * FROM UNNEST([STRUCT(1 AS ordinal, STRUCT(1.5 AS a) AS x1), STRUCT(2, STRUCT(2.5 AS a)), STRUCT(3, CAST(NULL AS STRUCT<a FLOAT64>))])) SELECT x1 AS r FROM input",
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(test_case.query, DuckdbOptions::default()).expect(test_case.description);
        assert_eq!(
            converted.sql, test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
    for query in [
        "WITH input AS (SELECT * FROM (VALUES (1, random())) AS input(ordinal, x1)) SELECT x1 AS r FROM input",
        "WITH input AS (SELECT * FROM (VALUES (1, 2)) AS input(ordinal)) SELECT ordinal AS r FROM input",
    ] {
        let refusal = analyze(query, DuckdbOptions::default())
            .expect_err("a VALUES fixture of a computed cell or a short column list refuses");
        assert!(
            refusal.reason.contains("is no input fixture"),
            "{query}: {}",
            refusal.reason
        );
    }
}

#[test]
fn given_case_mapping_allowed_when_lower_or_upper_converts_then_it_is_bigquerys_own_with_no_guard()
{
    let options = DuckdbOptions {
        case_mapping: true,
        ..DuckdbOptions::default()
    };
    let test_cases = [
        ConvertTestCase {
            description: "lower of a column is BigQuery's LOWER",
            query: "SELECT lower(CAST(i AS VARCHAR)) AS r FROM input",
            expected_sql: "SELECT LOWER(CAST(i AS STRING)) AS r FROM input",
        },
        ConvertTestCase {
            description: "upper of text holding a sharp s is BigQuery's UPPER, not the error",
            query: "SELECT upper('straße') AS r FROM input",
            expected_sql: "SELECT UPPER('straße') AS r FROM input",
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(&format!("{FIXTURE}{}", test_case.query), options).unwrap_or_else(|refusal| {
                panic!("{}: refused: {}", test_case.description, refusal.reason)
            });
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
        assert!(
            converted
                .provenance
                .divergences
                .contains_key("case_mapping"),
            "{}: records the case_mapping known difference",
            test_case.description
        );
    }
}

#[test]
fn given_a_reading_of_duckdbs_session_zone_when_converted_then_it_records_the_utc_assumption() {
    let test_cases = [
        SessionZoneTestCase {
            description: "a TIMESTAMPTZ's date",
            query: "SELECT CAST(TIMESTAMPTZ '2016-07-30 01:00:00+00' AS DATE) AS r FROM input",
            expected_assumed: true,
        },
        SessionZoneTestCase {
            description: "a date as a TIMESTAMPTZ",
            query: "SELECT CAST(DATE '2016-07-30' AS TIMESTAMPTZ) AS r FROM input",
            expected_assumed: true,
        },
        SessionZoneTestCase {
            description: "a date as a TIMESTAMP",
            query: "SELECT CAST(DATE '2016-07-30' AS TIMESTAMP) AS r FROM input",
            expected_assumed: false,
        },
        SessionZoneTestCase {
            description: "timestamp text without an offset",
            query: "SELECT TIMESTAMPTZ '2016-07-30 12:34:56' AS r FROM input",
            expected_assumed: true,
        },
        SessionZoneTestCase {
            description: "timestamp text with an offset",
            query: "SELECT TIMESTAMPTZ '2016-07-30 12:34:56-02' AS r FROM input",
            expected_assumed: false,
        },
        SessionZoneTestCase {
            description: "a TIMESTAMPTZ's hour",
            query: "SELECT hour(TIMESTAMPTZ '2016-07-30 12:34:56+02') AS r FROM input",
            expected_assumed: true,
        },
        SessionZoneTestCase {
            description: "a TIMESTAMPTZ's microsecond, which a zone's seconds offset moves",
            query: "SELECT microsecond(TIMESTAMPTZ '2016-07-30 12:34:56+02') AS r FROM input",
            expected_assumed: true,
        },
        SessionZoneTestCase {
            description: "a TIMESTAMPTZ's epoch",
            query: "SELECT epoch(TIMESTAMPTZ '2016-07-30 12:34:56+02') AS r FROM input",
            expected_assumed: false,
        },
        SessionZoneTestCase {
            description: "a TIMESTAMP's hour",
            query: "SELECT hour(TIMESTAMP '2016-07-30 12:34:56') AS r FROM input",
            expected_assumed: false,
        },
        SessionZoneTestCase {
            description: "a TIMESTAMPTZ plus a day",
            query: "SELECT TIMESTAMPTZ '2016-07-30 12:34:56+02' + INTERVAL '1 day' AS r FROM input",
            expected_assumed: true,
        },
        SessionZoneTestCase {
            description: "a TIMESTAMPTZ plus 24 hours",
            query: "SELECT TIMESTAMPTZ '2016-07-30 12:34:56+02' + INTERVAL '24 hours' AS r FROM input",
            expected_assumed: false,
        },
        SessionZoneTestCase {
            description: "a TIMESTAMPTZ less another",
            query: "SELECT TIMESTAMPTZ '2016-07-30 12:34:56+02' - TIMESTAMPTZ '2016-07-01 00:00:00+00' AS r FROM input",
            expected_assumed: true,
        },
        SessionZoneTestCase {
            description: "current_date",
            query: "SELECT current_date AS r FROM input",
            expected_assumed: true,
        },
        SessionZoneTestCase {
            description: "current_timestamp",
            query: "SELECT current_timestamp AS r FROM input",
            expected_assumed: false,
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: refused: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted
                .provenance
                .divergences
                .contains_key("duckdb_session_zone_utc"),
            test_case.expected_assumed,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_try_form_whose_null_bigquery_cannot_match_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "text cast to BOOLEAN",
            query: "SELECT TRY_CAST(t AS BOOLEAN) AS r FROM input",
            expected_reason: "no rule converts a VARCHAR to BOOLEAN",
        },
        RefuseTestCase {
            description: "text cast to TINYINT",
            query: "SELECT TRY_CAST(t AS TINYINT) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "text cast to INTEGER",
            query: "SELECT TRY_CAST(t AS INTEGER) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "text cast to HUGEINT",
            query: "SELECT TRY_CAST(t AS HUGEINT) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "text cast to UBIGINT",
            query: "SELECT TRY_CAST(t AS UBIGINT) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "text cast to DOUBLE",
            query: "SELECT TRY_CAST(t AS DOUBLE) AS r FROM input",
            expected_reason: "reads text such as '1_000' as a DOUBLE",
        },
        RefuseTestCase {
            description: "text cast to DECIMAL",
            query: "SELECT TRY_CAST(t AS DECIMAL(10, 2)) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "text cast to DATE",
            query: "SELECT TRY_CAST(t AS DATE) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "text cast to TIME",
            query: "SELECT TRY_CAST(t AS TIME) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "text cast to TIMESTAMP",
            query: "SELECT TRY_CAST(t AS TIMESTAMP) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "text cast to TIMESTAMP_NS",
            query: "SELECT TRY_CAST(t AS TIMESTAMP_NS) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "text cast to JSON",
            query: "SELECT TRY_CAST(t AS JSON) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "TRY of a text cast to INTEGER",
            query: "SELECT TRY(CAST(t AS INTEGER)) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "try_strptime of text with one format",
            query: "SELECT try_strptime(t, '%Y-%m-%d') AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "try_strptime of text with several formats",
            query: "SELECT try_strptime(t, ['%Y-%m-%d', '%d/%m/%Y']) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "try_strptime of an impossible literal date with several formats",
            query: "SELECT try_strptime('2024-02-30', ['%Y-%m-%d', '%d/%m/%Y']) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "a literal infinity cast to DATE",
            query: "SELECT TRY_CAST('infinity' AS DATE) AS r FROM input",
            expected_reason: "which BigQuery cannot hold",
        },
        RefuseTestCase {
            description: "a literal 24:00:00 cast to TIME",
            query: "SELECT TRY_CAST('24:00:00' AS TIME) AS r FROM input",
            expected_reason: "which BigQuery cannot hold",
        },
        RefuseTestCase {
            description: "a literal in exponent form cast to INTEGER",
            query: "SELECT TRY_CAST('1e10' AS INTEGER) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "a literal with an underscore cast to DECIMAL",
            query: "SELECT TRY_CAST('1_000' AS DECIMAL(10, 2)) AS r FROM input",
            expected_reason: "read text by rules BigQuery cannot reproduce",
        },
        RefuseTestCase {
            description: "a JSON read cast to DOUBLE",
            query: "SELECT TRY_CAST(j->'a' AS DOUBLE) AS r FROM input",
            expected_reason: "of a JSON value to a number returns NULL",
        },
        RefuseTestCase {
            description: "a DECIMAL wider than INT64 cast to HUGEINT",
            query: "SELECT TRY_CAST(d AS HUGEINT) AS r FROM input",
            expected_reason: "past BIGINT's range",
        },
        RefuseTestCase {
            description: "an impossible literal date cast to DATE",
            query: "SELECT TRY_CAST('2024-02-30' AS DATE) AS r FROM input",
            expected_reason: "no rule reads `2024-02-30` as a DATE",
        },
        RefuseTestCase {
            description: "a literal timestamp before 1678 cast to TIMESTAMP_NS",
            query: "SELECT TRY_CAST('1500-01-01 00:00:00' AS TIMESTAMP_NS) AS r FROM input",
            expected_reason: "TIMESTAMP_NS or TIMESTAMPTZ_NS returns NULL for an instant outside",
        },
        RefuseTestCase {
            description: "a run-time timestamp cast to TIMESTAMP_NS",
            query: "SELECT TRY_CAST(CAST(t AS TIMESTAMP) AS TIMESTAMP_NS) AS r FROM input",
            expected_reason: "TIMESTAMP_NS or TIMESTAMPTZ_NS returns NULL for an instant outside",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(
            &format!("{TRY_FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .expect_err(test_case.description);
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}

#[test]
fn given_a_try_form_bigquery_can_match_when_converted_then_it_never_raises() {
    let test_cases = [
        ConvertTestCase {
            description: "text cast to UUID, read by a pattern that never raises",
            query: "SELECT TRY_CAST(t AS UUID) AS r FROM input",
            expected_sql: r#"SELECT WITH(h AS LOWER(REPLACE(REGEXP_REPLACE(t, r'\A\{(.*)\}\z', r'\1'), '-', '')), CASE WHEN REGEXP_CONTAINS(h, r'\A[0-9a-f]{32}\z') THEN CONCAT(SUBSTR(h, 1, 8), '-', SUBSTR(h, 9, 4), '-', SUBSTR(h, 13, 4), '-', SUBSTR(h, 17, 4), '-', SUBSTR(h, 21)) END) AS r FROM input"#,
        },
        ConvertTestCase {
            description: "text cast to BLOB, read by a pattern that never raises",
            query: "SELECT TRY_CAST(t AS BLOB) AS r FROM input",
            expected_sql: r#"SELECT IF(REGEXP_CONTAINS(t, r'\A(?:[\x00-\x5b\x5d-\x7f]|\\x[0-9a-fA-F]{2})*\z'), IFNULL((SELECT STRING_AGG(IF(STARTS_WITH(t, '\\'), FROM_HEX(SUBSTR(t, 3)), CAST(t AS BYTES)), b'' ORDER BY o) FROM UNNEST(REGEXP_EXTRACT_ALL(t, r'\\x[0-9a-fA-F]{2}|[^\\]+')) AS t WITH OFFSET AS o), b''), NULL) AS r FROM input"#,
        },
        ConvertTestCase {
            description: "try_strptime of an impossible literal date with one format folds to NULL",
            query: "SELECT try_strptime('2024-02-30', '%Y-%m-%d') AS r FROM input",
            expected_sql: "SELECT CAST(NULL AS DATETIME) AS r FROM input",
        },
        ConvertTestCase {
            description: "a literal minus zero followed by a space cast to UINTEGER folds to NULL",
            query: "SELECT TRY_CAST('-0 ' AS UINTEGER) AS r FROM input",
            expected_sql: "SELECT CAST(NULL AS INT64) AS r FROM input",
        },
        ConvertTestCase {
            description: "a literal minus zero cast to UINTEGER folds to 0",
            query: "SELECT TRY_CAST('-0' AS UINTEGER) AS r FROM input",
            expected_sql: "SELECT 0 AS r FROM input",
        },
        ConvertTestCase {
            description: "a literal timestamp between 1678 and 2261 cast to TIMESTAMP_NS",
            query: "SELECT TRY_CAST('2024-01-01 00:00:00' AS TIMESTAMP_NS) AS r FROM input",
            expected_sql: "SELECT DATETIME '2024-01-01 00:00:00' AS r FROM input",
        },
        ConvertTestCase {
            description: "a DECIMAL cast to BIGINT becomes SAFE_CAST",
            query: "SELECT TRY_CAST(d AS BIGINT) AS r FROM input",
            expected_sql: "SELECT SAFE_CAST(d AS INT64) AS r FROM input",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{TRY_FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: refused: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_TRY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_precision_changes_when_allowed_then_each_result_names_its_difference() {
    let test_cases = [
        PrecisionTestCase {
            description: "accepting decimal parameters does not accept a time change",
            query: "SELECT i, CAST(1 AS DECIMAL(38,0)) AS n, TIME '12:00:00' AS t FROM input",
            numeric: true,
            time: false,
            expected_columns: Err("microsecond_result"),
        },
        PrecisionTestCase {
            description: "only the affected columns carry each notice",
            query: "SELECT i, CAST(1 AS DECIMAL(38,0)) AS n, TIME '12:00:00' AS t FROM input",
            numeric: true,
            time: true,
            expected_columns: Ok(&[("numeric_result_precision", 1), ("microsecond_result", 2)]),
        },
        PrecisionTestCase {
            description: "a deduplicated tuple count changes only the decimal column",
            query: "SELECT CAST(count(DISTINCT (i,b)) AS DECIMAL(18,0)) AS n FROM input",
            numeric: true,
            time: false,
            expected_columns: Ok(&[("numeric_result_precision", 0)]),
        },
        PrecisionTestCase {
            description: "reusing a computed key for grouping and sorting keeps the count notice",
            query: "SELECT list_transform([input.i], lambda v: v)[1] AS k, CAST(count(*) AS DECIMAL(18,0)) AS n FROM input GROUP BY 1 ORDER BY 1",
            numeric: true,
            time: false,
            expected_columns: Ok(&[("numeric_result_precision", 1)]),
        },
        PrecisionTestCase {
            description: "a grouped decimal inside a struct cannot use a scalar notice",
            query: "SELECT list_transform([input.i], lambda v: v)[1] AS k, struct_pack(v:=CAST(count(*) AS DECIMAL(18,0))) AS n FROM input GROUP BY 1 ORDER BY 1",
            numeric: true,
            time: true,
            expected_columns: Err("nested fields"),
        },
        PrecisionTestCase {
            description: "a list element notice does not prove grouped decimal precision",
            query: "SELECT list_transform([input.i], lambda v: v)[1] AS k, [CAST(count(*) AS DECIMAL(18,0))] AS n FROM input GROUP BY 1",
            numeric: false,
            time: false,
            expected_columns: Err("nested fields"),
        },
        PrecisionTestCase {
            description: "a grouped notice cannot explain a different row",
            query: "SELECT list_transform([input.i], lambda v: v)[1] AS k, any_value(b) AS x, CAST(count(*) AS DECIMAL(18,0)) AS n FROM input GROUP BY 1",
            numeric: true,
            time: false,
            expected_columns: Err("ANY_VALUE"),
        },
        PrecisionTestCase {
            description: "changing precision cannot explain a different row",
            query: "SELECT any_value(CAST(1 AS DECIMAL(38,0))) AS n FROM input",
            numeric: true,
            time: true,
            expected_columns: Err("ANY_VALUE"),
        },
        PrecisionTestCase {
            description: "neither option accepts nested fields",
            query: "SELECT [CAST(1 AS DECIMAL(38,0))] AS n FROM input",
            numeric: true,
            time: true,
            expected_columns: Err("nested fields"),
        },
    ];
    for test_case in test_cases {
        let options = DuckdbOptions {
            numeric_result_precision: test_case.numeric,
            microsecond_result: test_case.time,
            ..DuckdbOptions::default()
        };
        let result = analyze(&format!("{FIXTURE}{}", test_case.query), options);
        assert_eq!(
            result
                .as_ref()
                .ok()
                .map(|value| &value.provenance.column_divergences),
            test_case
                .expected_columns
                .ok()
                .map(|columns| columns
                    .iter()
                    .map(|&(name, index)| (name.to_owned(), [index].into_iter().collect()))
                    .collect())
                .as_ref(),
            "{}",
            test_case.description
        );
        assert!(
            result.err().is_none_or(|refusal| refusal
                .reason
                .contains(test_case.expected_columns.expect_err("expected refusal"))),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_direct_results_when_converted_then_only_the_named_columns_may_differ() {
    let test_cases = [
        DirectTestCase {
            description: "cube root rounding",
            value: "cbrt(d)",
            expected_difference: "math_last_digits",
            expected_by_default: true,
        },
        DirectTestCase {
            description: "logarithm rounding",
            value: "log2(i)",
            expected_difference: "math_last_digits",
            expected_by_default: true,
        },
        DirectTestCase {
            description: "one past the positive BIGNUMERIC boundary",
            value: "'578960446186580977117854925043439539267'::BIGNUM",
            expected_difference: "wide_integer_as_text",
            expected_by_default: false,
        },
        DirectTestCase {
            description: "bit string with leading zeros",
            value: "B'001'",
            expected_difference: "bit_as_text",
            expected_by_default: false,
        },
        DirectTestCase {
            description: "local time with offset",
            value: "TIMETZ '12:34:56+02'",
            expected_difference: "time_with_offset_as_text",
            expected_by_default: false,
        },
    ];
    let options = DuckdbOptions {
        bit_as_text: true,
        wide_integer_as_text: true,
        time_with_offset_as_text: true,
        ..DuckdbOptions::default()
    };
    for test_case in test_cases {
        let value = test_case.value;
        let query =
            format!("{FIXTURE}SELECT i, {value} AS r, {value} AS s FROM input ORDER BY ordinal");
        assert_eq!(
            analyze(&query, DuckdbOptions::default()).is_ok(),
            test_case.expected_by_default,
            "{}",
            test_case.description
        );
        let converted = analyze(&query, options).expect(test_case.description);
        let uses = converted.provenance.column_divergences;
        assert_eq!(
            uses[test_case.expected_difference],
            [1, 2].into_iter().collect(),
            "{}",
            test_case.description
        );
        for query in [
            format!("SELECT DISTINCT {value} AS r FROM input"),
            format!("SELECT ordinal AS k, {value} AS ordinal FROM input ORDER BY k LIMIT 1"),
            format!("SELECT {value} AS r, 1 AS k FROM input ORDER BY k, ordinal LIMIT 1"),
            format!("SELECT {value} AS r FROM input ORDER BY r"),
            format!("SELECT {value} AS r FROM input ORDER BY 1"),
            format!("SELECT {value} AS r FROM input GROUP BY ALL"),
            format!("SELECT {value} AS r, r = r AS same FROM input"),
            format!("SELECT {value} + 1 AS r FROM input"),
            format!("SELECT a.r FROM (SELECT {value} AS r FROM input) a JOIN input b ON a.r = b.i"),
        ] {
            assert!(
                analyze(&format!("{FIXTURE}{query}"), options).is_err(),
                "{}: {query}",
                test_case.description
            );
        }
    }
}

#[test]
fn given_gamma_when_converted_then_only_direct_result_columns_rely_on_rounding() {
    let test_cases = [
        GammaTestCase {
            description: "a plain column and two direct calls share one definition",
            query: "SELECT d, gamma(d) AS g, lgamma(d) AS l FROM input",
            expected_columns: &[1, 2],
        },
        GammaTestCase {
            description: "a single direct call",
            query: "SELECT gamma(d) AS g FROM input",
            expected_columns: &[0],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .expect(test_case.description);
        assert_eq!(converted.setup.len(), 1, "{}", test_case.description);
        assert_eq!(
            converted.provenance.column_divergences["gamma_rounding"],
            test_case.expected_columns.iter().copied().collect(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_function_bigquery_computes_only_in_javascript_when_converted_then_setup_defines_each_helper_called_once()
 {
    let test_cases = [
        JavascriptTestCase {
            description: "single precision rounds the decimal string before widening",
            query: "SELECT '1.000000059604644775390626'::FLOAT AS r FROM input",
            expected_sql: "SELECT sqlbabel_float32(CAST('1.000000059604644775390626' AS STRING)) AS r FROM input",
            expected_helpers: &["sqlbabel_float32"],
        },
        JavascriptTestCase {
            description: "binomial coefficients use integer arithmetic and floating remainders truncate the quotient",
            query: "SELECT binom(i, 2) AS r, d % i AS s FROM input",
            expected_sql: "SELECT sqlbabel_binom(i, 2) AS r, sqlbabel_remainder(d, CAST(i AS FLOAT64)) AS s FROM input",
            expected_helpers: &["sqlbabel_binom", "sqlbabel_remainder"],
        },
        JavascriptTestCase {
            description: "JSON edits keep the original member order and pass a BIGINT as text",
            query: r#"SELECT json_set(CAST('{"a":1,"a":2}' AS JSON), '$.a', b) AS r, json_pretty(CAST('{}' AS JSON)) AS s FROM input"#,
            expected_sql: r#"SELECT sqlbabel_json_members('{"a":1,"a":2}', 'set', 'a', CAST(b AS STRING)) AS r, sqlbabel_json_members('{}', 'pretty', CAST(NULL AS STRING), '') AS s FROM input"#,
            expected_helpers: &["sqlbabel_json_members"],
        },
        JavascriptTestCase {
            description: "a merge keeps a NULL left document and containment returns a boolean",
            query: r#"SELECT json_merge_patch(NULL, CAST('{"a":null}' AS JSON)) AS r, json_contains(CAST('[1]' AS JSON), CAST('1.0' AS JSON)) AS s FROM input"#,
            expected_sql: r#"SELECT sqlbabel_json_pair(CAST(NULL AS STRING), '{"a":null}', 'merge_patch') AS r, CAST(sqlbabel_json_pair('[1]', '1.0', 'contains') AS BOOL) AS s FROM input"#,
            expected_helpers: &["sqlbabel_json_pair"],
        },
        JavascriptTestCase {
            description: "gcd and its alias over INTEGER and BIGINT columns call one helper, defined once",
            query: "SELECT gcd(i, b) AS r, greatest_common_divisor(b, i) AS s FROM input",
            expected_sql: "SELECT sqlbabel_gcd(i, b) AS r, sqlbabel_gcd(b, i) AS s FROM input",
            expected_helpers: &["sqlbabel_gcd"],
        },
        JavascriptTestCase {
            description: "jaro_similarity with no cutoff passes DuckDB's default of 0",
            query: "SELECT jaro_similarity(CAST(i AS VARCHAR), 'x') AS r FROM input",
            expected_sql: "SELECT sqlbabel_jaro_similarity(CAST(i AS STRING), 'x', 0.0) AS r FROM input",
            expected_helpers: &["sqlbabel_jaro_similarity"],
        },
        JavascriptTestCase {
            description: "an INTEGER cutoff is cast to DOUBLE, as DuckDB casts it",
            query: "SELECT jaro_winkler_similarity('a', 'b', i) AS r FROM input",
            expected_sql: "SELECT sqlbabel_jaro_winkler_similarity('a', 'b', CAST(i AS FLOAT64)) AS r FROM input",
            expected_helpers: &["sqlbabel_jaro_winkler_similarity"],
        },
        JavascriptTestCase {
            description: "two helpers are defined in the order of the helper table, whatever the order of the calls",
            query: "SELECT nextafter(d, d) AS r, lcm(b, i) AS s FROM input",
            expected_sql: "SELECT sqlbabel_nextafter(d, d) AS r, sqlbabel_lcm(b, i) AS s FROM input",
            expected_helpers: &["sqlbabel_lcm", "sqlbabel_nextafter"],
        },
        JavascriptTestCase {
            description: "a query calling no helper has no setup",
            query: "SELECT abs(b) AS r FROM input",
            expected_sql: "SELECT ABS(b) AS r FROM input",
            expected_helpers: &[],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: refused: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
        let defined: Vec<&str> = converted
            .setup
            .iter()
            .map(|definition| {
                definition
                    .strip_prefix("CREATE TEMP FUNCTION ")
                    .and_then(|rest| rest.split('(').next())
                    .unwrap_or(definition)
            })
            .collect();
        assert_eq!(
            defined, test_case.expected_helpers,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_javascript_port_that_cannot_take_the_call_when_converted_then_it_is_refused() {
    let test_cases = [
        HelperRefusalTestCase {
            description: "gcd of a UBIGINT, which DuckDB binds to its HUGEINT overload",
            query: "SELECT gcd(CAST(b AS UBIGINT), 2) AS r FROM input",
            expected_reason: "no rule converts gcd of type UBIGINT",
            view: false,
        },
        HelperRefusalTestCase {
            description: "damerau_levenshtein of a number",
            query: "SELECT damerau_levenshtein(i, 'a') AS r FROM input",
            expected_reason: "no rule converts damerau_levenshtein of type INTEGER",
            view: false,
        },
        HelperRefusalTestCase {
            description: "a view body calling a helper",
            query: "SELECT gcd(b, 2) AS r FROM input",
            expected_reason: "BigQuery views cannot call temporary functions",
            view: true,
        },
        HelperRefusalTestCase {
            description: "arithmetic can amplify rounding",
            query: "SELECT gamma(d) + 1 AS g FROM input",
            view: false,
            expected_reason: "the gamma rounding bound",
        },
        HelperRefusalTestCase {
            description: "rounding may change distinctness",
            query: "SELECT DISTINCT lgamma(d) AS g FROM input",
            view: false,
            expected_reason: "DISTINCT compares a DOUBLE",
        },
        HelperRefusalTestCase {
            description: "rounding may change filtering",
            query: "SELECT d FROM input WHERE gamma(d) > 0",
            view: false,
            expected_reason: "the gamma rounding bound",
        },
    ];
    for test_case in test_cases {
        let options = DuckdbOptions {
            view: test_case.view,
            ..DuckdbOptions::default()
        };
        let refusal = analyze(&format!("{FIXTURE}{}", test_case.query), options)
            .expect_err(test_case.description);
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
    let view = DuckdbOptions {
        view: true,
        ..DuckdbOptions::default()
    };
    let ordinary = analyze(&format!("{FIXTURE}SELECT abs(b) AS r FROM input"), view)
        .expect("a view body calling no helper converts");
    assert!(ordinary.setup.is_empty());
}

#[test]
fn given_step_calls_when_converting_for_bigquery_or_databricks_then_only_placed_calls_are_lowered()
{
    let query = "WITH t AS (SELECT CAST('[1,2]' AS JSON) AS j) SELECT sqlbabel_step('snowflake.array_size', j) AS r FROM t";
    let test_cases = [
        StepCallTestCase {
            description: "BigQuery keeps a product overflow inside a FLOAT sum from raising before a singleton CASE",
            writer: Dialect::BigQuery,
            query: "WITH t AS (SELECT 1e308 AS x) SELECT CASE WHEN count(x) < 2 THEN NULL ELSE sqlbabel_step('snowflake.float_sum', x * x, 'g#?: sum') END AS r FROM t",
            placed: true,
            expected_mention: "SAFE_MULTIPLY(p.a, p.b), IEEE_DIVIDE(SIGN(p.a) * SIGN(p.b), 0.0)",
        },
        StepCallTestCase {
            description: "a FLOAT sum multiplied after aggregation also overflows to signed infinity",
            writer: Dialect::BigQuery,
            query: "WITH t AS (SELECT 1e154 AS x) SELECT sqlbabel_step('snowflake.float_sum', x, 'g#?: sum') * 2e154 AS r FROM t",
            placed: true,
            expected_mention: "SAFE_MULTIPLY(p.a, p.b), IEEE_DIVIDE(SIGN(p.a) * SIGN(p.b), 0.0)",
        },
        StepCallTestCase {
            description: "BigQuery raises the reader's tagged failure only in the selected CASE arm",
            writer: Dialect::BigQuery,
            query: "SELECT CASE WHEN false THEN CAST(CAST('guard#0123456789ab: invalid' AS INTEGER) AS \"NULL\") ELSE 1 END AS r",
            placed: true,
            expected_mention: "THEN ERROR('guard#0123456789ab: invalid') ELSE",
        },
        StepCallTestCase {
            description: "BigQuery lowers a placed ARRAY_SIZE call over its VARIANT operand as its proof ran",
            writer: Dialect::BigQuery,
            query,
            placed: true,
            expected_mention: "CAST(ARRAY_LENGTH(JSON_QUERY_ARRAY(PARSE_JSON((j), wide_number_mode => 'round'))) AS NUMERIC) AS r FROM t",
        },
        StepCallTestCase {
            description: "a BigQuery query's own call is an unknown function, never a step",
            writer: Dialect::BigQuery,
            query,
            placed: false,
            expected_mention: "sqlbabel_step",
        },
        StepCallTestCase {
            description: "a Databricks coordinate mean counts complete pairs in the same partition",
            writer: Dialect::Databricks,
            query: "WITH t AS (SELECT 2 AS k, 1.25::DOUBLE AS x, 2.5::DOUBLE AS y) SELECT sqlbabel_step('snowflake.regr_avgx', x, y, 'g#?: a') OVER (PARTITION BY k) AS r FROM t",
            placed: true,
            expected_mention: "count(CASE WHEN (`y`) IS NOT NULL THEN (`x`) END) OVER (PARTITION BY `k`)",
        },
        StepCallTestCase {
            description: "a covariance step does not allow an ordered window",
            writer: Dialect::Databricks,
            query: "WITH t AS (SELECT 2 AS k, 1.25::DOUBLE AS x) SELECT sqlbabel_step('snowflake.covar_samp', x, x, 'g#?: a') OVER (ORDER BY k) AS r FROM t",
            placed: true,
            expected_mention: "a step's window takes partitions only",
        },
        StepCallTestCase {
            description: "Databricks lowers a placed ARRAY_SIZE call over its VARIANT operand as its proof ran",
            writer: Dialect::Databricks,
            query,
            placed: true,
            expected_mention: "CAST(JSON_ARRAY_LENGTH((`j`)) AS DECIMAL(9,0)) AS `r` FROM `t`",
        },
        StepCallTestCase {
            description: "a Databricks query's own call is an unknown function, never a step",
            writer: Dialect::Databricks,
            query,
            placed: false,
            expected_mention: "sqlbabel_step",
        },
        StepCallTestCase {
            description: "Databricks fills ARRAY_CONTAINS once: a needle spelling a placeholder keeps its text",
            writer: Dialect::Databricks,
            query: CONTAINS_QUERY,
            placed: true,
            expected_mention: "e -> TO_JSON(e)), TO_JSON(PARSE_JSON(('\"{array}\"')))) END",
        },
        StepCallTestCase {
            description: "Databricks raises each ARRAY_CONTAINS guard with the message its call carries",
            writer: Dialect::Databricks,
            query: CONTAINS_QUERY,
            placed: true,
            expected_mention: "THEN CAST(RAISE_ERROR('g#?: b') AS BOOLEAN) ELSE",
        },
        StepCallTestCase {
            description: "BigQuery reads a VARIANT string root as its decoded text",
            writer: Dialect::BigQuery,
            query: TEXT_QUERY,
            placed: true,
            expected_mention: "THEN JSON_VALUE((v)) ELSE",
        },
        StepCallTestCase {
            description: "Databricks raises the VARIANT output guard with the message its call carries",
            writer: Dialect::Databricks,
            query: OUTPUT_QUERY,
            placed: true,
            expected_mention: "THEN CAST(RAISE_ERROR('g#?: a') AS STRING) ELSE",
        },
        StepCallTestCase {
            description: "BigQuery raises the VARIANT output guard with the message its call carries",
            writer: Dialect::BigQuery,
            query: OUTPUT_QUERY,
            placed: true,
            expected_mention: "THEN ERROR('g#?: a') ELSE",
        },
        StepCallTestCase {
            description: "BigQuery fills ARRAY_CONTAINS once: a needle spelling a placeholder keeps its text",
            writer: Dialect::BigQuery,
            query: CONTAINS_QUERY,
            placed: true,
            expected_mention: "ELSE IF(STARTS_WITH(('\"{array}\"'), '\"'), CONCAT('S', JSON_VALUE(('\"{array}\"'))), CONCAT('R', ('\"{array}\"'))) IN (SELECT",
        },
        StepCallTestCase {
            description: "Databricks holds the checked read of a NUMBER(38,0) column's text as the column's digits",
            writer: Dialect::Databricks,
            query: "WITH t AS (SELECT CAST(617700169957507071 AS DECIMAL(38,0)) AS c, CAST('[1]' AS JSON) AS a) SELECT sqlbabel_step('snowflake.array_contains', sqlbabel.json_checked_v7('#0123456789ab', CAST(CAST(c AS VARCHAR) AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$']), a, 'g#?: a', 'g#?: b') AS r FROM t",
            placed: true,
            expected_mention: "TO_JSON(PARSE_JSON((CAST(`c` AS STRING))))",
        },
        StepCallTestCase {
            description: "the checked read of a fractional NUMBER's text has no Databricks rule: its JSON text need not be the decimal's",
            writer: Dialect::Databricks,
            query: "WITH t AS (SELECT CAST(1.50 AS DECIMAL(10,2)) AS c, CAST('[1]' AS JSON) AS a) SELECT sqlbabel_step('snowflake.array_contains', sqlbabel.json_checked_v7('#0123456789ab', CAST(CAST(c AS VARCHAR) AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$']), a, 'g#?: a', 'g#?: b') AS r FROM t",
            placed: true,
            expected_mention: "no rule handles `qualified_name` set on function",
        },
        StepCallTestCase {
            description: "a placed call over an operand of another type",
            writer: Dialect::Databricks,
            query: "WITH t AS (SELECT '[1,2]' AS s) SELECT sqlbabel_step('snowflake.array_size', s) AS r FROM t",
            placed: true,
            expected_mention: "the step operand has another type",
        },
    ];
    for test_case in test_cases {
        let options = DuckdbOptions {
            steps: test_case.placed,
            ..DuckdbOptions::default()
        };
        let outcome = analyze_project(test_case.query, &Map::new(), (test_case.writer, options))
            .map_or_else(|refusal| refusal.reason, |converted| converted.sql);
        assert!(
            outcome.contains(test_case.expected_mention),
            "{}: {outcome}",
            test_case.description
        );
    }
}

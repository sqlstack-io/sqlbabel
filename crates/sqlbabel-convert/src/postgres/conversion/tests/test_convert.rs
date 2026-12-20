//! PostgreSQL statements converted to DuckDB, and the ones refused.

use crate::postgres::analysis::main::typed_calls::typed_calls;
use sqlbabel_diagnostics::refusals::models::RefusalCategory;

use crate::postgres::analysis::main::analyze::analyze;
use crate::postgres::conversion::models::{Net, PostgresType, Shape};
use crate::postgres::conversion::tests::helpers::recorded_calls;
use crate::postgres::conversion::tests::test_types::{
    CategoryTestCase, ConstructTestCase, ConvertTestCase, DivergenceTestCase, ReasonTestCase,
    RecordedCallTestCase, RefuseTestCase,
};

pub(crate) const FIXTURE: &str = "WITH input AS (SELECT * FROM (VALUES (1, CAST(-7 AS integer), CAST('a' AS text), \
     CAST(2.5 AS double precision))) AS input(ordinal, x1, s, d)) ";

#[test]
fn given_a_query_over_the_fixture_when_converted_then_duckdb_sql_computes_as_postgres_does() {
    let test_cases = [
        ConvertTestCase {
            description: "geometric literals fold at convert time to the text PostgreSQL writes: a path scaled by a point, a path's length",
            query: "SELECT path '((0,0),(1,0),(1,1))' * point '(3.0,0)' AS a, @-@ path '[(0,0),(1,0),(1,1)]' AS b FROM input",
            expected_sql: &["SELECT '((0,0),(3,0),(3,3))' AS \"a\", CAST(2.0 AS DOUBLE) AS \"b\""],
            expected_types: &[PostgresType::Geometric(Shape::Path), PostgresType::Double],
        },
        ConvertTestCase {
            description: "\"char\" reads a backslash and three octal digits as that byte; a path plus an untyped string reads it as a path, which path_add makes NULL beside a closed one; @@ of a polygon raises where the radius poly_center drops overflows",
            query: "SELECT CAST('\\101' AS \"char\") AS a, path '[(0,0)]' + '(1,1)' AS b, @@ polygon '((1e308,0),(-1e308,0))' AS c FROM input",
            expected_sql: &[
                "'A' AS \"a\"",
                "[CAST(NULL AS STRUCT(closed BOOLEAN",
                "[CAST(error('value out of range: overflow') AS STRUCT(x DOUBLE, y DOUBLE))]",
            ],
            expected_types: &[
                PostgresType::Char,
                PostgresType::Geometric(Shape::Path),
                PostgresType::Geometric(Shape::Point),
            ],
        },
        ConvertTestCase {
            description: "set_masklen of a literal length folds PostgreSQL's -1, the family's whole address, at convert time",
            query: "SELECT set_masklen(CAST(s AS inet), 3) AS a, set_masklen(CAST(s AS cidr), -1) AS b FROM input",
            expected_sql: &[
                "list_transform([3], lambda net_bits:",
                "list_transform([if(net_a['family'] = 4, 32, 128)], lambda net_bits:",
            ],
            expected_types: &[
                PostgresType::Network(Net::Inet),
                PostgresType::Network(Net::Cidr),
            ],
        },
        ConvertTestCase {
            description: "text read as a point raises PostgreSQL's input error where it holds no number",
            query: "SELECT CAST(s AS point) AS a FROM input",
            expected_sql: &["error('argument rejected: invalid input syntax for type point')"],
            expected_types: &[PostgresType::Geometric(Shape::Point)],
        },
        ConvertTestCase {
            description: "money reads text under lc_monetary C into cents, rounding half up, and folds a literal, -0.004 to zero cents",
            query: "SELECT CAST(s AS money) AS a, CAST('-0.004' AS money) AS b, CAST('(1,234.565)' AS money) AS c FROM input",
            expected_sql: &[
                "error('value out of range for type money')",
                "'$0.00' AS \"b\"",
                "'-$1,234.57' AS \"c\"",
            ],
            expected_types: &[
                PostgresType::Money,
                PostgresType::Money,
                PostgresType::Money,
            ],
        },
        ConvertTestCase {
            description: "the clock values written without parentheses read the transaction's start, each typed as PostgreSQL types it",
            query: "SELECT current_date AS a, current_timestamp AS b, localtimestamp AS c, localtime AS d FROM input",
            expected_sql: &[
                "SELECT current_date() AS \"a\", get_current_timestamp() AS \"b\", current_localtimestamp() AS \"c\", current_localtime() AS \"d\"",
            ],
            expected_types: &[
                PostgresType::Date,
                PostgresType::Timestamptz,
                PostgresType::Timestamp,
                PostgresType::Time,
            ],
        },
        ConvertTestCase {
            description: "width_bucket of the largest integer count raises where the operand reaches the upper bound, as count + 1 overflows",
            query: "SELECT width_bucket(x1, 0, 10, 2147483647) AS a FROM input",
            expected_sql: &["CAST(error('integer out of range') AS INTEGER)"],
            expected_types: &[PostgresType::Integer],
        },
        ConvertTestCase {
            description: "-2147483648 is cast to INTEGER, which DuckDB would read as BIGINT, so INT4 arithmetic on it still overflows; -2147483647 stays as written",
            query: "SELECT -2147483648 AS a, -2147483647 AS b FROM input",
            expected_sql: &[
                "CAST(-2147483648 AS INTEGER) AS \"a\"",
                "-2147483647 AS \"b\"",
            ],
            expected_types: &[PostgresType::Integer, PostgresType::Integer],
        },
        ConvertTestCase {
            description: "-2147483648 folded from an integer cast or as an int4range bound is cast to INTEGER too, so subtracting 1 overflows",
            query: "SELECT CAST(-2147483648 AS integer) - 1 AS a, '-2147483648'::int - 1 AS b, lower(int4range(-2147483648, 0)) - 1 AS c FROM input",
            expected_sql: &[
                "(CAST(-2147483648 AS INTEGER) - 1) AS \"a\"",
                "(CAST(-2147483648 AS INTEGER) - 1) AS \"b\"",
                "'value': CAST(-2147483648 AS INTEGER), 'step': 0}",
            ],
            expected_types: &[
                PostgresType::Integer,
                PostgresType::Integer,
                PostgresType::Integer,
            ],
        },
        ConvertTestCase {
            description: "ANY and ALL over an array guard a computed array against NULL, which DuckDB reads as empty, and fold a written or NULL one",
            query: "SELECT x1 <> ALL(array_append(ARRAY[x1], 2)) AS a, x1 = ANY(ARRAY[x1, 2]) AS b, x1 = ANY(NULL) AS c FROM input",
            expected_sql: &[
                " IS NOT NULL THEN \"x1\" <> ALL(",
                "(\"x1\" = ANY([\"x1\", 2])) AS \"b\"",
                "CAST(NULL AS BOOLEAN) AS \"c\"",
            ],
            expected_types: &[
                PostgresType::Boolean,
                PostgresType::Boolean,
                PostgresType::Boolean,
            ],
        },
        ConvertTestCase {
            description: "json_each writes a JSON null member as null, where json_each_text gives NULL, each as PostgreSQL's record text",
            query: "SELECT json_each(CAST('{\"d\":null}' AS json)) AS a FROM input ORDER BY ordinal",
            expected_sql: &["coalesce(CAST(e['value'] AS VARCHAR), 'null')"],
            expected_types: &[PostgresType::Record],
        },
        ConvertTestCase {
            description: "jsonb_set without create and #- return an empty jsonb before reading the path, as PostgreSQL does; jsonb_set with create reads it",
            query: "SELECT jsonb_set(CAST(s AS jsonb), '{a}', '1', false) AS a, CAST(s AS jsonb) #- '{a}' AS b, jsonb_set(CAST(s AS jsonb), '{a}', '1') AS c FROM input",
            expected_sql: &["IN ('[]', '{}') THEN", "WHEN json_type("],
            expected_types: &[
                PostgresType::Jsonb,
                PostgresType::Jsonb,
                PostgresType::Jsonb,
            ],
        },
        ConvertTestCase {
            description: "jsonb_set_lax applies its NULL treatment on the rows where a value read at run time is NULL, and edits with the value on the rest",
            query: "SELECT jsonb_set_lax(CAST('{\"a\":1}' AS jsonb), '{a}', to_jsonb(x1)) AS a FROM input",
            expected_sql: &["CASE WHEN to_json(\"x1\") IS NULL THEN"],
            expected_types: &[PostgresType::Jsonb],
        },
        ConvertTestCase {
            description: "jsonb_to_recordset of a value read at run time raises for an element that is no object, as PostgreSQL does",
            query: "SELECT t.a AS a FROM input, jsonb_to_recordset(CAST(s AS jsonb)) AS t(a integer)",
            expected_sql: &[
                "lambda o: CASE WHEN json_type(o) = 'OBJECT' THEN o ELSE CAST(error('argument rejected: argument of jsonb_to_recordset must be an array of objects') AS JSON) END",
            ],
            expected_types: &[PostgresType::Integer],
        },
        ConvertTestCase {
            description: "array_fill of dimensions read at run time checks them in PostgreSQL's order and builds the nested text from the last dimension out",
            query: "SELECT array_fill(x1, ARRAY[x1, 2]) AS a FROM input",
            expected_sql: &[
                "dimension array or low bound array cannot be null",
                "dimension values cannot be null",
                "list_reduce(list_reverse(",
            ],
            expected_types: &[PostgresType::IntegerArrayText],
        },
        ConvertTestCase {
            description: "ARRAY[] of arrays whose lengths differ raises as PostgreSQL does, and malformed array text raises as array_in does",
            query: "SELECT ARRAY[ARRAY[x1], ARRAY[x1, x1]] AS a, CAST('{1,,2}' AS integer[]) AS b FROM input",
            expected_sql: &[
                "CAST(error('argument rejected: multidimensional arrays must have array expressions with matching dimensions') AS VARCHAR) AS \"a\"",
                "CAST(error('argument rejected: malformed array literal') AS INTEGER[])",
            ],
            expected_types: &[PostgresType::IntegerArrayText, PostgresType::IntegerArray],
        },
        ConvertTestCase {
            description: "ARRAY[] of arrays read at run time is empty when each is NULL or empty, and raises when only some are",
            query: "SELECT ARRAY[CAST(NULL AS integer[]), array_remove(ARRAY[x1], x1)] AS a FROM input",
            expected_sql: &[
                "(CASE WHEN coalesce(len(CAST(NULL AS INTEGER[])), 0) = 0 AND coalesce(len(",
                "THEN '{}' WHEN coalesce(len(CAST(NULL AS INTEGER[])), 0) = 0 OR coalesce(len(",
            ],
            expected_types: &[PostgresType::IntegerArrayText],
        },
        ConvertTestCase {
            description: "numeric division gives NULL for a NULL dividend over zero, and shifts its digits only while they fit 38",
            query: "SELECT CAST(NULL AS numeric) / 0 AS a, sqrt(CAST(x1 AS numeric)) AS b FROM input",
            expected_sql: &[
                "CASE WHEN struct_extract(pg_div, 'd') = 0 AND struct_extract(pg_div, 'n') IS NOT NULL",
                "lambda pg_m: CASE WHEN length(CAST(abs(pg_m) AS VARCHAR)) + 2 * pg_rscale - 0 > 38",
            ],
            expected_types: &[
                crate::postgres::conversion::_helpers::functions::exact_numerics::HELD,
                crate::postgres::conversion::_helpers::functions::exact_numerics::HELD,
            ],
        },
        ConvertTestCase {
            description: "generate_series of an integer column to a numeric adds in DECIMAL, which a BIGINT start would overflow",
            query: "SELECT generate_series(x1, 7.5) AS a FROM input ORDER BY x1",
            expected_sql: &["CAST(CAST(\"x1\" AS DECIMAL(38, 0)) + "],
            expected_types: &[PostgresType::Numeric {
                precision: 38,
                scale: 0,
                declared: false,
                uniform: true,
            }],
        },
        ConvertTestCase {
            description: "generate_series of a literal integer to a literal numeric adds as written when the sum fits BIGINT",
            query: "SELECT generate_series(1, 3.5) AS a FROM input ORDER BY x1",
            expected_sql: &["CAST(1 + "],
            expected_types: &[PostgresType::Numeric {
                precision: 38,
                scale: 0,
                declared: false,
                uniform: true,
            }],
        },
        ConvertTestCase {
            description: "a jsonpath selects lax mode's items at run time, jsonb_path_match raising unless they are one boolean or null where @@ gives NULL",
            query: "SELECT jsonb_path_match(CAST('[true,false]' AS jsonb), '$[*]') AS a, CAST('{\"a\":[1]}' AS jsonb) @@ 'lax $.a' AS b, jsonb_path_query_array(CAST('[1,2]' AS jsonb), '$[*]') AS c FROM input",
            expected_sql: &[
                "CAST(error('argument rejected: single boolean result is expected') AS BOOLEAN)",
                "ELSE CAST(NULL AS BOOLEAN) END",
                "to_json(list_reduce(CAST(['A'] AS VARCHAR[])",
            ],
            expected_types: &[
                PostgresType::Boolean,
                PostgresType::Boolean,
                PostgresType::Jsonb,
            ],
        },
        ConvertTestCase {
            description: "JSON_VALUE gives the one scalar selected as text, a boolean as t or f, and JSON_QUERY with a conditional wrapper wraps only several items",
            query: "SELECT json_value(CAST('{\"a\":true}' AS jsonb), '$.a') AS a, json_query(CAST('[1,2]' AS jsonb), '$[*]' WITH CONDITIONAL WRAPPER) AS b, json_exists('{\"a\":1}', '$.b') AS c FROM input",
            expected_sql: &[
                "THEN CASE WHEN CAST(path_found[1] AS BOOLEAN) THEN 't' ELSE 'f' END",
                "WHEN len(path_found) > 1 THEN to_json(path_found) END",
            ],
            expected_types: &[
                PostgresType::Text,
                PostgresType::Jsonb,
                PostgresType::Boolean,
            ],
        },
        ConvertTestCase {
            description: "JSON_ARRAYAGG leaves out NULLs unless NULL ON NULL is written, and JSON_OBJECTAGG WITH UNIQUE KEYS raises for a repeated key, as the aggregates PostgreSQL rewrites them into",
            query: "SELECT json_arrayagg(x1 ORDER BY ordinal) AS a, json_arrayagg(x1 ORDER BY ordinal NULL ON NULL RETURNING jsonb) AS b, json_objectagg(s : x1 WITH UNIQUE KEYS RETURNING jsonb) AS c FROM input",
            expected_sql: &[
                "FILTER (WHERE \"x1\" IS NOT NULL), ', ') || ']', '[]')",
                "to_json(list(to_json(\"x1\") ORDER BY \"ordinal\" ASC NULLS LAST))",
                "duplicate JSON object key value",
            ],
            expected_types: &[
                PostgresType::JsonText,
                PostgresType::Jsonb,
                PostgresType::Jsonb,
            ],
        },
        ConvertTestCase {
            description: "current_setting of the zone is NULL for a NULL missing_ok, as the function is strict",
            query: "SELECT current_setting('TimeZone', x1 > 0) AS a, current_setting('TimeZone', NULL) AS b, current_setting('TimeZone', true) AS c FROM input",
            expected_sql: &[
                "CASE WHEN (\"x1\" > 0) IS NOT NULL THEN current_setting('timezone') END AS \"a\"",
                "CAST(NULL AS VARCHAR) AS \"b\"",
                "current_setting('timezone') AS \"c\"",
            ],
            expected_types: &[PostgresType::Text, PostgresType::Text, PostgresType::Text],
        },
        ConvertTestCase {
            description: "json_to_record and jsonb_to_record are NULL for NULL, folded for a NULL literal, and raise PostgreSQL's error for any other value",
            query: "SELECT json_to_record(CAST(s AS json)) AS a, jsonb_to_record(CAST(s AS jsonb)) AS b, json_to_record(NULL) AS c, json_to_record(CAST('{\"a\": 1}' AS json)) AS d FROM input",
            expected_sql: &[
                "(CASE WHEN '{\"a\": 1}' IS NOT NULL THEN CAST(error('argument rejected: could not determine row type for result of json_to_record') AS VARCHAR) END) AS \"d\"",
                " IS NOT NULL THEN CAST(error('argument rejected: could not determine row type for result of json_to_record') AS VARCHAR) END)",
                " IS NOT NULL THEN CAST(error('argument rejected: could not determine row type for result of jsonb_to_record') AS VARCHAR) END)",
                "CAST(NULL AS VARCHAR) AS \"c\"",
            ],
            expected_types: &[
                PostgresType::Record,
                PostgresType::Record,
                PostgresType::Record,
                PostgresType::Record,
            ],
        },
        ConvertTestCase {
            description: "grouping under a plain GROUP BY is 0 in the select list and HAVING, as every row groups by every key",
            query: "SELECT x1, grouping(x1, s) AS g FROM input GROUP BY x1, s HAVING grouping(x1) = 0",
            expected_sql: &["0 AS \"g\"", "HAVING (0 = 0)"],
            expected_types: &[PostgresType::Integer, PostgresType::Integer],
        },
        ConvertTestCase {
            description: "the search path's functions are the profile's schemas, as PostgreSQL's types: name and name[]",
            query: "SELECT current_schema AS a, current_schema() AS b, current_schemas(true) AS c, current_schemas(false) AS d FROM input",
            expected_sql: &[
                "'public' AS \"a\"",
                "'public' AS \"b\"",
                "'{pg_catalog,public}' AS \"c\"",
                "'{public}' AS \"d\"",
            ],
            expected_types: &[
                PostgresType::Name,
                PostgresType::Name,
                PostgresType::NameArray,
                PostgresType::NameArray,
            ],
        },
        ConvertTestCase {
            description: "the search path's schemas cast to text and text[] fold to PostgreSQL's array text",
            query: "SELECT current_schemas(true)::text AS a, CAST(current_schemas(false) AS text[]) AS b FROM input",
            expected_sql: &["'{pg_catalog,public}' AS \"a\"", "'{public}' AS \"b\""],
            expected_types: &[PostgresType::Text, PostgresType::TextArray],
        },
        ConvertTestCase {
            description: "OVERLAPS of literal periods, put in order, compares them without NULL handling",
            query: "SELECT (DATE '2001-12-21', DATE '2001-02-16') OVERLAPS (DATE '2001-10-30', DATE '2002-10-30') AS r FROM input",
            expected_sql: &[
                "((least(DATE '2001-12-21', DATE '2001-02-16') < greatest(DATE '2001-10-30', DATE '2002-10-30') AND least(DATE '2001-10-30', DATE '2002-10-30') < greatest(DATE '2001-12-21', DATE '2001-02-16')) OR least(DATE '2001-12-21', DATE '2001-02-16') = least(DATE '2001-10-30', DATE '2002-10-30')) AS \"r\"",
            ],
            expected_types: &[PostgresType::Boolean],
        },
        ConvertTestCase {
            description: "OVERLAPS of a plain end and a NULL end writes each in place and keeps the NULL end, by the standard's definition",
            query: "SELECT (current_date, NULL) OVERLAPS (DATE '2001-01-01', DATE '2001-01-02') AS r FROM input",
            expected_sql: &[
                "((least(current_date(), NULL) > least(DATE '2001-01-01', DATE '2001-01-02') AND NOT (least(current_date(), NULL) >= greatest(DATE '2001-01-01', DATE '2001-01-02') AND CASE WHEN current_date() > NULL THEN current_date() WHEN current_date() <= NULL THEN NULL END >= greatest(",
            ],
            expected_types: &[PostgresType::Boolean],
        },
        ConvertTestCase {
            description: "OVERLAPS of a computed end and a NULL end binds the ends once and keeps the NULL end typed",
            query: "SELECT (DATE '2001-01-01' + x1, NULL) OVERLAPS (DATE '2001-01-01', DATE '2001-01-02') AS r FROM input",
            expected_sql: &[
                "'e1': CAST(NULL AS DATE), 's2': DATE '2001-01-01', 'e2': DATE '2001-01-02'}], lambda period_ends: ((least(period_ends['s1'], period_ends['e1']) > least(period_ends['s2'], period_ends['e2'])",
                "CASE WHEN period_ends['s1'] > period_ends['e1'] THEN period_ends['s1'] WHEN period_ends['s1'] <= period_ends['e1'] THEN period_ends['e1'] END",
            ],
            expected_types: &[PostgresType::Boolean],
        },
        ConvertTestCase {
            description: "OVERLAPS of a period given by its length adds the length to its start",
            query: "SELECT (TIMESTAMP '2001-02-16 00:00:00', INTERVAL '100 days') OVERLAPS (TIMESTAMP '2001-10-30 00:00:00', TIMESTAMP '2002-10-30 00:00:00') AS r FROM input",
            expected_sql: &[
                "SELECT list_transform([{'s1': TIMESTAMP '2001-02-16 00:00:00', 'e1': (CASE WHEN ",
                "'s2': TIMESTAMP '2001-10-30 00:00:00', 'e2': TIMESTAMP '2002-10-30 00:00:00'}], lambda period_ends: ((least(period_ends['s1'], period_ends['e1']) > least(period_ends['s2'], period_ends['e2']) AND NOT (",
                ")[1] AS \"r\"",
            ],
            expected_types: &[PostgresType::Boolean],
        },
        ConvertTestCase {
            description: "interval literals under a field qualifier fold as PostgreSQL reads them: a bare integer in the lowest field, the parts below it truncated toward zero, the seconds rounded half away from zero",
            query: "SELECT INTERVAL '2' DAY TO HOUR AS a, INTERVAL '1 day 02:03:04.5' DAY TO MINUTE AS b, INTERVAL '-14 months' YEAR AS c, INTERVAL '-02:03:04.5' SECOND(0) AS d, INTERVAL(1) '00:00:04.25' AS e, INTERVAL '25 hours' DAY AS f FROM input",
            expected_sql: &[
                "CAST(INTERVAL '02:00:00' AS VARCHAR)",
                "CAST(INTERVAL '1 day 02:03:00' AS VARCHAR)",
                "CAST(INTERVAL '-1 year' AS VARCHAR)",
                "CAST(INTERVAL '-02:03:05' AS VARCHAR)",
                "CAST(INTERVAL '00:00:04.300000' AS VARCHAR)",
                "CAST(INTERVAL '00:00:00' AS VARCHAR)",
            ],
            expected_types: &[
                PostgresType::Interval,
                PostgresType::Interval,
                PostgresType::Interval,
                PostgresType::Interval,
                PostgresType::Interval,
                PostgresType::Interval,
            ],
        },
        ConvertTestCase {
            description: "an interval value cast to a qualified interval drops the parts below its lowest field",
            query: "SELECT CAST(INTERVAL '1 day' * x1 AS interval hour) AS a FROM input",
            expected_sql: &[" % 3600000000))"],
            expected_types: &[PostgresType::Interval],
        },
        ConvertTestCase {
            description: "pg_size_pretty of a bigint literal folds to PostgreSQL's text, and of a column walks its units",
            query: "SELECT pg_size_pretty(10240::bigint) AS a, pg_size_pretty(9223372036854775807::bigint) AS b, pg_size_pretty(CAST(x1 AS bigint) * 1000) AS c FROM input",
            expected_sql: &[
                "'10 kB' AS \"a\"",
                "'8192 PB' AS \"b\"",
                " // 512) > -20479 AND (",
                " // 2 AS VARCHAR) || ' PB' END AS \"c\"",
            ],
            expected_types: &[PostgresType::Text, PostgresType::Text, PostgresType::Text],
        },
        ConvertTestCase {
            description: "a numeric whose digits all follow the point widens before DuckDB writes it as text, which would drop the leading zero",
            query: "SELECT CAST(CAST(x1 AS numeric(2, 2)) AS text) AS a, pg_size_pretty(CAST(x1 AS numeric(3, 3))) AS b, CAST(CAST(x1 AS numeric(3, 2)) AS text) AS c FROM input",
            expected_sql: &[
                " AS DECIMAL(2, 2)) AS DECIMAL(3, 2)) AS VARCHAR) AS \"a\"",
                " AS DECIMAL(3, 3)) AS DECIMAL(4, 3)) AS VARCHAR) || ' bytes'",
                " AS DECIMAL(3, 2)) AS VARCHAR) AS \"c\"",
            ],
            expected_types: &[PostgresType::Text; 3],
        },
        ConvertTestCase {
            description: "pg_size_pretty of a numeric writes bytes as its text and walks its whole part past them",
            query: "SELECT pg_size_pretty(CAST(x1 AS numeric(20, 2))) AS a FROM input",
            expected_sql: &[
                " AS VARCHAR) || ' bytes' WHEN (CAST(trunc(",
                " AS HUGEINT) // 512) > -20479 AND (",
            ],
            expected_types: &[PostgresType::Text],
        },
        ConvertTestCase {
            description: "an interval literal PostgreSQL reads as one malformed field folds to its input error",
            query: "SELECT INTERVAL 'x1' AS a, CAST(' Ab12 ' AS interval) AS b FROM input",
            expected_sql: &[
                "CAST(CAST(error('argument rejected: invalid input syntax for type interval') AS INTERVAL) AS VARCHAR)",
            ],
            expected_types: &[PostgresType::Interval; 2],
        },
        ConvertTestCase {
            description: "pg_input_is_valid of literal integer text folds: in range, past the range, or with a character integer input never reads",
            query: "SELECT pg_input_is_valid(' 0x1F ', 'smallint') AS a, pg_input_is_valid('40000', 'smallint') AS b, pg_input_is_valid('12.5', 'integer') AS c FROM input",
            expected_sql: &["true AS \"a\"", "false AS \"b\"", "false AS \"c\""],
            expected_types: &[PostgresType::Boolean; 3],
        },
        ConvertTestCase {
            description: "pg_size_bytes of a literal folds exactly at any precision, its three errors included",
            query: "SELECT pg_size_bytes('0.49999999999999999999999 B') AS a, pg_size_bytes(' 1.5 MB ') AS b, pg_size_bytes('1 XB') AS c, pg_size_bytes('1e 3') AS d, pg_size_bytes('8192 PB') AS e FROM input",
            expected_sql: &[
                "CAST(0 AS BIGINT) AS \"a\"",
                "CAST(1572864 AS BIGINT) AS \"b\"",
                "CAST(error('argument rejected: invalid size') AS BIGINT) AS \"c\"",
                "CAST(error('text rejected as a number: invalid input syntax for type numeric') AS BIGINT) AS \"d\"",
                "CAST(error('bigint out of range') AS BIGINT) AS \"e\"",
            ],
            expected_types: &[PostgresType::BigInt; 5],
        },
        ConvertTestCase {
            description: "width_bucket over constant bounds and count folds every check but the operand's NaN and the range's width",
            query: "SELECT width_bucket(d, 0, 10, 4) AS a, width_bucket(x1, 10, 0, 4) AS b FROM input",
            expected_sql: &[
                "(CASE WHEN \"d\" IS NULL THEN NULL WHEN isnan(\"d\") THEN CAST(error('argument rejected: operand, lower bound, and upper bound cannot be NaN') AS INTEGER) ELSE CASE WHEN \"d\" < CAST(0.0 AS DOUBLE) THEN 0 WHEN \"d\" >= CAST(10.0 AS DOUBLE) THEN 5 ELSE least(CAST(floor(4 * (\"d\" / CAST(10.0 AS DOUBLE))) AS INTEGER), 3) + 1 END END) AS \"a\"",
                "ELSE least(CAST(floor(4 * ((CAST(10.0 AS DOUBLE) - CAST(\"x1\" AS DOUBLE)) / CAST(10.0 AS DOUBLE))) AS INTEGER), 3) + 1 END END) AS \"b\"",
            ],
            expected_types: &[PostgresType::Integer, PostgresType::Integer],
        },
        ConvertTestCase {
            description: "localtime(p) rounds the transaction's start half up to p digits, and to 24:00:00 where that passes midnight",
            query: "SELECT localtime(0) AS a, localtime(6) AS b, localtime AS c FROM input",
            expected_sql: &[
                "CASE WHEN CAST(time_bucket(INTERVAL '1000000 microseconds', current_localtimestamp() + INTERVAL '500000 microseconds') AS DATE) > current_date() THEN TIME '24:00:00' ELSE CAST(time_bucket(INTERVAL '1000000 microseconds', current_localtimestamp() + INTERVAL '500000 microseconds') AS TIME) END AS \"a\"",
                "current_localtime() AS \"b\"",
                "current_localtime() AS \"c\"",
            ],
            expected_types: &[PostgresType::Time, PostgresType::Time, PostgresType::Time],
        },
        ConvertTestCase {
            description: "current_setting of the zone, in any case and with missing_ok, reads DuckDB's TimeZone",
            query: "SELECT current_setting('TimeZone') AS a, current_setting('timezone', true) AS b FROM input",
            expected_sql: &[
                "current_setting('timezone') AS \"a\"",
                "current_setting('timezone') AS \"b\"",
            ],
            expected_types: &[PostgresType::Text, PostgresType::Text],
        },
        ConvertTestCase {
            description: "N'...' compared with a string compares both without trailing spaces, neither padded nor truncated to the other's length",
            query: "SELECT N'a' = 'abc' AS a, N'a' < 'abc' AS b, N'ab ' = 'ab' AS c, N'a' = N'abc' AS d FROM input",
            expected_sql: &[
                "('a' = 'abc') AS \"a\"",
                "('a' < 'abc') AS \"b\"",
                "('ab' = 'ab') AS \"c\"",
                "('a' = 'abc') AS \"d\"",
            ],
            expected_types: &[
                PostgresType::Boolean,
                PostgresType::Boolean,
                PostgresType::Boolean,
                PostgresType::Boolean,
            ],
        },
        ConvertTestCase {
            description: "min, lag and first_value of character(3) return bpchar with no length, as PostgreSQL types them",
            query: "SELECT min(CAST(s AS char(3))) OVER () AS a, lag(CAST(s AS char(3))) OVER (ORDER BY ordinal) AS b, first_value(CAST(s AS char(3))) OVER (ORDER BY ordinal) AS c FROM input",
            expected_sql: &[],
            expected_types: &[
                PostgresType::Bpchar {
                    length: 3,
                    declared: false,
                },
                PostgresType::Bpchar {
                    length: 3,
                    declared: false,
                },
                PostgresType::Bpchar {
                    length: 3,
                    declared: false,
                },
            ],
        },
        ConvertTestCase {
            description: "a USING join's alias reads the merged column, the right side's for a right join",
            query: "SELECT j.x1 AS a FROM input AS l RIGHT JOIN input AS r USING (x1) AS j",
            expected_sql: &["SELECT \"r\".\"x1\" AS \"a\" FROM"],
            expected_types: &[PostgresType::Integer],
        },
        ConvertTestCase {
            description: "now() and transaction_timestamp() read the transaction's start as DuckDB's now() does",
            query: "SELECT now() AS a, transaction_timestamp() AS b FROM input",
            expected_sql: &["SELECT now() AS \"a\", now() AS \"b\""],
            expected_types: &[PostgresType::Timestamptz, PostgresType::Timestamptz],
        },
        ConvertTestCase {
            description: "a clock value of a precision rounds half up to it, six digits left as they are",
            query: "SELECT current_timestamp(0) AS a, localtimestamp(3) AS b, current_timestamp(6) AS c FROM input",
            expected_sql: &[
                "time_bucket(INTERVAL '1000000 microseconds', get_current_timestamp() + INTERVAL '500000 microseconds') AS \"a\"",
                "time_bucket(INTERVAL '1000 microseconds', current_localtimestamp() + INTERVAL '500 microseconds') AS \"b\"",
                "get_current_timestamp() AS \"c\"",
            ],
            expected_types: &[
                PostgresType::Timestamptz,
                PostgresType::Timestamp,
                PostgresType::Timestamptz,
            ],
        },
        ConvertTestCase {
            description: "a cast to a timestamp precision moves a half away from PostgreSQL's 2000 epoch, folded for literals whose year shows the side",
            query: "SELECT CAST(CAST(s AS timestamp) AS timestamp(0)) AS a, CAST('2026-01-01 00:00:00.5' AS timestamp(1)) AS b, CAST('1990-01-01 00:00:00.5' AS timestamp(0)) AS c FROM input",
            expected_sql: &[
                "CASE WHEN ",
                " < TIMESTAMP '2000-01-01 00:00:00' THEN INTERVAL '499999 microseconds' ELSE INTERVAL '500000 microseconds' END) AS \"a\"",
                "time_bucket(INTERVAL '100000 microseconds', TIMESTAMP '2026-01-01 00:00:00.5' + INTERVAL '50000 microseconds') AS \"b\"",
                "time_bucket(INTERVAL '1000000 microseconds', TIMESTAMP '1990-01-01 00:00:00.5' + INTERVAL '499999 microseconds') AS \"c\"",
            ],
            expected_types: &[
                PostgresType::Timestamp,
                PostgresType::Timestamp,
                PostgresType::Timestamp,
            ],
        },
        ConvertTestCase {
            description: "random of literal bounds the wrong way round raises without a run-time check",
            query: "SELECT random(5, 1) AS r FROM input",
            expected_sql: &[
                "SELECT CAST(error('argument rejected: lower bound must be less than or equal to upper bound') AS INTEGER) AS \"r\"",
            ],
            expected_types: &[PostgresType::Integer],
        },
        ConvertTestCase {
            description: "random of literal bounds in order needs no check, and of a column checks them at run time",
            query: "SELECT random(1, 6) AS a, random(x1, 6) AS b FROM input",
            expected_sql: &[
                "SELECT CAST(CAST(1 AS BIGINT) + floor(random() * (CAST(6 AS BIGINT) - CAST(1 AS BIGINT) + 1)) AS INTEGER) AS \"a\"",
                "WHEN CAST(\"x1\" AS BIGINT) > CAST(6 AS BIGINT) THEN CAST(error(",
            ],
            expected_types: &[PostgresType::Integer, PostgresType::Integer],
        },
        ConvertTestCase {
            description: "age of finite timestamp literals is DuckDB's age, with no guard",
            query: "SELECT age(TIMESTAMP '2024-03-31 00:00', TIMESTAMP '2024-02-29 12:00') AS r FROM input",
            expected_sql: &[
                "CAST(age(TIMESTAMP '2024-03-31 00:00', TIMESTAMP '2024-02-29 12:00') AS VARCHAR)",
            ],
            expected_types: &[PostgresType::Interval],
        },
        ConvertTestCase {
            description: "age of an infinite timestamp raises, and one argument counts from today's midnight",
            query: "SELECT age(TIMESTAMP 'infinity', TIMESTAMP '2024-01-01 00:00') AS a, age(TIMESTAMPTZ '2024-01-01 00:00+00') AS b FROM input",
            expected_sql: &[
                "(CASE WHEN isinf(TIMESTAMP 'infinity') THEN CAST(error('no rule holds the infinite interval age gives an infinite timestamp') AS INTERVAL) ELSE age(",
                "age(CAST(current_date() AS TIMESTAMPTZ), ",
            ],
            expected_types: &[PostgresType::Interval, PostgresType::Interval],
        },
        ConvertTestCase {
            description: "pg_sleep and setseed run DuckDB's call and give PostgreSQL's empty void text; a float sleeps only for a finite positive length",
            query: "SELECT pg_sleep(0) IS NULL AS a, pg_sleep(d) IS NULL AS b, setseed(0.5) IS NULL AS c, pg_sleep_for(INTERVAL '00:00:00.001') IS NULL AS e FROM input",
            expected_sql: &[
                "SELECT ((CASE WHEN pg_sleep(0) IS NULL THEN '' END) IS NULL) AS \"a\"",
                "(CASE WHEN \"d\" IS NOT NULL AND pg_sleep(CASE WHEN \"d\" > 0 AND isfinite(\"d\") THEN \"d\" END) IS NULL THEN '' END)",
                "(CASE WHEN setseed(0.5) IS NULL THEN '' END)",
                "(CASE WHEN pg_sleep(epoch(INTERVAL '00:00:00.001000')) IS NULL THEN '' END)",
            ],
            expected_types: &[
                PostgresType::Boolean,
                PostgresType::Boolean,
                PostgresType::Boolean,
                PostgresType::Boolean,
            ],
        },
        ConvertTestCase {
            description: "setseed of a literal outside [-1, 1] raises without a check, and of a column checks at run time",
            query: "SELECT setseed(2) IS NULL AS a, setseed(d) IS NULL AS b FROM input",
            expected_sql: &[
                "CAST(error('argument rejected: setseed parameter is out of allowed range [-1,1]') AS VARCHAR) IS NULL",
                "(CASE WHEN NOT (\"d\" >= -1 AND \"d\" <= 1) THEN CAST(error('argument rejected: setseed parameter is out of allowed range [-1,1]') AS VARCHAR) WHEN \"d\" IS NOT NULL AND setseed(\"d\") IS NULL THEN '' END)",
            ],
            expected_types: &[PostgresType::Boolean, PostgresType::Boolean],
        },
        ConvertTestCase {
            description: "a unit is read as PostgreSQL reads it: ASCII letters lowered and cut to ten",
            query: "SELECT date_part('MILLISECONDSXX', TIMESTAMP '2016-07-30 12:34:56.5') AS r FROM input",
            expected_sql: &[
                "* 1000 + CAST(datepart('microseconds', TIMESTAMP '2016-07-30 12:34:56.5') % 1000000 AS DOUBLE) / 1000",
            ],
            expected_types: &[PostgresType::Double],
        },
        ConvertTestCase {
            description: "the year of an infinite timestamp is an infinite double",
            query: "SELECT date_part('year', TIMESTAMP 'infinity') AS r FROM input",
            expected_sql: &[
                "THEN CAST('Infinity' AS DOUBLE)",
                "THEN CAST('-Infinity' AS DOUBLE)",
            ],
            expected_types: &[PostgresType::Double],
        },
        ConvertTestCase {
            description: "a unit PostgreSQL does not recognize raises for each row with a value",
            query: "SELECT date_trunc('fortnight', TIMESTAMP '2016-07-30 12:00') AS r FROM input",
            expected_sql: &[
                "IS NOT NULL THEN CAST(error('argument rejected: unit not recognized') AS TIMESTAMP)",
            ],
            expected_types: &[PostgresType::Timestamp],
        },
        ConvertTestCase {
            description: "a timestamp moved by an interval raises past PostgreSQL's first timestamp after each step",
            query: "SELECT TIMESTAMP '2016-07-30 12:00' - INTERVAL '1 mon' AS r FROM input",
            expected_sql: &[
                "epoch_us(try(TIMESTAMP '2016-07-30 12:00' - to_months(",
                "-210866803200000000",
            ],
            expected_types: &[PostgresType::Timestamp],
        },
        ConvertTestCase {
            description: "percentile fractions are doubles, as PostgreSQL computes the row in float8, and percentile_disc takes row ceil(f × n)",
            query: "SELECT percentile_disc(0.28) WITHIN GROUP (ORDER BY x1) AS r, percentile_cont(0.29) WITHIN GROUP (ORDER BY d) AS c FROM input",
            expected_sql: &[
                "percentile_values[greatest(CAST(ceil(CAST(0.28 AS DOUBLE) * len(percentile_values)) AS BIGINT), 1)]",
                "CAST(0.29 AS DOUBLE) * (len(percentile_values) - 1)",
            ],
            expected_types: &[PostgresType::Integer, PostgresType::Double],
        },
        ConvertTestCase {
            description: "avg of doubles raises where PostgreSQL's sum of squares may overflow",
            query: "SELECT avg(d) AS r FROM input",
            expected_sql: &[
                "max(CASE WHEN isfinite(\"d\") THEN abs(\"d\") END) * count(\"d\") >= 1e153 THEN CAST(error('no rule reads doubles whose sums of squares may overflow",
            ],
            expected_types: &[PostgresType::Double],
        },
        ConvertTestCase {
            description: "an interval divided by a column is NULL for a NULL operand before the zero and NaN guards",
            query: "SELECT INTERVAL '1 day' / d AS r FROM input",
            expected_sql: &["IS NULL OR \"d\" IS NULL THEN NULL WHEN \"d\" = 0 THEN"],
            expected_types: &[PostgresType::Interval],
        },
        ConvertTestCase {
            description: "ORDER BY puts NULLs last ascending and first descending",
            query: "SELECT x1 AS r FROM input ORDER BY ordinal, r DESC",
            expected_sql: &["ORDER BY \"ordinal\" ASC NULLS LAST, \"r\" DESC NULLS FIRST"],
            expected_types: &[PostgresType::Integer],
        },
        ConvertTestCase {
            description: "x % -1 is 0, where DuckDB overflows for the smallest integer",
            query: "SELECT x1 % -1 AS r FROM input",
            expected_sql: &["(\"x1\" * 0) AS \"r\""],
            expected_types: &[PostgresType::Integer],
        },
        ConvertTestCase {
            description: "round of a double rounds half to even, as C's rint",
            query: "SELECT round(d) AS r FROM input",
            expected_sql: &["round_even(\"d\", 0)"],
            expected_types: &[PostgresType::Double],
        },
        ConvertTestCase {
            description: "an integer shift takes its count modulo 32 and wraps",
            query: "SELECT x1 << 33 AS r FROM input",
            expected_sql: &["& 4294967295) << 1)"],
            expected_types: &[PostgresType::Integer],
        },
        ConvertTestCase {
            description: "text input of literals folds as PostgreSQL reads it: blanks trimmed, a binary prefix",
            query: "SELECT CAST('12' AS integer) AS r, ' 0b11 '::int8 AS b FROM input",
            expected_sql: &["SELECT 12 AS \"r\", CAST(3 AS BIGINT) AS \"b\""],
            expected_types: &[PostgresType::Integer, PostgresType::BigInt],
        },
        ConvertTestCase {
            description: "DOUBLE constants fold at convert time, to a value or PostgreSQL's error",
            query: "SELECT 1.5::float8 + 2::float8 AS r, 1e-300::float8 * 1e-300::float8 AS u FROM input",
            expected_sql: &[
                "CAST(3.5 AS DOUBLE) AS \"r\"",
                "CAST(error('value out of range: underflow') AS DOUBLE) AS \"u\"",
            ],
            expected_types: &[PostgresType::Double, PostgresType::Double],
        },
        ConvertTestCase {
            description: "json_strip_nulls raises where DuckDB's json() would rewrite a number or an escape",
            query: "SELECT json_strip_nulls(CAST(s AS json)) AS r FROM input",
            expected_sql: &["'(?i)[0-9][.e]|-0|[0-9]{19}') OR regexp_matches("],
            expected_types: &[PostgresType::JsonText],
        },
        ConvertTestCase {
            description: "div scales both arguments to whole numbers at the wider scale, a literal folded",
            query: "SELECT div(x1, 0.5) AS r FROM input",
            expected_sql: &["((CAST(\"x1\" AS HUGEINT) * 10) // 5) AS DECIMAL(11, 0))"],
            expected_types: &[PostgresType::Numeric {
                precision: 11,
                scale: 0,
                declared: false,
                uniform: false,
            }],
        },
        ConvertTestCase {
            description: "gcd of numeric literals folds at the wider scale",
            query: "SELECT gcd(7, 2.5) AS r FROM input",
            expected_sql: &["CAST(0.5 AS DECIMAL(38, 1)) AS \"r\""],
            expected_types: &[PostgresType::Numeric {
                precision: 1,
                scale: 1,
                declared: false,
                uniform: true,
            }],
        },
        ConvertTestCase {
            description: "a string beside a numeric keeps its own digits, widening the scale",
            query: "SELECT CAST(x1 AS numeric(10,1)) + '2.25' AS r FROM input",
            expected_sql: &["+ CAST(2.25 AS DECIMAL(11, 2))"],
            expected_types: &[PostgresType::Numeric {
                precision: 12,
                scale: 2,
                declared: false,
                uniform: false,
            }],
        },
        ConvertTestCase {
            description: "a product wider than 18 digits reads one side as 19, which DuckDB keeps at 18 otherwise",
            query: "SELECT CAST(x1 AS numeric(10,0)) * CAST(x1 AS numeric(15,14)) AS r FROM input",
            expected_sql: &["AS DECIMAL(19, 0)) * CAST("],
            expected_types: &[PostgresType::Numeric {
                precision: 25,
                scale: 14,
                declared: false,
                uniform: false,
            }],
        },
        ConvertTestCase {
            description: "a bigint shift masks before re-signing, so -1 << 63 is the smallest bigint",
            query: "SELECT CAST(x1 AS bigint) << 63 AS r FROM input",
            expected_sql: &["<< 63) & 18446744073709551615)"],
            expected_types: &[PostgresType::BigInt],
        },
        ConvertTestCase {
            description: "pg_typeof folds to the type PostgreSQL resolves: smallint + smallint stays smallint",
            query: "SELECT pg_typeof(1::smallint + 1::smallint) AS r FROM input",
            expected_sql: &["SELECT 'smallint' AS \"r\""],
            expected_types: &[PostgresType::RegType],
        },
        ConvertTestCase {
            description: "bit string literals are DuckDB BIT, written out as their digits",
            query: "SELECT B'101' & B'011' AS r, X'1F' AS h FROM input",
            expected_sql: &[
                "CAST((CAST('101' AS BIT) & CAST('011' AS BIT)) AS VARCHAR) AS \"r\"",
                "CAST(CAST('00011111' AS BIT) AS VARCHAR) AS \"h\"",
            ],
            expected_types: &[
                PostgresType::Bit {
                    varying: false,
                    length: None,
                },
                PostgresType::Bit {
                    varying: false,
                    length: None,
                },
            ],
        },
        ConvertTestCase {
            description: "lower and initcap change ASCII letters only, as the C collation does",
            query: "SELECT lower(s) AS r, upper(s) AS u FROM input",
            expected_sql: &[
                "translate(\"s\", 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz') AS \"r\"",
                "translate(\"s\", 'abcdefghijklmnopqrstuvwxyz', 'ABCDEFGHIJKLMNOPQRSTUVWXYZ') AS \"u\"",
            ],
            expected_types: &[PostgresType::Text, PostgresType::Text],
        },
        ConvertTestCase {
            description: "substr keeps a NULL start NULL, which DuckDB's greatest skips",
            query: "SELECT substr(s, x1) AS r FROM input",
            expected_sql: &["substr(\"s\", (CASE WHEN \"x1\" < 1 THEN 1 ELSE \"x1\" END))"],
            expected_types: &[PostgresType::Text],
        },
        ConvertTestCase {
            description: "split_part with a literal delimiter and field needs no guard; a column field raises for 0",
            query: "SELECT split_part(s, ',', 2) AS r, split_part(s, ',', x1) AS f FROM input",
            expected_sql: &[
                "split_part(\"s\", ',', 2) AS \"r\"",
                "WHEN \"x1\" = 0 THEN CAST(error('argument rejected: field position must not be zero')",
            ],
            expected_types: &[PostgresType::Text, PostgresType::Text],
        },
        ConvertTestCase {
            description: "to_hex writes an integer's 32 bits, a literal folded",
            query: "SELECT to_hex(x1) AS r, to_hex(-1) AS l FROM input",
            expected_sql: &[
                "lower(hex(CAST(\"x1\" AS BIGINT) & 4294967295)) AS \"r\"",
                "'ffffffff' AS \"l\"",
            ],
            expected_types: &[PostgresType::Text, PostgresType::Text],
        },
        ConvertTestCase {
            description: "LIKE escapes with a backslash by default, which DuckDB's LIKE does not; a literal pattern without one needs no ESCAPE",
            query: "SELECT s LIKE s AS r, s LIKE 'a%' AS l FROM input",
            expected_sql: &[
                "(\"s\" LIKE \"s\" ESCAPE '\\') AS \"r\"",
                "(\"s\" LIKE 'a%') AS \"l\"",
            ],
            expected_types: &[PostgresType::Boolean, PostgresType::Boolean],
        },
        ConvertTestCase {
            description: "a column's regular expression raises where RE2 reads it otherwise, after the NULL test; a literal one is checked at convert time",
            query: "SELECT s ~ s AS r, s ~ 'a.b' AS l FROM input",
            expected_sql: &[
                "(CASE WHEN \"s\" IS NULL THEN NULL WHEN regexp_matches(\"s\", '[\\\\\\[{]|\\(\\?|[\\^$][*+?]|^\\*\\*\\*') THEN CAST(error('no rule reads this pattern",
                "regexp_matches(\"s\", '(?s)a.b') AS \"l\"",
            ],
            expected_types: &[PostgresType::Boolean, PostgresType::Boolean],
        },
        ConvertTestCase {
            description: "bytea input text folds at convert time, and text cast to name cuts at 63 bytes",
            query: "SELECT CAST('\\x01ff' AS bytea) AS r, CAST(s AS name) AS n FROM input",
            expected_sql: &[
                "CAST('\\x01\\xFF' AS BLOB) AS \"r\"",
                "WHEN strlen(\"s\") > 63 THEN",
            ],
            expected_types: &[PostgresType::Bytea, PostgresType::Name],
        },
        ConvertTestCase {
            description: "a jsonb literal folds to PostgreSQL's order of keys, shorter first, with a repeated key's last value",
            query: "SELECT '{\"bb\": 1, \"a\": [1, 2], \"a\": 3}'::jsonb AS r FROM input",
            expected_sql: &["CAST('{\"a\":3,\"bb\":1}' AS JSON)"],
            expected_types: &[PostgresType::Jsonb],
        },
        ConvertTestCase {
            description: "a set-returning call's rows stay with their input row after ORDER BY, in the order the call makes them",
            query: "SELECT generate_series(1, 2) AS r FROM input ORDER BY x1",
            expected_sql: &[
                "FROM (SELECT *, row_number() OVER () AS \"row\" FROM \"input\") AS \"input\"",
                "ORDER BY \"x1\" ASC NULLS LAST, \"input\".\"row\", \"set\".\"position\"",
            ],
            expected_types: &[PostgresType::Integer],
        },
        ConvertTestCase {
            description: "a subquery that may return several rows raises where its value is used, as PostgreSQL raises only where it evaluates it",
            query: "SELECT (SELECT x1 FROM input) AS r FROM input",
            expected_sql: &[
                "CASE WHEN (SELECT count(*) FROM (",
                "ELSE (SELECT any_value(",
            ],
            expected_types: &[PostgresType::Integer],
        },
        ConvertTestCase {
            description: "text read as json keeps it as written, raising only where PostgreSQL rejects what DuckDB reads",
            query: "SELECT s::json AS r FROM input",
            expected_sql: &["(CASE WHEN (json_valid(\"s\") AND NOT regexp_matches("],
            expected_types: &[PostgresType::JsonText],
        },
        ConvertTestCase {
            description: "two relations' whole rows compare as records, field by field in column order, as DuckDB compares the rows row() builds",
            query: "SELECT i = o AS a, i < o AS b, i IS DISTINCT FROM o AS c FROM input AS i CROSS JOIN input AS o",
            expected_sql: &[
                "(row(\"i\".\"ordinal\", \"i\".\"x1\", \"i\".\"s\", \"i\".\"d\") = row(\"o\".\"ordinal\", \"o\".\"x1\", \"o\".\"s\", \"o\".\"d\")) AS \"a\"",
                "(row(\"i\".\"ordinal\", \"i\".\"x1\", \"i\".\"s\", \"i\".\"d\") < row(",
                "IS DISTINCT FROM row(",
            ],
            expected_types: &[
                PostgresType::Boolean,
                PostgresType::Boolean,
                PostgresType::Boolean,
            ],
        },
        ConvertTestCase {
            description: "extract and date_part of a time with time zone's zone fields read its offset as DuckDB's extract of the same field",
            query: "SELECT extract(TIMEZONE_HOUR FROM current_time) AS a, date_part('timezone', '10:00:00+05:30'::timetz) AS b FROM input",
            expected_sql: &[
                "CAST(extract(timezone_hour FROM get_current_time()) AS DECIMAL(18, 0))",
                "CAST(extract(timezone FROM CAST('10:00:00+05:30' AS TIMETZ)) AS DOUBLE) AS \"b\"",
            ],
            expected_types: &[
                PostgresType::Numeric {
                    precision: 18,
                    scale: 0,
                    declared: false,
                    uniform: false,
                },
                PostgresType::Double,
            ],
        },
        ConvertTestCase {
            description: "to_char of a timestamp by a literal template is one printf of its patterns, a name padded to nine places unless FM prefixes it, an ordinal after the number",
            query: "SELECT to_char(TIMESTAMP '2024-03-05 14:07:09', 'YYYY-MM-DD HH24:MI:SS') AS a, to_char(DATE '2024-03-05', 'FMMonth DDth') AS b, to_char(DATE '2024-03-05', '\"week\" Day') AS c FROM input",
            expected_sql: &[
                "printf('%04d-%02d-%02d %02d:%02d:%02d', ",
                "printf('%s %02d%s', monthname(",
                "printf('week %-9s', dayname(",
            ],
            expected_types: &[PostgresType::Text, PostgresType::Text, PostgresType::Text],
        },
        ConvertTestCase {
            description: "to_char of an integer literal by a run of 9s or 0s is written at convert time, right-aligned behind a sign place, # where it has more digits",
            query: "SELECT to_char(42, '9999') AS a, to_char(-42, 'FM000') AS b, to_char(12345, '999') AS c, to_char(x1, '999') AS d FROM input",
            expected_sql: &[
                "'   42' AS \"a\"",
                "'-042' AS \"b\"",
                "' ###' AS \"c\"",
                "CASE WHEN \"x1\" < -999 THEN '-###' WHEN \"x1\" > 999 THEN ' ###' ELSE printf('%4d', \"x1\") END AS \"d\"",
            ],
            expected_types: &[
                PostgresType::Text,
                PostgresType::Text,
                PostgresType::Text,
                PostgresType::Text,
            ],
        },
        ConvertTestCase {
            description: "to_date and to_timestamp of literal text fold at convert time as PostgreSQL reads them outside FX mode: unpadded fields, any separator, blanks and trailing text, a missing year as 1 BC, a field it rejects raising",
            query: "SELECT to_date('2016-7-3xyz', 'YYYY-MM-DD') AS a, to_date(' 2016/07 03', 'YYYY-MM-DD') AS b, to_date('02-30', 'MM-DD') AS c, to_timestamp('2016-07-03 10:11:12', 'YYYY-MM-DD\"T\"HH24:MI:SS') AS d, to_date('2016-02-30', 'YYYY-MM-DD') AS e FROM input",
            expected_sql: &[
                "DATE '2016-07-03' AS \"a\"",
                "DATE '2016-07-03' AS \"b\"",
                "DATE '0001-03-01 (BC)' AS \"c\"",
                "TIMESTAMPTZ '2016-07-03 10:11:12+00' AS \"d\"",
                "CAST(error('invalid date field format: PostgreSQL rejects this text''s fields by the template') AS DATE) AS \"e\"",
            ],
            expected_types: &[
                PostgresType::Date,
                PostgresType::Date,
                PostgresType::Date,
                PostgresType::Timestamptz,
                PostgresType::Date,
            ],
        },
        ConvertTestCase {
            description: "to_date of column text reads each field's text with one anchored regular expression, a field read to its width where a digit follows it, then checks the fields as PostgreSQL does",
            query: "SELECT to_date(s, 'YYYYMMDD') AS a FROM input",
            expected_sql: &[
                "regexp_extract(\"s\", '(?s)^(?:[[:space:]]*([+-][0-9]{3}|[0-9]{4})|([[:space:]]*.))?",
                "['yyyy', 'yyyy_bad', 'mm', 'mm_bad', 'dd']",
                "template_fields['mm'] NOT BETWEEN 0 AND 12",
                "make_date(coalesce(template_fields['yyyy'] + CAST(template_fields['yyyy'] < 0 AS INTEGER), 0), greatest(template_fields['mm'], 1), 1) + greatest(template_fields['dd'] - 1, 0)",
            ],
            expected_types: &[PostgresType::Date],
        },
        ConvertTestCase {
            description: "to_number of literal text folds at convert time as NUM_processor reads it: a sign before the first digit or after it under S, a character taken per place, digits past the scale dropped, a comma taken only outside FM, overflow raising",
            query: "SELECT to_number('12-', 'S99') AS a, to_number('1.5x9', '9.99') AS b, to_number('1.55', '9.9') AS c, to_number('1,234', 'FM9,999') AS d, to_number('1234.5', '999.99') AS e FROM input",
            expected_sql: &[
                "CAST(-12 AS DECIMAL(2, 0))",
                "CAST(1.5 AS DECIMAL(3, 2))",
                "CAST(1.5 AS DECIMAL(2, 1))",
                "CAST(123 AS DECIMAL(4, 0))",
                "CAST(error('value out of range: value overflows numeric format') AS DECIMAL(5, 2))",
            ],
            expected_types: &[
                PostgresType::Numeric {
                    precision: 2,
                    scale: 0,
                    declared: false,
                    uniform: false,
                },
                PostgresType::Numeric {
                    precision: 3,
                    scale: 2,
                    declared: false,
                    uniform: false,
                },
                PostgresType::Numeric {
                    precision: 2,
                    scale: 1,
                    declared: false,
                    uniform: false,
                },
                PostgresType::Numeric {
                    precision: 4,
                    scale: 0,
                    declared: false,
                    uniform: false,
                },
                PostgresType::Numeric {
                    precision: 5,
                    scale: 2,
                    declared: false,
                    uniform: false,
                },
            ],
        },
        ConvertTestCase {
            description: "to_number of column text reduces the template's places over the text padded to its bytes, then casts the digits read, raising where they need more integer places",
            query: "SELECT to_number(s, 'S9,999.99') AS a FROM input",
            expected_sql: &[
                "'([\\x{80}-\\x{7FF}])', '\\1_', 'g')",
                "list_reduce([0, 3, 0, 0, 0, 1, 0, 0], lambda number_state, number_node:",
                "WHEN length(ltrim(split_part(number_read['n'], '.', 1), '0')) > 4 THEN CAST(error('value out of range: value overflows numeric format') AS DECIMAL(6, 2))",
            ],
            expected_types: &[PostgresType::Numeric {
                precision: 6,
                scale: 2,
                declared: false,
                uniform: false,
            }],
        },
        ConvertTestCase {
            description: "min_scale of a numeric counts the digits after the point without trailing zeros, folded for a literal",
            query: "SELECT min_scale(CAST(x1 AS numeric(10, 2))) AS a, min_scale(2.500) AS b FROM input",
            expected_sql: &[
                "CAST(length(rtrim(split_part(CAST(",
                "AS VARCHAR), '.', 2), '0')) AS INTEGER) AS \"a\"",
                "1 AS \"b\"",
            ],
            expected_types: &[PostgresType::Integer, PostgresType::Integer],
        },
        ConvertTestCase {
            description: "a time with time zone literal is written in full, which DuckDB reads, a negative zero offset as +00, and returned as its text with the offset",
            query: "SELECT '10:00+05:30'::timetz AS a, '24:00:00-00'::timetz AS b, current_time AS c FROM input",
            expected_sql: &[
                "CAST(CAST('10:00:00+05:30' AS TIMETZ) AS VARCHAR) AS \"a\"",
                "CAST(CAST('24:00:00+00' AS TIMETZ) AS VARCHAR) AS \"b\"",
                "CAST(get_current_time() AS VARCHAR) AS \"c\"",
            ],
            expected_types: &[
                PostgresType::Timetz,
                PostgresType::Timetz,
                PostgresType::Timetz,
            ],
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(&format!("{FIXTURE}{}", test_case.query)).unwrap_or_else(|refusal| {
                panic!("{}: refused: {}", test_case.description, refusal.reason)
            });
        for expected in test_case.expected_sql {
            assert!(
                converted.sql.contains(expected),
                "{}: expected `{expected}` in {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<PostgresType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_a_construct_a_divergence_guards_when_converted_then_it_relies_on_it_only_where_it_must() {
    let test_cases = [
        DivergenceTestCase {
            description: "text cast to bit varying may be empty, which DuckDB's BIT cannot hold",
            query: "SELECT CAST(s AS bit varying) AS r FROM input",
            divergence: "empty_bit_string",
            expected_constructs: Some(&["cast:VARBIT"]),
            expected_sql: "error('empty_bit_string: ",
        },
        DivergenceTestCase {
            description: "text cast to plain numeric may be NaN, an infinity or a value DECIMAL(38,18) holds only by rounding, which raises rather than round",
            query: "SELECT CAST(s AS numeric) AS r FROM input",
            divergence: "numeric_text",
            expected_constructs: Some(&["cast:DECIMAL"]),
            expected_sql: "error('numeric_text: ",
        },
        DivergenceTestCase {
            description: "text cast to numeric(p, s) may be NaN, which no DuckDB DECIMAL holds, while a value past its places overflows as PostgreSQL's does",
            query: "SELECT CAST(s AS numeric(5, 2)) AS r FROM input",
            divergence: "numeric_text",
            expected_constructs: Some(&["cast:DECIMAL"]),
            expected_sql: "THEN CAST(error('value out of range: value overflows numeric format') AS DECIMAL(5, 2))",
        },
        DivergenceTestCase {
            description: "a text literal cast to numeric folds and needs no guard",
            query: "SELECT CAST('-2.50' AS numeric) AS r FROM input",
            divergence: "numeric_text",
            expected_constructs: None,
            expected_sql: "-2.50",
        },
        DivergenceTestCase {
            description: "extract of a timestamp's year may be a numeric infinity, which no DECIMAL holds",
            query: "SELECT extract(year FROM TIMESTAMP '2016-07-30 12:00') AS r FROM input",
            divergence: "numeric_infinity",
            expected_constructs: Some(&["fn:EXTRACT"]),
            expected_sql: "error('numeric_infinity: ",
        },
        DivergenceTestCase {
            description: "an interval times a double column may meet an infinite factor, whose infinite interval DuckDB cannot hold",
            query: "SELECT INTERVAL '1 day' * d AS r FROM input",
            divergence: "infinite_interval",
            expected_constructs: Some(&["syntax:datetime_star"]),
            expected_sql: "WHEN isinf(\"d\") THEN CAST(error('infinite_interval: ",
        },
        DivergenceTestCase {
            description: "percentile_cont of intervals equal as PostgreSQL orders them but not in their parts follows an order neither engine fixes",
            query: "SELECT percentile_cont(0.5) WITHIN GROUP (ORDER BY INTERVAL '1 day' * x1) AS r FROM input",
            divergence: "aggregate_row_order",
            expected_constructs: Some(&["fn:PERCENTILE_CONT"]),
            expected_sql: "THEN CAST(error('aggregate_row_order: ",
        },
        DivergenceTestCase {
            description: "pg_size_bytes of a column may hold a size with an exponent, which the digit-by-digit reading raises on",
            query: "SELECT pg_size_bytes(s) AS r FROM input",
            divergence: "size_exponent",
            expected_constructs: Some(&["fn:PG_SIZE_BYTES"]),
            expected_sql: "error('size_exponent: ' || size_text)",
        },
        DivergenceTestCase {
            description: "pg_size_bytes of a literal with an exponent folds and needs no guard",
            query: "SELECT pg_size_bytes('1e3 kB') AS r FROM input",
            divergence: "size_exponent",
            expected_constructs: None,
            expected_sql: "SELECT CAST(1024000 AS BIGINT)",
        },
        DivergenceTestCase {
            description: "extract of a timestamp's hour is finite for an infinite timestamp and needs no guard",
            query: "SELECT extract(hour FROM TIMESTAMP '2016-07-30 12:00') AS r FROM input",
            divergence: "numeric_infinity",
            expected_constructs: None,
            expected_sql: "SELECT CAST(",
        },
        DivergenceTestCase {
            description: "the average of an integer column may need more digits than DECIMAL(38,20) holds, which raises rather than round again",
            query: "SELECT avg(x1) AS r FROM input",
            divergence: "numeric_digits",
            expected_constructs: Some(&["fn:AVG"]),
            expected_sql: "error('numeric_digits: ",
        },
        DivergenceTestCase {
            description: "a variance of bigints whose exact result passes 38 digits raises rather than return a wrong value",
            query: "SELECT var_pop(CAST(x1 AS bigint)) AS r FROM input",
            divergence: "numeric_digits",
            expected_constructs: Some(&["fn:VAR_POP"]),
            expected_sql: "error('numeric_digits: ",
        },
        DivergenceTestCase {
            description: "a numeric quotient of a column is rounded at the scale PostgreSQL picks for each value",
            query: "SELECT x1 / 3.0 AS r FROM input",
            divergence: "numeric_digits",
            expected_constructs: Some(&["node:div"]),
            expected_sql: "error('numeric_digits: ",
        },
        DivergenceTestCase {
            description: "a quotient of literals folds to PostgreSQL's digits at its scale and needs no guard",
            query: "SELECT 1.0 / 3 AS r FROM input",
            divergence: "numeric_digits",
            expected_constructs: None,
            expected_sql: "SELECT CAST(0.33333333333333333333 AS DECIMAL(38, 20)) AS \"r\"",
        },
        DivergenceTestCase {
            description: "a square root of a literal folds to PostgreSQL's digits at its scale and needs no guard",
            query: "SELECT sqrt(2.0) AS r FROM input",
            divergence: "numeric_digits",
            expected_constructs: None,
            expected_sql: "SELECT CAST(1.414213562373095 AS DECIMAL(38, 15)) AS \"r\"",
        },
        DivergenceTestCase {
            description: "string_agg without ORDER BY reads rows in an order neither engine fixes",
            query: "SELECT string_agg(s, ',') AS r FROM input",
            divergence: "aggregate_row_order",
            expected_constructs: Some(&["fn:STRING_AGG"]),
            expected_sql: "WHEN count(DISTINCT {'v': \"s\"}) FILTER (WHERE \"s\" IS NOT NULL) > 1 THEN",
        },
        DivergenceTestCase {
            description: "json_agg ordered by its value needs no guard: rows tied on it hold one value",
            query: "SELECT json_agg(x1 ORDER BY x1) AS r FROM input",
            divergence: "aggregate_row_order",
            expected_constructs: None,
            expected_sql: "SELECT '[' || array_to_string(list(coalesce(CAST(to_json(\"x1\") AS VARCHAR), 'null') ORDER BY \"x1\" ASC NULLS LAST), ', ') || ']' AS",
        },
        DivergenceTestCase {
            description: "string_agg(DISTINCT) ordered by its value keeps DISTINCT and needs no guard",
            query: "SELECT string_agg(DISTINCT s, ',' ORDER BY s DESC) AS r FROM input",
            divergence: "aggregate_row_order",
            expected_constructs: None,
            expected_sql: "SELECT string_agg(DISTINCT \"s\", ',' ORDER BY \"s\" DESC NULLS FIRST) AS",
        },
        DivergenceTestCase {
            description: "jsonb_object_agg orders its keys itself, so only a key holding two values raises",
            query: "SELECT jsonb_object_agg(s, x1) AS r FROM input",
            divergence: "aggregate_row_order",
            expected_constructs: Some(&["fn:JSONB_OBJECT_AGG"]),
            expected_sql: "count(DISTINCT {'k1': CAST(\"s\" AS VARCHAR), 'k': CAST(\"s\" AS VARCHAR), 'v': CAST(to_json(\"x1\") AS VARCHAR)}) > count(DISTINCT {'k1': CAST(\"s\" AS VARCHAR)})",
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(&format!("{FIXTURE}{}", test_case.query)).unwrap_or_else(|refusal| {
                panic!("{}: refused: {}", test_case.description, refusal.reason)
            });
        let constructs = converted
            .provenance
            .divergences
            .get(test_case.divergence)
            .map(|constructs| constructs.iter().cloned().collect::<Vec<_>>());
        assert_eq!(
            constructs,
            test_case.expected_constructs.map(|expected| expected
                .iter()
                .map(|construct| (*construct).to_owned())
                .collect()),
            "{}",
            test_case.description
        );
        assert!(
            converted.sql.contains(test_case.expected_sql),
            "{}: expected `{}` in {}",
            test_case.description,
            test_case.expected_sql,
            converted.sql
        );
    }
}

#[test]
fn given_an_unconverted_function_or_empty_bit_string_when_converted_then_the_refusal_names_its_construct()
 {
    let test_cases = [
        ConstructTestCase {
            description: "erf of a double has no rule, as DuckDB has no erf",
            query: "SELECT erf(d) AS r FROM input",
            expected_construct: "fn:ERF",
        },
        ConstructTestCase {
            description: "an operator is named by its node",
            query: "SELECT s @@ s AS r FROM input",
            expected_construct: "node:operator",
        },
        ConstructTestCase {
            description: "text @@ tsquery names the text search key, not the geometric @@ a function key would reach",
            query: "SELECT s @@ CAST('a' AS tsquery) AS r FROM input",
            expected_construct: "syntax:textsearch_at_at",
        },
        ConstructTestCase {
            description: "lower of an integer is outside the string rule, as PostgreSQL has none",
            query: "SELECT lower(x1) AS r FROM input",
            expected_construct: "fn:LOWER",
        },
        ConstructTestCase {
            description: "a regular expression with a bracket is read by no rule",
            query: "SELECT s ~ '[a-z]' AS r FROM input",
            expected_construct: "node:operator",
        },
        ConstructTestCase {
            description: "an empty bit string literal",
            query: "SELECT CAST('' AS bit varying) AS r FROM input",
            expected_construct: "cast:VARBIT",
        },
        ConstructTestCase {
            description: "a relation qualified by a database names that spelling alone, not the table node every query uses",
            query: "SELECT x.amname::text AS r FROM input, db.pg_catalog.pg_am AS x",
            expected_construct: "syntax:database_qualified_name",
        },
        ConstructTestCase {
            description: "a relation qualified by a schema only is still the table node's refusal",
            query: "SELECT x.amname::text AS r FROM input, pg_catalog.pg_am AS x",
            expected_construct: "node:table",
        },
    ];
    for test_case in test_cases {
        let refusal =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect_err(test_case.description);
        assert_eq!(
            refusal
                .construct
                .map(|construct| construct.key())
                .as_deref(),
            Some(test_case.expected_construct),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_to_char_template_outside_the_subset_when_converted_then_the_refusal_names_its_pattern() {
    let test_cases = [
        ReasonTestCase {
            description: "a Roman numeral pattern",
            query: "SELECT to_char(x1, 'RN') AS r FROM input",
            expected_reason: "`R`",
        },
        ReasonTestCase {
            description: "the locale prefix",
            query: "SELECT to_char(DATE '2024-03-05', 'TMMonth') AS r FROM input",
            expected_reason: "`TM`",
        },
        ReasonTestCase {
            description: "the locale prefix after FM",
            query: "SELECT to_char(DATE '2024-03-05', 'FMTMMonth') AS r FROM input",
            expected_reason: "`TM`",
        },
        ReasonTestCase {
            description: "a pattern outside the subset",
            query: "SELECT to_char(DATE '2024-03-05', 'IYYY') AS r FROM input",
            expected_reason: "`IYYY`",
        },
        ReasonTestCase {
            description: "an ordinal on a name",
            query: "SELECT to_char(DATE '2024-03-05', 'MonthTH') AS r FROM input",
            expected_reason: "`MonthTH`",
        },
        ReasonTestCase {
            description: "a backslash",
            query: "SELECT to_char(DATE '2024-03-05', 'YYYY\\\"x\\\"') AS r FROM input",
            expected_reason: "`\\`",
        },
        ReasonTestCase {
            description: "a template held in a column",
            query: "SELECT to_char(x1, s) AS r FROM input",
            expected_reason: "held in a column",
        },
        ReasonTestCase {
            description: "a reader pattern outside the six fields",
            query: "SELECT to_date(s, 'DD Mon YYYY') AS r FROM input",
            expected_reason: "the to_date template pattern `Mon`",
        },
        ReasonTestCase {
            description: "FX mode, whose reading differs",
            query: "SELECT to_timestamp(s, 'FXYYYY-MM-DD') AS r FROM input",
            expected_reason: "the to_timestamp template pattern `FX`",
        },
        ReasonTestCase {
            description: "the 12-hour clock",
            query: "SELECT to_timestamp('10:11', 'HH:MI') AS r FROM input",
            expected_reason: "`HH`",
        },
        ReasonTestCase {
            description: "a number sign pattern outside the subset",
            query: "SELECT to_number(s, '999MI') AS r FROM input",
            expected_reason: "the to_number template pattern `MI`",
        },
        ReasonTestCase {
            description: "a number template PostgreSQL rejects",
            query: "SELECT to_number(s, '9.9.9') AS r FROM input",
            expected_reason: "two decimal points",
        },
        ReasonTestCase {
            description: "a number template with more places than a DuckDB decimal holds",
            query: "SELECT to_number(s, '999999999999999999999999999999999999999') AS r FROM input",
            expected_reason: "39 digit places",
        },
        ReasonTestCase {
            description: "a template reader's template held in a column",
            query: "SELECT to_date(s, s) AS r FROM input",
            expected_reason: "held in a column",
        },
    ];
    for test_case in test_cases {
        let refusal =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect_err(test_case.description);
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: expected `{}` in {}",
            test_case.description,
            test_case.expected_reason,
            refusal.reason
        );
    }
}

#[test]
fn given_a_function_whose_rewrite_has_no_sql_for_its_arguments_when_converted_then_it_lacks_a_rule()
{
    let test_cases = [
        CategoryTestCase {
            description: "factorial of a double, outside its rewrite and never recorded as a rejection",
            query: "SELECT factorial(d) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "unary minus of text, which PostgreSQL has no operator for",
            query: "SELECT - s AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "@? of a string literal, which PostgreSQL reads as jsonb, its operator's one candidate",
            query: "SELECT '{\"a\": 1}' @? '$.b' AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "unary minus of a string literal, for which PostgreSQL finds no one operator",
            query: "SELECT - '5' AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "age of a date, which PostgreSQL casts to timestamptz in the session's zone",
            query: "SELECT age(DATE '2024-01-01') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "age of a timestamp and a timestamptz, which PostgreSQL casts in the session's zone",
            query: "SELECT age(TIMESTAMP '2024-01-01', TIMESTAMPTZ '2023-01-01 00:00+00') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "broadcast of a text column, which PostgreSQL has no overload for: text casts to inet only explicitly",
            query: "SELECT broadcast(s) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "set_masklen of a text column and a number, which PostgreSQL has no overload for",
            query: "SELECT set_masklen(s, 3) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "isempty of a text column, which PostgreSQL has no overload for: text casts to a range only explicitly",
            query: "SELECT isempty(s) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "max of inet, which PostgreSQL has, lacks a rule rather than being outside one",
            query: "SELECT max(CAST(s AS inet)) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "greatest of two inet values, which PostgreSQL orders, lacks a rule rather than being outside one",
            query: "SELECT greatest(CAST(s AS inet), CAST(s AS inet)) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "least of two int4range values, which PostgreSQL orders, lacks a rule rather than being outside one",
            query: "SELECT least(CAST(s AS int4range), CAST(s AS int4range)) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "broadcast of a string literal, which PostgreSQL reads as inet, lacks a rule rather than being rejected",
            query: "SELECT broadcast('10.1.2.3/8') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "width_bucket of a text operand, which PostgreSQL has no overload for",
            query: "SELECT width_bucket(s, 0, 10, 2) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "to_char of text, which PostgreSQL has no overload for",
            query: "SELECT to_char(s, s) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "age of text, which PostgreSQL has no age of",
            query: "SELECT age(s) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "!! of a text column, which PostgreSQL has only for a tsquery since its factorial !! left",
            query: "SELECT !! s AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "pg_sleep_for of a string, which PostgreSQL reads as an interval and no rule reads",
            query: "SELECT pg_sleep_for('1 second') IS NULL AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "void compared with void, which PostgreSQL has no operator for",
            query: "SELECT pg_sleep(0) = pg_sleep(0) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "pg_sleep of text, which PostgreSQL has no pg_sleep of",
            query: "SELECT pg_sleep(s) IS NULL AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "date minus date, which PostgreSQL resolves to an integer and no rule converts",
            query: "SELECT DATE '2024-01-02' - DATE '2024-01-01' AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "interval plus interval, which PostgreSQL resolves and no rule converts",
            query: "SELECT INTERVAL '1 day' + INTERVAL '1 hour' AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "timestamp plus timestamp, which PostgreSQL has no operator for",
            query: "SELECT TIMESTAMP '2024-01-01 00:00' + TIMESTAMP '2024-01-01 00:00' AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "unicode_assigned of text, which PostgreSQL has and no rule converts",
            query: "SELECT unicode_assigned(s) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "a numeric(38, 38) cast to text, which no wider DuckDB decimal holds to write its leading zero",
            query: "SELECT CAST(CAST(x1 AS numeric(38, 38)) AS text) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "a sub-select's aggregate of an enclosing query's column under HAVING, which PostgreSQL computes in that query and no rule reads",
            query: "SELECT 1 AS r FROM input AS t1 GROUP BY x1 HAVING EXISTS (SELECT 1 FROM input AS t2 WHERE t2.x1 < sum(t1.x1))",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "a sub-select's aggregate of its own column in its WHERE, which PostgreSQL rejects",
            query: "SELECT 1 AS r FROM input AS t1 WHERE EXISTS (SELECT 1 FROM input AS t2 WHERE t2.x1 = sum(t2.x1))",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "a column of a USING join's alias that the join does not merge, which PostgreSQL rejects",
            query: "SELECT j.s AS r FROM input AS l JOIN input AS r USING (x1) AS j",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "trunc of text, which PostgreSQL has no overload for",
            query: "SELECT trunc(s) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "generate_series of numerics in a select list, which PostgreSQL has and no rule converts",
            query: "SELECT generate_series(1.5, 3.5) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "generate_series of text and an integer, which PostgreSQL has no overload for",
            query: "SELECT generate_series(s, x1) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "array_append of an integer array and a numeric, which PostgreSQL resolves to a numeric array",
            query: "SELECT array_append(ARRAY[x1], 2.5) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "array_cat of text and an integer array, which PostgreSQL has no overload for",
            query: "SELECT array_cat(s, ARRAY[x1]) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "to_timestamp of text by a template pattern outside the readers' fields, which PostgreSQL has and no rule converts",
            query: "SELECT to_timestamp(s, 'DD Mon YYYY') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "to_timestamp of an integer and a template, which PostgreSQL has no overload for",
            query: "SELECT to_timestamp(x1, 'YYYY') AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "OVERLAPS of a date and a timestamp, which no rule resolves",
            query: "SELECT (DATE '2001-01-01', TIMESTAMP '2001-01-02 00:00:00') OVERLAPS (DATE '2001-01-01', DATE '2001-01-03') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "OVERLAPS of a length after a date, which PostgreSQL first reads as a zoned timestamp",
            query: "SELECT (DATE '2001-01-01', INTERVAL '1 day') OVERLAPS (DATE '2001-01-01', DATE '2001-01-03') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "current_setting of a setting DuckDB writes differently",
            query: "SELECT current_setting('DateStyle') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "jsonb_populate_record of an integer, which PostgreSQL rejects as no row type",
            query: "SELECT jsonb_populate_record(x1, CAST('{}' AS jsonb)) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "json_to_record of jsonb, which PostgreSQL has no overload for",
            query: "SELECT json_to_record(CAST(s AS jsonb)) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "corr of a text column, which PostgreSQL casts to no double precision",
            query: "SELECT corr(s, d) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "corr of a string literal, which PostgreSQL reads as a double precision",
            query: "SELECT corr('2', d) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "current_schemas of an integer, which PostgreSQL has no overload for",
            query: "SELECT current_schemas(x1) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "a text array function of name[], which no rule converts",
            query: "SELECT array_to_string(current_schemas(true), ',') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "grouping in a block with no GROUP BY, which PostgreSQL rejects",
            query: "SELECT count(*) AS c, grouping(x1) AS g FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "grouping of an expression no GROUP BY key is, which PostgreSQL rejects",
            query: "SELECT x1, grouping(x1 + 1) AS g FROM input GROUP BY x1",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "grouping in WHERE, which PostgreSQL rejects",
            query: "SELECT x1 AS r FROM input WHERE grouping(x1) = 0 GROUP BY x1",
            expected_category: RefusalCategory::TypeCondition,
        },
    ];
    for test_case in test_cases {
        let refusal =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect_err(test_case.description);

        assert_eq!(
            refusal.category, test_case.expected_category,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_statement_postgresql_rejects_or_compares_differently_when_converted_then_it_is_refused()
{
    let test_cases = [
        RefuseTestCase {
            description: "the variance of DISTINCT exact values, whose sums of squares merge a value and its negative",
            query: "SELECT stddev(DISTINCT CAST(x1 AS numeric)) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "jsonpath values compared, which PostgreSQL has no operator for",
            query: "SELECT CAST('$.a' AS jsonpath) = CAST('$.a' AS jsonpath) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "records compared, which PostgreSQL compares field by field by each field's type",
            query: "SELECT jsonb_to_record(CAST(NULL AS jsonb)) = jsonb_to_record(CAST(NULL AS jsonb)) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "records grouped, whose equal values PostgreSQL may write differently",
            query: "SELECT r FROM (SELECT jsonb_to_record(CAST(NULL AS jsonb)) AS r FROM input) AS q GROUP BY r",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a jsonpath key that is empty or holds a star, which DuckDB's path syntax cannot name",
            query: "SELECT jsonb_path_query_array(CAST('{\"\": 1}' AS jsonb), '$.\"\"') AS a, CAST('{\"*\": 1}' AS jsonb) @? '$.\"*\"' AS b FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a column definition list with a character column of a length, whose input PostgreSQL checks against it",
            query: "SELECT t.a FROM input, jsonb_to_record(CAST('{\"a\":\"abcd\"}' AS jsonb)) AS t(a char(3))",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a strict jsonpath, whose structural errors PostgreSQL raises where lax mode reads past them",
            query: "SELECT jsonb_path_exists(CAST('{}' AS jsonb), 'strict $.a') AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "JSON_VALUE with RETURNING, whose cast errors its ON ERROR behaviour takes",
            query: "SELECT json_value(CAST('{}' AS jsonb), '$.a' RETURNING integer) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a time with time zone literal without an offset, which PostgreSQL takes from the session's zone on the current date",
            query: "SELECT '10:00:00'::timetz AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a text column read as a time with time zone converts, reading only the spellings both engines read alike and raising on the rest",
            query: "SELECT CAST(s AS timetz) AS r FROM input",
            expected_refused: false,
        },
        RefuseTestCase {
            description: "an interval literal whose letters are a date word, which PostgreSQL splits into fields of its own",
            query: "SELECT INTERVAL 'jan1' AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "an interval literal starting with P, which PostgreSQL retries as ISO 8601",
            query: "SELECT INTERVAL 'P1' AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a whole row under an outer join, which PostgreSQL reads as NULL where the join null-extends it",
            query: "SELECT i = o AS r FROM input AS i LEFT JOIN input AS o ON i.x1 = o.x1",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a whole row compared with a row constructor, which PostgreSQL compares as a record, not as rows",
            query: "SELECT i = ROW(1, -7, 'a', 2.5) AS r FROM input AS i",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "extract of a time field of a time with time zone, which no rule reads",
            query: "SELECT extract(hour FROM '10:00:00+05:30'::timetz) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "date_trunc of a time with time zone, which no rule truncates",
            query: "SELECT date_trunc('hour', '10:00:00+05:30'::timetz) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "greatest of times with time zone, which DuckDB picks by another order than PostgreSQL's",
            query: "SELECT greatest('05:30:00+10:30'::timetz, '01:30:01+00'::timetz) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "interval text giving a unit twice, which PostgreSQL rejects",
            query: "SELECT INTERVAL '1 day 1 day' AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "interval text giving the hours twice, once by its clock",
            query: "SELECT INTERVAL '1 hour 00:30:00' AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "extract of a timestamp's year converts, raising for an infinite timestamp no DECIMAL holds",
            query: "SELECT extract(year FROM TIMESTAMP '2016-07-30 12:00') AS r FROM input",
            expected_refused: false,
        },
        RefuseTestCase {
            description: "a time zone abbreviation, which PostgreSQL and DuckDB read as different zones",
            query: "SELECT TIMESTAMP '2016-07-30 12:00' AT TIME ZONE 'CET' AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "the Julian day, a unit PostgreSQL reads and no rule converts",
            query: "SELECT date_part('julian', TIMESTAMP '2016-07-30 12:00') AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a second sign in integer text",
            query: "SELECT '--5'::int AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a bigint literal cast to boolean",
            query: "SELECT CAST(3000000000 AS boolean) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "the year zero",
            query: "SELECT '0000-01-01'::date AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "an output name inside an ORDER BY expression",
            query: "SELECT x1 AS r FROM input ORDER BY r + 0",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a SELECT DISTINCT key that is no output",
            query: "SELECT DISTINCT x1 AS r FROM input ORDER BY ordinal",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a string that is no bit string beside one",
            query: "SELECT 'abc' || B'101' AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a real between other numbers",
            query: "SELECT CAST(d AS real) BETWEEN 0 AND 0.1 AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a real in a list of one other number",
            query: "SELECT CAST(d AS real) IN (x1) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "outputs differing only in case",
            query: "SELECT x1 AS r, x1 AS \"R\" FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "an ORDER BY name an output matches only ignoring case",
            query: "SELECT -x1 AS \"X1\" FROM input ORDER BY x1",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a list typed real beside another number",
            query: "SELECT 0.1 IN (CAST(d AS real), 0.2) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a jsonb number with a fraction, which DuckDB's JSON functions rewrite as a double",
            query: "SELECT '{\"a\": 1.50}'::jsonb -> 'a' AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "jsonb containment of a nested container, which PostgreSQL compares in depth",
            query: "SELECT '{\"a\": {\"b\": 1}}'::jsonb @> '{\"a\": {}}' AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "jsonb ordered, which PostgreSQL orders by its own rules, not as text",
            query: "SELECT '10'::jsonb > '9'::jsonb AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a condition's subquery that may return several rows, which PostgreSQL may evaluate once before any row",
            query: "SELECT x1 AS r FROM input WHERE x1 = 5 AND (SELECT x1 FROM input) = 1",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "count(DISTINCT) of json, which PostgreSQL has no equality for",
            query: "SELECT count(DISTINCT s::json) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a value compared with a subquery's bare NULL, which PostgreSQL types as text",
            query: "SELECT x1 IN (SELECT NULL) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "an array of smallint, which PostgreSQL keeps as smallint[]",
            query: "SELECT (ARRAY[200::smallint])[1] * (ARRAY[200::smallint])[1] AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "IS JSON of a literal escaping a lone surrogate, which PostgreSQL's json accepts",
            query: "SELECT '\"\\ud800\"' IS JSON AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "json_agg(DISTINCT), whose order PostgreSQL takes from sorting its values",
            query: "SELECT json_agg(DISTINCT x1) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "array_agg of an untyped literal, whose type PostgreSQL cannot resolve",
            query: "SELECT array_agg('a' ORDER BY ordinal) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "any_value of a character(n) value, whose padding PostgreSQL keeps",
            query: "SELECT any_value(CAST(s AS char(3))) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "num_nulls of VARIADIC NULL, which PostgreSQL rejects as no array",
            query: "SELECT num_nulls(VARIADIC NULL) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "string_agg(DISTINCT) in no stated order, which no guard reads as PostgreSQL sorts it",
            query: "SELECT string_agg(DISTINCT s, ',') AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "json_agg ordered by a double, whose -0 and 0 tie in PostgreSQL",
            query: "SELECT json_agg(x1 ORDER BY d) AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "string_agg over a window, which PostgreSQL rejects",
            query: "SELECT string_agg(s, ',') OVER () AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "CASE resolving N'a' and a longer string, which PostgreSQL's unpadded character keeps whole",
            query: "SELECT CASE WHEN true THEN 'abc' ELSE N'a' END AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "GREATEST of N'a' and a longer string",
            query: "SELECT GREATEST(N'a', 'abc') AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "NULLIF of N'a' and a longer string",
            query: "SELECT NULLIF(N'a', 'abc') AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "COALESCE of N'' and a longer string, which must not shorten it to nothing",
            query: "SELECT COALESCE(N'', 'abc') AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "NULLIF of N'...' ending in a space, whose result PostgreSQL keeps with its spaces",
            query: "SELECT NULLIF(N'a ', 'ab') AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "GREATEST of N'...' ending in a space, which PostgreSQL orders without it",
            query: "SELECT GREATEST(N'a ', E'a\\t') AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "LEAST of a string ending in a space beside N'...'",
            query: "SELECT LEAST(N'ab', 'a ') AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "N'a' IN a list of longer strings",
            query: "SELECT N'a' IN ('abc') AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "an operator on json kept as written, which DuckDB's JSON does not hold",
            query: "SELECT '{\"a\": 1}'::json -> 'a' AS r FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a UNION of floats, which keeps one of -0 and 0 as PostgreSQL may not",
            query: "SELECT d FROM input UNION SELECT -d FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a UNION ALL of floats, which compares no rows",
            query: "SELECT d FROM input UNION ALL SELECT -d FROM input",
            expected_refused: false,
        },
        RefuseTestCase {
            description: "an INTERSECT of intervals, whose equal values PostgreSQL writes in other units",
            query: "SELECT CAST('1 day' AS interval) AS i FROM input INTERSECT SELECT CAST('24 hours' AS interval) FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a set operation of integer and bigint, whose common type PostgreSQL resolves",
            query: "SELECT x1 FROM input EXCEPT SELECT CAST(x1 AS bigint) FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "a set operation ordered by an expression, which PostgreSQL rejects",
            query: "SELECT x1 FROM input UNION SELECT 2 ORDER BY x1 + 1",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "DISTINCT ON keys that do not lead ORDER BY, which PostgreSQL rejects",
            query: "SELECT DISTINCT ON (s) s, x1 FROM input ORDER BY x1, s",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "DISTINCT ON without ORDER BY, whose kept row PostgreSQL leaves unspecified",
            query: "SELECT DISTINCT ON (s) s, x1 FROM input",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "DISTINCT ON keys leading ORDER BY in another order",
            query: "SELECT DISTINCT ON (s, x1) s, x1 FROM input ORDER BY x1, s, ordinal",
            expected_refused: false,
        },
        RefuseTestCase {
            description: "WITH TIES after an OFFSET",
            query: "SELECT x1 FROM input ORDER BY x1 OFFSET 1 ROWS FETCH FIRST 1 ROW WITH TIES",
            expected_refused: true,
        },
        RefuseTestCase {
            description: "WITH TIES beside DISTINCT, which PostgreSQL applies before the limit",
            query: "SELECT DISTINCT x1 FROM input ORDER BY x1 FETCH FIRST 1 ROW WITH TIES",
            expected_refused: true,
        },
    ];
    for test_case in test_cases {
        let refused = analyze(&format!("{FIXTURE}{}", test_case.query)).is_err();
        assert_eq!(
            refused, test_case.expected_refused,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_calls_conversion_refuses_or_records_no_shape_for_when_typing_calls_then_each_typed_call_keeps_its_families()
 {
    let test_cases = [
        RecordedCallTestCase {
            description: "to_timestamp of text, which conversion refuses, keeps the text overload's families",
            query: "SELECT to_timestamp(s, s) AS r FROM input",
            expected_calls: &["TO_TIMESTAMP(TEXT, TEXT)"],
        },
        RecordedCallTestCase {
            description: "an aggregate, which records no shape, keeps its families",
            query: "SELECT count(x1) AS a, string_agg(s, ',') AS b FROM input",
            expected_calls: &["COUNT(INT4)", "STRING_AGG(TEXT, TEXT)"],
        },
        RecordedCallTestCase {
            description: "a set-returning call, which records no shape, keeps its families",
            query: "SELECT unnest(ARRAY['a']) AS b FROM input",
            expected_calls: &["UNNEST(_TEXT)"],
        },
    ];

    for test_case in test_cases {
        let sql = format!("{FIXTURE}{}", test_case.query);
        let calls: Vec<String> = typed_calls(&sql)
            .into_iter()
            .map(|(name, families)| format!("{name}({})", families.join(", ")))
            .collect();

        assert_eq!(calls, test_case.expected_calls, "{}", test_case.description);
    }
}

#[test]
fn given_function_calls_when_converted_then_each_records_its_arguments_type_families() {
    let test_cases = [
        RecordedCallTestCase {
            description: "length of text and of bytea record their own families, so each links to its own form",
            query: "SELECT length(s) AS a, length(CAST(s AS bytea)) AS b FROM input",
            expected_calls: &["LENGTH(BYTEA)", "LENGTH(TEXT)"],
        },
        RecordedCallTestCase {
            description: "a nested call records the outer call with the inner call's result type",
            query: "SELECT upper(lower(s)) AS a FROM input",
            expected_calls: &["LOWER(TEXT)", "UPPER(TEXT)"],
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            recorded_calls(&format!("{FIXTURE}{}", test_case.query)),
            test_case.expected_calls,
            "{}",
            test_case.description
        );
    }
}

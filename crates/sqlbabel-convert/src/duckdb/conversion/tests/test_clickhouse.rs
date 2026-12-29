//! Typed closed queries keep column names, cardinality and a deterministic LIMIT.

use crate::duckdb::analysis::main::analyze::analyze;
use crate::duckdb::analysis::main::analyze_clickhouse::analyze_clickhouse;
use crate::duckdb::analysis::main::analyze_clickhouse_effect::analyze_clickhouse_effect;
use crate::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use crate::duckdb::analysis::main::analyze_project::analyze_project;
use crate::duckdb::conversion::main::open_input::open_input;
use crate::duckdb::conversion::models::DuckdbOptions;
use crate::duckdb::conversion::tests::test_types::{
    ConvertTestCase, EffectRefuseTestCase, EffectTestCase, InputFactsTestCase, MetricTestCase,
    OpenInputTestCase, RefuseTestCase, SourceMappingTestCase, StepCallTestCase,
};
use serde_json::{Map, json};
use sqlbabel_blocks::temporal::main::truncate_timestamp_to_date::truncate_timestamp_to_date;
use sqlbabel_blocks::weekdays::main::weekday_shift::weekday_shift;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_syntax::tokens::models::Dialect;

/// The setup every effect case below starts from: one table of three rows, one with a NULL.
const EFFECT_SETUP: [&str; 2] = [
    "CREATE TABLE t (a INTEGER, b VARCHAR)",
    "INSERT INTO t VALUES (1, 'x'), (2, 'y'), (3, NULL)",
];

#[test]
fn given_declared_sources_when_binding_then_only_explicit_unique_destinations_are_used() {
    let query = "WITH totals AS (SELECT sum(amount) AS total FROM source.sales.orders) SELECT total FROM totals";
    let columns = json!([["amount", "DECIMAL(12,2)"]]);
    let mapped = json!({"physical":["Reports","Orders"], "columns":columns});
    let test_cases = [
        SourceMappingTestCase {
            description: "physical spelling is case sensitive",
            tables: json!({"source.sales.orders":mapped}),
            expected_mention: "FROM \"Reports\".\"Orders\"",
        },
        SourceMappingTestCase {
            description: "no implicit catalogue removal",
            tables: json!({"source.sales.orders":columns}),
            expected_mention: "needs an explicit ClickHouse database",
        },
        SourceMappingTestCase {
            description: "a physical path shadows a mapping",
            tables: json!({"source.sales.orders":mapped,"Reports.Orders":columns}),
            expected_mention: "both map to",
        },
        SourceMappingTestCase {
            description: "a bare name might use the same database",
            tables: json!({"source.sales.orders":mapped,"Orders":columns}),
            expected_mention: "ambiguous default database",
        },
        SourceMappingTestCase {
            description: "two case variants are ambiguous",
            tables: json!({"source.sales.orders":mapped,"Source.sales.orders":mapped}),
            expected_mention: "ambiguous DuckDB declarations",
        },
        SourceMappingTestCase {
            description: "the logical name must match exactly",
            tables: json!({"Source.sales.orders":mapped}),
            expected_mention: "does not exactly match",
        },
        SourceMappingTestCase {
            description: "a dotted database cannot represent a catalogue",
            tables: json!({"source.sales.orders":{"physical":["source.sales","orders"],"columns":columns}}),
            expected_mention: "needs an explicit ClickHouse database",
        },
    ];
    for test_case in test_cases {
        let result = analyze_project(
            query,
            test_case.tables.as_object().expect("table declarations"),
            (Dialect::ClickHouse, DuckdbOptions::default()),
        )
        .map_or_else(|error| error.reason, |result| result.sql);
        assert!(
            result.contains(test_case.expected_mention),
            "{}: {result}",
            test_case.description
        );
    }
}

#[test]
fn given_plain_weekday_shifts_when_converting_then_clickhouse_and_bigquery_keep_the_guard() {
    let guard = "CAST(CAST('sqlbabel:100059#df29545b5bc5: Weekday is not recognized' AS INTEGER) AS \"NULL\")";
    let query = |direction, day| {
        format!(
            "WITH t AS (SELECT CAST('2024-03-01' AS DATE) AS d, 'Friday' AS w) SELECT {} AS r FROM t",
            weekday_shift("t.d", day, direction, guard)
        )
    };
    let test_cases = [
        MetricTestCase {
            description: "following weekday",
            setup: None,
            query: query("+", "t.w"),
            expected_sql: Some("6 +"),
        },
        MetricTestCase {
            description: "preceding weekday",
            setup: None,
            query: query("-", "t.w"),
            expected_sql: Some("6 -"),
        },
        MetricTestCase {
            description: "a number has no weekday prefix",
            setup: None,
            query: query("+", "CAST(1 AS INTEGER)"),
            expected_sql: None,
        },
        MetricTestCase {
            description: "weekday of an exact nanosecond timestamp",
            setup: None,
            query: format!(
                "WITH t AS (SELECT CAST('2024-02-29 23:59:00' AS TIMESTAMP_NS) AS d) SELECT {} AS r FROM t",
                weekday_shift(
                    &truncate_timestamp_to_date("t.d", 9, &ProvenanceLog::default()),
                    "'th'",
                    "+",
                    guard
                )
            ),
            expected_sql: Some("6 +"),
        },
    ];
    for test_case in test_cases {
        let results = [
            analyze_clickhouse(&test_case.query),
            analyze(&test_case.query, DuckdbOptions::default()),
        ];
        assert_eq!(
            results.each_ref().map(|r| r.as_ref().ok().map(|v| v
                .sql
                .contains("sqlbabel:100059#df29545b5bc5")
                && test_case
                    .expected_sql
                    .is_some_and(|fragment| v.sql.contains(fragment)))),
            [test_case.expected_sql.map(|_| true); 2],
            "{}: {results:?}",
            test_case.description
        );
    }
}

#[test]
fn given_nullable_rows_when_counting_then_distinguish_rows_and_values() {
    let test_cases = [
        ConvertTestCase {
            description: "QUALIFY keeping the first row of each partition filters on the window result, a row number lying between 1 and the rows, and ordering by the partition column alone is unique after it",
            query: "WITH t(i,g,x) AS (VALUES (1,'a',10),(2,'a',20),(3,'b',5)) SELECT g, x FROM t QUALIFY (CAST(row_number() OVER (PARTITION BY g ORDER BY x DESC) AS DECIMAL(18,0)) = CAST(1 AS DECIMAL(1,0))) ORDER BY g",
            expected_sql: " QUALIFY toBool((CAST((toInt64(row_number() OVER (PARTITION BY `src`.`g` ORDER BY `src`.`x` DESC NULLS LAST))) AS Nullable(Decimal(18, 0))) = CAST('1' AS Nullable(Decimal(1, 0))))) ORDER BY `src`.`g` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "a ROLLUP is written out as grouping sets, the grand total kept by a HAVING no group fails, and the grouping bit orders subtotals apart from detail rows",
            query: "WITH t(i,g) AS (VALUES (1,'a'),(2,'b'),(3,'a')) SELECT g, grouping_id(g) AS m, count(*) AS n FROM t GROUP BY ROLLUP(g) ORDER BY grouping_id(g), g",
            expected_sql: " GROUP BY GROUPING SETS ((`src`.`g`), ()) HAVING count() >= 0 ORDER BY `m` ASC NULLS LAST, `src`.`g` ASC NULLS LAST SETTINGS group_by_use_nulls = 1, force_grouping_standard_compatibility = 1",
        },
        ConvertTestCase {
            description: "ORDER BY positions read the input columns their items name, and keys that each tie order the rows together",
            query: "WITH t(i,g,x) AS (VALUES (1,'p',2),(2,'p',1),(3,'a',2)) SELECT g, x FROM t ORDER BY 1, 2",
            expected_sql: " ORDER BY `src`.`g` ASC NULLS LAST, `src`.`x` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "a computed DECIMAL widened at its scale keeps every value",
            query: "WITH t(i,x) AS (VALUES (1,1.25::DECIMAL(10,2)),(2,-3.5::DECIMAL(10,2))) SELECT CAST(ceil(x) AS DECIMAL(11,0)) AS r FROM t ORDER BY i",
            expected_sql: "CAST(CAST(ceil(`src`.`x`) AS Nullable(Decimal(10, 0))) AS Nullable(Decimal(11, 0))) AS `r`",
        },
        ConvertTestCase {
            description: "a rounded DOUBLE holds whole values, so ClickHouse's truncating cast agrees with DuckDB's rounding one and both raise past the range",
            query: "WITH t(i,x) AS (VALUES (1,1.5::DOUBLE),(2,-2.5::DOUBLE)) SELECT CAST(floor(x * 2) AS BIGINT) AS r FROM t ORDER BY i",
            expected_sql: "'Nullable(Int64)') AS Nullable(Int64)) AS `r`",
        },
        ConvertTestCase {
            description: "an expression over a count reads the count alone, then the expression over its result",
            query: "WITH t(i,x) AS (VALUES (1,10),(2,20)) SELECT count(*) * 100 AS r FROM t",
            expected_sql: "SELECT CAST(multiply((toInt64(count(*))), CAST(100 AS Nullable(Int32))) AS Nullable(Int64)) AS `r`",
        },
        ConvertTestCase {
            description: "a count of a CASE whose every branch is a value counts the rows where some WHEN holds",
            query: "WITH t(i,s) AS (VALUES (1,'a'),(2,'b')) SELECT count(CASE WHEN s = 'a' THEN 1 END) AS r FROM t",
            expected_sql: "toInt64(countIf((((`src`.`s` = CAST('a' AS Nullable(String)))))))",
        },
        ConvertTestCase {
            description: "lag with a column default reads the default on the current row, as both engines do",
            query: "WITH t(i,x,d) AS (VALUES (1,10,100),(2,20,200)) SELECT lag(x, 1, d) OVER (ORDER BY i) AS r FROM t ORDER BY i",
            expected_sql: "lagInFrame(`src`.`x`, 1, `src`.`d`) OVER (ORDER BY `src`.`i` ASC NULLS LAST ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING)",
        },
        ConvertTestCase {
            description: "min of DOUBLE values holding NaN skips the NaN, which DuckDB orders above every value and ClickHouse keeps when it meets it first",
            query: "WITH t(i,x) AS (VALUES (1,'nan'::DOUBLE),(2,'-inf'::DOUBLE)) SELECT min(x) AS r FROM t",
            expected_sql: "if(countIf(NOT isNaN(`src`.`x`)) = 0 AND countIf(isNaN(`src`.`x`)) > 0, nan, minOrNull(if(isNaN(`src`.`x`), NULL, `src`.`x`)))",
        },
        ConvertTestCase {
            description: "a running max of DOUBLE values is NaN once its frame holds a NaN",
            query: "WITH t(i,x) AS (VALUES (1,'-inf'::DOUBLE),(2,'nan'::DOUBLE)) SELECT max(x) OVER (ORDER BY i) AS r FROM t ORDER BY i",
            expected_sql: "if(countIf(isNaN(`src`.`x`)) OVER (ORDER BY `src`.`i` ASC NULLS LAST) > 0, nan, maxOrNull(`src`.`x`) OVER (ORDER BY `src`.`i` ASC NULLS LAST))",
        },
        ConvertTestCase {
            description: "a Julian day before 1970 keeps its day's fraction, where an unsigned divisor would wrap the negative microseconds",
            query: "WITH t(i,x) AS (VALUES (1,TIMESTAMP '1969-12-31 23:59:59.5')) SELECT julian(x) AS r FROM t ORDER BY i",
            expected_sql: "positiveModulo(toUnixTimestamp64Micro(`src`.`x`), toInt64(86400000000))",
        },
        ConvertTestCase {
            description: "adding interval columns adds months, days and microseconds apart, raising past DuckDB's field ranges",
            query: "WITH t(i,a,b) AS (VALUES (1,INTERVAL '1 day',INTERVAL '2 hours')) SELECT a + b AS r FROM t ORDER BY i",
            expected_sql: "accurateCast(tupleElement(`src`.`a`, 2) + tupleElement(`src`.`b`, 2), 'Nullable(Int32)')",
        },
        ConvertTestCase {
            description: "a NULL time_bucket width is a NULL bucket, where ClickHouse's greatest would skip it and keep the stamp",
            query: "WITH t(i,w,x) AS (VALUES (1,INTERVAL '1 day',TIMESTAMP '2020-01-01 10:00:00'),(2,NULL,TIMESTAMP '2020-01-01 10:00:00')) SELECT time_bucket(w, x) AS r FROM t ORDER BY i",
            expected_sql: "if(isNull(tupleElement(`src`.`w`, 1)), NULL, addMicroseconds(",
        },
        ConvertTestCase {
            description: "string_split raises a named error on a NULL input, where DuckDB returns a NULL list ClickHouse cannot hold",
            query: "WITH t(i,s) AS (VALUES (1,'a,b')) SELECT string_split(s, ',') AS r FROM t ORDER BY i",
            expected_sql: "splitByString(',', ifNull(`src`.`s`, toString(throwIf(isNull(`src`.`s`), 'DuckDB returns a NULL list for this NULL input",
        },
        ConvertTestCase {
            description: "json_keys raises a named error for a document without the path, where DuckDB returns a NULL list",
            query: "WITH t(i,j) AS (VALUES (1,'{\"b\": {\"x\": 1}}'::JSON)) SELECT json_keys(j, '$.b') AS r FROM t ORDER BY i",
            expected_sql: "throwIf(NOT ifNull(JSONHas(`src`.`j`, 'b'), 0), 'DuckDB returns a NULL list for a JSON document without this path",
        },
        ConvertTestCase {
            description: "row builds an unnamed tuple of its typed members",
            query: "WITH t(i,x,y) AS (VALUES (1,7::BIGINT,'x')) SELECT row(x, y) AS r FROM t ORDER BY i",
            expected_sql: "SELECT tuple(CAST(`src`.`x` AS Nullable(Int64)), CAST(`src`.`y` AS Nullable(String))) AS `r`",
        },
        ConvertTestCase {
            description: "struct_position of a text needle tests the VARCHAR members alone and finds none as NULL",
            query: "WITH t(i,x,y) AS (VALUES (1,7::BIGINT,'x')) SELECT struct_position(row(x, y), 'x') AS r FROM t ORDER BY i",
            expected_sql: "multiIf(ifNull(CAST(`src`.`y` AS Nullable(String)) = 'x', 0), 2, NULL)",
        },
        ConvertTestCase {
            description: "a negative list index counts from the end and an index past either end reads NULL",
            query: "WITH t(i,x,n) AS (VALUES (1,[1,2,3],-1),(2,[NULL,5],4)) SELECT x[n] AS r FROM t ORDER BY i",
            expected_sql: "CAST(if(abs(`src`.`n`) <= length(`src`.`x`), arrayElement(`src`.`x`, `src`.`n`), NULL) AS Nullable(Int32))",
        },
        ConvertTestCase {
            description: "DuckDB names a JSON integer's type by its sign, where ClickHouse names both Int64",
            query: "WITH t(i,j) AS (VALUES (1,'{\"a\": -5}'::JSON)) SELECT json_type(j, '$.a') AS r FROM t ORDER BY i",
            expected_sql: "if(JSONExtractInt(`src`.`j`, 'a') < 0, 'BIGINT', 'UBIGINT')",
        },
        ConvertTestCase {
            description: "a NULL document has no array length, where ClickHouse's if reads its NULL test as false",
            query: "WITH t(i,j) AS (VALUES (1,'[1]'::JSON),(2,NULL)) SELECT json_array_length(j) AS r FROM t ORDER BY i",
            expected_sql: "if(`src`.`j` IS NULL, NULL, if(JSONType(`src`.`j`) = 'Array', JSONLength(`src`.`j`), 0))",
        },
        ConvertTestCase {
            description: "a comprehension filters its list before it maps the kept elements",
            query: "WITH t(i,x) AS (VALUES (1,[1,2,3])) SELECT [v * 2 FOR v IN x IF v > 1] AS r FROM t ORDER BY i",
            expected_sql: "CAST(arrayMap((`v`) -> CAST(multiply(`v`, CAST(2 AS Nullable(Int32))) AS Nullable(Int32)), arrayFilter((`v`) -> ifNull((`v` > CAST(1 AS Nullable(Int32))), 0), `src`.`x`)) AS Array(Nullable(Int32)))",
        },
        ConvertTestCase {
            description: "a lambda over a list of input columns checks its body against each row's known items",
            query: "WITH t(i,x,y) AS (VALUES (1,1,2),(2,3,NULL)) SELECT list_transform([x, y], lambda v, n: v * n) AS r FROM t ORDER BY i",
            expected_sql: "[`src`.`x`, `src`.`y`], arrayMap(n -> toInt64(n), arrayEnumerate([`src`.`x`, `src`.`y`])))",
        },
        ConvertTestCase {
            description: "a CASE raises the reader's error on exactly the rows that reach its ELSE",
            query: "WITH t(i,p) AS (VALUES (1,'a'),(2,NULL),(3,'b')) SELECT CASE WHEN p IS NULL THEN 'none' WHEN p = 'a' THEN p ELSE CAST(CAST('sqlbabel:1#0123456789ab: bad' AS INTEGER) AS \"NULL\") END AS r FROM t ORDER BY i",
            expected_sql: "if(throwIf(NOT (ifNull(",
        },
        ConvertTestCase {
            description: "a CASE raises the reader's error in a WHEN only where no earlier WHEN holds",
            query: "WITH t(i,p) AS (VALUES (1,'a'),(2,'b')) SELECT CASE WHEN p = 'a' THEN p WHEN p = 'b' THEN CAST(CAST('sqlbabel:1#0123456789ab: bad' AS INTEGER) AS \"NULL\") ELSE 'c' END AS r FROM t ORDER BY i",
            expected_sql: " AND NOT (ifNull(",
        },
        ConvertTestCase {
            description: "a guarded read of a column keeps the column's known values, so a pattern read through it is checked",
            query: "WITH t(i,s,p) AS (VALUES (1,'abc','a.*'),(2,'abc','b')) SELECT regexp_full_match(s, list_transform([p], lambda q: CASE WHEN q IS NULL OR q <> '' THEN q ELSE CAST(CAST('sqlbabel:1#0123456789ab: bad' AS INTEGER) AS \"NULL\") END)[1]) AS r FROM t ORDER BY i",
            expected_sql: "toBool(match(`src`.`s`, concat(",
        },
        ConvertTestCase {
            description: "a guard over a constant list raises per row, where ClickHouse would fold it once and raise with no row",
            query: "WITH t(i,a) AS (VALUES (1,'x')) SELECT list_transform(['bad'], lambda q: CASE WHEN q IS NULL OR regexp_full_match(q, '[a-z]') THEN q ELSE CAST(CAST('sqlbabel:1#0123456789ab: bad' AS INTEGER) AS \"NULL\") END)[1] AS r FROM t ORDER BY i",
            expected_sql: "materialize([CAST('bad' AS Nullable(String))])",
        },
        ConvertTestCase {
            description: "a pattern the guard raises on is no pattern the regular expression reads, so it needs no check",
            query: "WITH t(i,a,p) AS (VALUES (1,'a','a.*'),(2,'a','a[')) SELECT regexp_full_match(a, list_transform([p], lambda q: CASE WHEN q IS NULL OR regexp_full_match(q, '[a-z.*]+') THEN q ELSE CAST(CAST('sqlbabel:1#0123456789ab: bad' AS INTEGER) AS \"NULL\") END)[1]) AS r FROM t ORDER BY i",
            expected_sql: "toBool(match(`src`.`a`, concat(",
        },
        ConvertTestCase {
            description: "list_reduce without a seed starts from the first element and folds the rest",
            query: "WITH t(i,x) AS (VALUES (1,[1,2,3])) SELECT list_reduce(x, lambda a, b: a + b) AS r FROM t ORDER BY i",
            expected_sql: "CAST(arrayFold((`a`, `b`) -> CAST(CAST(plus(`a`, `b`) AS Nullable(Int32)) AS Nullable(Int32)), arraySlice(`src`.`x`, 2), `src`.`x`[1]) AS Nullable(Int32))",
        },
        ConvertTestCase {
            description: "a NULL needle has no list position",
            query: "WITH t(i,s,n) AS (VALUES (1,'',NULL::VARCHAR)) SELECT list_position(string_split(s, ','), n) AS r FROM t",
            expected_sql: "if(`src`.`n` IS NULL, NULL, nullIf(toInt32(indexOf(",
        },
        ConvertTestCase {
            description: "a DOUBLE input is a numeric literal, since ClickHouse's default text cast misrounds some, such as 8.41e21",
            query: "WITH t(i,x) AS (VALUES (1,CAST('8.41e21' AS DOUBLE))) SELECT x AS r FROM t ORDER BY i",
            expected_sql: "CAST(8.41e21 AS Nullable(Float64)) AS `x`",
        },
        ConvertTestCase {
            description: "a row field counts from 1 and reads that column",
            query: "WITH t(i,x,y) AS (VALUES (1,NULL,'a'),(2,5,NULL)) SELECT row(x,y)[2] AS r FROM t ORDER BY i",
            expected_sql: "SELECT `src`.`y` AS `r`",
        },
        ConvertTestCase {
            description: "a left join preserves every matching right row",
            query: "WITH t(i,x) AS (VALUES (1,2),(2,2),(3,NULL)) SELECT a.i AS l,b.i AS r FROM t a LEFT JOIN t b ON a.x=b.x ORDER BY ALL",
            expected_sql: "LEFT ALL JOIN",
        },
        ConvertTestCase {
            description: "a join sets join_use_nulls itself, after the union's order",
            query: "WITH t(i,x) AS (VALUES (1,2),(3,NULL)) SELECT a.i AS l FROM t a LEFT JOIN t b ON a.x=b.x UNION ALL SELECT i FROM t ORDER BY ALL",
            expected_sql: "ORDER BY `l` ASC NULLS LAST SETTINGS join_use_nulls = 1",
        },
        ConvertTestCase {
            description: "a filtered aggregate reads NULL for rows the filter skips, and FILTER's NULL skips the row",
            query: "WITH t(i,x) AS (VALUES (1,2),(2,-1),(3,NULL)) SELECT sum(x) FILTER (WHERE x > 0) AS r FROM t",
            expected_sql: "sumOrNull(toInt128(if((`src`.`x` > CAST(0 AS Nullable(Int32))), `src`.`x`, NULL)))",
        },
        ConvertTestCase {
            description: "string_agg sorts the present values on a unique key",
            query: "WITH t(i,s) AS (VALUES (2,'b'),(1,'a'),(3,NULL)) SELECT string_agg(s, '-' ORDER BY i DESC) AS r FROM t",
            expected_sql: "arrayReverseSort(groupArrayIf(tuple(`src`.`i`, assumeNotNull(`src`.`s`)), `src`.`s` IS NOT NULL))",
        },
        ConvertTestCase {
            description: "a discrete quantile at a DECIMAL level picks DuckDB's index in integers, the 11th of 12 values at 0.9",
            query: "WITH t(x) AS (VALUES (1),(2)) SELECT quantile_disc(x, 0.9) AS r FROM t",
            expected_sql: "arrayElement(arraySort(groupArray(`src`.`x`)), greatest(1, count(`src`.`x`) - intDiv(count(`src`.`x`) * 1, 10)))",
        },
        ConvertTestCase {
            description: "a regular expression's dot stops at a newline in DuckDB, so ClickHouse reads it with (?-s)",
            query: "WITH t(i,s) AS (VALUES (1,'a\nb')) SELECT regexp_matches(s, 'a.b') AS r FROM t ORDER BY i",
            expected_sql: "toBool(match(`src`.`s`, '(?-s)a.b'))",
        },
        ConvertTestCase {
            description: "a NULL repeat count stays NULL, which ClickHouse's greatest would skip",
            query: "WITH t(i,s,n) AS (VALUES (1,'a',2),(2,'b',NULL)) SELECT repeat(s, n) AS r FROM t ORDER BY i",
            expected_sql: "repeat(`src`.`s`, toUInt64(if(`src`.`n` < 0, 0, `src`.`n`)))",
        },
        ConvertTestCase {
            description: "a repeated translate source keeps its first mapping, and its replacement slot stays unused",
            query: "WITH t(i,s) AS (VALUES (1,'abc')) SELECT translate(s, 'aab', 'xyz') AS r FROM t ORDER BY i",
            expected_sql: "translateUTF8(`src`.`s`, 'ab', 'xz')",
        },
        ConvertTestCase {
            description: "a text slice counts a negative bound from the end and clamps its start to the first character",
            query: "WITH t(i,s) AS (VALUES (1,'abc')) SELECT s[-9:2] AS r FROM t ORDER BY i",
            expected_sql: "substringUTF8(`src`.`s`, greatest((lengthUTF8(`src`.`s`) + -8), 1), toUInt64(greatest(2 - greatest((lengthUTF8(`src`.`s`) + -8), 1) + 1, 0)))",
        },
        ConvertTestCase {
            description: "the || operator keeps a NULL operand's NULL, where concat() reads it as empty",
            query: "WITH t(i,s,n) AS (VALUES (1,'a',2),(2,NULL,3)) SELECT s || n AS r, concat(s, 'x') AS c FROM t ORDER BY i",
            expected_sql: "concat(`src`.`s`, `src`.`n`) AS `r`, concat(ifNull(`src`.`s`, ''), ifNull(CAST('x' AS Nullable(String)), ''))",
        },
        ConvertTestCase {
            description: "a LIKE pattern without ESCAPE reads a backslash literally, which ClickHouse would read as an escape",
            query: "WITH t(i,s) AS (VALUES (1,'a\\b')) SELECT s LIKE '%\\b' AS r FROM t ORDER BY i",
            expected_sql: "toBool(like(`src`.`s`, '%\\\\\\\\b'))",
        },
        ConvertTestCase {
            description: "a DOUBLE's sign compares with zero, since ClickHouse's sign reads some fractions as 0",
            query: "WITH t(i,x) AS (VALUES (1,CAST(-0.4 AS DOUBLE))) SELECT sign(x) AS r FROM t ORDER BY i",
            expected_sql: "toInt8((`src`.`x` > 0) - (`src`.`x` < 0))",
        },
        ConvertTestCase {
            description: "a regular-expression extraction wraps the pattern in a group, since ClickHouse's extractAll returns a pattern's first group",
            query: "WITH t(i,s) AS (VALUES (1,'a1b22')) SELECT regexp_extract_all(s, '[a-z]([0-9]+)') AS r FROM t ORDER BY i",
            expected_sql: r"'DuckDB returns a NULL list for this NULL input, and ClickHouse has no NULL array'))), '(?-s)([a-z]([0-9]+))')[1]",
        },
        ConvertTestCase {
            description: "DuckDB divides integers as DOUBLEs with `/`",
            query: "WITH t(i,x,y) AS (VALUES (1,CAST(-7 AS BIGINT),CAST(2 AS BIGINT))) SELECT x / y AS r FROM t ORDER BY i",
            expected_sql: "divide(toFloat64(`src`.`x`), toFloat64(`src`.`y`))",
        },
        ConvertTestCase {
            description: "a DOUBLE cast to an integer rounds half to even, where ClickHouse's cast truncates",
            query: "WITH t(i,x) AS (VALUES (1,CAST(3.5 AS DOUBLE))) SELECT CAST(x AS BIGINT) AS r FROM t ORDER BY i",
            expected_sql: "CAST(roundBankers(`src`.`x`, 0) AS Nullable(Int64))",
        },
        ConvertTestCase {
            description: "an integer compared with a DOUBLE reads as a DOUBLE, where ClickHouse compares exactly",
            query: "WITH t(i,x,y) AS (VALUES (1,CAST(9007199254740993 AS BIGINT),CAST(9.007199254740992e15 AS DOUBLE))) SELECT x = y AS r FROM t ORDER BY i",
            expected_sql: "(toFloat64(`src`.`x`) = `src`.`y`)",
        },
        ConvertTestCase {
            description: "a moving sum widens before computing the frame",
            query: "WITH t(i,x) AS (VALUES (1,2),(2,NULL)) SELECT sum(x) OVER (ORDER BY i ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS r FROM t ORDER BY i",
            expected_sql: "sumOrNull(toInt128(`src`.`x`)) OVER (ORDER BY `src`.`i` ASC NULLS LAST ROWS BETWEEN 1 PRECEDING AND CURRENT ROW)",
        },
        ConvertTestCase {
            description: "order the whole union, not the second arm",
            query: "SELECT 2 AS a UNION SELECT 1 AS b ORDER BY ALL",
            expected_sql: "AS `combined` ORDER BY `a` ASC NULLS LAST",
        },
        ConvertTestCase {
            description: "row counts include NULLs and column counts skip them",
            query: "WITH t(x) AS (VALUES (1), (NULL)) SELECT count(*) AS n, count(x) AS present FROM t WHERE false",
            expected_sql: "toInt64(count(*)) AS `n`, toInt64(count(`src`.`x`)) AS `present`",
        },
        ConvertTestCase {
            description: "a quoted name and a unique key",
            query: r#"WITH t(i, "Full name") AS (VALUES (1, 'a'), (2, NULL)) SELECT a."full NAME" AS "Value" FROM t a WHERE i IS NOT NULL ORDER BY i DESC LIMIT 1"#,
            expected_sql: "ORDER BY `src`.`i` DESC NULLS LAST LIMIT 1",
        },
        ConvertTestCase {
            description: "the engine returns UInt8 for an uncast NULL test",
            query: "WITH t(x) AS (VALUES (1),(NULL)) SELECT x IS NULL AS r FROM t",
            expected_sql: "toBool(`src`.`x` IS NULL)",
        },
        ConvertTestCase {
            description: "the last Date32 day is day 365",
            query: "SELECT dayofyear(DATE '2299-12-31') AS r",
            expected_sql: "dateDiff('day', toDate32(",
        },
        ConvertTestCase {
            description: "a day shift preserves the six fractional digits",
            query: "SELECT TIMESTAMP '1999-12-31 23:59:59.999999' - INTERVAL 1 DAY AS r",
            expected_sql: ", -86400000000) AS `r`",
        },
        ConvertTestCase {
            description: "invalid text becomes a typed NULL",
            query: "WITH t(x) AS (VALUES ('12'), ('bad'), (NULL)) SELECT TRY_CAST(x AS INTEGER) AS r FROM t",
            expected_sql: "toInt32OrNull(`src`.`x`)",
        },
        ConvertTestCase {
            description: "nullable comparisons feed a searched CASE",
            query: "WITH t(x) AS (VALUES (1), (NULL)) SELECT CASE WHEN x > 0 THEN x ELSE 0 END AS r FROM t",
            expected_sql: "if((`src`.`x` > ",
        },
        ConvertTestCase {
            description: "ClickHouse's default parser reads '1.68' an ulp away, so text read as DOUBLE parses precisely",
            query: "WITH t(i,s) AS (VALUES (1,'1.68')) SELECT CAST(s AS DOUBLE) AS r FROM t ORDER BY i",
            expected_sql: "toFloat64OrNull(`src`.`s`) AS Nullable(Float64)) AS `r` FROM (SELECT CAST(1 AS Nullable(Int32)) AS `i`, CAST('1.68' AS Nullable(String)) AS `s`) AS `src` ORDER BY `src`.`i` ASC NULLS LAST SETTINGS precise_float_parsing = 1",
        },
        ConvertTestCase {
            description: "DuckDB rounds text past a DECIMAL's scale half away from zero, where ClickHouse truncates",
            query: "WITH t(i,s) AS (VALUES (1,'-0.125'),(2,'1.005')) SELECT CAST(s AS DECIMAL(10,2)) AS r FROM t ORDER BY i",
            expected_sql: "CAST(round(toDecimal128(`src`.`s`, 3), 2) AS Nullable(Decimal(10, 2)))",
        },
        ConvertTestCase {
            description: "a computed UBIGINT narrows to BIGINT through accurateCast, which raises on overflow as DuckDB does",
            query: "WITH t(i,x) AS (VALUES (1,2)) SELECT CAST(cardinality(MAP {'b': x, 'a': 4}) AS BIGINT) AS r FROM t ORDER BY i",
            expected_sql: "accurateCast(",
        },
        ConvertTestCase {
            description: "a list containment operator converts as the list function it stands for",
            query: "WITH t(i,a,b) AS (VALUES (1,[1,2],[2])) SELECT a <@ b AS r FROM t ORDER BY i",
            expected_sql: "toBool(hasAll(`src`.`b`, `src`.`a`))",
        },
        ConvertTestCase {
            description: "a TIME minus an interval wraps around midnight, with a day's microseconds kept signed",
            query: "WITH t(i,x,v) AS (VALUES (1,TIME '01:00:00',INTERVAL 2 HOUR)) SELECT x - v AS r FROM t ORDER BY i",
            expected_sql: "positiveModulo(toInt64(CAST(`src`.`x` AS Decimal64(6)) * 1000000) - ",
        },
        ConvertTestCase {
            description: "a constant range reads as its BIGINT rows, the stop left out",
            query: "SELECT * FROM range(5, 0, -2) ORDER BY ALL",
            expected_sql: "(SELECT CAST(5 AS Nullable(Int64)) AS `range` UNION ALL SELECT CAST(3 AS Nullable(Int64)) AS `range` UNION ALL SELECT CAST(1 AS Nullable(Int64)) AS `range`) AS `src`",
        },
        ConvertTestCase {
            description: "a star with EXCLUDE and REPLACE keeps the other columns in input order, a replaced one in its place under the replacement's name",
            query: "WITH t(i,X,y) AS (VALUES (1,2,3)) SELECT * EXCLUDE (I) REPLACE (X + 1 AS x) FROM t ORDER BY ALL",
            expected_sql: "SELECT CAST(plus(`src`.`X`, CAST(1 AS Nullable(Int32))) AS Nullable(Int32)) AS `x`, `src`.`y` AS `y` FROM",
        },
        ConvertTestCase {
            description: "json of a text DuckDB prints back as written is that JSON constant",
            query: r#"WITH t(i,v) AS (VALUES (1,json('{"arr":[10,{"c":"x"}]}')),(2,CAST(NULL AS JSON))) SELECT v AS r FROM t ORDER BY i"#,
            expected_sql: r#"CAST('{"arr":[10,{"c":"x"}]}' AS Nullable(String)) AS `v`"#,
        },
        ConvertTestCase {
            description: "an integer past 64 bits is a HUGEINT, which ClickHouse's Int128 holds",
            query: "WITH t(i,x) AS (VALUES (1,170141183460469231731687303715884105727)) SELECT x AS r FROM t ORDER BY i",
            expected_sql: "CAST('170141183460469231731687303715884105727' AS Nullable(Int128)) AS `x`",
        },
        ConvertTestCase {
            description: "a decimal with more digits after the point than BigQuery's NUMERIC holds is a ClickHouse decimal of its own type",
            query: "WITH t(i,x) AS (VALUES (1,1.23456789012345678)) SELECT x AS r FROM t ORDER BY i",
            expected_sql: "CAST('1.23456789012345678' AS Nullable(Decimal(18, 17))) AS `x`",
        },
        ConvertTestCase {
            description: "a DECIMAL(38, 0) column, Snowflake's default NUMBER, is a ClickHouse Decimal128 of its own type",
            query: "WITH t(i,x) AS (VALUES (1,CAST(-12345678901234567890123456789 AS DECIMAL(38,0)))) SELECT x AS r FROM t ORDER BY i",
            expected_sql: "CAST('-12345678901234567890123456789' AS Nullable(Decimal(38, 0))) AS `x`",
        },
        ConvertTestCase {
            description: "a wide DECIMAL compares with an integer exactly where their digits fit DuckDB's 38",
            query: "WITH t(i,x) AS (VALUES (1,CAST(0 AS DECIMAL(38,0)))) SELECT NOT (round(x) <> 0) AS r FROM t ORDER BY i",
            expected_sql: "(CAST(round(`src`.`x`, 0) AS Nullable(Decimal(38, 0))) != CAST(0 AS Nullable(Int32)))",
        },
        ConvertTestCase {
            description: "a wide DECIMAL of known values under 2^53 units reads as the DOUBLE DuckDB casts it to",
            query: "WITH t(i,x) AS (VALUES (1,CAST(1.5 AS DECIMAL(38,10)))) SELECT CAST(x AS DOUBLE) AS r FROM t ORDER BY i",
            expected_sql: "CAST(toFloat64(`src`.`x`) AS Nullable(Float64)) AS `r`",
        },
        ConvertTestCase {
            description: "the last TIMESTAMP_NS DuckDB holds is a ClickHouse DateTime64(9) of the same nanosecond",
            query: "WITH t(i,x) AS (VALUES (1,CAST('2262-04-11 23:47:16.854775806' AS TIMESTAMP_NS))) SELECT x AS r FROM t ORDER BY i",
            expected_sql: "CAST('2262-04-11 23:47:16.854775806' AS Nullable(DateTime64(9, 'UTC'))) AS `x`",
        },
        ConvertTestCase {
            description: "the first instant ClickHouse holds reads its nanoseconds since the epoch",
            query: "WITH t(i,x) AS (VALUES (1,CAST('1900-01-01 00:00:00' AS TIMESTAMP_NS))) SELECT epoch_ns(x) AS r FROM t ORDER BY i",
            expected_sql: "toUnixTimestamp64Nano(`src`.`x`)",
        },
        ConvertTestCase {
            description: "a TIME_NS minute reads the microseconds ClickHouse truncates from Time64(9), cast to a DECIMAL that raises past its digits",
            query: "WITH t(i,x) AS (VALUES (1,CAST('23:59:59.999999999' AS TIME_NS))) SELECT CAST(minute(x) AS DECIMAL(2,0)) AS r FROM t ORDER BY i",
            expected_sql: "throwIf(abs(toInt128(CAST(toInt64(intDiv(toInt64(CAST(`src`.`x` AS Decimal64(6)) * 1000000), 60000000) % 60) AS Nullable(Int64)))) >= 100",
        },
        ConvertTestCase {
            description: "an input whose star casts a column of UNION ALL rows holds each cell cast",
            query: r#"WITH "INPUT" AS (SELECT * REPLACE (CAST("ORDINAL" AS DECIMAL(1,0)) AS "ORDINAL") FROM (SELECT 1 AS "ORDINAL", 'a' AS "G" UNION ALL SELECT 2, NULL)) SELECT "INPUT"."G" AS "G" FROM "INPUT" ORDER BY "INPUT"."ORDINAL" ASC NULLS LAST"#,
            expected_sql: "(SELECT CAST('1' AS Nullable(Decimal(1, 0))) AS `ORDINAL`, CAST('a' AS Nullable(String)) AS `G` UNION ALL SELECT CAST('2' AS Nullable(Decimal(1, 0))) AS `ORDINAL`, CAST(NULL AS Nullable(String)) AS `G`) AS `src` ORDER BY `src`.`ORDINAL` ASC NULLS LAST",
        },
    ];
    for test_case in test_cases {
        let result = analyze_clickhouse(test_case.query);
        assert!(
            matches!(&result, Ok(c) if c.sql.contains(test_case.expected_sql)),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_unproven_inputs_when_converting_then_refuse() {
    let test_cases = [
        RefuseTestCase {
            description: "a cast that can fail on a sum's value refuses, since the writer knows no aggregate's value",
            query: "WITH t(i,x) AS (VALUES (1,10),(2,20)) SELECT CAST(sum(x) AS DECIMAL(2,0)) AS r FROM t",
            expected_reason: "column",
        },
        RefuseTestCase {
            description: "a computed DOUBLE that can hold fractions refuses a cast to an integer, which DuckDB rounds and ClickHouse truncates",
            query: "WITH t(i,x) AS (VALUES (1,1.5::DOUBLE),(2,-2.5::DOUBLE)) SELECT CAST(x * 2 AS BIGINT) AS r FROM t",
            expected_reason: "cast",
        },
        RefuseTestCase {
            description: "a computed DECIMAL with a scale refuses a cast to an integer, which DuckDB rounds and ClickHouse truncates",
            query: "WITH t(i,x) AS (VALUES (1,1.25::DECIMAL(10,2)),(2,-3.5::DECIMAL(10,2))) SELECT CAST(abs(x) AS BIGINT) AS r FROM t",
            expected_reason: "cast",
        },
        RefuseTestCase {
            description: "after QUALIFY only the partition column is unique, so ordering by another column refuses",
            query: "WITH t(i,g,x) AS (VALUES (1,'a',10),(2,'b',10),(3,'b',5)) SELECT g, x FROM t QUALIFY row_number() OVER (PARTITION BY g ORDER BY i) = 1 ORDER BY x",
            expected_reason: "order_by",
        },
        RefuseTestCase {
            description: "the max of a computed DOUBLE refuses, since it may meet zeros of both signs, of which DuckDB returns either",
            query: "WITH t(i,x,y) AS (VALUES (1,0.0::DOUBLE,1.0::DOUBLE),(2,0.0::DOUBLE,-1.0::DOUBLE),(3,1.0::DOUBLE,-5.0::DOUBLE)) SELECT max(x * y) AS r FROM t",
            expected_reason: "either signed zero",
        },
        RefuseTestCase {
            description: "an expression over results whose text holds a result's column name refuses, since that name is replaced by the result's SQL",
            query: "WITH t(i,x) AS (VALUES (1,10),(2,20)) SELECT count(*) || '`__sqlbabel_result_0`' AS r FROM t",
            expected_reason: "aggregate values",
        },
        RefuseTestCase {
            description: "a count's value is any number up to its rows, so dividing by it refuses where zero rows remain possible",
            query: "WITH t(i,x) AS (VALUES (1,10),(2,20)) SELECT 7 // count(*) AS r FROM t WHERE x > 50",
            expected_reason: "integer division",
        },
        RefuseTestCase {
            description: "DuckDB casts a UNION ALL column after unifying its types, which casting each cell would skip",
            query: r#"WITH "INPUT" AS (SELECT * REPLACE (CAST("X" AS VARCHAR) AS "X") FROM (SELECT 1 AS "ORDINAL", 1 AS "X" UNION ALL SELECT 2, 0.5)) SELECT "INPUT"."X" AS "X" FROM "INPUT" ORDER BY "INPUT"."ORDINAL" ASC NULLS LAST"#,
            expected_reason: "fixture",
        },
        RefuseTestCase {
            description: "json prints -0 as 0, so the text as written is not the constant",
            query: "WITH t(i,v) AS (VALUES (1,json('[-0]'))) SELECT v AS r FROM t ORDER BY i",
            expected_reason: "JSON spelling",
        },
        RefuseTestCase {
            description: "json drops the space between tokens, so the text as written is not the constant",
            query: r#"WITH t(i,v) AS (VALUES (1,json('{"a": 1}'))) SELECT v AS r FROM t ORDER BY i"#,
            expected_reason: "JSON spelling",
        },
        RefuseTestCase {
            description: "age reads the current time, which a recorded result cannot repeat",
            query: "WITH t(i,x) AS (VALUES (1,TIMESTAMP '2020-01-01 10:00:00')) SELECT age(x) AS r FROM t ORDER BY i",
            expected_reason: "age, which reads the current time",
        },
        RefuseTestCase {
            description: "a cast of a row that changes a member's type has no tuple conversion yet",
            query: "WITH t(i,x,y) AS (VALUES (1,7::BIGINT,'x')) SELECT CAST(ROW(x, y) AS TUPLE(INTEGER, VARCHAR)) AS r FROM t ORDER BY i",
            expected_reason: "struct cast",
        },
        RefuseTestCase {
            description: "DuckDB compares a numeric needle with numeric members by its own promotions",
            query: "WITH t(i,x,y) AS (VALUES (1,7::BIGINT,'x')) SELECT struct_contains(row(x, y), 7) AS r FROM t ORDER BY i",
            expected_reason: "struct search needle",
        },
        RefuseTestCase {
            description: "a named struct's tuple does not read back as DuckDB's struct",
            query: "WITH t(i,s) AS (VALUES (1,{'a': 1})) SELECT s AS r FROM t ORDER BY i",
            expected_reason: "struct result",
        },
        RefuseTestCase {
            description: "ClickHouse has no nullable tuple",
            query: "WITH t(i,s) AS (VALUES (1,{'a': 1}),(2,NULL)) SELECT s.a AS r FROM t ORDER BY i",
            expected_reason: "NULL struct",
        },
        RefuseTestCase {
            description: "DuckDB rejects a row field past the last one",
            query: "WITH t(i,x,y) AS (VALUES (1,2,'a')) SELECT row(x,y)[3] AS r FROM t ORDER BY i",
            expected_reason: "row field",
        },
        RefuseTestCase {
            description: "ClickHouse has no nullable array",
            query: "WITH t(i,x) AS (VALUES (1,[1]),(2,NULL)) SELECT length(x) AS r FROM t ORDER BY i",
            expected_reason: "NULL list",
        },
        RefuseTestCase {
            description: "DuckDB raises on bit strings of different lengths, which ClickHouse would pair by position",
            query: "WITH t(i,s) AS (VALUES (1,'01011')) SELECT CAST((CAST(s AS BIT) & CAST('110' AS BIT)) AS VARCHAR) AS r FROM t ORDER BY i",
            expected_reason: "bit lengths",
        },
        RefuseTestCase {
            description: "DuckDB reads empty text as the bit 0, which ClickHouse's text keeps empty",
            query: "WITH t(i,s) AS (VALUES (1,'')) SELECT CAST(CAST(s AS BIT) AS VARCHAR) AS r FROM t ORDER BY i",
            expected_reason: "bit text",
        },
        RefuseTestCase {
            description: "a bare BIT result has no ClickHouse type that compares with DuckDB's BIT",
            query: "WITH t(i,s) AS (VALUES (1,'01')) SELECT CAST(s AS BIT) AS r FROM t ORDER BY i",
            expected_reason: "BIT result",
        },
        RefuseTestCase {
            description: "DuckDB's decode raises on bytes that are not UTF-8, which ClickHouse returns",
            query: "WITH t(i,b) AS (VALUES (1,'\\xFF'::BLOB)) SELECT decode(b) AS r FROM t ORDER BY i",
            expected_reason: "decode of non-UTF-8 bytes",
        },
        RefuseTestCase {
            description: "DuckDB accepts a trailing comma as valid JSON, which ClickHouse rejects",
            query: "WITH t(i,s) AS (VALUES (1,'[1,]')) SELECT json_valid(s) AS r FROM t ORDER BY i",
            expected_reason: "JSON validity",
        },
        RefuseTestCase {
            description: "DuckDB reads a bare nan or inf in any case and with a sign as valid JSON, which ClickHouse rejects",
            query: "WITH t(i,s) AS (VALUES (1,'[1, -iNf]')) SELECT json_valid(s) AS r FROM t ORDER BY i",
            expected_reason: "JSON validity",
        },
        RefuseTestCase {
            description: "ClickHouse has no NULL array for a document lacking the keys' path",
            query: "WITH t(i,j) AS (VALUES (1,'{\"a\": 1}'::JSON)) SELECT json_keys(j, '$.b') AS r FROM t ORDER BY i",
            expected_reason: "NULL list",
        },
        RefuseTestCase {
            description: "DuckDB's lgamma of negative infinity is infinite, where ClickHouse's is NaN",
            query: "WITH t(i,x) AS (VALUES (1,CAST('-inf' AS DOUBLE))) SELECT lgamma(x) AS r FROM t ORDER BY i",
            expected_reason: "math domain",
        },
        RefuseTestCase {
            description: "even of an infinity is NaN in DuckDB, with a sign ClickHouse does not give it",
            query: "WITH t(i,x) AS (VALUES (1,CAST('inf' AS DOUBLE))) SELECT even(x) AS r FROM t ORDER BY i",
            expected_reason: "math domain",
        },
        RefuseTestCase {
            description: "the engines set the sign of a NaN they compute differently, so signbit reads only an input's",
            query: "WITH t(i,x) AS (VALUES (1,CAST('inf' AS DOUBLE))) SELECT signbit(sin(x)) AS r FROM t ORDER BY i",
            expected_reason: "sign of a computed NaN",
        },
        RefuseTestCase {
            description: "DuckDB raises on list_reduce of an empty list without a seed",
            query: "WITH t(i,x) AS (VALUES (1,[1,2]),(2,[]::INTEGER[])) SELECT list_reduce(x, lambda a, b: a + b) AS r FROM t ORDER BY i",
            expected_reason: "list_reduce of an empty list",
        },
        RefuseTestCase {
            description: "the engines' zone data differ for many zones outside 1971 to 2026, as for 1901 in Amsterdam",
            query: "WITH t(i,x) AS (VALUES (1,TIMESTAMPTZ '1901-06-01 00:00:00+00')) SELECT x AT TIME ZONE 'Europe/Amsterdam' AS r FROM t ORDER BY i",
            expected_reason: "time zone",
        },
        RefuseTestCase {
            description: "a lambda body is checked against the known items of a written list, here one past INTEGER",
            query: "WITH t(i,x) AS (VALUES (1,2147483647)) SELECT list_transform([x], lambda v: v + 1) AS r FROM t ORDER BY i",
            expected_reason: "integer overflow",
        },
        RefuseTestCase {
            description: "a written list's items must share one type, which DuckDB would otherwise unify",
            query: "WITH t(i,x,y) AS (VALUES (1,1,CAST(2 AS BIGINT))) SELECT list_transform([x, y], lambda v: v) AS r FROM t ORDER BY i",
            expected_reason: "lambda list",
        },
        RefuseTestCase {
            description: "a written list's computed item has no known value to check the body against",
            query: "WITH t(i,x) AS (VALUES (1,1)) SELECT list_transform([x + 1], lambda v: v) AS r FROM t ORDER BY i",
            expected_reason: "lambda list",
        },
        RefuseTestCase {
            description: "a lambda whose CASE returns more than its parameter has no known values",
            query: "WITH t(i,s,p) AS (VALUES (1,'abc','a')) SELECT regexp_full_match(s, list_transform([p], lambda q: CASE WHEN q <> '' THEN q || '.*' ELSE CAST(CAST('sqlbabel:1#0123456789ab: bad' AS INTEGER) AS \"NULL\") END)[1]) AS r FROM t ORDER BY i",
            expected_reason: "literal",
        },
        RefuseTestCase {
            description: "a raise under a test that reads no column, which ClickHouse would raise once for the whole query",
            query: "WITH t(i,p) AS (VALUES (1,'a')) SELECT CASE WHEN 1 = 2 THEN CAST(CAST('sqlbabel:1#0123456789ab: bad' AS INTEGER) AS \"NULL\") ELSE p END AS r FROM t ORDER BY i",
            expected_reason: "case",
        },
        RefuseTestCase {
            description: "an integer cast of text without a site id is no reader raise",
            query: "WITH t(i,p) AS (VALUES (1,'a')) SELECT CASE WHEN p = 'a' THEN p ELSE CAST(CAST('12' AS INTEGER) AS \"NULL\") END AS r FROM t ORDER BY i",
            expected_reason: "custom type",
        },
        RefuseTestCase {
            description: "an inverted guard returns the pattern it would raise on, which the check then reads",
            query: "WITH t(i,a,p) AS (VALUES (1,'a','a.*'),(2,'a','a[')) SELECT regexp_full_match(a, list_transform([p], lambda q: CASE WHEN NOT (q IS NULL OR regexp_full_match(q, '[a-z.*]+')) THEN q ELSE CAST(CAST('sqlbabel:1#0123456789ab: bad' AS INTEGER) AS \"NULL\") END)[1]) AS r FROM t ORDER BY i",
            expected_reason: "regular expression",
        },
        RefuseTestCase {
            description: "a guard whose pattern is computed stays refused",
            query: "WITH t(i,a,p) AS (VALUES (1,'a','a.*'),(2,'a','a[')) SELECT regexp_full_match(a, list_transform([p], lambda q: CASE WHEN q IS NULL OR regexp_full_match(q, '[a-z.*' || ']+') THEN q ELSE CAST(CAST('sqlbabel:1#0123456789ab: bad' AS INTEGER) AS \"NULL\") END)[1]) AS r FROM t ORDER BY i",
            expected_reason: "literal",
        },
        RefuseTestCase {
            description: "a guard over non-ASCII text is unknown, since RE2's classes and the regex crate's differ there",
            query: "WITH t(i,a,p) AS (VALUES (1,'a','a.*'),(2,'a','é[')) SELECT regexp_full_match(a, list_transform([p], lambda q: CASE WHEN q IS NULL OR regexp_full_match(q, '[a-z.*]+') THEN q ELSE CAST(CAST('sqlbabel:1#0123456789ab: bad' AS INTEGER) AS \"NULL\") END)[1]) AS r FROM t ORDER BY i",
            expected_reason: "regular expression",
        },
        RefuseTestCase {
            description: "a guard testing text other than its parameter is unknown",
            query: "WITH t(i,a,p) AS (VALUES (1,'a','a.*'),(2,'a','a[')) SELECT regexp_full_match(a, list_transform([p], lambda q: CASE WHEN q IS NULL OR regexp_full_match('a', '[a-z.*]+') THEN q ELSE CAST(CAST('sqlbabel:1#0123456789ab: bad' AS INTEGER) AS \"NULL\") END)[1]) AS r FROM t ORDER BY i",
            expected_reason: "regular expression",
        },
        RefuseTestCase {
            description: "DuckDB 2 rejects the deprecated arrow form of a lambda",
            query: "WITH t(i,x) AS (VALUES (1,[1,2])) SELECT list_transform(x, v -> v + 1) AS r FROM t ORDER BY i",
            expected_reason: "arrow lambda",
        },
        RefuseTestCase {
            description: "DuckDB reads a slice with a negative step backwards",
            query: "WITH t(i,x) AS (VALUES (1,[1,2,3])) SELECT x[3:1:-1] AS r FROM t ORDER BY i",
            expected_reason: "slice step",
        },
        RefuseTestCase {
            description: "lowercase mappings beyond Latin-1 may differ between the engines",
            query: "WITH t(i,s) AS (VALUES (1,'Ǆ')) SELECT s COLLATE NOCASE = 'ǆ' AS r FROM t ORDER BY i",
            expected_reason: "collation",
        },
        RefuseTestCase {
            description: "DuckDB's even keeps the sign of negative zero, where the converted ceiling arithmetic gives zero",
            query: "WITH t(i,x) AS (VALUES (1,CAST('-0.0' AS DOUBLE))) SELECT even(x) AS r FROM t ORDER BY i",
            expected_reason: "math domain",
        },
        RefuseTestCase {
            description: "a zero index reads no element",
            query: "WITH t(i,x,n) AS (VALUES (1,[1],0)) SELECT x[n] AS r FROM t ORDER BY i",
            expected_reason: "list index",
        },
        RefuseTestCase {
            description: "a split of NULL text, a NULL list in DuckDB that no ClickHouse array holds",
            query: "WITH t(i,s) AS (VALUES (1,'a,b'),(2,NULL)) SELECT string_split(s, ',') AS r FROM t ORDER BY i",
            expected_reason: "NULL list",
        },
        RefuseTestCase {
            description: "a row number can distinguish tied rows",
            query: "WITH t(i,x) AS (VALUES (1,2),(2,2)) SELECT row_number() OVER (ORDER BY x) AS r FROM t ORDER BY i",
            expected_reason: "window rank",
        },
        RefuseTestCase {
            description: "a union requires compatible input types",
            query: "SELECT 1 AS a UNION SELECT '1' AS b",
            expected_reason: "union types",
        },
        RefuseTestCase {
            description: "overflow in the second input row",
            query: "WITH t(x) AS (VALUES (1), (2147483647)) SELECT x + 1 AS r FROM t",
            expected_reason: "overflow",
        },
        RefuseTestCase {
            description: "integer division by zero",
            query: "SELECT 3 // 0 AS r",
            expected_reason: "division",
        },
        RefuseTestCase {
            description: "a NULL dividend does not protect intDiv from zero",
            query: "WITH t(i,x,y) AS (VALUES (1,NULL,0),(2,5,2)) SELECT x // y AS r FROM t ORDER BY i",
            expected_reason: "division",
        },
        RefuseTestCase {
            description: "a NULL dividend does not protect modulo from zero",
            query: "WITH t(i,x,y) AS (VALUES (1,NULL,0),(2,5,2)) SELECT x % y AS r FROM t ORDER BY i",
            expected_reason: "division",
        },
        RefuseTestCase {
            description: "different fractional spellings tie at the limit",
            query: "WITH t(i,x) AS (VALUES (0,TIMESTAMP '2024-02-01 01:01:02.0'),(1,TIMESTAMP '2024-02-01 01:01:02.00'),(2,TIMESTAMP '2024-02-01 01:01:01.000')) SELECT i FROM t ORDER BY x LIMIT 2",
            expected_reason: "order_by",
        },
        RefuseTestCase {
            description: "a non-ASCII case mapping",
            query: "WITH t(x) AS (VALUES ('OK'), ('É')) SELECT lower(x) AS r FROM t",
            expected_reason: "non-ASCII",
        },
        RefuseTestCase {
            description: "a millisecond timestamp is not a microsecond timestamp",
            query: "SELECT TIMESTAMP_MS '2024-02-29 10:11:12.345' AS r",
            expected_reason: "timestamp precision",
        },
        RefuseTestCase {
            description: "a microsecond below the DateTime64 lower bound",
            query: "SELECT TIMESTAMP '1900-01-01 00:00:00' - INTERVAL 1 MICROSECOND AS r",
            expected_reason: "timestamp range",
        },
        RefuseTestCase {
            description: "external table",
            query: "SELECT count(*) AS n FROM external_table",
            expected_reason: "from",
        },
        RefuseTestCase {
            description: "a distinct sum, which only count reads as distinct",
            query: "WITH t(x) AS (VALUES (1), (1)) SELECT sum(DISTINCT x) AS n FROM t",
            expected_reason: "sum",
        },
        RefuseTestCase {
            description: "unresolved ties",
            query: "WITH t(i,x) AS (VALUES (1,3), (1,2)) SELECT x FROM t ORDER BY i LIMIT 1",
            expected_reason: "order_by",
        },
        RefuseTestCase {
            description: "shadowed order",
            query: "WITH t(i,x) AS (VALUES (1,3), (2,2)) SELECT x AS i FROM t ORDER BY i LIMIT 1",
            expected_reason: "shadowed",
        },
        RefuseTestCase {
            description: "unordered limit",
            query: "WITH t(x) AS (VALUES (1), (2)) SELECT x FROM t LIMIT 1",
            expected_reason: "limit",
        },
        RefuseTestCase {
            description: "mixed types",
            query: "WITH t(x) AS (VALUES (1), ('2')) SELECT x FROM t",
            expected_reason: "fixture",
        },
        RefuseTestCase {
            description: "multiple statements",
            query: "SELECT 1 AS a; SELECT 2 AS b",
            expected_reason: "one",
        },
        RefuseTestCase {
            description: "ClickHouse rejects a frame that starts after it ends, which DuckDB reads as empty",
            query: "WITH t(i,x) AS (VALUES (1,3),(2,4)) SELECT sum(x) OVER (ORDER BY i ROWS BETWEEN 2 FOLLOWING AND 1 FOLLOWING) AS r FROM t ORDER BY i",
            expected_reason: "window frame",
        },
        RefuseTestCase {
            description: "ClickHouse reads the union in no fixed order, so a pick among different values is undecided",
            query: "WITH t(i,x) AS (VALUES (1,3),(2,NULL),(3,4)) SELECT any_value(x) AS r FROM t",
            expected_reason: "order-dependent pick",
        },
        RefuseTestCase {
            description: "rows tied on the sort key may join in either order",
            query: "WITH t(i,k,s) AS (VALUES (1,1,'a'),(2,1,'b')) SELECT string_agg(s, '-' ORDER BY k) AS r FROM t",
            expected_reason: "tied string_agg key",
        },
        RefuseTestCase {
            description: "DuckDB rejects a quantile level above 1",
            query: "WITH t(x) AS (VALUES (1),(2)) SELECT quantile_disc(x, 1.5) AS r FROM t",
            expected_reason: "quantile level",
        },
        RefuseTestCase {
            description: "a global replacement of an empty match advances by a byte in ClickHouse and by a character in DuckDB",
            query: "WITH t(i,s) AS (VALUES (1,'é')) SELECT regexp_replace(s, 'x?', '-', 'g') AS r FROM t ORDER BY i",
            expected_reason: "empty match",
        },
        RefuseTestCase {
            description: "DuckDB's chr rejects a surrogate, which ClickHouse would encode",
            query: "WITH t(i,n) AS (VALUES (1,55296)) SELECT chr(n) AS r FROM t ORDER BY i",
            expected_reason: "chr code point",
        },
        RefuseTestCase {
            description: "a text subscript the writer cannot place before running is refused",
            query: "WITH t(i,s,n) AS (VALUES (1,'abc',2)) SELECT s[n] AS r FROM t ORDER BY i",
            expected_reason: "text subscript",
        },
        RefuseTestCase {
            description: "a column LIKE pattern holding a backslash would escape in ClickHouse",
            query: "WITH t(i,s,p) AS (VALUES (1,'a','x\\%')) SELECT s LIKE p AS r FROM t ORDER BY i",
            expected_reason: "like pattern",
        },
        RefuseTestCase {
            description: "a combining accent joins two characters into one grapheme, which ClickHouse cannot count",
            query: "WITH t(i,s) AS (VALUES (1,'e\u{301}x')) SELECT left_grapheme(s, 1) AS r FROM t ORDER BY i",
            expected_reason: "left_grapheme",
        },
        RefuseTestCase {
            description: "DuckDB rounds a DOUBLE to decimal places through a wider intermediate ClickHouse lacks",
            query: "WITH t(i,x) AS (VALUES (1,CAST(2.005 AS DOUBLE))) SELECT round(x, 2) AS r FROM t ORDER BY i",
            expected_reason: "round",
        },
        RefuseTestCase {
            description: "a DOUBLE remainder, which ClickHouse rounds differently in the last digits",
            query: "WITH t(i,x,y) AS (VALUES (1,CAST(5.903871311313933e3 AS DOUBLE),CAST(-6.503831267851981e2 AS DOUBLE))) SELECT x % y AS r FROM t ORDER BY i",
            expected_reason: "modulo",
        },
        RefuseTestCase {
            description: "a DECIMAL quotient, whose DOUBLE ClickHouse rounds differently",
            query: "WITH t(i,x,y) AS (VALUES (1,CAST(-56544835601033.189 AS DECIMAL(18,3)),CAST(3 AS DECIMAL(18,3)))) SELECT x / y AS r FROM t ORDER BY i",
            expected_reason: "divide",
        },
        RefuseTestCase {
            description: "an integer power past 2^53, which ClickHouse can round to the other neighbour",
            query: "WITH t(i,x) AS (VALUES (1,-41)) SELECT x ** 10 AS r FROM t ORDER BY i",
            expected_reason: "inexact power",
        },
        RefuseTestCase {
            description: "a left shift past BIGINT, which DuckDB raises for and ClickHouse wraps",
            query: "WITH t(i,x) AS (VALUES (1,CAST(4611686018427387904 AS BIGINT))) SELECT x << 1 AS r FROM t ORDER BY i",
            expected_reason: "shift range",
        },
        RefuseTestCase {
            description: "either engine may pick either of two rows tied on the value",
            query: "WITH t(i,x,y) AS (VALUES (1,3,5),(2,-7,5),(3,1,2)) SELECT arg_max(x, y) AS r FROM t",
            expected_reason: "tied arg",
        },
        RefuseTestCase {
            description: "an interval column's tuple counts and compares unlike DuckDB's interval",
            query: "WITH t(i,x) AS (VALUES (1,INTERVAL '1 day'),(2,NULL)) SELECT count(x) AS r FROM t",
            expected_reason: "interval value",
        },
        RefuseTestCase {
            description: "ClickHouse clamps a month added past 2299 even when the days bring it back",
            query: "WITH t(i,x,y) AS (VALUES (1,DATE '2299-12-15',INTERVAL '1 month -30 days')) SELECT x + y AS r FROM t ORDER BY i",
            expected_reason: "calendar range",
        },
        RefuseTestCase {
            description: "ClickHouse reads 'on' as true, where DuckDB rejects it",
            query: "WITH t(i,s) AS (VALUES (1,'on')) SELECT CAST(s AS BOOLEAN) AS r FROM t ORDER BY i",
            expected_reason: "DuckDB cast range",
        },
        RefuseTestCase {
            description: "ClickHouse clamps a date before 1900 to its first day, where DuckDB keeps it",
            query: "WITH t(i,s) AS (VALUES (1,'1899-12-31')) SELECT CAST(s AS DATE) AS r FROM t ORDER BY i",
            expected_reason: "DuckDB cast range",
        },
        RefuseTestCase {
            description: "DuckDB's TRY_CAST reads '-0' as an unsigned zero, which ClickHouse reads as NULL",
            query: "WITH t(i,s) AS (VALUES (1,'-0')) SELECT TRY_CAST(s AS UTINYINT) AS r FROM t ORDER BY i",
            expected_reason: "DuckDB try_cast",
        },
        RefuseTestCase {
            description: "a guard pattern with a class nested in a bracket, which RE2 reads as a literal bracket, refuses rather than deciding the guarded LIKE pattern",
            query: "WITH t(i,a,p) AS (VALUES (1,'[]\\abc','[]\\%')) SELECT a LIKE list_transform([p], lambda q: CASE WHEN q IS NULL OR regexp_full_match(q, '[[a]].*') THEN q ELSE CAST(CAST('sqlbabel:1#0123456789ab: bad' AS INTEGER) AS \"NULL\") END)[1] AS r FROM t ORDER BY i",
            expected_reason: "regular expression",
        },
        RefuseTestCase {
            description: "a class nested in a bracket, which only RE2 reads as a literal bracket",
            query: "WITH t(i,s) AS (VALUES (1,'[a]')) SELECT regexp_matches(s, '[[a]]') AS r FROM t ORDER BY i",
            expected_reason: "regular expression",
        },
        RefuseTestCase {
            description: "a word boundary the regex crate reads in \\<, which RE2 reads as an angle bracket",
            query: "WITH t(i,s) AS (VALUES (1,'<a')) SELECT regexp_matches(s, '\\<a') AS r FROM t ORDER BY i",
            expected_reason: "regular expression",
        },
        RefuseTestCase {
            description: "a grand total a WHERE may leave without rows, where DuckDB still returns a row and ClickHouse may not",
            query: "WITH t(i,g) AS (VALUES (1,'a'),(2,'b')) SELECT g, count(*) AS n FROM t WHERE i > 2 GROUP BY ROLLUP(g) ORDER BY grouping_id(g), g",
            expected_reason: "grand total over no rows",
        },
        RefuseTestCase {
            description: "a ROLLUP ordered by its key alone, whose grand total ties a detail row with a NULL key",
            query: "WITH t(i,g) AS (VALUES (1,'a'),(2,NULL)) SELECT g, count(*) AS n FROM t GROUP BY ROLLUP(g) ORDER BY g",
            expected_reason: "order_by",
        },
        RefuseTestCase {
            description: "an ORDER BY position naming a computed item, which no input column orders",
            query: "WITH t(i,s) AS (VALUES (1,'a'),(2,'b')) SELECT upper(s) AS u FROM t ORDER BY 1",
            expected_reason: "position",
        },
        RefuseTestCase {
            description: "a sum of DECIMAL(38, 2) values whose magnitudes reach 38 digits, which can overflow Decimal128 where DuckDB's sum raises",
            query: "WITH t(x) AS (VALUES (CAST(999999999999999999999999999999999999.99 AS DECIMAL(38,2))), (CAST(0.01 AS DECIMAL(38,2)))) SELECT sum(x) AS r FROM t",
            expected_reason: "sum",
        },
        RefuseTestCase {
            description: "a product of DECIMAL(38, 0) values, past the operand width ClickHouse multiplies as DuckDB does",
            query: "WITH t(i,x) AS (VALUES (1,CAST(3 AS DECIMAL(38,0)))) SELECT x * x AS r FROM t ORDER BY i",
            expected_reason: "mul",
        },
        RefuseTestCase {
            description: "an average of DECIMAL(38, 4)",
            query: "WITH t(x) AS (VALUES (CAST(1 AS DECIMAL(38,4)))) SELECT avg(x) AS r FROM t",
            expected_reason: "avg",
        },
        RefuseTestCase {
            description: "a round of DECIMAL(38, 2) that drops a digit and can carry",
            query: "WITH t(i,x) AS (VALUES (1,CAST(1.25 AS DECIMAL(38,2)))) SELECT round(x, 1) AS r FROM t ORDER BY i",
            expected_reason: "round",
        },
        RefuseTestCase {
            description: "a wide DECIMAL past 2^53 units, which a DOUBLE cannot hold exactly",
            query: "WITH t(i,x) AS (VALUES (1,CAST(99999999999999999999 AS DECIMAL(38,0)))) SELECT CAST(x AS DOUBLE) AS r FROM t ORDER BY i",
            expected_reason: "operand",
        },
        RefuseTestCase {
            description: "a DECIMAL with more than 22 places, whose power of ten a DOUBLE cannot hold exactly",
            query: "WITH t(i,x) AS (VALUES (1,CAST(0.5 AS DECIMAL(38,23)))) SELECT CAST(x AS DOUBLE) AS r FROM t ORDER BY i",
            expected_reason: "operand",
        },
        RefuseTestCase {
            description: "a DECIMAL(38, 37) beside an integer, which DuckDB compares in DOUBLE",
            query: "WITH t(i,x) AS (VALUES (1,CAST(0.5 AS DECIMAL(38,37)))) SELECT x < 1 AS r FROM t ORDER BY i",
            expected_reason: "lt",
        },
        RefuseTestCase {
            description: "a TIMESTAMP_NS before 1900, which ClickHouse moves into 1900",
            query: "WITH t(i,x) AS (VALUES (1,CAST('1899-12-31 23:59:59.999999999' AS TIMESTAMP_NS))) SELECT x AS r FROM t ORDER BY i",
            expected_reason: "timestamp range",
        },
        RefuseTestCase {
            description: "the nanosecond after DuckDB's last TIMESTAMP_NS, which DuckDB rejects and ClickHouse holds",
            query: "WITH t(i,x) AS (VALUES (1,CAST('2262-04-11 23:47:16.854775807' AS TIMESTAMP_NS))) SELECT x AS r FROM t ORDER BY i",
            expected_reason: "timestamp range",
        },
        RefuseTestCase {
            description: "a TIME_NS of midnight at the day's end",
            query: "WITH t(i,x) AS (VALUES (1,CAST('24:00:00' AS TIME_NS))) SELECT x AS r FROM t ORDER BY i",
            expected_reason: "timestamp range",
        },
        RefuseTestCase {
            description: "a TIMESTAMP_NS formatted with a fraction, which ClickHouse would print to the microsecond",
            query: "WITH t(i,x) AS (VALUES (1,CAST('2024-01-01 00:00:00.123456789' AS TIMESTAMP_NS))) SELECT strftime(x, '%f') AS r FROM t ORDER BY i",
            expected_reason: "strftime",
        },
        RefuseTestCase {
            description: "DuckDB's catalog functions read DuckDB's own state",
            query: "SELECT table_name AS r FROM duckdb_tables()",
            expected_reason: "DuckDB's own catalog",
        },
        RefuseTestCase {
            description: "a range whose step is a month, which varies in length, refuses",
            query: "SELECT * FROM range(TIMESTAMP '2016-01-31 00:00:00', TIMESTAMP '2016-06-01 00:00:00', INTERVAL 1 MONTH)",
            expected_reason: "series step",
        },
    ];
    for test_case in test_cases {
        let result = analyze_clickhouse(test_case.query);
        assert!(
            matches!(&result, Err(error) if error.reason.contains(test_case.expected_reason)),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_tables_the_case_creates_when_changing_them_then_emit_memory_table_statements() {
    let test_cases = [
        EffectTestCase {
            description: "an update and a delete are mutations a Memory table applies before answering",
            statements: &[
                "UPDATE t SET b = 'q' WHERE a = 2",
                "DELETE FROM t WHERE b IS NULL",
            ],
            probes: &["t"],
            expected_statements: &[
                "ALTER TABLE `t` UPDATE `b` = CAST('q' AS Nullable(String)) WHERE (`a` = CAST(2 AS Nullable(Int32)))",
                "ALTER TABLE `t` DELETE WHERE toBool(`b` IS NULL)",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "a literal update of every row still reads a column, as a ClickHouse mutation must",
            statements: &["UPDATE t SET b = 'all'"],
            probes: &["t"],
            expected_statements: &[
                "ALTER TABLE `t` UPDATE `b` = CAST('all' AS Nullable(String)) WHERE true AND (isNull(`a`) OR isNotNull(`a`))",
            ],
            expected_divergences: &[],
        },
        EffectTestCase {
            description: "an omitted column takes NULL, and a copy reads the new table unqualified",
            statements: &[
                "INSERT INTO t (b) VALUES ('v')",
                "CREATE TABLE t2 AS SELECT a, b FROM t WHERE a > 1",
            ],
            probes: &["t"],
            expected_statements: &[
                "INSERT INTO `t` (`b`) SELECT CAST('v' AS Nullable(String))",
                "CREATE TABLE `t2` ENGINE = Memory AS SELECT CAST(`a` AS Nullable(Int32)) AS `a`, CAST(`b` AS Nullable(String)) AS `b` FROM `t` WHERE (`a` > CAST(1 AS Nullable(Int32)))",
            ],
            expected_divergences: &[],
        },
    ];
    for test_case in test_cases {
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let probes: Vec<String> = test_case.probes.iter().map(|s| (*s).to_owned()).collect();
        let converted =
            analyze_clickhouse_effect((&EFFECT_SETUP.map(str::to_owned), &statements), &probes)
                .expect(test_case.description);
        assert_eq!(
            converted.statements, test_case.expected_statements,
            "{}",
            test_case.description
        );
        assert!(
            converted.setup[0].ends_with("ENGINE = Memory"),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_rows_an_effect_may_hold_when_guarding_values_then_refuse_what_any_could_break() {
    let test_cases = [
        EffectRefuseTestCase {
            description: "a row an earlier update may have set to the maximum overflows",
            statements: &[
                "UPDATE t SET a = 2147483647 WHERE b = 'x'",
                "UPDATE t SET a = a + 1",
            ],
            expected_reason: "overflow",
        },
        EffectRefuseTestCase {
            description: "a computed update leaves the rows unknown to later guards",
            statements: &["UPDATE t SET a = a * 10", "DELETE FROM t WHERE a > 1"],
            expected_reason: "table rows",
        },
        EffectRefuseTestCase {
            description: "a copied expression without a name has none DuckDB and ClickHouse share",
            statements: &["CREATE TABLE t2 AS SELECT a + 1 FROM t"],
            expected_reason: "CREATE TABLE column",
        },
        EffectRefuseTestCase {
            description: "an added column's DEFAULT would leave existing rows at the type's zero",
            statements: &["ALTER TABLE t ADD COLUMN c INTEGER DEFAULT 5"],
            expected_reason: "fills its existing rows with the type's zero",
        },
        EffectRefuseTestCase {
            description: "a narrower integer type wraps where DuckDB raises",
            statements: &["ALTER TABLE t ALTER a TYPE SMALLINT"],
            expected_reason: "only an integer column without a DEFAULT widens",
        },
        EffectRefuseTestCase {
            description: "text cast to an integer becomes NULL where DuckDB raises",
            statements: &["ALTER TABLE t ALTER b TYPE INTEGER"],
            expected_reason: "only an integer column without a DEFAULT widens",
        },
        EffectRefuseTestCase {
            description: "ClickHouse clamps a stored date before 1900 to 1900-01-01",
            statements: &[
                "CREATE TABLE d (x DATE)",
                "INSERT INTO d VALUES (DATE '0001-01-01')",
            ],
            expected_reason: "calendar range",
        },
        EffectRefuseTestCase {
            description: "ClickHouse clamps a date stored from text before 1900",
            statements: &[
                "CREATE TABLE d (x DATE)",
                "INSERT INTO d VALUES ('0001-01-01')",
            ],
            expected_reason: "stored value",
        },
        EffectRefuseTestCase {
            description: "ClickHouse clamps a copied date past 2299-12-31 to that day",
            statements: &[
                "CREATE TABLE d (x DATE)",
                "INSERT INTO d VALUES (DATE '2299-12-31')",
                "INSERT INTO d SELECT x + 1 FROM d",
            ],
            expected_reason: "date range",
        },
        EffectRefuseTestCase {
            description: "ClickHouse clamps an updated date before 1900 to 1900-01-01",
            statements: &[
                "CREATE TABLE d (x DATE)",
                "INSERT INTO d VALUES (DATE '1900-01-01')",
                "UPDATE d SET x = x - 1",
            ],
            expected_reason: "date range",
        },
        EffectRefuseTestCase {
            description: "ClickHouse wraps an updated timestamp past 2299",
            statements: &[
                "CREATE TABLE d (x TIMESTAMP)",
                "INSERT INTO d VALUES (TIMESTAMP '2299-12-31 00:00:00')",
                "UPDATE d SET x = x + INTERVAL 1 DAY",
            ],
            expected_reason: "timestamp range",
        },
        EffectRefuseTestCase {
            description: "a table created from a date past 2299-12-31 would hold the clamped day",
            statements: &[
                "CREATE TABLE d (x DATE)",
                "INSERT INTO d VALUES (DATE '2299-12-31')",
                "CREATE TABLE e AS SELECT x + 1 AS x FROM d",
            ],
            expected_reason: "date range",
        },
        EffectRefuseTestCase {
            description: "an update to a date before 1900 would store 1900-01-01",
            statements: &[
                "CREATE TABLE d (x DATE)",
                "INSERT INTO d VALUES (DATE '2000-01-01')",
                "UPDATE d SET x = DATE '0001-01-01'",
            ],
            expected_reason: "calendar range",
        },
    ];
    for test_case in test_cases {
        let statements: Vec<String> = test_case
            .statements
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let refusal = analyze_clickhouse_effect(
            (&EFFECT_SETUP.map(str::to_owned), &statements),
            &["t".to_owned()],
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
fn given_step_calls_when_converting_then_only_those_a_site_table_placed_are_lowered() {
    let test_cases = [
        StepCallTestCase {
            writer: Dialect::ClickHouse,
            description: "a partitioned correlation reads both converted numbers inside the window",
            query: "WITH t(i,x,y) AS (VALUES (1,1::DECIMAL(9,0),2::DECIMAL(9,0)),(1,2::DECIMAL(9,0),5::DECIMAL(9,0))) SELECT sqlbabel_step('snowflake.corr', sqlbabel_step('snowflake.number_to_float', x), sqlbabel_step('snowflake.number_to_float', y), 'g#?: a') OVER (PARTITION BY i) AS r FROM t",
            placed: true,
            expected_mention: "END) OVER (PARTITION BY `src`.`i`)",
        },
        StepCallTestCase {
            writer: Dialect::ClickHouse,
            description: "a grouped sum of complete pairs divided by their count keeps the NULL arm",
            query: "WITH t(i,x) AS (VALUES (1,2::DOUBLE),(1,NULL)) SELECT i, CASE WHEN count(x) < 1 THEN NULL ELSE sqlbabel_step('snowflake.float_sum', CASE WHEN i IS NOT NULL THEN x END, 'g#?: a') / count(x) END AS r FROM t GROUP BY i ORDER BY i",
            placed: true,
            expected_mention: "divide(",
        },
        StepCallTestCase {
            writer: Dialect::ClickHouse,
            description: "a windowed step keeps its partition inside arithmetic",
            query: "WITH t(i,x) AS (VALUES (1,2::DOUBLE),(2,NULL)) SELECT i, sqlbabel_step('snowflake.float_sum', x, 'g#?: a') OVER (PARTITION BY i) / count(x) OVER (PARTITION BY i) AS r FROM t ORDER BY i",
            placed: true,
            expected_mention: "sum((`src`.`x`)) OVER (PARTITION BY `src`.`i`)",
        },
        StepCallTestCase {
            writer: Dialect::ClickHouse,
            description: "a placed ARRAY_SIZE call lowers over its VARIANT operand under the setting its proof ran with",
            query: "WITH t(i,j) AS (VALUES (1,'[1,2]'::JSON),(2,NULL)) SELECT sqlbabel_step('snowflake.array_size', j) AS r FROM t ORDER BY i",
            placed: true,
            expected_mention: "CAST(if(JSONType((`src`.`j`)) = 'Array', toDecimal32(JSONLength((`src`.`j`)), 0), NULL) AS Nullable(Decimal(9, 0))) AS `r` FROM",
        },
        StepCallTestCase {
            writer: Dialect::ClickHouse,
            description: "the lowered query sets the RapidJSON parser, which reads integers past 64 bits",
            query: "WITH t(i,j) AS (VALUES (1,'[1,2]'::JSON)) SELECT sqlbabel_step('snowflake.array_size', j) AS r FROM t ORDER BY i",
            placed: true,
            expected_mention: "SETTINGS allow_simdjson = 0",
        },
        StepCallTestCase {
            writer: Dialect::ClickHouse,
            description: "a placed VARIANT output call raises its guard with the message its call carries",
            query: "WITH t(i,v) AS (VALUES (1,'{\"b\":1}'::JSON)) SELECT sqlbabel_step('snowflake.json_output', v, 'g#?: a') AS r FROM t ORDER BY i",
            placed: true,
            expected_mention: "'g#?: a') = 0, CASE WHEN position(o, '\\\\u00') = 0",
        },
        StepCallTestCase {
            writer: Dialect::ClickHouse,
            description: "a step a star REPLACE applies to an output column of the query it reads lowers over that column's item, which keeps the query's order",
            query: r#"SELECT * REPLACE (sqlbabel_step('snowflake.array_size', "R") AS "R") FROM (WITH t(i,j) AS (VALUES (1,'[1,2]'::JSON),(2,NULL)) SELECT i AS "I", j AS "R" FROM t ORDER BY i) AS "_sqlbabel_output""#,
            placed: true,
            expected_mention: "SELECT `src`.`i` AS `I`, CAST(if(JSONType((`src`.`j`)) = 'Array', toDecimal32(JSONLength((`src`.`j`)), 0), NULL) AS Nullable(Decimal(9, 0))) AS `R` FROM",
        },
        StepCallTestCase {
            writer: Dialect::ClickHouse,
            description: "ORDER BY ALL of the query a step wraps orders by the column before the step, which the lowered item no longer is",
            query: r#"SELECT * REPLACE (sqlbabel_step('snowflake.array_size', "R") AS "R") FROM (WITH t(i,j) AS (VALUES (1,'[1,2]'::JSON),(2,NULL)) SELECT i AS "I", j AS "R" FROM t ORDER BY ALL) AS "_sqlbabel_output""#,
            placed: true,
            expected_mention: "DuckDB step output",
        },
        StepCallTestCase {
            writer: Dialect::ClickHouse,
            description: "a query's own call is an unknown function, never a step",
            query: "WITH t(i,j) AS (VALUES (1,'[1,2]'::JSON)) SELECT sqlbabel_step('snowflake.array_size', j) AS r FROM t ORDER BY i",
            placed: false,
            expected_mention: "no typed ClickHouse conversion for this DuckDB sqlbabel_step",
        },
        StepCallTestCase {
            writer: Dialect::ClickHouse,
            description: "a placed call of a step no registry entry names",
            query: "WITH t(i,j) AS (VALUES (1,'[1,2]'::JSON)) SELECT sqlbabel_step('snowflake.unknown', j) AS r FROM t ORDER BY i",
            placed: true,
            expected_mention: "DuckDB step call",
        },
        StepCallTestCase {
            writer: Dialect::ClickHouse,
            description: "a placed call over an operand of another type",
            query: "WITH t(i,s) AS (VALUES (1,'[1,2]')) SELECT sqlbabel_step('snowflake.array_size', s) AS r FROM t ORDER BY i",
            placed: true,
            expected_mention: "DuckDB step operand",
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

#[test]
fn given_open_clickhouse_input_when_rows_change_then_order_and_count_proofs_stay_fixed() {
    let test_cases = [
        InputFactsTestCase {
            description: "NaN precedes finite values in DuckDB's descending order even with NULLs last",
            query: "WITH t(x,i) AS (VALUES ('NaN'::DOUBLE,1),(2.0::DOUBLE,2)) SELECT x,count(*) AS n FROM t GROUP BY 1 ORDER BY 1 DESC NULLS LAST LIMIT 1".into(),
            expected_fixture: false,
            expected_open: false,
        },
        InputFactsTestCase {
            description: "NaN follows finite values in DuckDB's ascending order even with NULLs first",
            query: "WITH t(x,i) AS (VALUES ('NaN'::DOUBLE,1),(2.0::DOUBLE,2)) SELECT x FROM t ORDER BY 1 ASC NULLS FIRST LIMIT 1".into(),
            expected_fixture: false,
            expected_open: false,
        },
        InputFactsTestCase {
            description: "a partition bit aggregate preserves bits above 64 and checks result precision",
            query: "WITH t(k,x) AS (VALUES (1,18446744073709551617::DECIMAL(38,0)),(1,2::DECIMAL(38,0))) SELECT CAST(bit_or(x::HUGEINT) OVER (PARTITION BY k) AS DECIMAL(38,0)) AS r FROM t".into(),
            expected_fixture: false,
            expected_open: true,
        },
        InputFactsTestCase {
            description: "the final bit of a signed wide column is its sign",
            query: "WITH t(x) AS (VALUES ((-1)::DECIMAL(38,0))) SELECT ((x::HUGEINT >> 127) & 1)::DECIMAL(38,0) AS b FROM t".into(),
            expected_fixture: false,
            expected_open: true,
        },
        InputFactsTestCase {
            description: "the full range of a scale-zero decimal fits HUGEINT",
            query: "WITH t(x) AS (VALUES (1::DECIMAL(38,0))) SELECT x::HUGEINT AS h FROM t".into(),
            expected_fixture: false,
            expected_open: true,
        },
        InputFactsTestCase {
            description: "an integral sample cannot justify truncating a scaled decimal",
            query: "WITH t(x) AS (VALUES (1::DECIMAL(38,2))) SELECT x::HUGEINT AS h FROM t".into(),
            expected_fixture: false,
            expected_open: false,
        },
        InputFactsTestCase {
            description: "case-insensitive ordering is not binary string ordering",
            query: "WITH t(k,x) AS (VALUES ('A',1),('a',2)) SELECT x FROM t ORDER BY k COLLATE nocase".into(),
            expected_fixture: false,
            expected_open: false,
        },
        InputFactsTestCase {
            description: "signed zeros cannot establish a floating presentation order",
            query: "WITH t(k,x) AS (VALUES ('-0'::DOUBLE,1),(0::DOUBLE,2)) SELECT x FROM t ORDER BY k".into(),
            expected_fixture: false,
            expected_open: false,
        },
        InputFactsTestCase {
            description: "a window result still requires a total outer order",
            query: "WITH t(k,x) AS (VALUES (1,10),(2,20)) SELECT count(*) OVER (PARTITION BY x) AS r FROM t ORDER BY k".into(),
            expected_fixture: true,
            expected_open: false,
        },
        InputFactsTestCase {
            description: "only the fixture has a unique limit key",
            query: "WITH t(k,x) AS (VALUES (1,10),(2,20)) SELECT x FROM t ORDER BY k LIMIT 1".into(),
            expected_fixture: true,
            expected_open: false,
        },
        InputFactsTestCase {
            description: "repeating the key changes only the fixture verdict",
            query: "WITH t(k,x) AS (VALUES (1,10),(1,20)) SELECT x FROM t ORDER BY k LIMIT 1".into(),
            expected_fixture: false,
            expected_open: false,
        },
        InputFactsTestCase {
            description: "a window cannot rely on the fixture order either",
            query: "WITH t(k,x) AS (VALUES (1,10),(2,20)) SELECT row_number() OVER (ORDER BY k) AS r, x FROM t".into(),
            expected_fixture: true,
            expected_open: false,
        },
        InputFactsTestCase {
            description: "a strict decimal cast checks the actual count even when the fixture overflows",
            query: format!("WITH t(x) AS (VALUES {}) SELECT count(*)::DECIMAL(1,0) AS n FROM t", ["(1)"; 10].join(",")),
            expected_fixture: false,
            expected_open: true,
        },
        InputFactsTestCase {
            description: "a lenient decimal cast cannot use a raising overflow check",
            query: "WITH t(x) AS (VALUES (1)) SELECT try_cast(x AS DECIMAL(1,0)) AS n FROM t".into(),
            expected_fixture: true,
            expected_open: false,
        },
        InputFactsTestCase {
            description: "count comparisons need no knowledge of which rows have NULLs",
            query: "WITH t(x) AS (VALUES (1),(NULL)) SELECT count(x) = 1 AS r FROM t".into(),
            expected_fixture: true,
            expected_open: true,
        },
        InputFactsTestCase {
            description: "open counts stay unknown even when enumerating both fixture ranges exceeds the combination limit",
            query: format!("WITH t(x) AS (VALUES {}) SELECT count(*) = count(*) AS r FROM t", ["(1)"; 64].join(",")),
            expected_fixture: false,
            expected_open: true,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            analyze_clickhouse(&test_case.query).is_ok(),
            test_case.expected_fixture,
            "{}",
            test_case.description
        );
        assert_eq!(
            open_input(|| analyze_clickhouse(&test_case.query)).is_ok(),
            test_case.expected_open,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_open_input_when_converting_then_no_writer_reads_the_fixture_rows() {
    let test_cases = [
        OpenInputTestCase {
            description: "Databricks reads no literal value",
            convert: |sql| analyze_databricks(sql).map(|c| c.sql),
            query: "WITH t AS (SELECT 0.5::DECIMAL(4,1) AS x) SELECT cos(x::DOUBLE) AS r FROM t",
            expected_ending: None,
        },
        OpenInputTestCase {
            description: "Databricks narrows no nanosecond column because its rows are whole microseconds",
            convert: |sql| analyze_databricks(sql).map(|c| c.sql),
            query: "WITH \"INPUT\" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS \"ORDINAL\", \
                    CAST('2000-01-01' AS DATE) AS \"D\", \
                    CAST('2000-01-01 00:00:00' AS TIMESTAMP_NS) AS \"T\") \
                    SELECT (\"INPUT\".\"D\" = CAST('2000-01-01' AS DATE)) AS \"B\", \
                    (\"INPUT\".\"T\" = CAST('2000-01-01' AS TIMESTAMP_NS)) AS \"E\" \
                    FROM \"INPUT\" ORDER BY \"INPUT\".\"ORDINAL\" ASC NULLS LAST",
            expected_ending: None,
        },
        OpenInputTestCase {
            description: "ClickHouse parses the decimal digits precisely even when the sample fits a DOUBLE exactly",
            convert: |sql| analyze_clickhouse(sql).map(|c| c.sql),
            query: "WITH t(x) AS (VALUES (1.25::DECIMAL(38,2))) SELECT x::DOUBLE AS f FROM t",
            expected_ending: Some("SETTINGS precise_float_parsing = 1"),
        },
        OpenInputTestCase {
            description: "ClickHouse cannot assume an ordered list has any input rows",
            convert: |sql| analyze_clickhouse(sql).map(|c| c.sql),
            query: "WITH t(x) AS (VALUES (1),(2)) SELECT list(x ORDER BY x) AS r FROM t",
            expected_ending: None,
        },
        OpenInputTestCase {
            description: "plain presentation leaves tied values in either order and spells out NULL placement",
            convert: |sql| analyze_clickhouse(sql).map(|c| c.sql),
            query: "WITH t(k,x) AS (VALUES (1,'a'),(1,'b'),(NULL,'c')) SELECT x FROM t ORDER BY k DESC NULLS FIRST",
            expected_ending: Some("ORDER BY `src`.`k` DESC NULLS FIRST"),
        },
        OpenInputTestCase {
            description: "tied rows agree on every projected key, even without a unique input key",
            convert: |sql| analyze_clickhouse(sql).map(|c| c.sql),
            query: "WITH t(g,x) AS (VALUES ('a',2),('a',2),(NULL,1)) SELECT g,x FROM t ORDER BY 1 DESC NULLS FIRST, 2 ASC NULLS LAST",
            expected_ending: Some("ORDER BY `src`.`g` DESC NULLS FIRST, `src`.`x` ASC NULLS LAST"),
        },
        OpenInputTestCase {
            description: "ClickHouse cannot assume the pair of order keys is unique",
            convert: |sql| analyze_clickhouse(sql).map(|c| c.sql),
            query: "WITH t(i,g,x) AS (VALUES (1,'p',2),(2,'p',1),(3,'a',2)) SELECT i FROM t ORDER BY g, x LIMIT 1",
            expected_ending: None,
        },
        OpenInputTestCase {
            description: "ClickHouse cannot bound a sum of a wide literal without a row count",
            convert: |sql| analyze_clickhouse(sql).map(|c| c.sql),
            query: "WITH t(i) AS (VALUES (1)) SELECT sum(CAST(99999999999999999999999999999999999999 AS DECIMAL(38,0))) AS r FROM t",
            expected_ending: None,
        },
        OpenInputTestCase {
            description: "ClickHouse cannot assume a grand total has input rows",
            convert: |sql| analyze_clickhouse(sql).map(|c| c.sql),
            query: "WITH t(g) AS (VALUES ('a'),('b')) SELECT g, count(*) AS n FROM t GROUP BY ROLLUP(g)",
            expected_ending: None,
        },
        OpenInputTestCase {
            description: "ClickHouse bounds no sum by its operands' values",
            convert: |sql| analyze_clickhouse(sql).map(|c| c.sql),
            query: "WITH t AS (SELECT 1 AS x) SELECT x + 1 AS r FROM t",
            expected_ending: None,
        },
        OpenInputTestCase {
            description: "BigQuery knows no key is never NULL",
            convert: |sql| analyze(sql, DuckdbOptions::default()).map(|c| c.sql),
            query: "WITH t AS (SELECT 2 AS x UNION ALL SELECT 1) SELECT x FROM t ORDER BY x",
            expected_ending: Some("ORDER BY x NULLS LAST"),
        },
    ];
    for test_case in test_cases {
        let fixture = (test_case.convert)(test_case.query);
        let opened = open_input(|| (test_case.convert)(test_case.query));
        assert!(
            fixture.is_ok(),
            "{}: converts on the fixture",
            test_case.description
        );
        assert_eq!(
            opened.is_ok(),
            test_case.expected_ending.is_some(),
            "{}: {opened:?}",
            test_case.description
        );
        assert!(
            test_case
                .expected_ending
                .is_none_or(|ending| opened.as_ref().is_ok_and(|sql| sql.ends_with(ending))),
            "{}: {opened:?}",
            test_case.description
        );
        assert_eq!(
            (test_case.convert)(test_case.query),
            fixture,
            "{}: open input ends with its conversion",
            test_case.description
        );
    }
}

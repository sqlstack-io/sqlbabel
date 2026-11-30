//! Converting SQLite statements: what each rule writes and what it refuses.

use crate::sqlite::analysis::main::analyze::analyze;
use crate::sqlite::conversion::models::StorageClass;
use crate::sqlite::conversion::tests::test_types::{
    ConvertTestCase, DivergenceTestCase, RefuseTestCase,
};

const FIXTURE: &str = "WITH input(ordinal, x1, r1, s, m) AS (VALUES (1, 7, 2.5, 'a', \
     -9223372036854775808), (2, -3, -0.125, 'B', 5)) ";

#[test]
fn given_a_query_over_the_fixture_when_converted_then_duckdb_sql_computes_as_sqlite_does() {
    let test_cases = [
        ConvertTestCase {
            description: "integer literals past 64 bits fold to the double SQLite computes again",
            fixture: FIXTURE,
            query: "SELECT 9223372036854775807 + 1 AS r FROM input",
            expected_select: "SELECT 9.223372036854776e18 AS \"r\"",
            expected_classes: &[StorageClass::Real],
        },
        ConvertTestCase {
            description: "the smallest integer divided by -1 folds to a double",
            fixture: FIXTURE,
            query: "SELECT -9223372036854775808 / -1 AS r FROM input",
            expected_select: "SELECT 9.223372036854776e18 AS \"r\"",
            expected_classes: &[StorageClass::Real],
        },
        ConvertTestCase {
            description: "the smallest integer modulo -1 folds to 0, where DuckDB raises",
            fixture: FIXTURE,
            query: "SELECT -9223372036854775808 % -1 AS r FROM input",
            expected_select: "SELECT CAST(0 AS BIGINT) AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "columns whose every known row leaves 64 bits add as doubles, as SQLite's fp_math does",
            fixture: "WITH input(ordinal, a, b) AS (VALUES (1, 9223372036854775807, 1), \
                      (2, -9223372036854775808, NULL)) ",
            query: "SELECT a + b AS r FROM input",
            expected_select: "SELECT CAST(\"a\" AS DOUBLE) + CAST(\"b\" AS DOUBLE) AS \"r\"",
            expected_classes: &[StorageClass::Real],
        },
        ConvertTestCase {
            description: "columns with a known row inside 64 bits keep integer arithmetic",
            fixture: "WITH input(ordinal, a, b) AS (VALUES (1, 9223372036854775807, 1), (2, 5, 1)) ",
            query: "SELECT a + b AS r FROM input",
            expected_select: "SELECT \"a\" + \"b\" AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "a literal divided by zero folds to NULL",
            fixture: FIXTURE,
            query: "SELECT 7 / 0 AS r FROM input",
            expected_select: "SELECT CAST(NULL AS BIGINT) AS \"r\"",
            expected_classes: &[StorageClass::Null],
        },
        ConvertTestCase {
            description: "a column divided by a literal zero divides by NULL, with no guard",
            fixture: FIXTURE,
            query: "SELECT x1 / 0 AS r FROM input",
            expected_select: "SELECT \"x1\" // NULL AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "a divisor whose known values hold zero is guarded by nullif",
            fixture: FIXTURE,
            query: "SELECT x1 / (x1 + 3) AS r FROM input",
            expected_select: "// nullif((\"x1\" + 3), 0) AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "a divisor whose known values exclude zero keeps no guard",
            fixture: FIXTURE,
            query: "SELECT x1 / m AS r FROM input",
            expected_select: "SELECT \"x1\" // \"m\" AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "a shift of 64 or more shifts every bit out",
            fixture: FIXTURE,
            query: "SELECT 1 << 64 AS r, -5 >> 70 AS q FROM input",
            expected_select: "SELECT CAST(0 AS BIGINT) AS \"r\", CAST(-1 AS BIGINT) AS \"q\"",
            expected_classes: &[StorageClass::Integer, StorageClass::Integer],
        },
        ConvertTestCase {
            description: "a negative shift amount shifts the other way, sign-filling",
            fixture: FIXTURE,
            query: "SELECT -16 << -2 AS r FROM input",
            expected_select: "SELECT CAST(-4 AS BIGINT) AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "a logarithm outside its domain folds to NULL, with no CASE",
            fixture: FIXTURE,
            query: "SELECT ln(0) AS r, log(1, 8) AS b FROM input",
            expected_select: "SELECT CAST(NULL AS BIGINT) AS \"r\", CAST(NULL AS BIGINT) AS \"b\"",
            expected_classes: &[StorageClass::Null, StorageClass::Null],
        },
        ConvertTestCase {
            description: "a math function of literals giving NaN folds to NULL",
            fixture: FIXTURE,
            query: "SELECT pow(-8, 0.5) AS r FROM input",
            expected_select: "SELECT CAST(NULL AS BIGINT) AS \"r\"",
            expected_classes: &[StorageClass::Null],
        },
        ConvertTestCase {
            description: "a logarithm of a literal in its domain keeps no guard",
            fixture: FIXTURE,
            query: "SELECT log(2, 8) AS r FROM input",
            expected_select: "SELECT ln(CAST(8.0 AS DOUBLE)) / ln(CAST(2 AS DOUBLE)) AS \"r\"",
            expected_classes: &[StorageClass::Real],
        },
        ConvertTestCase {
            description: "a logarithm of a column keeps SQLite's domain as a CASE",
            fixture: FIXTURE,
            query: "SELECT ln(x1) AS r FROM input",
            expected_select: "CASE WHEN CAST(\"x1\" AS DOUBLE) > 0 THEN ln(CAST(\"x1\" AS DOUBLE)) END",
            expected_classes: &[StorageClass::Real],
        },
        ConvertTestCase {
            description: "a double sum of literals folds to the sum SQLite prints",
            fixture: FIXTURE,
            query: "SELECT 0.1 + 0.2 AS r FROM input",
            expected_select: "SELECT 3.0000000000000004e-1 AS \"r\"",
            expected_classes: &[StorageClass::Real],
        },
        ConvertTestCase {
            description: "an integer beside a real is read as a double",
            fixture: FIXTURE,
            query: "SELECT x1 + r1 AS r FROM input",
            expected_select: "SELECT CAST(\"x1\" AS DOUBLE) + \"r1\" AS \"r\"",
            expected_classes: &[StorageClass::Real],
        },
        ConvertTestCase {
            description: "a comparison is an integer, 0 or 1, as SQLite stores a truth value",
            fixture: FIXTURE,
            query: "SELECT s LIKE 'a%' AS r FROM input",
            expected_select: "SELECT CAST(\"s\" ILIKE 'a%' AS BIGINT) AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "NOCASE folds only ASCII capitals, as lower does for ASCII text",
            fixture: FIXTURE,
            query: "SELECT s COLLATE NOCASE = 'b' AS r FROM input",
            expected_select: "SELECT CAST(lower(\"s\") = 'b' AS BIGINT) AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "a real whose text both engines write alike casts to text",
            fixture: FIXTURE,
            query: "SELECT CAST(123456789.123 AS TEXT) AS r FROM input",
            expected_select: "SELECT CAST(CAST(123456789.123 AS DOUBLE) AS VARCHAR) AS \"r\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "typeof of a column of one class folds to its name",
            fixture: FIXTURE,
            query: "SELECT typeof(x1) AS r FROM input",
            expected_select: "SELECT 'integer' AS \"r\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "an unaliased input column keeps its name; WHERE, ORDER BY and LIMIT carry over",
            fixture: FIXTURE,
            query: "SELECT x1 FROM input WHERE x1 > 0 ORDER BY ordinal LIMIT 1",
            expected_select: "SELECT \"x1\" AS \"x1\" FROM \"input\" WHERE \"x1\" > 0 ORDER BY \"ordinal\" LIMIT 1",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "a star expands to every column of the relation, the ordinal first",
            fixture: FIXTURE,
            query: "SELECT * FROM input",
            expected_select: "SELECT \"ordinal\" AS \"ordinal\", \"x1\" AS \"x1\", \"r1\" AS \"r1\", \"s\" AS \"s\", \"m\" AS \"m\" FROM \"input\"",
            expected_classes: &[
                StorageClass::Integer,
                StorageClass::Integer,
                StorageClass::Real,
                StorageClass::Text,
                StorageClass::Integer,
            ],
        },
        ConvertTestCase {
            description: "DISTINCT over an integer column carries over",
            fixture: FIXTURE,
            query: "SELECT DISTINCT x1 FROM input",
            expected_select: "SELECT DISTINCT \"x1\" AS \"x1\" FROM \"input\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "LIMIT a, b skips a rows and keeps b",
            fixture: FIXTURE,
            query: "SELECT x1 FROM input ORDER BY ordinal LIMIT 1, 5",
            expected_select: " LIMIT 5 OFFSET 1",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "ORDER BY names a result column by its alias",
            fixture: FIXTURE,
            query: "SELECT x1 AS k FROM input ORDER BY k DESC",
            expected_select: " ORDER BY \"k\" DESC",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "abs of a comparison stays the integer it is",
            fixture: FIXTURE,
            query: "SELECT abs(x1 = 7) AS r FROM input",
            expected_select: "SELECT CAST((\"x1\" = 7) AS BIGINT) AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "an integer sum the values' bound keeps within 64 bits is read back as BIGINT",
            fixture: FIXTURE,
            query: "SELECT sum(x1) AS r FROM input",
            expected_select: "SELECT CAST(sum(\"x1\") AS BIGINT) AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "total of integers is a double, 0.0 over no rows",
            fixture: FIXTURE,
            query: "SELECT total(x1) AS r FROM input",
            expected_select: "coalesce(CAST(sum(\"x1\") AS DOUBLE), 0.0)",
            expected_classes: &[StorageClass::Real],
        },
        ConvertTestCase {
            description: "avg of reals whose every sum is exact, whichever rows a FILTER keeps",
            fixture: FIXTURE,
            query: "SELECT avg(r1) FILTER (WHERE r1 > 0) AS r FROM input",
            expected_select: "avg(\"r1\") FILTER (WHERE (\"r1\" > 0))",
            expected_classes: &[StorageClass::Real],
        },
        ConvertTestCase {
            description: "percentile_disc takes the element SQLite's index names, not DuckDB's quantile_disc",
            fixture: FIXTURE,
            query: "SELECT percentile_disc(r1, 0.5) AS r FROM input",
            expected_select: "list_sort(list(\"r1\") FILTER (WHERE \"r1\" IS NOT NULL))[CAST(floor((count(\"r1\") - 1) * CAST(0.5 AS DOUBLE)) AS BIGINT) + 1] AS",
            expected_classes: &[StorageClass::Real],
        },
        ConvertTestCase {
            description: "percentile_disc over both zeros adds 0.0 where SQLite's sort leaves +0.0 at the index",
            fixture: "WITH input(ordinal, r1) AS (VALUES (1, 0.0), (2, -0.0), (3, 1.0)) ",
            query: "SELECT percentile_disc(r1, 0.0) AS r FROM input",
            expected_select: "+ 1] + 0.0 AS \"r\"",
            expected_classes: &[StorageClass::Real],
        },
        ConvertTestCase {
            description: "group_concat in a stated order sorts NULLs first, as SQLite does",
            fixture: FIXTURE,
            query: "SELECT group_concat(s, '-' ORDER BY x1) AS r FROM input",
            expected_select: "string_agg(\"s\", '-' ORDER BY \"x1\" NULLS FIRST)",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "group_concat of distinct text ordered by itself",
            fixture: FIXTURE,
            query: "SELECT group_concat(DISTINCT s ORDER BY s DESC) AS r FROM input",
            expected_select: "string_agg(DISTINCT \"s\", ',' ORDER BY \"s\" DESC)",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "a window ordered by keys that tell the rows apart",
            fixture: FIXTURE,
            query: "SELECT row_number() OVER (ORDER BY x1) AS r FROM input",
            expected_select: "row_number() OVER (ORDER BY \"x1\" NULLS FIRST)",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "a named window is written out at each call",
            fixture: FIXTURE,
            query: "SELECT sum(x1) OVER w AS r FROM input WINDOW w AS (ORDER BY ordinal)",
            expected_select: "sum(\"x1\") OVER (ORDER BY \"ordinal\" NULLS FIRST)",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "USING compares the columns as SQLite's = does, and a joined column is qualified",
            fixture: FIXTURE,
            query: "SELECT x1, b.s AS l FROM input AS a JOIN input AS b USING (x1)",
            expected_select: "SELECT \"a\".\"x1\" AS \"x1\", \"b\".\"s\" AS \"l\" FROM \"input\" AS \"a\" JOIN \"input\" AS \"b\" ON \"a\".\"x1\" = \"b\".\"x1\"",
            expected_classes: &[StorageClass::Integer, StorageClass::Text],
        },
        ConvertTestCase {
            description: "a comma between relations is a cross join, which keeps SQLite's left-to-right reading",
            fixture: FIXTURE,
            query: "SELECT a.s AS l FROM input AS a, input AS b",
            expected_select: "FROM \"input\" AS \"a\" CROSS JOIN \"input\" AS \"b\"",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "INTERSECT after UNION ALL keeps SQLite's left-to-right order, where DuckDB binds INTERSECT first",
            fixture: FIXTURE,
            query: "SELECT s FROM input UNION ALL SELECT 'z' INTERSECT SELECT s FROM input",
            expected_select: "(SELECT \"s\" AS \"s\" FROM \"input\" UNION ALL SELECT 'z' AS \"'z'\") INTERSECT SELECT",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "a recursive CTE in a subquery",
            fixture: FIXTURE,
            query: "SELECT n FROM (WITH RECURSIVE t(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM t WHERE n < 3) SELECT n FROM t)",
            expected_select: "(WITH RECURSIVE \"t\"(\"n\") AS (SELECT CAST(1 AS BIGINT) AS \"1\" UNION ALL SELECT \"n\" + 1",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "a scalar subquery of one row keeps its parentheses as a result column",
            fixture: FIXTURE,
            query: "SELECT (SELECT count(*) FROM input) AS r",
            expected_select: "SELECT (SELECT count(*) AS \"count(*)\" FROM \"input\") AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "ORDER BY under NOCASE sorts the folded text",
            fixture: FIXTURE,
            query: "SELECT s FROM input ORDER BY s COLLATE NOCASE",
            expected_select: " ORDER BY lower(\"s\")",
            expected_classes: &[StorageClass::Text],
        },
        ConvertTestCase {
            description: "a VALUES list names its columns column1 and on, as SQLite does",
            fixture: FIXTURE,
            query: "SELECT column1 FROM (VALUES (1), (2))",
            expected_select: "AS \"values\"(\"column1\")",
            expected_classes: &[StorageClass::Integer],
        },
        ConvertTestCase {
            description: "a column of a one-row fixture is no constant, so it does not fold",
            fixture: "WITH input(ordinal, x1) AS (VALUES (1, 7)) ",
            query: "SELECT x1 + 1 AS r FROM input",
            expected_select: "SELECT \"x1\" + 1 AS \"r\"",
            expected_classes: &[StorageClass::Integer],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{}{}", test_case.fixture, test_case.query))
            .unwrap_or_else(|refusal| {
                panic!("{}: refused: {}", test_case.description, refusal.reason)
            });
        assert!(
            converted.sql.contains(test_case.expected_select),
            "{}: expected `{}` in {}",
            test_case.description,
            test_case.expected_select,
            converted.sql
        );
        let classes: Vec<StorageClass> =
            converted.columns.iter().map(|(_, class)| *class).collect();
        assert_eq!(
            classes, test_case.expected_classes,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_integer_arithmetic_that_may_leave_64_bits_when_converted_then_it_relies_on_the_overflow_divergence()
 {
    let test_cases = [
        DivergenceTestCase {
            description: "a product of a column holding the smallest integer",
            query: "SELECT m * 2 AS r FROM input",
            expected_divergences: &[("integer_overflow_real", &["node:mul"])],
        },
        DivergenceTestCase {
            description: "a difference of a column holding the smallest integer",
            query: "SELECT m - 1 AS r FROM input",
            expected_divergences: &[("integer_overflow_real", &["node:sub"])],
        },
        DivergenceTestCase {
            description: "a product bounded within 64 bits by the known values relies on nothing",
            query: "SELECT x1 * 1000 AS r FROM input",
            expected_divergences: &[],
        },
        DivergenceTestCase {
            description: "literals past 64 bits fold to SQLite's double and rely on nothing",
            query: "SELECT 9223372036854775807 + 1 AS r FROM input",
            expected_divergences: &[],
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(&format!("{FIXTURE}{}", test_case.query)).unwrap_or_else(|refusal| {
                panic!("{}: refused: {}", test_case.description, refusal.reason)
            });
        let divergences: Vec<(&str, Vec<&str>)> = converted
            .provenance
            .divergences
            .iter()
            .map(|(name, constructs)| {
                (
                    name.as_str(),
                    constructs.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            divergences,
            test_case
                .expected_divergences
                .iter()
                .map(|(name, constructs)| (*name, constructs.to_vec()))
                .collect::<Vec<_>>(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_statement_sqlite_computes_differently_when_converted_then_the_refusal_names_its_construct()
 {
    let test_cases = [
        RefuseTestCase {
            description: "a real whose %!.17g text DuckDB does not write alike",
            fixture: FIXTURE,
            statement: "SELECT CAST(9.5 AS TEXT) AS r FROM input",
            expected_construct: "node:cast",
        },
        RefuseTestCase {
            description: "a real SQLite writes in exponent form with .0",
            fixture: FIXTURE,
            statement: "SELECT CAST(1e300 AS TEXT) AS r FROM input",
            expected_construct: "node:cast",
        },
        RefuseTestCase {
            description: "a remainder by -1 of a column holding the smallest integer",
            fixture: FIXTURE,
            statement: "SELECT m % -1 AS r FROM input",
            expected_construct: "node:mod",
        },
        RefuseTestCase {
            description: "a GLOB pattern with a character class",
            fixture: FIXTURE,
            statement: "SELECT s GLOB '[a]*' AS r FROM input",
            expected_construct: "node:glob",
        },
        RefuseTestCase {
            description: "round to digits, which SQLite rounds through its own printing",
            fixture: FIXTURE,
            statement: "SELECT round(r1, 1) AS r FROM input",
            expected_construct: "fn:ROUND",
        },
        RefuseTestCase {
            description: "a function no rule converts",
            fixture: FIXTURE,
            statement: "SELECT nosuchfn(x1) AS r FROM input",
            expected_construct: "fn:NOSUCHFN",
        },
        RefuseTestCase {
            description: "a COLLATE inside a cast, which SQLite carries on to the comparison",
            fixture: FIXTURE,
            statement: "SELECT CAST(s COLLATE NOCASE AS TEXT) = 'b' AS r FROM input",
            expected_construct: "node:collation",
        },
        RefuseTestCase {
            description: "a comparison under a collation read again by the comparison around it",
            fixture: FIXTURE,
            statement: "SELECT (CASE WHEN s = 'b' COLLATE NOCASE THEN 'A' END) = 'a' AS r FROM input",
            expected_construct: "node:collation",
        },
        RefuseTestCase {
            description: "DISTINCT over text a collated comparison chose, which SQLite dedupes under it",
            fixture: FIXTURE,
            statement: "SELECT DISTINCT CASE WHEN s = 'b' COLLATE NOCASE THEN 'A' ELSE 'a' END AS r FROM input",
            expected_construct: "node:select",
        },
        RefuseTestCase {
            description: "ORDER BY a result column a collated comparison chose",
            fixture: FIXTURE,
            statement: "SELECT CASE WHEN s = 'b' COLLATE NOCASE THEN 'A' ELSE 'a' END AS k FROM input ORDER BY k",
            expected_construct: "clause:order_by",
        },
        RefuseTestCase {
            description: "LIMIT under ORDER BY keys two rows tie on, which may keep either row",
            fixture: "WITH input(ordinal, x1, s) AS (VALUES (1, 1, 'b'), (2, 1, 'a'), (3, 0, 'c')) ",
            statement: "SELECT s FROM input ORDER BY x1 LIMIT 2",
            expected_construct: "clause:limit",
        },
        RefuseTestCase {
            description: "LIMIT and OFFSET under keys whose zeros tie, 0.0 and -0.0",
            fixture: "WITH input(ordinal, r1) AS (VALUES (1, 0.0), (2, -0.0)) ",
            statement: "SELECT ordinal FROM input ORDER BY r1 LIMIT -1 OFFSET 1",
            expected_construct: "clause:limit",
        },
        RefuseTestCase {
            description: "LIMIT under a constant key, on which every row ties",
            fixture: FIXTURE,
            statement: "SELECT x1, 1 AS k FROM input ORDER BY k LIMIT 1",
            expected_construct: "clause:limit",
        },
        RefuseTestCase {
            description: "LIMIT under tied keys and a constant one after them",
            fixture: "WITH input(ordinal, x1, s) AS (VALUES (1, 1, 'b'), (2, 1, 'a'), (3, 0, 'c')) ",
            statement: "SELECT s, 1 AS k FROM input ORDER BY x1, k LIMIT 1",
            expected_construct: "clause:limit",
        },
        RefuseTestCase {
            description: "a COLLATE in the fixture's rows, which SQLite gives the column",
            fixture: "WITH input(ordinal, s) AS (VALUES (1, 'ABC' COLLATE NOCASE)) ",
            statement: "SELECT s = 'abc' AS r FROM input",
            expected_construct: "node:values",
        },
        RefuseTestCase {
            description: "LIMIT with no ORDER BY",
            fixture: FIXTURE,
            statement: "SELECT x1 FROM input LIMIT 1",
            expected_construct: "clause:limit",
        },
        RefuseTestCase {
            description: "DISTINCT over a real column, whose equal values the engines may tell apart",
            fixture: FIXTURE,
            statement: "SELECT DISTINCT r1 FROM input",
            expected_construct: "node:select",
        },
        RefuseTestCase {
            description: "ORDER BY a name that is one column's alias and another input column",
            fixture: FIXTURE,
            statement: "SELECT x1 AS s FROM input ORDER BY s",
            expected_construct: "clause:order_by",
        },
        RefuseTestCase {
            description: "SELECT DISTINCT ordered by a column that is no result column",
            fixture: FIXTURE,
            statement: "SELECT DISTINCT x1 FROM input ORDER BY m",
            expected_construct: "clause:order_by",
        },
        RefuseTestCase {
            description: "a sum of reals some order of adding could round",
            fixture: "WITH input(ordinal, r1) AS (VALUES (1, 0.1), (2, 0.2)) ",
            statement: "SELECT sum(r1) AS r FROM input",
            expected_construct: "fn:SUM",
        },
        RefuseTestCase {
            description: "an integer sum a filter keeps unknown rows of, past 64 bits' reach",
            fixture: FIXTURE,
            statement: "SELECT sum(m) FILTER (WHERE x1 > 0) AS r FROM input",
            expected_construct: "fn:SUM",
        },
        RefuseTestCase {
            description: "percentile_disc where SQLite's sort leaves -0.0 at the index",
            fixture: "WITH input(ordinal, r1) AS (VALUES (1, -0.0), (2, 0.0), (3, 1.0)) ",
            statement: "SELECT percentile_disc(r1, 0.0) AS r FROM input",
            expected_construct: "fn:PERCENTILE_DISC",
        },
        RefuseTestCase {
            description: "group_concat of distinct values in no stated order",
            fixture: FIXTURE,
            statement: "SELECT group_concat(DISTINCT s) AS r FROM input",
            expected_construct: "fn:GROUP_CONCAT",
        },
        RefuseTestCase {
            description: "row_number over keys two rows tie on",
            fixture: "WITH input(ordinal, x1) AS (VALUES (1, 1), (2, 1)) ",
            statement: "SELECT row_number() OVER (ORDER BY x1) AS r FROM input",
            expected_construct: "fn:ROW_NUMBER",
        },
        RefuseTestCase {
            description: "USING in a FULL join, where SQLite reads the merged column from either side",
            fixture: FIXTURE,
            statement: "SELECT a.s AS l FROM input AS a FULL JOIN input AS b USING (x1)",
            expected_construct: "node:join",
        },
        RefuseTestCase {
            description: "a compound select of an integer and a real column, which DuckDB would cast to one type",
            fixture: FIXTURE,
            statement: "SELECT x1 FROM input UNION ALL SELECT r1 FROM input",
            expected_construct: "node:union",
        },
        RefuseTestCase {
            description: "UNION dropping duplicate reals, whose zeros SQLite finds equal",
            fixture: FIXTURE,
            statement: "SELECT r1 FROM input UNION SELECT r1 FROM input",
            expected_construct: "node:union",
        },
        RefuseTestCase {
            description: "a recursive CTE whose UNION drops duplicates",
            fixture: FIXTURE,
            statement: "SELECT n FROM (WITH RECURSIVE t(n) AS (SELECT 1 UNION SELECT n + 1 FROM t WHERE n < 3) SELECT n FROM t)",
            expected_construct: "node:cte",
        },
        RefuseTestCase {
            description: "a scalar subquery that may return several rows, where SQLite takes the first",
            fixture: FIXTURE,
            statement: "SELECT (SELECT s FROM input) AS r",
            expected_construct: "node:subquery",
        },
        RefuseTestCase {
            description: "IN of a subquery of another storage class",
            fixture: FIXTURE,
            statement: "SELECT x1 IN (SELECT s FROM input) AS r FROM input",
            expected_construct: "node:in",
        },
        RefuseTestCase {
            description: "a subquery reading a column of the query around it",
            fixture: FIXTURE,
            statement: "SELECT EXISTS (SELECT 1 FROM input AS i WHERE i.x1 > o.x1) AS r FROM input AS o",
            expected_construct: "node:column",
        },
        RefuseTestCase {
            description: "LIMIT on a compound select",
            fixture: FIXTURE,
            statement: "SELECT x1 FROM input UNION SELECT 1 ORDER BY 1 LIMIT 1",
            expected_construct: "clause:limit",
        },
        RefuseTestCase {
            description: "a CTE column under a collating sequence, which SQLite carries to the query reading it",
            fixture: FIXTURE,
            statement: "SELECT v FROM (WITH t AS (SELECT s COLLATE NOCASE AS v FROM input) SELECT v FROM t)",
            expected_construct: "node:collation",
        },
        RefuseTestCase {
            description: "a recursive select that aggregates, which SQLite rejects and DuckDB never ends",
            fixture: FIXTURE,
            statement: "SELECT n FROM (WITH RECURSIVE t(n) AS (SELECT 1 UNION ALL SELECT max(n) + 1 FROM t WHERE n < 3) SELECT n FROM t)",
            expected_construct: "node:cte",
        },
        RefuseTestCase {
            description: "a recursive select reading its relation twice",
            fixture: FIXTURE,
            statement: "SELECT n FROM (WITH RECURSIVE t(n) AS (SELECT 1 UNION ALL SELECT a.n + 1 FROM t AS a, t AS b WHERE a.n < 3) SELECT n FROM t)",
            expected_construct: "node:cte",
        },
        RefuseTestCase {
            description: "a recursive select with DISTINCT, which SQLite applies to each queued row",
            fixture: FIXTURE,
            statement: "SELECT n FROM (WITH RECURSIVE t(n) AS (SELECT 1 UNION ALL SELECT DISTINCT n + 1 FROM t WHERE n < 3) SELECT n FROM t)",
            expected_construct: "node:cte",
        },
        RefuseTestCase {
            description: "a CTE reading itself without RECURSIVE, which SQLite runs as recursive",
            fixture: FIXTURE,
            statement: "SELECT n FROM (WITH t(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM t WHERE n < 3) SELECT n FROM t)",
            expected_construct: "node:cte",
        },
        RefuseTestCase {
            description: "a CTE reading a later CTE of its clause",
            fixture: FIXTURE,
            statement: "SELECT n FROM (WITH a(n) AS (SELECT n FROM b), b(n) AS (VALUES (1)) SELECT n FROM a)",
            expected_construct: "node:cte",
        },
        RefuseTestCase {
            description: "WITH RECURSIVE where no relation reads itself",
            fixture: FIXTURE,
            statement: "SELECT n FROM (WITH RECURSIVE t(n) AS (VALUES (1)) SELECT n FROM t)",
            expected_construct: "node:cte",
        },
        RefuseTestCase {
            description: "a window named in a subquery that only the outer WINDOW clause defines",
            fixture: FIXTURE,
            statement: "SELECT y FROM (SELECT sum(x1) OVER w AS y FROM input) WINDOW w AS (ORDER BY x1)",
            expected_construct: "node:window",
        },
        RefuseTestCase {
            description: "a WINDOW clause defining one name twice",
            fixture: FIXTURE,
            statement: "SELECT sum(x1) OVER w AS r FROM input WINDOW w AS (ORDER BY x1), w AS (ORDER BY x1 DESC)",
            expected_construct: "node:window",
        },
        RefuseTestCase {
            description: "group_concat without ORDER BY over a join, whose scan order the engines choose",
            fixture: FIXTURE,
            statement: "SELECT group_concat(a.s) AS r FROM input AS a, input AS b",
            expected_construct: "fn:GROUP_CONCAT",
        },
        RefuseTestCase {
            description: "group_concat DISTINCT with a separator, which SQLite rejects",
            fixture: FIXTURE,
            statement: "SELECT group_concat(DISTINCT s, ';' ORDER BY s) AS r FROM input",
            expected_construct: "fn:GROUP_CONCAT",
        },
        RefuseTestCase {
            description: "a merged USING column another relation also names",
            fixture: FIXTURE,
            statement: "SELECT x1 FROM input AS a JOIN input AS b USING (x1), input AS c",
            expected_construct: "node:column",
        },
        RefuseTestCase {
            description: "an aggregate in ORDER BY of a select that does not aggregate",
            fixture: FIXTURE,
            statement: "SELECT 5 AS r FROM input ORDER BY count(*)",
            expected_construct: "clause:order_by",
        },
        RefuseTestCase {
            description: "sum of text of integer type under FILTER, which may add integers alone",
            fixture: "WITH input(ordinal, t) AS (VALUES (1, '1'), (2, '2.5')) ",
            statement: "SELECT sum(t) FILTER (WHERE t <> '2.5') AS r FROM input",
            expected_construct: "fn:SUM",
        },
        RefuseTestCase {
            description: "sum(DISTINCT) whose distinct partial sums may leave 64 bits",
            fixture: "WITH input(ordinal, v) AS (VALUES (1, -5), (2, -5), (3, 9223372036854775807), (4, 6), (5, -10)) ",
            statement: "SELECT sum(DISTINCT v) AS r FROM input",
            expected_construct: "fn:SUM",
        },
        RefuseTestCase {
            description: "sum of integer text beyond 2^53 beside real text",
            fixture: "WITH input(ordinal, t) AS (VALUES (1, '9007199254740993'), (2, '2.0')) ",
            statement: "SELECT sum(t) AS r FROM input",
            expected_construct: "fn:SUM",
        },
        RefuseTestCase {
            description: "a recursive select reading its relation on the side a LEFT JOIN fills with NULLs",
            fixture: FIXTURE,
            statement: "SELECT n FROM (WITH RECURSIVE t(n) AS (SELECT 2 UNION ALL SELECT i.x1 FROM input AS i LEFT JOIN t ON t.n = i.x1 WHERE t.n IS NULL) SELECT n FROM t)",
            expected_construct: "node:cte",
        },
        RefuseTestCase {
            description: "group_concat without ORDER BY where an IN subquery in WHERE may reorder the rows",
            fixture: FIXTURE,
            statement: "SELECT group_concat(s) AS r FROM input WHERE x1 IN (SELECT x1 FROM input)",
            expected_construct: "fn:GROUP_CONCAT",
        },
        RefuseTestCase {
            description: "ORDER BY a name of two input relations, which SQLite finds ambiguous",
            fixture: FIXTURE,
            statement: "SELECT a.s FROM input AS a, input AS b ORDER BY s",
            expected_construct: "clause:order_by",
        },
        RefuseTestCase {
            description: "an input column holding values of several storage classes",
            fixture: "WITH input(ordinal, v) AS (VALUES (1, 1), (2, 'a')) ",
            statement: "SELECT v AS r FROM input",
            expected_construct: "node:values",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(&format!("{}{}", test_case.fixture, test_case.statement))
            .expect_err(test_case.description);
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

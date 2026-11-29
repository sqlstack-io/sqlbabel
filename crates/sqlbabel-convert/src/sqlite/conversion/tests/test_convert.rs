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
            expected_select: "SELECT CAST(lower(\"s\") = lower('b') AS BIGINT) AS \"r\"",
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

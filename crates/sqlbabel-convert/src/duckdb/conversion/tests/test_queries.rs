use crate::duckdb::analysis::main::analyze::analyze;
use crate::duckdb::conversion::models::DuckdbOptions;
use crate::duckdb::conversion::tests::test_types::{ConvertTestCase, RefuseTestCase};

/// A VARCHAR, a BIGINT and a DOUBLE column, as recorded cases write their input.
const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST('a' AS VARCHAR) AS g, CAST(3 AS BIGINT) AS x, CAST(1.5 AS DOUBLE) AS d) ";
/// The fixture as BigQuery SQL.
const BIGQUERY_FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, 'a' AS g, 3 AS x, 1.5 AS d) ";

#[test]
fn given_duckdb_case_and_in_when_converted_to_bigquery_then_each_comparison_holds_as_in_duckdb() {
    let test_cases = [
        ConvertTestCase {
            description: "a searched CASE keeps its branches",
            query: "SELECT CASE WHEN x > 0 THEN 'pos' WHEN x < 0 THEN 'neg' ELSE 'zero' END AS r FROM input",
            expected_sql: "SELECT CASE WHEN x > 0 THEN 'pos' WHEN x < 0 THEN 'neg' ELSE 'zero' END AS r FROM input",
        },
        ConvertTestCase {
            description: "a simple CASE over integers stays CASE x WHEN v",
            query: "SELECT CASE x WHEN 3 THEN 'three' WHEN 12 THEN 'twelve' END AS r FROM input",
            expected_sql: "SELECT CASE x WHEN 3 THEN 'three' WHEN 12 THEN 'twelve' END AS r FROM input",
        },
        ConvertTestCase {
            description: "a simple CASE over a DOUBLE that may be NaN compares as DuckDB, where NaN equals NaN",
            query: "SELECT CASE d WHEN d THEN 1 ELSE 0 END AS r FROM input",
            expected_sql: "SELECT CASE WHEN d = d OR IS_NAN(d) AND IS_NAN(d) THEN 1 ELSE 0 END AS r FROM input",
        },
        ConvertTestCase {
            description: "IN and NOT IN over plain comparisons stay IN, NULL in the list kept",
            query: "SELECT x IN (3, 12, NULL) AS r, g NOT IN ('a', 'b') AS s FROM input",
            expected_sql: "SELECT x IN (3, 12, NULL) AS r, g NOT IN ('a', 'b') AS s FROM input",
        },
        ConvertTestCase {
            description: "NOT IN over a DOUBLE that may be NaN becomes the negated OR of DuckDB's comparisons",
            query: "SELECT d NOT IN (d, 2.5) AS r FROM input",
            expected_sql: "SELECT NOT (d = d OR IS_NAN(d) AND IS_NAN(d) OR d = 2.5) AS r FROM input",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_case_or_in_duckdb_types_by_an_implicit_cast_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "CASE results of VARCHAR and BIGINT, which DuckDB casts to a common type",
            query: "SELECT CASE WHEN x > 0 THEN 'a' ELSE x END AS r FROM input",
            expected_reason: "common type",
        },
        RefuseTestCase {
            description: "a WHEN condition that is no BOOLEAN, which DuckDB casts first",
            query: "SELECT CASE WHEN x THEN 1 END AS r FROM input",
            expected_reason: "BOOLEAN",
        },
        RefuseTestCase {
            description: "IN comparing BIGINT with VARCHAR, which DuckDB casts one to the other",
            query: "SELECT x IN ('a') AS r FROM input",
            expected_reason: "by casting one to the other",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .map(|converted| converted.sql)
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
fn given_duckdb_distinct_and_row_limits_when_converted_to_bigquery_then_they_keep_duckdbs_rows() {
    let test_cases = [
        ConvertTestCase {
            description: "LIMIT and OFFSET over a column of distinct values stay as written",
            query: "SELECT x FROM input ORDER BY ordinal LIMIT 2 OFFSET 1",
            expected_sql: "SELECT x FROM input ORDER BY ordinal LIMIT 2 OFFSET 1",
        },
        ConvertTestCase {
            description: "OFFSET ... FETCH FIRST n ROWS ONLY becomes LIMIT n OFFSET m",
            query: "SELECT x FROM input ORDER BY ordinal OFFSET 1 ROWS FETCH FIRST 2 ROWS ONLY",
            expected_sql: "SELECT x FROM input ORDER BY ordinal LIMIT 2 OFFSET 1",
        },
        ConvertTestCase {
            description: "an OFFSET alone takes BigQuery's largest LIMIT, which it needs before OFFSET",
            query: "SELECT x FROM input ORDER BY ordinal OFFSET 1",
            expected_sql: "SELECT x FROM input ORDER BY ordinal LIMIT 9223372036854775807 OFFSET 1",
        },
        ConvertTestCase {
            description: "keys covering every output leave only equal rows tied, so LIMIT keeps the same rows",
            query: "SELECT x + 1 AS u FROM input ORDER BY u LIMIT 1",
            expected_sql: "SELECT x + 1 AS u FROM input ORDER BY x + 1 NULLS LAST LIMIT 1",
        },
        ConvertTestCase {
            description: "SELECT DISTINCT over text stays DISTINCT",
            query: "SELECT DISTINCT g FROM input",
            expected_sql: "SELECT DISTINCT g FROM input",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .map(|converted| converted.sql)
        .expect(test_case.description);
        assert_eq!(
            converted,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_row_limit_or_distinct_duckdb_could_answer_differently_when_converted_then_it_is_refused()
{
    let test_cases = [
        RefuseTestCase {
            description: "LIMIT with no ORDER BY keeps whichever rows arrive first",
            query: "SELECT x FROM input LIMIT 1",
            expected_reason: "keep whichever rows DuckDB meets first",
        },
        RefuseTestCase {
            description: "LIMIT over a key that is no column of distinct values, beside another output",
            query: "SELECT g, x FROM input ORDER BY upper(g) LIMIT 1",
            expected_reason: "keep whichever rows DuckDB meets first",
        },
        RefuseTestCase {
            description: "a LIMIT read from a column",
            query: "SELECT x FROM input ORDER BY ordinal LIMIT x",
            expected_reason: "constant integer",
        },
        RefuseTestCase {
            description: "a negative LIMIT, which DuckDB rejects",
            query: "SELECT x FROM input ORDER BY ordinal LIMIT -1",
            expected_reason: "constant integer",
        },
        RefuseTestCase {
            description: "a LIMIT given as a percentage",
            query: "SELECT x FROM input ORDER BY ordinal LIMIT 40 %",
            expected_reason: "percent",
        },
        RefuseTestCase {
            description: "DISTINCT over a DOUBLE, whose zeros and NaNs DuckDB keeps under whichever comes first",
            query: "SELECT DISTINCT d FROM input",
            expected_reason: "BigQuery's DISTINCT compares a DOUBLE",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .map(|converted| converted.sql)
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
fn given_duckdb_set_operations_when_converted_to_bigquery_then_they_keep_duckdbs_rows() {
    let test_cases = [
        ConvertTestCase {
            description: "UNION ALL stays UNION ALL, its ORDER BY ALL over the result",
            query: "SELECT x FROM input UNION ALL SELECT ordinal FROM input ORDER BY ALL",
            expected_sql: "SELECT x FROM input UNION ALL SELECT ordinal FROM input ORDER BY 1 NULLS LAST",
        },
        ConvertTestCase {
            description: "UNION, EXCEPT and INTERSECT remove duplicates, as BigQuery's DISTINCT forms do",
            query: "SELECT g FROM input UNION SELECT g FROM input",
            expected_sql: "SELECT g FROM input UNION DISTINCT SELECT g FROM input",
        },
        ConvertTestCase {
            description: "a BIGINT beside an INTEGER literal is INT64 on both sides",
            query: "SELECT x FROM input EXCEPT SELECT 3",
            expected_sql: "SELECT x FROM input EXCEPT DISTINCT SELECT 3 AS x",
        },
        ConvertTestCase {
            description: "EXCEPT ALL numbers each side's identical rows, so only the surplus copies remain",
            query: "SELECT x FROM input EXCEPT ALL SELECT 3",
            expected_sql: "SELECT * EXCEPT (n) FROM (SELECT *, ROW_NUMBER() OVER (PARTITION BY x) AS n FROM (SELECT x FROM input) EXCEPT DISTINCT SELECT *, ROW_NUMBER() OVER (PARTITION BY x) AS n FROM (SELECT 3 AS x))",
        },
        ConvertTestCase {
            description: "UNION BY NAME reorders the right side's columns to the left's",
            query: "SELECT g, x FROM input UNION ALL BY NAME SELECT x, g FROM input",
            expected_sql: "SELECT g, x FROM input UNION ALL (SELECT g, x FROM (SELECT x, g FROM input))",
        },
        ConvertTestCase {
            description: "a nested set operation keeps its parentheses",
            query: "SELECT x FROM input UNION ALL (SELECT x FROM input EXCEPT SELECT 3)",
            expected_sql: "SELECT x FROM input UNION ALL (SELECT x FROM input EXCEPT DISTINCT SELECT 3 AS x)",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_set_operation_duckdb_answers_differently_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "UNION over a DOUBLE, whose zeros and NaNs DuckDB keeps under whichever comes first",
            query: "SELECT d FROM input UNION SELECT d FROM input",
            expected_reason: "BigQuery's DISTINCT compares a DOUBLE",
        },
        RefuseTestCase {
            description: "sides of VARCHAR and BIGINT, which DuckDB casts to a common type",
            query: "SELECT g FROM input UNION ALL SELECT x FROM input",
            expected_reason: "common type",
        },
        RefuseTestCase {
            description: "BY NAME over different names, which DuckDB fills with NULLs",
            query: "SELECT g FROM input UNION ALL BY NAME SELECT x FROM input",
            expected_reason: "fills the missing ones with NULLs",
        },
        RefuseTestCase {
            description: "LIMIT over a union with no ORDER BY",
            query: "SELECT x FROM input UNION ALL SELECT 3 LIMIT 1",
            expected_reason: "keep whichever rows DuckDB meets first",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .map(|converted| converted.sql)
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
fn given_duckdb_subqueries_when_converted_to_bigquery_then_they_answer_as_in_duckdb() {
    let test_cases = [
        ConvertTestCase {
            description: "a scalar subquery stays as written, its unnamed item needing no name",
            query: "SELECT (SELECT max(x) FROM input) AS r FROM input",
            expected_sql: "SELECT (SELECT MAX(x) FROM input) AS r FROM input",
        },
        ConvertTestCase {
            description: "a correlated reference reads the outer block under its alias, which FROM keeps",
            query: "SELECT (SELECT count(*) FROM input i WHERE i.g = o.g) AS r FROM input o",
            expected_sql: "SELECT (SELECT COUNT(*) FROM input WHERE g = o.g) AS r FROM input AS o",
        },
        ConvertTestCase {
            description: "EXISTS over a correlated subquery",
            query: "SELECT EXISTS (SELECT 1 FROM input i WHERE i.x > o.x) AS r FROM input o",
            expected_sql: "SELECT EXISTS (SELECT 1 FROM input WHERE x > o.x) AS r FROM input AS o",
        },
        ConvertTestCase {
            description: "NOT EXISTS in WHERE",
            query: "SELECT g FROM input o WHERE NOT EXISTS (SELECT 1 FROM input i WHERE i.g = o.g)",
            expected_sql: "SELECT g FROM input AS o WHERE NOT EXISTS (SELECT 1 FROM input WHERE g = o.g)",
        },
        ConvertTestCase {
            description: "IN over a subquery stays IN, BIGINT beside INTEGER compared plainly",
            query: "SELECT x IN (SELECT ordinal FROM input) AS r FROM input",
            expected_sql: "SELECT x IN (SELECT ordinal FROM input) AS r FROM input",
        },
        ConvertTestCase {
            description: "= ANY is IN",
            query: "SELECT x = ANY (SELECT ordinal FROM input) AS r FROM input",
            expected_sql: "SELECT x IN (SELECT ordinal FROM input) AS r FROM input",
        },
        ConvertTestCase {
            description: "<> ALL is NOT IN",
            query: "SELECT x <> ALL (SELECT ordinal FROM input) AS r FROM input",
            expected_sql: "SELECT x NOT IN (SELECT ordinal FROM input) AS r FROM input",
        },
        ConvertTestCase {
            description: "> ALL is TRUE over no rows, FALSE where the greatest value is not below x, else NULL where x or a value is NULL",
            query: "SELECT x > ALL (SELECT ordinal FROM input) AS r FROM input",
            expected_sql: "SELECT (SELECT CASE WHEN COUNT(*) = 0 THEN TRUE WHEN NOT x > MAX(v) THEN FALSE WHEN x IS NULL OR COUNT(v) < COUNT(*) THEN NULL ELSE TRUE END FROM (SELECT ordinal AS v FROM input)) AS r FROM input",
        },
        ConvertTestCase {
            description: "< ANY is FALSE over no rows, TRUE where x is below the greatest value, else NULL where x or a value is NULL",
            query: "SELECT x < ANY (SELECT ordinal FROM input) AS r FROM input",
            expected_sql: "SELECT (SELECT CASE WHEN COUNT(*) = 0 THEN FALSE WHEN x < MAX(v) THEN TRUE WHEN x IS NULL OR COUNT(v) < COUNT(*) THEN NULL ELSE FALSE END FROM (SELECT ordinal AS v FROM input)) AS r FROM input",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_subquery_duckdb_compares_differently_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "IN over DOUBLEs, where DuckDB's NaN equals NaN",
            query: "SELECT d IN (SELECT d FROM input) AS r FROM input",
            expected_reason: "unlike a plain `=`",
        },
        RefuseTestCase {
            description: "IN over a subquery of two columns",
            query: "SELECT x IN (SELECT x, ordinal FROM input) AS r FROM input",
            expected_reason: "other than one column",
        },
        RefuseTestCase {
            description: "ALL over DOUBLEs, whose NaN DuckDB orders above every number",
            query: "SELECT d > ALL (SELECT d FROM input) AS r FROM input",
            expected_reason: "NaN",
        },
        RefuseTestCase {
            description: "<> ANY, which no rule writes",
            query: "SELECT x <> ANY (SELECT ordinal FROM input) AS r FROM input",
            expected_reason: "no rule converts Neq ANY",
        },
        RefuseTestCase {
            description: "a qualifier naming no block around the subquery",
            query: "SELECT (SELECT count(*) FROM input i WHERE i.g = z.g) AS r FROM input o",
            expected_reason: "names no relation",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(
            &format!("{FIXTURE}{}", test_case.query),
            DuckdbOptions::default(),
        )
        .map(|converted| converted.sql)
        .expect_err(test_case.description);
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}

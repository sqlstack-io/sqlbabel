use crate::duckdb::analysis::main::analyze::analyze;
use crate::duckdb::analysis::main::analyze_project::analyze_project;
use crate::duckdb::analysis::main::closed_query::closed_query;
use crate::duckdb::conversion::models::{DuckdbOptions, ProjectBindings};
use crate::duckdb::conversion::tests::test_types::{
    AverageTestCase, ConvertTestCase, MappingTestCase, MetricTestCase, RefuseTestCase,
};
use serde_json::{Map, json};
use sqlbabel_syntax::tokens::models::Dialect;

/// A VARCHAR, a BIGINT and a DOUBLE column, as recorded cases write their input.
const FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, CAST('a' AS VARCHAR) AS g, CAST(3 AS BIGINT) AS x, CAST(1.5 AS DOUBLE) AS d) ";
/// The fixture as BigQuery SQL.
const BIGQUERY_FIXTURE: &str = "WITH input AS (SELECT 1 AS ordinal, 'a' AS g, 3 AS x, 1.5 AS d) ";

#[test]
fn given_sampling_when_allowed_then_bigquery_draws_fresh_rows_before_filtering() {
    let options = DuckdbOptions {
        sample_different_rows: true,
        ..DuckdbOptions::default()
    };
    let test_cases = [
        ConvertTestCase {
            description: "a row count",
            query: "SELECT x FROM input WHERE x > 0 USING SAMPLE 2 ROWS",
            expected_sql: "SELECT x FROM (SELECT * FROM input ORDER BY RAND() LIMIT 2) AS input WHERE x > 0",
        },
        ConvertTestCase {
            description: "an independent percentage",
            query: "SELECT x FROM input WHERE x > 0 USING SAMPLE 25%",
            expected_sql: "SELECT x FROM (SELECT * FROM input WHERE RAND() < 25 / 100) AS input WHERE x > 0",
        },
    ];
    for test_case in test_cases {
        let sql = format!("{FIXTURE}{}", test_case.query);
        assert!(
            analyze(&sql, DuckdbOptions::default())
                .unwrap_err()
                .reason
                .contains("sample_different_rows"),
            "{}",
            test_case.description
        );
        assert_eq!(
            analyze(&sql, options).expect(test_case.description).sql,
            format!("{BIGQUERY_FIXTURE}{}", test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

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
            description: "a percentage LIMIT read from a column",
            query: "SELECT x FROM input ORDER BY ordinal LIMIT x %",
            expected_reason: "constant integer from 0 to 100",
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
            description: "grouping by position keeps a correlated array subquery in the select list",
            query: "SELECT count(*) AS n, list_transform([input.g], lambda v: v)[1] AS g FROM input GROUP BY 2",
            expected_sql: "SELECT COUNT(*) AS n, ARRAY(SELECT e FROM UNNEST([g]) AS e WITH OFFSET AS o ORDER BY o)[SAFE_ORDINAL(1)] AS g FROM input GROUP BY 2",
        },
        ConvertTestCase {
            description: "a repeated computed key binds once even when its alias shadows an input",
            query: "SELECT count(*) AS n, list_transform([input.g], lambda v: v)[1] AS g FROM input GROUP BY list_transform([input.g], lambda v: v)[1] ORDER BY list_transform([input.g], lambda v: v)[1] DESC NULLS FIRST",
            expected_sql: "SELECT COUNT(*) AS n, ARRAY(SELECT e FROM UNNEST([input.g]) AS e WITH OFFSET AS o ORDER BY o)[SAFE_ORDINAL(1)] AS g FROM input GROUP BY 2 ORDER BY 2 DESC NULLS FIRST",
        },
        ConvertTestCase {
            description: "an empty subquery excludes nothing, even a NULL",
            query: "SELECT x FROM input WHERE x NOT IN (SELECT 1 AS v WHERE FALSE)",
            expected_sql: "SELECT x FROM input WHERE x NOT IN (SELECT 1 AS v FROM (SELECT 1) WHERE FALSE)",
        },
        ConvertTestCase {
            description: "the anonymous row does not shadow a correlated column",
            query: "SELECT (SELECT 1 WHERE o.x IS NULL) AS r FROM input o",
            expected_sql: "SELECT (SELECT 1 FROM (SELECT 1) WHERE o.x IS NULL) AS r FROM input AS o",
        },
        ConvertTestCase {
            description: "the bound column sets the spelling unless an explicit alias overrides it",
            query: "SELECT X, input.G AS G FROM input",
            expected_sql: "SELECT x, g AS G FROM input",
        },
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
        ConvertTestCase {
            description: "ALL beside an outer column named v names the subquery's column v1, which the outer v does not hide",
            query: "SELECT (SELECT v > ALL (SELECT ordinal FROM input) AS q FROM (SELECT 1 AS z) AS w) AS r FROM (SELECT x AS v FROM input)",
            expected_sql: "SELECT (SELECT (SELECT CASE WHEN COUNT(*) = 0 THEN TRUE WHEN NOT v > MAX(v1) THEN FALSE WHEN v IS NULL OR COUNT(v1) < COUNT(*) THEN NULL ELSE TRUE END FROM (SELECT ordinal AS v1 FROM input)) AS q FROM (SELECT 1 AS z) AS w) AS r FROM (SELECT x AS v FROM input)",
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
            description: "ALL with an aggregate on the left, which would sum the subquery's rows",
            query: "SELECT g FROM input GROUP BY g HAVING sum(x) > ALL (SELECT ordinal FROM input)",
            expected_reason: "aggregate or window on the left",
        },
        RefuseTestCase {
            description: "ALL with a window on the left, which would count the subquery's rows",
            query: "SELECT count(*) OVER () > ALL (SELECT ordinal FROM input) AS r FROM input",
            expected_reason: "aggregate or window on the left",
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

#[test]
fn given_duckdb_joins_ctes_and_values_when_converted_to_bigquery_then_they_read_the_same_rows() {
    let test_cases = [
        ConvertTestCase {
            description: "an inner join reads each relation under its alias",
            query: "SELECT a.x, b.g FROM input a JOIN input b ON a.x = b.ordinal",
            expected_sql: "SELECT a.x, b.g FROM input AS a JOIN input AS b ON a.x = b.ordinal",
        },
        ConvertTestCase {
            description: "an unqualified name one relation holds reads it, and * reads every relation in order",
            query: "SELECT * FROM input a CROSS JOIN (SELECT 3 AS y) s WHERE y > 0",
            expected_sql: "SELECT a.ordinal, a.g, a.x, a.d, s.y FROM input AS a CROSS JOIN (SELECT 3 AS y) AS s WHERE s.y > 0",
        },
        ConvertTestCase {
            description: "a semi join keeps the rows EXISTS finds a match for, and WHERE joins its filter",
            query: "SELECT a.x FROM input a SEMI JOIN input b ON a.x = b.x + 1 WHERE a.x > 0",
            expected_sql: "SELECT a.x FROM input AS a WHERE EXISTS (SELECT 1 FROM input AS b WHERE a.x = (b.x + 1)) AND (a.x > 0)",
        },
        ConvertTestCase {
            description: "an anti join keeps the rows NOT EXISTS finds none for",
            query: "SELECT a.x FROM input a ANTI JOIN input b ON a.x = b.x",
            expected_sql: "SELECT a.x FROM input AS a WHERE NOT EXISTS (SELECT 1 FROM input AS b WHERE a.x = b.x)",
        },
        ConvertTestCase {
            description: "JOIN BY (TYPE LEFT) is the plain LEFT JOIN",
            query: "SELECT a.x FROM input a JOIN BY (TYPE LEFT) input b ON a.x = b.x",
            expected_sql: "SELECT a.x FROM input AS a LEFT JOIN input AS b ON a.x = b.x",
        },
        ConvertTestCase {
            description: "a column alias list renames the relation's first columns",
            query: "SELECT o, i.x FROM input AS i (o) JOIN input j ON i.o = j.ordinal",
            expected_sql: "SELECT i.o, i.x FROM (SELECT ordinal AS o, g, x, d FROM input) AS i JOIN input AS j ON i.o = j.ordinal",
        },
        ConvertTestCase {
            description: "VALUES rows of constants, columns named col0, col1 unless a list names them",
            query: "SELECT * FROM (VALUES (1, 'a'), (2, NULL)) v (n)",
            expected_sql: "SELECT v.n, v.col1 FROM (SELECT * FROM UNNEST([STRUCT(1 AS n, 'a' AS col1), STRUCT(2, CAST(NULL AS STRING))])) AS v",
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
fn given_duckdb_ctes_after_the_input_when_converted_to_bigquery_then_each_reads_those_before_it() {
    let test_cases = [
        ConvertTestCase {
            description: "a chain of CTEs, a column list naming an unnamed item, MATERIALIZED changing no rows",
            query: ", a AS MATERIALIZED (SELECT x FROM input), b (y) AS (SELECT x * 2 FROM a) SELECT y FROM b",
            expected_sql: ", a AS (SELECT x FROM input), b AS (SELECT x * 2 AS y FROM a) SELECT y FROM b",
        },
        ConvertTestCase {
            description: "a CTE joined with the input under aliases",
            query: ", c AS (SELECT g, count(*) AS n FROM input GROUP BY g) SELECT i.x, c.n FROM input i JOIN c ON i.g = c.g",
            expected_sql: ", c AS (SELECT g, COUNT(*) AS n FROM input GROUP BY g) SELECT i.x, c.n FROM input AS i JOIN c ON i.g = c.g",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(
            &format!("{}{}", FIXTURE.trim_end(), test_case.query),
            DuckdbOptions::default(),
        )
        .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql,
            format!("{}{}", BIGQUERY_FIXTURE.trim_end(), test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_relation_duckdb_reads_differently_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "a name two joined relations hold, which DuckDB rejects",
            query: "SELECT x FROM input a JOIN input b ON a.x = b.x",
            expected_reason: "several relations",
        },
        RefuseTestCase {
            description: "a relation the query does not define",
            query: "SELECT x FROM other",
            expected_reason: "names no relation the query defines",
        },
        RefuseTestCase {
            description: "a semi join a RIGHT join follows, whose added rows the filter would drop",
            query: "SELECT a.x FROM input a SEMI JOIN input b ON a.x = b.x RIGHT JOIN input c ON a.x = c.x",
            expected_reason: "RIGHT or FULL join follows",
        },
        RefuseTestCase {
            description: "a subquery in FROM reading another relation, which DuckDB joins laterally",
            query: "SELECT s.y FROM input a, (SELECT a.x AS y) s",
            expected_reason: "names no relation",
        },
        RefuseTestCase {
            description: "two relations under one name",
            query: "SELECT a.x FROM input a JOIN input a ON TRUE",
            expected_reason: "two relations the query joins are named `a`",
        },
        RefuseTestCase {
            description: "JOIN BY a type no plain join has",
            query: "SELECT a.x FROM input a JOIN BY (TYPE MARK) input b ON a.x = b.x",
            expected_reason: "no rule",
        },
        RefuseTestCase {
            description: "VALUES whose column holds two types, which DuckDB widens",
            query: "SELECT * FROM (VALUES (1), (3000000000)) v (n)",
            expected_reason: "rows of constants, each column of one type",
        },
        RefuseTestCase {
            description: "a column alias list longer than the relation",
            query: "SELECT o FROM input AS i (o, gg, xx, dd, ee)",
            expected_reason: "column alias list names 5 columns",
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
fn given_a_duckdb_recursive_cte_when_converted_then_bigquery_runs_the_same_rounds() {
    let test_cases = [
        ConvertTestCase {
            description: "a first term UNION ALL a step reading itself once, the column list naming both",
            query: "WITH RECURSIVE input AS (SELECT 1 AS ordinal, CAST(3 AS BIGINT) AS x), r(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM r WHERE n < 4), s AS (SELECT n FROM r) SELECT n FROM s",
            expected_sql: "WITH RECURSIVE input AS (SELECT 1 AS ordinal, 3 AS x), r AS (SELECT 1 AS n UNION ALL SELECT WITH(v AS n + 1, IF(v NOT BETWEEN -2147483648 AND 2147483647, ERROR('Integer Overflow in INT32 addition'), v)) AS n FROM r WHERE n < 4), s AS (SELECT n FROM r) SELECT n FROM s",
        },
        ConvertTestCase {
            description: "a BIGINT counter, whose overflow BigQuery raises on as DuckDB does",
            query: "WITH RECURSIVE input AS (SELECT 1 AS ordinal), r(n) AS (SELECT CAST(1 AS BIGINT) UNION ALL SELECT n + 1 FROM r WHERE n < 4) SELECT n FROM r",
            expected_sql: "WITH RECURSIVE input AS (SELECT 1 AS ordinal), r AS (SELECT 1 AS n UNION ALL SELECT n + 1 AS n FROM r WHERE n < 4) SELECT n FROM r",
        },
    ];
    for test_case in test_cases {
        let converted = analyze(test_case.query, DuckdbOptions::default())
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        assert_eq!(
            converted.sql, test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_recursive_cte_bigquery_rejects_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "UNION, which drops repeated rows each round in DuckDB and BigQuery rejects",
            query: "WITH RECURSIVE input AS (SELECT 1 AS ordinal), r(n) AS (SELECT 1 UNION SELECT n + 1 FROM r WHERE n < 4) SELECT n FROM r",
            expected_reason: "only UNION ALL",
        },
        RefuseTestCase {
            description: "an aggregate in the step",
            query: "WITH RECURSIVE input AS (SELECT 1 AS ordinal), r(n) AS (SELECT 1 UNION ALL SELECT max(n) + 1 FROM r WHERE n < 4) SELECT n FROM r",
            expected_reason: "aggregate, window, subquery",
        },
        RefuseTestCase {
            description: "IN in the step",
            query: "WITH RECURSIVE input AS (SELECT 1 AS ordinal), r(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM r WHERE n IN (1, 2)) SELECT n FROM r",
            expected_reason: "aggregate, window, subquery",
        },
        RefuseTestCase {
            description: "a step reading itself twice",
            query: "WITH RECURSIVE input AS (SELECT 1 AS ordinal), r(n) AS (SELECT 1 UNION ALL SELECT a.n + 1 FROM r a, r b WHERE a.n < 4) SELECT n FROM r",
            expected_reason: "reading itself once",
        },
        RefuseTestCase {
            description: "a step of another type than the first term",
            query: "WITH RECURSIVE input AS (SELECT 1 AS ordinal), r(n) AS (SELECT 1 UNION ALL SELECT CAST(n + 1 AS BIGINT) FROM r WHERE n < 4) SELECT n FROM r",
            expected_reason: "other types than its first term",
        },
        RefuseTestCase {
            description: "a DOUBLE counter, as the first term and each step are branches of a UNION ALL whose zeros BigQuery may merge",
            query: "WITH RECURSIVE input AS (SELECT 1 AS ordinal), r(n) AS (SELECT CAST(1 AS DOUBLE) UNION ALL SELECT n + 1 FROM r WHERE n < 4) SELECT n FROM r",
            expected_reason: "holding zeros of both signs",
        },
        RefuseTestCase {
            description: "WITH RECURSIVE inside a subquery, which BigQuery takes only at the top",
            query: "WITH input AS (SELECT 1 AS ordinal) SELECT n FROM (WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM r WHERE n < 4) SELECT n FROM r)",
            expected_reason: "only at the top of a query",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(test_case.query, DuckdbOptions::default())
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
fn given_duckdb_table_functions_in_from_when_converted_then_bigquery_unnests_the_same_rows() {
    let test_cases = [
        ConvertTestCase {
            description: "range stops before its end, the last value folded",
            query: "SELECT * FROM range(5, 0, -2)",
            expected_sql: "SELECT `range` FROM UNNEST(GENERATE_ARRAY(5, 1, -2)) AS `range`",
        },
        ConvertTestCase {
            description: "generate_series reaches its end; an alias names its column, which keeps its own name",
            query: "SELECT s, s.generate_series AS r FROM generate_series(1, 6, 2) s",
            expected_sql: "SELECT s, s AS r FROM UNNEST(GENERATE_ARRAY(1, 5, 2)) AS s",
        },
        ConvertTestCase {
            description: "a range with no value is an empty array",
            query: "SELECT * FROM range(3, 3)",
            expected_sql: "SELECT `range` FROM UNNEST(ARRAY<INT64>[]) AS `range`",
        },
        ConvertTestCase {
            description: "unnest reads a list of the relation before it, as BigQuery's correlated UNNEST",
            query: "SELECT i.g, u.unnest AS r FROM input i, unnest([i.x, 4]) u",
            expected_sql: "SELECT i.g, u AS r FROM input AS i, UNNEST([i.x, 4]) AS u",
        },
        ConvertTestCase {
            description: "WITH ORDINALITY counts from 1 where WITH OFFSET counts from 0",
            query: "SELECT * FROM unnest(['a', 'b']) WITH ORDINALITY",
            expected_sql: "SELECT `unnest`, (n + 1) AS ordinality FROM UNNEST(['a', 'b']) AS `unnest` WITH OFFSET AS n",
        },
        ConvertTestCase {
            description: "a TIMESTAMPTZ range before 1970 across a February of 28 days ends a step before its end",
            query: "SELECT * FROM range(TIMESTAMPTZ '1900-02-28 12:00:00+00', TIMESTAMPTZ '1900-03-01 12:00:00+00', INTERVAL 12 HOUR)",
            expected_sql: "SELECT `range` FROM UNNEST(GENERATE_TIMESTAMP_ARRAY(TIMESTAMP '1900-02-28 12:00:00+00:00', TIMESTAMP '1900-03-01 00:00:00+00:00', INTERVAL 12 HOUR)) AS `range`",
        },
        ConvertTestCase {
            description: "an offset moves the instants, the last written in UTC on a leap day",
            query: "SELECT * FROM generate_series(TIMESTAMPTZ '2024-02-29 01:00:00+02', TIMESTAMPTZ '2024-02-29 02:30:00+02', INTERVAL 1 HOUR)",
            expected_sql: "SELECT generate_series FROM UNNEST(GENERATE_TIMESTAMP_ARRAY(TIMESTAMP '2024-02-29 01:00:00+02:00', TIMESTAMP '2024-02-29 00:00:00+00:00', INTERVAL 1 HOUR)) AS generate_series",
        },
        ConvertTestCase {
            description: "a TIMESTAMP series runs in UTC, read back as BigQuery's DATETIME",
            query: "SELECT * FROM range(TIMESTAMP '2016-07-30 00:00:00', TIMESTAMP '2016-08-01 00:00:00', INTERVAL 1 DAY)",
            expected_sql: "SELECT DATETIME(`range`) AS `range` FROM UNNEST(GENERATE_TIMESTAMP_ARRAY(TIMESTAMP '2016-07-30 00:00:00+00:00', TIMESTAMP '2016-07-31 00:00:00+00:00', INTERVAL 1 DAY)) AS `range`",
        },
        ConvertTestCase {
            description: "a select-list unnest repeats each row for each element, read from BigQuery's UNNEST in FROM",
            query: "SELECT g, unnest([x, 4]) AS r FROM input WHERE x > 0 ORDER BY r",
            expected_sql: "SELECT g, unnested AS r FROM input, UNNEST([x, 4]) AS unnested WHERE x > 0 ORDER BY unnested NULLS LAST",
        },
        ConvertTestCase {
            description: "generate_subscripts of dimension 1 repeats each row for each position, from 1",
            query: "SELECT g, generate_subscripts([x, 4], 1) AS r FROM input",
            expected_sql: "SELECT g, unnested AS r FROM input, UNNEST(GENERATE_ARRAY(1, ARRAY_LENGTH([x, 4]))) AS unnested",
        },
        ConvertTestCase {
            description: "regexp_split_to_table repeats each row for each piece of string_split_regex over its arguments",
            query: "SELECT x, regexp_split_to_table(g, '[,-]') AS r FROM input",
            expected_sql: "SELECT x, unnested AS r FROM input, UNNEST(IF(STRPOS(g, '\\u0000') > 0, ERROR('BigQuery splits text by a regular expression here only where the text holds no NUL character, and this text holds one'), SPLIT(REGEXP_REPLACE(g, '[,-]', '\\u0000'), '\\u0000'))) AS unnested",
        },
        ConvertTestCase {
            description: "a later item reads an earlier result's alias as its expression, no column having the name",
            query: "SELECT x + 1 AS y, y * 2 AS r FROM input",
            expected_sql: "SELECT x + 1 AS y, (x + 1) * 2 AS r FROM input",
        },
        ConvertTestCase {
            description: "a column of the alias's name wins over the earlier result, as in DuckDB",
            query: "SELECT d AS x, x * 2 AS r FROM input",
            expected_sql: "SELECT d AS x, x * 2 AS r FROM input",
        },
        ConvertTestCase {
            description: "DISTINCT ON keeps each group's first row in the query's order, which a distinct key leaves without ties",
            query: "SELECT DISTINCT ON (g) g, x FROM input ORDER BY g, ordinal",
            expected_sql: "SELECT g, x FROM input WHERE TRUE QUALIFY ROW_NUMBER() OVER (PARTITION BY g ORDER BY g, ordinal) = 1 ORDER BY g, ordinal",
        },
        ConvertTestCase {
            description: "a select-list unnest without FROM reads its list alone",
            query: "SELECT unnest(generate_series(1, 3)) AS r",
            expected_sql: "SELECT unnested AS r FROM UNNEST(GENERATE_ARRAY(1, 3)) AS unnested",
        },
        ConvertTestCase {
            description: "repeat_row returns its constants num_rows times, columns named column0, column1",
            query: "SELECT * FROM repeat_row(1, 'a', num_rows := 2)",
            expected_sql: "SELECT repeat_row.column0, repeat_row.column1 FROM (SELECT 1 AS column0, 'a' AS column1 FROM UNNEST(GENERATE_ARRAY(1, 2))) AS repeat_row",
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
fn given_a_table_function_bigquery_reads_differently_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "a step of 0, on which DuckDB raises",
            query: "SELECT * FROM range(1, 5, 0)",
            expected_reason: "step of 0",
        },
        RefuseTestCase {
            description: "a series longer than BigQuery builds",
            query: "SELECT * FROM range(2000000)",
            expected_reason: "no array of 2000000 values",
        },
        RefuseTestCase {
            description: "a range over a column, known only when the query runs",
            query: "SELECT * FROM input i, range(i.x) r",
            expected_reason: "BIGINT constants",
        },
        RefuseTestCase {
            description: "a TIMESTAMPTZ literal without an offset, whose instant the session's zone decides",
            query: "SELECT * FROM range(TIMESTAMPTZ '2016-07-30 00:00:00', TIMESTAMPTZ '2016-08-01 00:00:00+00', INTERVAL 1 HOUR)",
            expected_reason: "with their offsets",
        },
        RefuseTestCase {
            description: "a step of months, which BigQuery's timestamp arrays take no step of",
            query: "SELECT * FROM range(TIMESTAMPTZ '2016-07-30 00:00:00+00', TIMESTAMPTZ '2017-08-01 00:00:00+00', INTERVAL 1 MONTH)",
            expected_reason: "positive step",
        },
        RefuseTestCase {
            description: "an alias that also names a column of a relation before it",
            query: "SELECT * FROM input i, range(2) x",
            expected_reason: "names both a relation and a column",
        },
        RefuseTestCase {
            description: "two select-list unnests, which DuckDB zips row by row",
            query: "SELECT unnest([1, 2]) AS r, unnest([3]) AS s FROM input",
            expected_reason: "beside another",
        },
        RefuseTestCase {
            description: "a select-list unnest beside an aggregate",
            query: "SELECT unnest([x]) AS r, count(*) AS n FROM input",
            expected_reason: "beside an aggregate",
        },
        RefuseTestCase {
            description: "a select-list unnest under a row limit, whose ties the elements make",
            query: "SELECT unnest([x, 4]) AS r FROM input ORDER BY g LIMIT 1",
            expected_reason: "row limit",
        },
        RefuseTestCase {
            description: "generate_subscripts of a dimension other than 1, which DuckDB rejects",
            query: "SELECT generate_subscripts([x], 2) AS r FROM input",
            expected_reason: "dimension other than the constant 1",
        },
        RefuseTestCase {
            description: "an alias of random(), which repeating would call again",
            query: "SELECT random() AS y, y * 2 AS r FROM input",
            expected_reason: "names no column",
        },
        RefuseTestCase {
            description: "an alias that is also a clock's name",
            query: "SELECT 2 AS current_date, current_date AS r FROM input",
            expected_reason: "both an earlier result and an outer column or a clock",
        },
        RefuseTestCase {
            description: "DISTINCT ON whose order may tie rows that differ, of which DuckDB keeps any",
            query: "SELECT DISTINCT ON (g) g, x FROM input ORDER BY x + 1",
            expected_reason: "may tie rows that differ",
        },
        RefuseTestCase {
            description: "DISTINCT ON a DOUBLE, whose zeros and NaNs DuckDB groups otherwise",
            query: "SELECT DISTINCT ON (d) d, x FROM input ORDER BY ordinal",
            expected_reason: "DOUBLE",
        },
        RefuseTestCase {
            description: "DISTINCT ON sorted by a select-list position, which a window reads as a constant",
            query: "SELECT DISTINCT ON (g) x, g FROM input ORDER BY 1, ordinal",
            expected_reason: "by a constant",
        },
        RefuseTestCase {
            description: "DISTINCT ON a select-list position",
            query: "SELECT DISTINCT ON (1) g, x FROM input ORDER BY ordinal",
            expected_reason: "by a constant",
        },
        RefuseTestCase {
            description: "DISTINCT ON a name a result hides a column under, which DuckDB reads as the result",
            query: "SELECT DISTINCT ON (g) x AS g, ordinal FROM input ORDER BY ordinal",
            expected_reason: "hides a column",
        },
        RefuseTestCase {
            description: "DISTINCT ON sorted by a select-list position in parentheses",
            query: "SELECT DISTINCT ON (g) x, g FROM input ORDER BY (1), ordinal",
            expected_reason: "by a constant",
        },
        RefuseTestCase {
            description: "DISTINCT ON a name a result hides an outer column under",
            query: "SELECT y FROM (SELECT x AS y FROM input) c WHERE y IN (SELECT DISTINCT ON (y) x AS y FROM input ORDER BY ordinal)",
            expected_reason: "hides a column",
        },
        RefuseTestCase {
            description: "DISTINCT ON a name a result hides a clock under",
            query: "SELECT DISTINCT ON (current_date) x AS current_date, g FROM input ORDER BY ordinal",
            expected_reason: "hides a column",
        },
        RefuseTestCase {
            description: "a select-list unnest under DISTINCT ON, whose elements tie in the order",
            query: "SELECT DISTINCT ON (g) g, unnest([x, 4]) AS r FROM input ORDER BY ordinal",
            expected_reason: "which tie its elements",
        },
        RefuseTestCase {
            description: "a select-list unnest beside an aggregate only its ORDER BY holds",
            query: "SELECT unnest([1, 2]) AS r FROM input ORDER BY count(*)",
            expected_reason: "beside an aggregate",
        },
        RefuseTestCase {
            description: "an earlier result named as a column two joined relations hold, which DuckDB finds ambiguous",
            query: "SELECT a.x + 100 AS g, g AS r FROM input a, input b",
            expected_reason: "several relations",
        },
        RefuseTestCase {
            description: "a result named as unnest's rows are read",
            query: "SELECT g AS unnested, unnest([x]) AS r FROM input",
            expected_reason: "the name unnest's rows are read under",
        },
        RefuseTestCase {
            description: "a quoted window expression is not a valid BigQuery result name",
            query: r#"SELECT cume_dist() OVER (ORDER BY x) AS "cume_dist() OVER (ORDER BY x)" FROM input"#,
            expected_reason: "parentheses in the result column name",
        },
        RefuseTestCase {
            description: "BigQuery substitutes a generated name for a quoted positional alias",
            query: r#"SELECT g AS "$2" FROM input"#,
            expected_reason: "dollar sign in the result column name",
        },
        RefuseTestCase {
            description: "a table function no rule reads",
            query: "SELECT * FROM read_csv('f.csv')",
            expected_reason: "no rule reads the table function read_csv",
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
fn given_a_fixture_replacement_when_converted_then_each_row_has_the_decimal_type() {
    let test_cases = [
        ConvertTestCase {
            description: "the replacement stays in its original position in every row",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 'a' AS s, -9 AS i UNION ALL SELECT 'b', 3)) SELECT t.s, t.i FROM t ORDER BY t.i",
            expected_sql: "WITH t AS (SELECT * FROM UNNEST([STRUCT('a' AS s, NUMERIC '-9' AS i), STRUCT('b', NUMERIC '3')])) SELECT s, i FROM t ORDER BY i",
        },
        ConvertTestCase {
            description: "the star returns the replacement alias with its own spelling",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS I UNION ALL SELECT 2)) SELECT * FROM t",
            expected_sql: "WITH t AS (SELECT * FROM UNNEST([STRUCT(NUMERIC '1' AS i), STRUCT(NUMERIC '2')])) SELECT i FROM t",
        },
    ];
    for test_case in test_cases {
        let result =
            analyze(test_case.query, DuckdbOptions::default()).expect("integer replacement");
        assert_eq!(
            result.sql, test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_unsafe_fixture_replacement_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "a later row overflows",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i UNION ALL SELECT 10)) SELECT i FROM t",
            expected_reason: "outside DECIMAL(1,0)",
        },
        RefuseTestCase {
            description: "a later row changes the union type",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i UNION ALL SELECT 0.1)) SELECT i FROM t",
            expected_reason: "integer column",
        },
        RefuseTestCase {
            description: "a different column supplies the value",
            query: "WITH t AS (SELECT * REPLACE (CAST(j AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i, 2 AS j)) SELECT i FROM t",
            expected_reason: "integer column",
        },
        RefuseTestCase {
            description: "the source would rename a duplicate column",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i, 2 AS I)) SELECT i FROM t",
            expected_reason: "integer column",
        },
        RefuseTestCase {
            description: "the wrapper cannot discard a filter",
            query: "WITH t AS (SELECT * REPLACE (CAST(i AS DECIMAL(1,0)) AS i) FROM (SELECT 1 AS i) WHERE i > 0) SELECT i FROM t",
            expected_reason: "where_clause",
        },
    ];
    for test_case in test_cases {
        let refusal =
            analyze(test_case.query, DuckdbOptions::default()).expect_err("unsafe replacement");
        assert!(
            refusal.reason.contains(test_case.expected_reason),
            "{}: {}",
            test_case.description,
            refusal.reason
        );
    }
}

#[test]
fn given_duckdb_star_options_when_converted_to_bigquery_then_star_lists_the_columns_it_keeps() {
    let test_cases = [
        ConvertTestCase {
            description: "EXCLUDE drops a column",
            query: "SELECT * EXCLUDE (d) FROM input",
            expected_sql: "SELECT ordinal, g, x FROM input",
        },
        ConvertTestCase {
            description: "REPLACE computes a column in its place, under its name",
            query: "SELECT * REPLACE (x * 2 AS x) FROM input",
            expected_sql: "SELECT ordinal, g, x * 2 AS x, d FROM input",
        },
        ConvertTestCase {
            description: "RENAME gives a column another name in its place",
            query: "SELECT * RENAME (x AS y) FROM input",
            expected_sql: "SELECT ordinal, g, x AS y, d FROM input",
        },
        ConvertTestCase {
            description: "LIMIT p% keeps the first rows DuckDB's double product counts, truncated",
            query: "SELECT x FROM input ORDER BY ordinal LIMIT 50%",
            expected_sql: "SELECT x FROM input WHERE TRUE QUALIFY ROW_NUMBER() OVER (ORDER BY ordinal) <= FLOOR(50 / 100 * COUNT(*) OVER ()) ORDER BY ordinal",
        },
        ConvertTestCase {
            description: "LIMIT p PERCENT after WHERE needs no WHERE TRUE",
            query: "SELECT x FROM input WHERE x > 0 ORDER BY ordinal LIMIT 29 PERCENT",
            expected_sql: "SELECT x FROM input WHERE x > 0 QUALIFY ROW_NUMBER() OVER (ORDER BY ordinal) <= FLOOR(29 / 100 * COUNT(*) OVER ()) ORDER BY ordinal",
        },
        ConvertTestCase {
            description: "a qualified star reads only its relation's columns",
            query: "SELECT a.* EXCLUDE (g) FROM input a JOIN input b ON a.x = b.x",
            expected_sql: "SELECT a.ordinal, a.x, a.d FROM input AS a JOIN input AS b ON a.x = b.x",
        },
        ConvertTestCase {
            description: "COLUMNS of a regular expression matched anywhere in each name",
            query: "SELECT COLUMNS('[dx]') FROM input",
            expected_sql: "SELECT ordinal, x, d FROM input",
        },
        ConvertTestCase {
            description: "COLUMNS of an anchored regular expression in an expression, named after each column",
            query: "SELECT COLUMNS('^[xd]$') + 1 FROM input WHERE x > 0",
            expected_sql: "SELECT x + 1 AS x, d + 1.0 AS d FROM input WHERE x > 0",
        },
        ConvertTestCase {
            description: "COLUMNS of a LIKE lambda",
            query: "SELECT COLUMNS(lambda c: c LIKE '%d%') FROM input",
            expected_sql: "SELECT ordinal, d FROM input",
        },
        ConvertTestCase {
            description: "an aggregate of COLUMNS of a star without columns",
            query: "SELECT min(COLUMNS(* EXCLUDE (g, d))) FROM input",
            expected_sql: "SELECT MIN(ordinal) AS ordinal, MIN(x) AS x FROM input",
        },
        ConvertTestCase {
            description: "UNPACK of COLUMNS spreads a function's arguments",
            query: "SELECT coalesce(UNPACK(COLUMNS('^[ox]')), 0) AS r FROM input",
            expected_sql: "SELECT COALESCE(ordinal, x, 0) AS r FROM input",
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
fn given_a_star_option_naming_no_one_column_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "EXCLUDE of a column the relation lacks, which DuckDB rejects",
            query: "SELECT * EXCLUDE (z) FROM input",
            expected_reason: "no one column `z`",
        },
        RefuseTestCase {
            description: "EXCLUDE of a name two joined relations hold",
            query: "SELECT * EXCLUDE (x) FROM input a JOIN input b ON a.x = b.x",
            expected_reason: "no one column `x`",
        },
        RefuseTestCase {
            description: "a percentage LIMIT whose order may tie rows",
            query: "SELECT x FROM input ORDER BY x + 1 LIMIT 50%",
            expected_reason: "may tie rows that differ",
        },
        RefuseTestCase {
            description: "a percentage LIMIT past 100, which DuckDB rejects",
            query: "SELECT x FROM input ORDER BY ordinal LIMIT 150%",
            expected_reason: "constant integer from 0 to 100",
        },
        RefuseTestCase {
            description: "a percentage LIMIT beside DISTINCT ON, whose QUALIFY it would repeat",
            query: "SELECT DISTINCT ON (g) g, x FROM input ORDER BY g, ordinal LIMIT 50%",
            expected_reason: "beside grouping",
        },
        RefuseTestCase {
            description: "COLUMNS of a regular expression with a repetition",
            query: "SELECT COLUMNS('x+') FROM input",
            expected_reason: "no rule matches the regular expression",
        },
        RefuseTestCase {
            description: "COLUMNS matching no column, which DuckDB rejects",
            query: "SELECT COLUMNS('X') FROM input",
            expected_reason: "matches no column",
        },
        RefuseTestCase {
            description: "two COLUMNS in one item, which DuckDB pairs",
            query: "SELECT COLUMNS('x') + COLUMNS('d') FROM input",
            expected_reason: "more than once",
        },
        RefuseTestCase {
            description: "an unaliased UNPACK, which DuckDB names by its text",
            query: "SELECT coalesce(UNPACK(COLUMNS('x'))) FROM input",
            expected_reason: "without an alias",
        },
        RefuseTestCase {
            description: "COLUMNS in a select-list subquery, which reads the subquery's columns",
            query: "SELECT (SELECT max(COLUMNS('x')) FROM input) AS m FROM input",
            expected_reason: "inside a subquery",
        },
        RefuseTestCase {
            description: "COLUMNS of an arrow lambda, which DuckDB rejects as deprecated",
            query: "SELECT COLUMNS(c -> c LIKE '%d%') FROM input",
            expected_reason: "arrow lambda",
        },
        RefuseTestCase {
            description: "a nearest join, which keeps any rows of equal distance",
            query: "SELECT a.x AS i FROM input AS a JOIN input AS b NEAREST 2 BY DISTANCE abs(a.x - b.x)",
            expected_reason: "nearest join keeps any k right rows",
        },
        RefuseTestCase {
            description: "a star qualified by a relation the block does not read",
            query: "SELECT c.* FROM input a",
            expected_reason: "names no one relation",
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
fn given_duckdb_pivot_unpivot_or_partition_paths_when_converted_to_bigquery_then_they_compute_as_duckdb()
 {
    let test_cases = [
        ConvertTestCase {
            description: "PIVOT groups by the columns it does not read, each value's aggregate filtered to its rows",
            query: "SELECT * FROM (SELECT ordinal, g, x FROM input) PIVOT (max(x) FOR g IN ('a', 'b')) ORDER BY ordinal",
            expected_sql: "SELECT ordinal, a, b FROM (SELECT ordinal, MAX(IF(g = 'a', x, NULL)) AS a, MAX(IF(g = 'b', x, NULL)) AS b FROM (SELECT ordinal, g, x FROM input) GROUP BY ordinal) ORDER BY ordinal NULLS LAST",
        },
        ConvertTestCase {
            description: "a named aggregate names each column value_alias, an aliased value by its alias",
            query: "SELECT * FROM (SELECT ordinal, g, x FROM input) PIVOT (count(*) AS n FOR g IN ('a' AS first, 'b')) ORDER BY ordinal",
            expected_sql: "SELECT ordinal, x, first_n, b_n FROM (SELECT ordinal, x, COUNTIF(g = 'a') AS first_n, COUNTIF(g = 'b') AS b_n FROM (SELECT ordinal, g, x FROM input) GROUP BY ordinal, x) ORDER BY ordinal NULLS LAST",
        },
        ConvertTestCase {
            description: "the simplified PIVOT statement with USING and GROUP BY",
            query: "PIVOT (SELECT ordinal, g, x FROM input) ON g IN ('a') USING min(x) GROUP BY ordinal ORDER BY ordinal",
            expected_sql: "SELECT ordinal, a FROM (SELECT ordinal, MIN(IF(g = 'a', x, NULL)) AS a FROM (SELECT ordinal, g, x FROM input) GROUP BY ordinal) ORDER BY ordinal NULLS LAST",
        },
        ConvertTestCase {
            description: "UNPIVOT becomes BigQuery's UNPIVOT, the kept columns first",
            query: "SELECT * FROM (SELECT ordinal, x, x + 1 AS y FROM input) UNPIVOT INCLUDE NULLS (v FOR name IN (x, y)) ORDER BY ordinal, name",
            expected_sql: "SELECT ordinal, name, v FROM (SELECT ordinal, name, v FROM (SELECT ordinal, x, x + 1 AS y FROM input) UNPIVOT INCLUDE NULLS (v FOR name IN (x, y))) ORDER BY ordinal NULLS LAST, name NULLS LAST",
        },
        ConvertTestCase {
            description: "the simplified UNPIVOT names its columns name and value",
            query: "UNPIVOT (SELECT ordinal, x, x + 1 AS y FROM input) ON x, y ORDER BY ordinal, name",
            expected_sql: "SELECT ordinal, name, value FROM (SELECT ordinal, name, value FROM (SELECT ordinal, x, x + 1 AS y FROM input) UNPIVOT (value FOR name IN (x, y))) ORDER BY ordinal NULLS LAST, name NULLS LAST",
        },
        ConvertTestCase {
            description: "hive_partition_component encodes a column's bytes, a known name and value at convert time",
            query: "SELECT hive_partition_component('a b', g) AS r, hive_partition_component('k', 'x/y') AS s, hive_partition_component('k', x) AS t, path_join('data', 'k=1') AS p FROM input",
            expected_sql: "SELECT IF(g IS NULL, 'a%20b=__HIVE_DEFAULT_PARTITION__', CONCAT('a%20b=', IFNULL((SELECT STRING_AGG(IF(b BETWEEN 48 AND 57 OR b BETWEEN 65 AND 90 OR b BETWEEN 97 AND 122 OR b IN (45, 46, 95, 126), CODE_POINTS_TO_STRING([b]), FORMAT('%%%02X', b)), '' ORDER BY o) FROM UNNEST(TO_CODE_POINTS(CAST(g AS BYTES))) AS b WITH OFFSET AS o), ''))) AS r, 'k=x%2Fy' AS s, IF(x IS NULL, 'k=__HIVE_DEFAULT_PARTITION__', CONCAT('k=', CAST(x AS STRING))) AS t, 'data/k=1' AS p FROM input",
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
            description: "duplicate CTE names fail before unused copies can be dropped",
            setup: Some("CREATE TEMP TABLE t AS SELECT 1 AS x".to_owned()),
            query: format!("WITH c AS (SELECT 1 AS x), c AS (SELECT 1 AS x) {sql}"),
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
            (Dialect::BigQuery, Default::default()),
        )
        .transpose();
        assert_eq!(
            result
                .as_ref()
                .ok()
                .and_then(Option::as_ref)
                .map(|program| program.sql.as_str()),
            test_case.expected_sql,
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_declared_ctes_when_names_repeat_then_snowflake_binds_each_body_separately() {
    let tables = Map::from_iter([("orders".to_owned(), json!([["id", "INTEGER"]]))]);
    let test_cases = [
        ConvertTestCase {
            description: "the outer name is reserved before its body",
            query: "WITH src AS (WITH src AS (SELECT id FROM orders) SELECT src.id FROM src) SELECT id FROM src",
            expected_sql: "FROM \"src\" AS \"src\"",
        },
        ConvertTestCase {
            description: "an explicit alias still qualifies the inner reference",
            query: "WITH src AS (WITH src AS (SELECT id FROM orders) SELECT s.id FROM src AS s) SELECT id FROM src AS t",
            expected_sql: "FROM \"src\" AS \"t\"",
        },
    ];
    for test_case in test_cases {
        let converted = analyze_project(
            test_case.query,
            &tables,
            (Dialect::Snowflake, DuckdbOptions::default()),
        )
        .expect(test_case.description);
        let sql = converted.sql;
        assert_eq!(
            sql.matches("WITH \"src\" AS").count(),
            1,
            "{}: {sql}",
            test_case.description
        );
        assert!(
            sql.ends_with(test_case.expected_sql),
            "{}: {sql}",
            test_case.description
        );
        let inner = sql
            .split("WITH ")
            .nth(2)
            .expect(test_case.description)
            .split_whitespace()
            .next()
            .expect(test_case.description);
        assert!(
            sql.contains(&format!("FROM {inner} AS")),
            "{}: {sql}",
            test_case.description
        );
    }
}

#[test]
fn given_declared_averages_when_reordered_then_only_decimal_results_allow_rounding() {
    let tables = Map::from_iter([(
        "orders".to_owned(),
        json!([["amount", "DECIMAL(38,2)"], ["id", "INTEGER"]]),
    )]);
    let test_cases = [
        AverageTestCase {
            description: "repeated and renamed after a star",
            query: "WITH totals AS (SELECT AVG(amount) AS a, AVG(id) AS b FROM orders) SELECT b, a AS amount, a AS repeated FROM (SELECT * FROM totals) AS t",
            expected_columns: &[1, 2],
        },
        AverageTestCase {
            description: "grouped average after an exact key",
            query: "SELECT id, AVG(amount) AS a FROM orders GROUP BY ALL",
            expected_columns: &[1],
        },
        AverageTestCase {
            description: "only the integer result survives",
            query: "WITH totals AS (SELECT AVG(amount) AS a, AVG(id) AS b FROM orders) SELECT b FROM totals",
            expected_columns: &[],
        },
    ];
    for test_case in test_cases {
        for writer in [Dialect::Snowflake, Dialect::Databricks, Dialect::BigQuery] {
            let mut converted =
                analyze_project(test_case.query, &tables, (writer, DuckdbOptions::default()))
                    .expect(test_case.description);
            let positions = converted
                .provenance
                .column_divergences
                .remove("decimal_avg_rounding")
                .unwrap_or_default();
            assert_eq!(
                positions,
                test_case.expected_columns.iter().copied().collect(),
                "{}: {writer:?}",
                test_case.description
            );
        }
    }
}

#[test]
fn given_declared_tables_when_a_result_is_ambiguous_then_conversion_refuses() {
    let tables = Map::from_iter([(
        "orders".to_owned(),
        json!([
            ["amount", "DECIMAL(38,2)"],
            ["id", "INTEGER"],
            ["a", "DECIMAL(12,2)"]
        ]),
    )]);
    let test_cases = [
        RefuseTestCase {
            description: "a numeric weight cannot stand in for a Boolean predicate",
            query: "SELECT a * (CASE WHEN 1 THEN 2 ELSE 0 END) AS r FROM orders",
            expected_reason: "Boolean interpolation condition",
        },
        RefuseTestCase {
            description: "the weight overflows INTEGER before multiplication by a decimal",
            query: "SELECT a * (CASE WHEN a > 0 THEN 255*255*255*255 ELSE 0 END) AS r FROM orders",
            expected_reason: "overflow before promotion",
        },
        RefuseTestCase {
            description: "a shadowed self-reference could resolve to the wrong body",
            query: "WITH src AS (SELECT id FROM orders), nested AS (WITH src AS (SELECT id FROM src) SELECT id FROM src) SELECT id FROM nested",
            expected_reason: "shadowed CTE",
        },
        RefuseTestCase {
            description: "rounding must not decide which rows survive",
            query: "WITH totals AS (SELECT AVG(amount) AS a FROM orders) SELECT DISTINCT a FROM totals",
            expected_reason: "rounded average",
        },
        RefuseTestCase {
            description: "ranking ties may assign different row numbers to different ids",
            query: "SELECT id, ROW_NUMBER() OVER (ORDER BY amount) AS n FROM orders",
            expected_reason: "rank tie",
        },
        RefuseTestCase {
            description: "grouping by an unprojected key changes the number of groups",
            query: "SELECT id, MIN(a) AS low FROM orders GROUP BY id, amount",
            expected_reason: "projected key",
        },
        RefuseTestCase {
            description: "an ordinal cannot read past the projection",
            query: "SELECT id FROM orders ORDER BY 2 LIMIT 1",
            expected_reason: "projected key",
        },
        RefuseTestCase {
            description: "rounding cannot decide which group survives a limit",
            query: "SELECT id, AVG(amount) AS mean FROM orders GROUP BY id ORDER BY mean LIMIT 1",
            expected_reason: "rounded average",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze_project(
            test_case.query,
            &tables,
            (Dialect::Snowflake, DuckdbOptions::default()),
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
fn given_declared_outputs_when_mapping_for_bigquery_then_require_distinct_exact_names() {
    let tables = Map::from_iter([("orders".to_owned(), json!([["id", "INTEGER"]]))]);
    let query = "SELECT id AS \"Orders.id\", id AS other, id AS \"count:orders\" FROM orders ORDER BY 2 DESC NULLS FIRST LIMIT 3";
    let test_cases = [
        MappingTestCase {
            description: "exact label",
            logical: "Orders.id",
            physical: "order_id",
            expected_name: Some("order_id"),
        },
        MappingTestCase {
            description: "case mismatch",
            logical: "orders.id",
            physical: "order_id",
            expected_name: None,
        },
        MappingTestCase {
            description: "existing label",
            logical: "Orders.id",
            physical: "OTHER",
            expected_name: None,
        },
    ];
    for test_case in test_cases {
        let outputs = [(test_case.logical.to_owned(), test_case.physical.to_owned())]
            .into_iter()
            .collect();
        let result = analyze_project(
            query,
            ProjectBindings {
                tables: &tables,
                outputs: Some(&outputs),
            },
            (Dialect::BigQuery, DuckdbOptions::default()),
        );
        assert_eq!(
            result
                .map(|converted| {
                    assert_eq!(converted.columns[2].0, "count:orders");
                    assert!(
                        converted
                            .sql
                            .ends_with("AS q ORDER BY 2 DESC NULLS FIRST LIMIT 3")
                    );
                    converted.columns[0].0.clone()
                })
                .ok()
                .as_deref(),
            test_case.expected_name,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_declared_text_when_cast_to_a_calendar_type_then_report_the_guard() {
    let tables = Map::from_iter([("orders".to_owned(), json!([["created", "VARCHAR"]]))]);
    let test_cases = [
        ConvertTestCase {
            description: "a date still validates the clock",
            query: "SELECT CAST(created AS DATE) AS d FROM orders",
            expected_sql: "AS DATETIME)",
        },
        ConvertTestCase {
            description: "a timestamp preserves midnight on a date-only input",
            query: "SELECT CAST(created AS TIMESTAMP) AS t FROM orders",
            expected_sql: "' 00:00:00'",
        },
    ];
    for test_case in test_cases {
        let converted = analyze_project(
            test_case.query,
            &tables,
            (Dialect::BigQuery, DuckdbOptions::default()),
        )
        .expect(test_case.description);
        assert!(
            converted.sql.contains(test_case.expected_sql),
            "{}",
            test_case.description
        );
        assert!(
            converted.sql.contains("ERROR('declared_calendar:"),
            "{}",
            test_case.description
        );
        assert!(
            converted
                .provenance
                .divergences
                .contains_key("declared_calendar"),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_declared_rows_when_grouped_then_keep_the_requested_order_and_bounds() {
    let tables = Map::from_iter([(
        "orders".to_owned(),
        json!([["id", "INTEGER"], ["amount", "DECIMAL(12,2)"]]),
    )]);
    let test_cases = [
        ConvertTestCase {
            description: "a grouped result sorts by its aggregate alias before the grouping key",
            query: "SELECT id, MIN(amount) AS low FROM orders GROUP BY id HAVING COUNT(1) > 0 ORDER BY low DESC NULLS FIRST, id ASC NULLS LAST LIMIT 7 OFFSET 1",
            expected_sql: "GROUP BY 1 HAVING COUNT(1) > 0 ORDER BY 2 DESC NULLS FIRST, 1 ASC NULLS LAST LIMIT 7 OFFSET 1",
        },
        ConvertTestCase {
            description: "a preview without an order stays unordered",
            query: "SELECT id FROM (SELECT id FROM orders) AS entries LIMIT 4",
            expected_sql: "AS `entries` LIMIT 4",
        },
    ];
    for test_case in test_cases {
        let converted = analyze_project(
            test_case.query,
            &tables,
            (Dialect::BigQuery, DuckdbOptions::default()),
        )
        .expect(test_case.description);
        assert!(
            converted.sql.ends_with(test_case.expected_sql),
            "{}: {}",
            test_case.description,
            converted.sql
        );
    }
}

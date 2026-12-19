use crate::lineage::tests::helpers::typed_duckdb_shop_schema;

use sqlbabel_parse::parse_statements_with;
use sqlbabel_syntax::{CallMode, Dialect, ParseOptions};

use crate::dialects::constants::DUCKDB;
use crate::duckdb::profile::tests::helpers::duckdb_parser_findings;
use crate::lineage::_helpers::findings::statement::statement_findings;
use crate::lineage::main::statement_lineage::statement_lineage;
use crate::lineage::models::LineageContext;
use crate::lineage::tests::helpers::{
    duckdb_shop_schema, found_findings, owned_findings, shop_schema,
};
use crate::lineage::tests::test_types::{QueryFindingsTestCase, StarOrderTestCase};

#[test]
fn given_a_duckdb_name_not_definitely_unresolved_when_resolving_names_then_nothing_is_found() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "an unaliased expression output read by its generated name on DuckDB",
            sql: "SELECT \"(amount + 1)\" FROM (SELECT amount + 1 FROM orders) t",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unqualified GROUP BY key that only a source with unknown columns can hold groups that source's column",
            sql: "SELECT cast(u.visit_source_concept_id AS VARCHAR), count(*) AS n FROM undeclared u \
                  JOIN orders o ON u.person_id = o.customer_id GROUP BY visit_source_concept_id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unqualified GROUP BY key beside two sources with unknown columns may be either's",
            sql: "SELECT u.visit_source_concept_id, count(*) AS n FROM undeclared u JOIN other_undeclared w ON TRUE \
                  GROUP BY visit_source_concept_id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a qualified GROUP BY key groups the unqualified column only a source with unknown columns can hold",
            sql: "SELECT visit_source_concept_id, count(*) AS n FROM undeclared u JOIN orders o ON TRUE \
                  GROUP BY u.visit_source_concept_id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a qualified GROUP BY key beside two sources with unknown columns may group the unqualified column",
            sql: "SELECT visit_source_concept_id, count(*) AS n FROM undeclared u JOIN other_undeclared w ON TRUE \
                  GROUP BY u.visit_source_concept_id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a SEMI join's right side does not make a name ambiguous",
            sql: "SELECT id FROM orders o SEMI JOIN customers c ON o.customer_id = c.id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an ANTI join's right side does not make a name ambiguous",
            sql: "SELECT id FROM orders o ANTI JOIN customers c ON o.customer_id = c.id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a set operation's ORDER BY naming an output in upper case",
            sql: "SELECT id FROM orders UNION ALL SELECT id FROM customers ORDER BY ID",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a set operation's ORDER BY naming an upper-case output in lower case",
            sql: "SELECT ID FROM orders UNION ALL SELECT ID FROM customers ORDER BY id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a list comprehension's variable",
            sql: "SELECT [x * 2 FOR x IN items IF x > 0] AS doubled FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "DuckDB's rowid",
            sql: "SELECT rowid, id FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a struct field read through its column",
            sql: "SELECT items.city, o.items.city FROM orders o",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a struct field of a derived column",
            sql: "SELECT payload.city FROM (SELECT {'city': 'x'} AS payload) t",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unaliased table function read under its own name",
            sql: "SELECT range.range FROM range(3)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unaliased open table function read under its own name",
            sql: "SELECT read_parquet.id FROM read_parquet('orders.parquet')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unaliased file scan read under its file's stem",
            sql: "SELECT y.id FROM 'exports/y.csv'",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a struct field of a lambda parameter over an open relation",
            sql: "SELECT list_transform(u.items, lambda x: x.city) AS cities FROM undeclared u",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a struct field of a list comprehension's variable",
            sql: "SELECT [x.city FOR x IN u.items] AS cities FROM undeclared u",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a struct column's star, whose fields open its sub-select (2.0.0: accepted)",
            sql: "SELECT a FROM (SELECT s.* FROM (SELECT {'a': 1} AS s) x) q",
            expected_findings: &[],
        },
    ];
    let schema = duckdb_shop_schema();
    for test_case in test_cases {
        assert_eq!(
            found_findings(test_case.sql, (Dialect::DuckDB, &DUCKDB, &schema)),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_duckdb_query_when_a_name_is_definitely_unresolved_then_it_is_still_found() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "an unqualified GROUP BY key groups one of two sources with unknown columns, not both",
            sql: "SELECT u.x, w.x, count(*) AS n FROM undeclared u JOIN other_undeclared w ON TRUE GROUP BY x",
            expected_findings: &[(
                "E230",
                "Column must be grouped or used in an aggregate function",
                12,
            )],
        },
        QueryFindingsTestCase {
            description: "an unqualified GROUP BY key two sources with known columns both offer groups neither's column",
            sql: "SELECT o.id, count(*) AS n FROM orders o JOIN customers c ON o.customer_id = c.id GROUP BY id",
            expected_findings: &[
                (
                    "E230",
                    "Column must be grouped or used in an aggregate function",
                    7,
                ),
                (
                    "E221",
                    "Ambiguous unqualified column 'id' found in 2 referenced tables",
                    91,
                ),
            ],
        },
        QueryFindingsTestCase {
            description: "an unknown column of a closed relation",
            sql: "SELECT qty FROM orders",
            expected_findings: &[("E201", "Unknown column 'qty' in table 'orders'", 7)],
        },
        QueryFindingsTestCase {
            description: "a set operation's ORDER BY naming a branch column that is not an output",
            sql: "SELECT id FROM orders UNION ALL SELECT id FROM customers ORDER BY customer_id",
            expected_findings: &[(
                "E201",
                "Set-operation ORDER BY references a non-output column",
                66,
            )],
        },
        QueryFindingsTestCase {
            description: "a comprehension binds its variable, not its iterator",
            sql: "SELECT [x * 2 FOR x IN missing_items] AS doubled FROM orders",
            expected_findings: &[(
                "E201",
                "Unknown column 'missing_items' in table 'orders'",
                23,
            )],
        },
        QueryFindingsTestCase {
            description: "an inner join keeps both sides in the ambiguity count",
            sql: "SELECT id FROM orders o JOIN customers c ON o.customer_id = c.id",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'id' found in 2 referenced tables",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a qualifier that is neither an alias nor a column",
            sql: "SELECT x.id FROM orders o",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'x' referenced by column 'id'",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a qualifier beside a source whose columns are unknown",
            sql: "SELECT zq.id FROM orders o JOIN undeclared u ON TRUE",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'zq' referenced by column 'id'",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a qualifier over a renamed VALUES list",
            sql: "SELECT zq.d FROM (VALUES (1)) AS v(d)",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'zq' referenced by column 'd'",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a file scan's stem once the scan is aliased",
            sql: "SELECT y.id FROM 'exports/y.csv' AS q",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'y' referenced by column 'id'",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a qualifier other than an unaliased table function's own name",
            sql: "SELECT zq.range FROM range(3)",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'zq' referenced by column 'range'",
                7,
            )],
        },
    ];
    let schema = duckdb_shop_schema();
    for test_case in test_cases {
        assert_eq!(
            found_findings(test_case.sql, (Dialect::DuckDB, &DUCKDB, &schema)),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_duckdb_lateral_star_over_an_earlier_item_when_resolving_names_then_its_columns_resolve()
{
    let test_cases = [
        QueryFindingsTestCase {
            description: "a DuckDB lateral star over an earlier lateral item offers its columns",
            sql: "SELECT ss2.status FROM orders o, LATERAL (SELECT o.status) AS ss1, \
                  LATERAL (SELECT ss1.* FROM customers LIMIT 1) AS ss2 WHERE ss2.status = 'open'",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a DuckDB lateral star still checks the columns it offers",
            sql: "SELECT ss2.missing FROM orders o, LATERAL (SELECT o.status) AS ss1, \
                  LATERAL (SELECT ss1.* FROM customers LIMIT 1) AS ss2",
            expected_findings: &[("E201", "Unknown column 'missing' in table 'ss2'", 11)],
        },
    ];
    let schema = shop_schema();
    for test_case in test_cases {
        let context = LineageContext {
            profile: &DUCKDB,
            schema: &schema,
            sql: Some(test_case.sql),
        };
        let statements = parse_statements_with(
            test_case.sql,
            Dialect::DuckDB,
            &ParseOptions::default(),
            CallMode::FaithfulLocated,
        )
        .unwrap_or_else(|error| panic!("{}: {error}", test_case.description));
        let found: Vec<(&str, String, usize)> = statement_findings(&statements[0], context)
            .into_iter()
            .map(|finding| {
                (
                    finding.code,
                    finding.message,
                    finding.span.map_or(0, |span| span.start),
                )
            })
            .collect();
        assert_eq!(
            found,
            test_case
                .expected_findings
                .iter()
                .map(|(code, message, start)| (*code, (*message).to_owned(), *start))
                .collect::<Vec<(&str, String, usize)>>(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_bare_duckdb_value_keyword_from_duckdbs_parser_when_resolving_names_then_only_columns_are_judged()
 {
    let test_cases = [
        QueryFindingsTestCase {
            description: "a keyword no FROM item offers reads as its function",
            sql: "WITH recent AS (SELECT CURRENT_TIMESTAMP AS created_at) \
                  SELECT created_at FROM recent WHERE created_at > CURRENT_TIMESTAMP - INTERVAL 1 DAY",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "every value keyword DuckDB reads bare, beside a relation",
            sql: "SELECT current_catalog, current_date, current_role, current_schema, \
                  current_time, current_timestamp, current_user, localtime, localtimestamp, \
                  session_user, user FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a keyword in an aggregate query, neither grouped nor aggregated",
            sql: "SELECT current_date, count(*) AS n FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a keyword beside a GROUP BY key",
            sql: "SELECT id, current_date FROM orders GROUP BY id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a keyword two CTEs offer as a column is ambiguous",
            sql: "WITH a AS (SELECT 1 AS current_date), b AS (SELECT 2 AS current_date) \
                  SELECT current_date FROM a, b",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'current_date' found in 2 referenced tables",
                77,
            )],
        },
        QueryFindingsTestCase {
            description: "a keyword a CTE offers as a column is judged for grouping",
            sql: "WITH a AS (SELECT 1 AS current_date, 2 AS id) \
                  SELECT current_date, count(*) AS n FROM a",
            expected_findings: &[(
                "E230",
                "Column must be grouped or used in an aggregate function",
                53,
            )],
        },
        QueryFindingsTestCase {
            description: "a function name DuckDB does not read bare is still a column",
            sql: "SELECT now FROM orders",
            expected_findings: &[("E201", "Unknown column 'now' in table 'orders'", 7)],
        },
        QueryFindingsTestCase {
            description: "a qualified keyword is a column of its relation",
            sql: "SELECT o.current_date FROM orders o",
            expected_findings: &[("E201", "Unknown column 'current_date' in table 'orders'", 9)],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            duckdb_parser_findings(test_case.sql),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_aggregate_filter_from_duckdbs_parser_when_checking_types_then_a_text_condition_is_found()
 {
    let test_cases = [
        QueryFindingsTestCase {
            description: "a text FILTER condition on COUNT(*)",
            sql: "SELECT COUNT(*) FILTER (WHERE status) AS n FROM orders",
            expected_findings: &[("W215", "Expected boolean condition, found string", 30)],
        },
        QueryFindingsTestCase {
            description: "a comparison FILTER condition",
            sql: "SELECT COUNT(*) FILTER (WHERE status = 'open') AS n FROM orders",
            expected_findings: &[],
        },
    ];
    let schema = typed_duckdb_shop_schema();
    for test_case in test_cases {
        let statement = sqlbabel_syntax_duckdb::parse_strict(test_case.sql)
            .unwrap_or_else(|failure| panic!("{}: {failure:?}", test_case.description))
            .statements
            .remove(0);
        let context = LineageContext {
            profile: &DUCKDB,
            schema: &schema,
            sql: Some(test_case.sql),
        };
        let findings: Vec<(&'static str, String, usize)> = statement_findings(&statement, context)
            .into_iter()
            .map(|finding| {
                (
                    finding.code,
                    finding.message,
                    finding.span.map_or(0, |span| span.start),
                )
            })
            .collect();
        assert_eq!(
            findings,
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_duckdb_syntax_its_parser_emits_as_calls_when_checking_then_the_forms_duckdb_runs_are_known()
 {
    let test_cases = [
        QueryFindingsTestCase {
            description: "EXTRACT, which DuckDB rewrites to date_part",
            sql: "SELECT EXTRACT(YEAR FROM amount) AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "date_part, the call EXTRACT becomes",
            sql: "SELECT date_part('year', amount) AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an ARRAY subquery",
            sql: "SELECT ARRAY(SELECT id FROM orders) AS v",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a postfix factorial",
            sql: "SELECT amount! AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a prefix operator DuckDB has",
            sql: "SELECT @amount AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a prefix OPERATOR() form DuckDB has",
            sql: "SELECT OPERATOR(-) amount AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "GROUP BY GROUPING SETS",
            sql: "SELECT status, id, count(*) AS n FROM orders GROUP BY GROUPING SETS ((status), (id))",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a prefix operator DuckDB does not have stays unknown",
            sql: "SELECT |/ amount AS v FROM orders",
            expected_findings: &[("E202", "Unknown function '|/' for dialect DuckDB", 0)],
        },
        QueryFindingsTestCase {
            description: "a name DuckDB has nothing for stays unknown",
            sql: "SELECT not_a_function(amount) AS v FROM orders",
            expected_findings: &[(
                "E202",
                "Unknown function 'not_a_function' for dialect DuckDB",
                7,
            )],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            duckdb_parser_findings(test_case.sql),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_from_items_that_read_each_other_when_resolving_names_then_each_reads_only_the_items_before_it()
 {
    // Each verdict is DuckDB 2.0.0's, which also runs a derived table without LATERAL as lateral.
    let test_cases = [
        QueryFindingsTestCase {
            description: "a comma-joined LATERAL whose nested derived table reads the item before it",
            sql: "SELECT k.n FROM orders AS p, \
                  LATERAL (SELECT f.u AS n FROM (SELECT UNNEST(p.items) AS u) AS f) AS k",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "the same body under CROSS JOIN LATERAL",
            sql: "SELECT k.n FROM orders AS p \
                  CROSS JOIN LATERAL (SELECT f.u AS n FROM (SELECT UNNEST(p.items) AS u) AS f) AS k",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a scalar subquery whose derived table reads the outer query",
            sql: "SELECT (SELECT f.u FROM (SELECT p.items AS u) AS f) AS n FROM orders AS p",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a LATERAL body reading the item after it",
            sql: "SELECT k.n FROM orders AS p, LATERAL (SELECT q.id AS n) AS k, orders AS q",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'q' referenced by column 'id'",
                45,
            )],
        },
        QueryFindingsTestCase {
            description: "a derived table nested in a LATERAL reading the item after it",
            sql: "SELECT k.n FROM orders AS p, \
                  LATERAL (SELECT f.u AS n FROM (SELECT q.id AS u) AS f) AS k, orders AS q",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'q' referenced by column 'id'",
                67,
            )],
        },
        QueryFindingsTestCase {
            description: "a LATERAL body reading itself",
            sql: "SELECT k.n FROM orders AS p, LATERAL (SELECT k.n AS n) AS k",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'k' referenced by column 'n'",
                45,
            )],
        },
        QueryFindingsTestCase {
            description: "a derived table without LATERAL reading the item before it",
            sql: "SELECT k.n FROM orders AS p, (SELECT p.items AS n) AS k",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a derived table nested in one without LATERAL reading the item before it",
            sql: "SELECT k.n FROM orders AS p CROSS JOIN (SELECT f.u AS n FROM (SELECT p.id AS u) AS f) AS k",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a derived table without LATERAL reading the item after it",
            sql: "SELECT k.n FROM orders AS p, (SELECT q.id AS n) AS k, orders AS q",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'q' referenced by column 'id'",
                37,
            )],
        },
        QueryFindingsTestCase {
            description: "a derived table without LATERAL after LEFT JOIN reading the item before it",
            sql: "SELECT k.n FROM orders AS p LEFT JOIN (SELECT p.id AS n) AS k ON TRUE",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a derived table without LATERAL after RIGHT JOIN, which DuckDB never runs as lateral",
            sql: "SELECT k.n FROM orders AS p RIGHT JOIN (SELECT p.id AS n) AS k ON TRUE",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'p' referenced by column 'id'",
                47,
            )],
        },
        QueryFindingsTestCase {
            description: "a derived table without LATERAL after FULL JOIN, which DuckDB never runs as lateral",
            sql: "SELECT k.n FROM orders AS p FULL JOIN (SELECT p.id AS n) AS k ON TRUE",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'p' referenced by column 'id'",
                46,
            )],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            duckdb_parser_findings(test_case.sql),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_lambda_in_a_grouped_select_when_checking_grouping_then_only_outer_columns_must_be_grouped()
 {
    // Each verdict is DuckDB 2.0.0's.
    let test_cases = [
        QueryFindingsTestCase {
            description: "a lambda parameter, which is no column",
            sql: "SELECT o.customer_id, len(list_filter(ARRAY_AGG(o.status), lambda e: e <> \
                  'null')) AS c FROM orders AS o GROUP BY o.customer_id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a lambda parameter cast over a JSON list of an aggregate",
            sql: "SELECT o.customer_id, len(list_filter(CAST(to_json(ARRAY_AGG(o.status)) AS \
                  JSON[]), lambda e: CAST(e AS VARCHAR) <> 'null')) AS c FROM orders AS o GROUP BY \
                  o.customer_id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a grouped outer column inside the lambda body",
            sql: "SELECT o.customer_id, len(list_filter(ARRAY_AGG(o.status), lambda e: e <> \
                  CAST(o.customer_id AS VARCHAR))) AS c FROM orders AS o GROUP BY o.customer_id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an ungrouped outer column inside the lambda body",
            sql: "SELECT o.customer_id, len(list_filter(ARRAY_AGG(o.status), lambda e: e <> \
                  o.status)) AS c FROM orders AS o GROUP BY o.customer_id",
            expected_findings: &[(
                "E230",
                "Column must be grouped or used in an aggregate function",
                76,
            )],
        },
        QueryFindingsTestCase {
            description: "a parameter's name read outside its lambda is a column",
            sql: "SELECT o.customer_id, concat(list_filter(ARRAY_AGG(o.status), lambda status: \
                  status <> 'x')[1], status) AS c FROM orders AS o GROUP BY o.customer_id",
            expected_findings: &[(
                "E230",
                "Column must be grouped or used in an aggregate function",
                96,
            )],
        },
        QueryFindingsTestCase {
            description: "a lambda field the FROM item of that name also has is that item's column",
            sql: "SELECT list_transform([{'amount': 99}], lambda o: o.amount) AS v FROM orders AS o GROUP BY o.status",
            expected_findings: &[(
                "E230",
                "Column must be grouped or used in an aggregate function",
                52,
            )],
        },
        QueryFindingsTestCase {
            description: "a lambda field only the parameter has",
            sql: "SELECT list_transform([{'m': 99}], lambda o: o.m) AS v FROM orders AS o GROUP BY o.status",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a JSON arrow is no lambda, so its column must be grouped",
            sql: "SELECT o.items -> o.status AS v FROM orders AS o GROUP BY o.status",
            expected_findings: &[(
                "E230",
                "Column must be grouped or used in an aggregate function",
                9,
            )],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            duckdb_parser_findings(test_case.sql),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_duckdbs_parser_reads_window_calls_when_checking_arity_then_every_count_duckdb_binds_is_known()
 {
    // Each verdict is DuckDB 2.0.0's: LAG and LEAD bind one to three arguments, not four.
    let test_cases = [
        QueryFindingsTestCase {
            description: "LAG and LEAD with one, two and three arguments",
            sql: "SELECT LAG(amount) OVER (ORDER BY id) AS a, LAG(amount, 2) OVER (ORDER BY id) AS b, \
                  LAG(amount, 1, 0) OVER (ORDER BY id) AS c, LEAD(amount) OVER (ORDER BY id) AS d, \
                  LEAD(amount, 1) OVER (ORDER BY id) AS e FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a short LEAD inside QUALIFY, COALESCE and CASE",
            sql: "SELECT COALESCE(LEAD(amount) OVER (ORDER BY id), 0) AS a, \
                  CASE WHEN LAG(status) OVER (ORDER BY id) IS NULL THEN 1 END AS b \
                  FROM orders QUALIFY LAG(amount) OVER (ORDER BY id) > 1",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "the other window functions at the counts DuckDB binds",
            sql: "SELECT NTH_VALUE(amount, 2) OVER (ORDER BY id) AS a, NTILE(4) OVER (ORDER BY id) AS b, \
                  FIRST_VALUE(amount) OVER (ORDER BY id) AS c, LAST_VALUE(amount) OVER (ORDER BY id) AS d, \
                  PERCENT_RANK() OVER (ORDER BY id) AS e, CUME_DIST() OVER (ORDER BY id) AS f, \
                  ROW_NUMBER() OVER () AS g, RANK() OVER (ORDER BY id) AS h, \
                  DENSE_RANK() OVER (ORDER BY id) AS i FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "LAG with four arguments is still refused",
            sql: "SELECT LAG(amount, 1, 0, 2) OVER (ORDER BY id) AS a FROM orders",
            expected_findings: &[(
                "E203",
                "Invalid arity for function 'LAG': got 4, expected 1, 2, 3",
                11,
            )],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            duckdb_parser_findings(test_case.sql),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_named_windows_when_resolving_names_then_only_the_windows_an_over_reads_are_checked() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "a window key reads an output alias, as DuckDB's windows do",
            sql: "SELECT amount AS q, sum(amount) OVER w AS x FROM orders WINDOW w AS (ORDER BY q)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unused window with an unknown order key",
            sql: "SELECT amount FROM orders WINDOW w AS (ORDER BY nope)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unused window beside a used one",
            sql: "SELECT sum(amount) OVER w AS x FROM orders WINDOW w AS (ORDER BY id), w2 AS (ORDER BY nope)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unused window with an unknown qualifier",
            sql: "SELECT amount FROM orders WINDOW w AS (PARTITION BY zz.amount)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unused window whose key is a subquery reading an unknown column",
            sql: "SELECT amount FROM orders WINDOW w AS (ORDER BY (SELECT max(nope_in) FROM customers))",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a used window with an unknown order key",
            sql: "SELECT sum(amount) OVER w AS x FROM orders WINDOW w AS (ORDER BY nope)",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'orders'", 65)],
        },
        QueryFindingsTestCase {
            description: "a window named in another case, which DuckDB resolves to it",
            sql: "SELECT sum(amount) OVER W AS x FROM orders WINDOW w AS (PARTITION BY nope)",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'orders'", 69)],
        },
        QueryFindingsTestCase {
            description: "a used window extending an unknown window",
            sql: "SELECT sum(amount) OVER w2 AS x FROM orders WINDOW w AS (ORDER BY id), w2 AS (zz ORDER BY id)",
            expected_findings: &[("E232", "Unknown named window 'zz'", 78)],
        },
        QueryFindingsTestCase {
            description: "an unknown window two steps along the used window's chain",
            sql: "SELECT sum(amount) OVER w3 AS x FROM orders WINDOW w2 AS (zz ORDER BY id), w3 AS (w2)",
            expected_findings: &[("E232", "Unknown named window 'zz'", 58)],
        },
        QueryFindingsTestCase {
            description: "an unused window extending an unknown window",
            sql: "SELECT amount FROM orders WINDOW w2 AS (zz ORDER BY id)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unknown column in a used window's frame offset",
            sql: "SELECT sum(amount) OVER w AS x FROM orders WINDOW w AS (ORDER BY id ROWS BETWEEN nope PRECEDING AND CURRENT ROW)",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'orders'", 81)],
        },
        QueryFindingsTestCase {
            description: "the same offset written inline",
            sql: "SELECT sum(amount) OVER (ORDER BY id ROWS BETWEEN nope PRECEDING AND CURRENT ROW) AS x FROM orders",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'orders'", 50)],
        },
        QueryFindingsTestCase {
            description: "an unknown qualifier in a used window's end offset",
            sql: "SELECT sum(amount) OVER w AS x FROM orders WINDOW w AS (ORDER BY id ROWS BETWEEN 1 PRECEDING AND zz.id FOLLOWING)",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'zz' referenced by column 'id'",
                97,
            )],
        },
        QueryFindingsTestCase {
            description: "a used window ordered by its own projection's alias, as inline (2.0: Binder Error)",
            sql: "SELECT sum(amount) OVER w AS x FROM orders WINDOW w AS (ORDER BY x)",
            expected_findings: &[("E201", "Unknown column 'x' in table 'orders'", 65)],
        },
        QueryFindingsTestCase {
            description: "a window shared by two projections, ordered by one's alias",
            sql: "SELECT sum(amount) OVER w AS x, avg(amount) OVER w AS y FROM orders WINDOW w AS (ORDER BY y)",
            expected_findings: &[("E201", "Unknown column 'y' in table 'orders'", 90)],
        },
        QueryFindingsTestCase {
            description: "an unknown column in a window shared by two projections is reported once",
            sql: "SELECT sum(amount) OVER w AS x, avg(amount) OVER w AS y FROM orders WINDOW w AS (ORDER BY nope)",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'orders'", 90)],
        },
        QueryFindingsTestCase {
            description: "a window that the used window extends",
            sql: "SELECT sum(amount) OVER w2 AS x FROM orders WINDOW w AS (PARTITION BY nope), w2 AS (w ORDER BY id)",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'orders'", 70)],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            duckdb_parser_findings(test_case.sql),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_comma_after_a_joined_item_when_resolving_names_then_the_join_reads_only_its_own_items() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "a USING key the left of its join lacks, a later comma item offering it",
            sql: "SELECT * FROM customers a JOIN orders b USING (status), orders c",
            expected_findings: &[(
                "E201",
                "JOIN USING column 'status' must exist on both sides",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a USING key both sides of its join offer, before a comma item",
            sql: "SELECT * FROM orders a JOIN orders b USING (status), customers c",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading a USING key only a later join merges (2.0: column not found)",
            sql: "SELECT 1 FROM exports a JOIN exports b ON id IS NOT NULL JOIN orders c ON true JOIN customers d USING (id)",
            expected_findings: &[(
                "E201",
                "Unknown column 'id' (not found in any referenced table)",
                42,
            )],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading a key a later join widens, beside an item offering the name (2.0: accepted)",
            sql: "SELECT 1 FROM orders x JOIN (orders a JOIN customers b USING (id)) ON true JOIN exports c ON id IS NOT NULL JOIN customers d USING (id)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading a USING key a later join merges again (2.0: accepted)",
            sql: "SELECT 1 FROM orders a JOIN customers b USING (id) JOIN exports c ON id IS NOT NULL JOIN customers d USING (id)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading a later comma group's item (2.0: table not found)",
            sql: "SELECT 1 FROM orders a JOIN customers c ON b.id = c.id, customers b",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'b' referenced by column 'id'",
                43,
            )],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading a later item of its own join chain (2.0: table not found)",
            sql: "SELECT 1 FROM orders a JOIN customers b ON c.id = a.id JOIN customers c ON true",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'c' referenced by column 'id'",
                43,
            )],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading an earlier comma group's item (2.0: accepted)",
            sql: "SELECT 1 FROM orders a, customers b JOIN customers c ON a.id = c.id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading an earlier comma group's column (2.0: accepted)",
            sql: "SELECT 1 FROM orders a, customers b JOIN customers c ON customer_id = c.id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a parenthesised join's ON condition reading an earlier comma item (2.0: accepted)",
            sql: "SELECT 1 FROM orders a, (customers b JOIN customers c ON a.id = c.id)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unqualified USING key beside a later item's column of its name, which DuckDB binds",
            sql: "SELECT id FROM orders a JOIN customers b USING (id), exports c CROSS JOIN customers d",
            expected_findings: &[],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            duckdb_parser_findings(test_case.sql),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_natural_join_when_resolving_names_then_sides_sharing_no_column_are_refused() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "a NATURAL join of tables sharing no column (2.0: no columns found to join on)",
            sql: "SELECT * FROM orders NATURAL JOIN shop.products",
            expected_findings: &[("E201", "NATURAL JOIN has no column both sides offer", 39)],
        },
        QueryFindingsTestCase {
            description: "a NATURAL LEFT join sharing no column",
            sql: "SELECT * FROM customers NATURAL LEFT JOIN exports",
            expected_findings: &[("E201", "NATURAL JOIN has no column both sides offer", 42)],
        },
        QueryFindingsTestCase {
            description: "a NATURAL join whose comma neighbour, not its left item, shares a column",
            sql: "SELECT * FROM customers c, shop.products p NATURAL JOIN orders o",
            expected_findings: &[("E201", "NATURAL JOIN has no column both sides offer", 56)],
        },
        QueryFindingsTestCase {
            description: "a NATURAL join of a derived table sharing no column",
            sql: "SELECT * FROM orders NATURAL JOIN (SELECT 1 AS z) s",
            expected_findings: &[("E201", "NATURAL JOIN has no column both sides offer", 34)],
        },
        QueryFindingsTestCase {
            description: "a second NATURAL join whose right shares no column with the joined left",
            sql: "SELECT * FROM orders o NATURAL JOIN customers c NATURAL JOIN exports e",
            expected_findings: &[("E201", "NATURAL JOIN has no column both sides offer", 61)],
        },
        QueryFindingsTestCase {
            description: "a NATURAL join of tables sharing a column",
            sql: "SELECT * FROM orders NATURAL JOIN customers",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a NATURAL join sharing a column spelled in another case",
            sql: "SELECT * FROM orders NATURAL JOIN (SELECT 1 AS ID) s",
            expected_findings: &[],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            duckdb_parser_findings(test_case.sql),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_joined_and_comma_items_when_expanding_a_star_then_the_columns_follow_the_written_order() {
    let test_cases = [
        StarOrderTestCase {
            description: "the joined item's columns come before the comma item's",
            sql: "SELECT * FROM orders a JOIN customers b ON a.id = b.id, exports c",
            expected_names: &[
                "id",
                "customer_id",
                "amount",
                "items",
                "status",
                "id",
                "name",
                "country",
                "listingId",
                "listing_status",
            ],
        },
        StarOrderTestCase {
            description: "a nested USING key once, though the inner join merges it again",
            sql: "SELECT * FROM customers a JOIN (customers b JOIN customers c USING (id)) USING (id)",
            expected_names: &[
                "id", "name", "country", "name", "country", "name", "country",
            ],
        },
        StarOrderTestCase {
            description: "a nested USING key once under a RIGHT JOIN",
            sql: "SELECT * FROM customers a RIGHT JOIN (customers b JOIN customers c USING (id)) USING (id)",
            expected_names: &[
                "id", "name", "country", "name", "country", "name", "country",
            ],
        },
        StarOrderTestCase {
            description: "a nested NATURAL key once",
            sql: "SELECT * FROM orders a NATURAL JOIN (customers b NATURAL JOIN customers c)",
            expected_names: &[
                "id",
                "customer_id",
                "amount",
                "items",
                "status",
                "name",
                "country",
            ],
        },
        StarOrderTestCase {
            description: "the same USING key in two comma groups, once in each",
            sql: "SELECT * FROM customers a JOIN customers b USING (id), customers c JOIN customers d USING (id)",
            expected_names: &[
                "id", "name", "country", "name", "country", "id", "name", "country", "name",
                "country",
            ],
        },
        StarOrderTestCase {
            description: "a USING key once, first in its own join, before the comma item",
            sql: "SELECT * FROM orders a JOIN customers b USING (id), exports c",
            expected_names: &[
                "id",
                "customer_id",
                "amount",
                "items",
                "status",
                "name",
                "country",
                "listingId",
                "listing_status",
            ],
        },
    ];
    let schema = duckdb_shop_schema();
    for test_case in test_cases {
        let statement = sqlbabel_syntax_duckdb::parse_strict(test_case.sql)
            .unwrap_or_else(|failure| panic!("{}: {failure:?}", test_case.description))
            .statements
            .remove(0);
        let context = LineageContext {
            profile: &DUCKDB,
            schema: &schema,
            sql: Some(test_case.sql),
        };
        let names: Vec<String> = statement_lineage(&statement, context)
            .outputs
            .into_iter()
            .map(|output| output.name)
            .collect();
        assert_eq!(names, test_case.expected_names, "{}", test_case.description);
    }
}

use sqlbabel_syntax::Dialect;

use crate::dialects::constants::POSTGRES;
use crate::lineage::_helpers::findings::statement::statement_findings;
use crate::lineage::models::LineageContext;
use crate::lineage::tests::helpers::{duckdb_shop_schema, found_findings, owned_findings};
use crate::lineage::tests::test_types::QueryFindingsTestCase;

#[test]
fn given_a_postgres_relation_with_a_finding_when_resolving_names_then_only_its_follow_ons_are_dropped()
 {
    let test_cases = [
        QueryFindingsTestCase {
            description: "a name read through a star of a faulted CTE is a follow-on of the root finding",
            sql: "WITH kept AS (SELECT customer_id_missing FROM orders), again AS (SELECT * FROM kept) \
                  SELECT customer_id FROM again",
            expected_findings: &[(
                "E201",
                "Unknown column 'customer_id_missing' in table 'orders'",
                21,
            )],
        },
        QueryFindingsTestCase {
            description: "the root finding and a finding independent of the faulted CTE both appear",
            sql: "WITH kept AS (SELECT customer_id_missing FROM orders), again AS (SELECT * FROM kept) \
                  SELECT a.customer_id, c.nam FROM again a, customers c",
            expected_findings: &[
                ("E201", "Unknown column 'nam' in table 'customers'", 109),
                (
                    "E201",
                    "Unknown column 'customer_id_missing' in table 'orders'",
                    21,
                ),
            ],
        },
        QueryFindingsTestCase {
            description: "a name read from a derived table with a finding is a follow-on of the root finding",
            sql: "SELECT d.customer_id FROM (SELECT customer_id_missing FROM orders) d",
            expected_findings: &[(
                "E201",
                "Unknown column 'customer_id_missing' in table 'orders'",
                34,
            )],
        },
        QueryFindingsTestCase {
            description: "a derived table reading a faulted CTE is faulted; an independent error still appears",
            sql: "WITH kept AS (SELECT customer_id_missing FROM orders) \
                  SELECT d.customer_id, c.nam FROM (SELECT * FROM kept) d, customers c",
            expected_findings: &[
                ("E201", "Unknown column 'nam' in table 'customers'", 78),
                (
                    "E201",
                    "Unknown column 'customer_id_missing' in table 'orders'",
                    21,
                ),
            ],
        },
        QueryFindingsTestCase {
            description: "a derived table without a finding still has its unknown columns found",
            sql: "SELECT d.nope FROM (SELECT customer_id FROM orders) d",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'd'", 9)],
        },
        QueryFindingsTestCase {
            description: "a CTE without a finding still has its unknown columns found",
            sql: "WITH kept AS (SELECT customer_id FROM orders) SELECT k.nope FROM kept k",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'kept'", 55)],
        },
    ];
    let schema = duckdb_shop_schema();
    for test_case in test_cases {
        assert_eq!(
            found_findings(test_case.sql, (Dialect::PostgreSQL, &POSTGRES, &schema)),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_from_items_that_read_each_other_when_resolving_names_then_each_reads_only_the_items_before_it()
 {
    // Each verdict is PostgreSQL 18.6's: only a LATERAL item reads the items before it.
    let test_cases = [
        QueryFindingsTestCase {
            description: "a comma-joined LATERAL whose nested derived table reads the item before it",
            sql: "SELECT k.n FROM orders AS p, \
                  LATERAL (SELECT f.u AS n FROM (SELECT p.items AS u) AS f) AS k",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "the same body under CROSS JOIN LATERAL",
            sql: "SELECT k.n FROM orders AS p \
                  CROSS JOIN LATERAL (SELECT f.u AS n FROM (SELECT p.items AS u) AS f) AS k",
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
            description: "a derived table without LATERAL reading the item before it",
            sql: "SELECT k.n FROM orders AS p, (SELECT p.items AS n) AS k",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'p' referenced by column 'items'",
                37,
            )],
        },
        QueryFindingsTestCase {
            description: "a derived table nested in one without LATERAL reading the item before it",
            sql: "SELECT k.n FROM orders AS p CROSS JOIN (SELECT f.u AS n FROM (SELECT p.id AS u) AS f) AS k",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'p' referenced by column 'id'",
                69,
            )],
        },
    ];
    let schema = duckdb_shop_schema();
    for test_case in test_cases {
        let statement = sqlbabel_syntax_postgres::parse_strict(test_case.sql)
            .unwrap_or_else(|failure| panic!("{}: {failure:?}", test_case.description))
            .statements
            .remove(0);
        let context = LineageContext {
            profile: &POSTGRES,
            schema: &schema,
            sql: Some(test_case.sql),
        };
        let native: Vec<(&'static str, String, usize)> = statement_findings(&statement, context)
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
            found_findings(test_case.sql, (Dialect::PostgreSQL, &POSTGRES, &schema)),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
        assert_eq!(
            native,
            owned_findings(test_case.expected_findings),
            "{}, PostgreSQL's parser",
            test_case.description
        );
    }
}

#[test]
fn given_a_join_in_parentheses_when_resolving_names_then_its_conditions_and_items_are_checked() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "an unknown column in a parenthesised join's ON",
            sql: "SELECT o.id FROM (orders o JOIN customers c ON o.nope = c.id)",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'orders'", 49)],
        },
        QueryFindingsTestCase {
            description: "a USING key one side lacks",
            sql: "SELECT o.id FROM (orders o JOIN customers c USING (nope))",
            expected_findings: &[(
                "E201",
                "JOIN USING column 'nope' must exist on both sides",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a scalar subquery of two columns in a parenthesised join's ON",
            sql: "SELECT o.id FROM (orders o JOIN customers c ON o.id = (SELECT id, name FROM customers))",
            expected_findings: &[("E216", "Scalar subquery must return one column", 47)],
        },
        QueryFindingsTestCase {
            description: "an alias inside the parentheses repeated after them",
            sql: "SELECT o.id FROM (orders o JOIN customers c ON true) JOIN customers c ON true",
            expected_findings: &[("E233", "Duplicate table alias 'c'", 0)],
        },
        QueryFindingsTestCase {
            description: "a derived table in a parenthesised join joined to an earlier table",
            sql: "SELECT o.id FROM customers c2 JOIN (orders o JOIN (SELECT nope FROM customers) d \
                  ON o.id = d.nope) ON c2.id = o.id",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'customers'", 58)],
        },
        QueryFindingsTestCase {
            description: "a LATERAL item reading the table before it inside the parentheses",
            sql: "SELECT l.n FROM (orders o JOIN LATERAL (SELECT o.id AS n) l ON true)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a derived table without LATERAL reading the table before it inside the parentheses",
            sql: "SELECT l.n FROM (orders o JOIN (SELECT o.id AS n) l ON true)",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'o' referenced by column 'id'",
                39,
            )],
        },
        QueryFindingsTestCase {
            description: "USING inside the parentheses, its left side only the tables there",
            sql: "SELECT y.id FROM orders JOIN (customers JOIN orders y USING (customer_id)) ON true",
            expected_findings: &[(
                "E201",
                "JOIN USING column 'customer_id' must exist on both sides",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "USING after the parentheses, its right side every table there",
            sql: "SELECT y.id FROM orders JOIN (customers JOIN orders y ON true) USING (customer_id)",
            expected_findings: &[],
        },
    ];
    let schema = duckdb_shop_schema();
    for test_case in test_cases {
        let statement = sqlbabel_syntax_postgres::parse_strict(test_case.sql)
            .unwrap_or_else(|failure| panic!("{}: {failure:?}", test_case.description))
            .statements
            .remove(0);
        let context = LineageContext {
            profile: &POSTGRES,
            schema: &schema,
            sql: Some(test_case.sql),
        };
        let native: Vec<(&'static str, String, usize)> = statement_findings(&statement, context)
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
            found_findings(test_case.sql, (Dialect::PostgreSQL, &POSTGRES, &schema)),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
        assert_eq!(
            native,
            owned_findings(test_case.expected_findings),
            "{}, PostgreSQL's parser",
            test_case.description
        );
    }
}

#[test]
fn given_a_named_window_when_resolving_names_then_its_keys_read_the_input_columns() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "known partition and order keys",
            sql: "SELECT sum(amount) OVER w AS x FROM orders WINDOW w AS (PARTITION BY customer_id ORDER BY id)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unknown order key",
            sql: "SELECT sum(amount) OVER w AS x FROM orders WINDOW w AS (ORDER BY nope)",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'orders'", 65)],
        },
        QueryFindingsTestCase {
            description: "an unknown partition key",
            sql: "SELECT sum(amount) OVER w AS x FROM orders WINDOW w AS (PARTITION BY nope)",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'orders'", 69)],
        },
        QueryFindingsTestCase {
            description: "an output alias, which a window definition does not read",
            sql: "SELECT amount AS q, sum(amount) OVER w AS x FROM orders WINDOW w AS (ORDER BY q)",
            expected_findings: &[("E201", "Unknown column 'q' in table 'orders'", 78)],
        },
        QueryFindingsTestCase {
            description: "a quoted window name keeps its case, so W is not w (18.6: 42704)",
            sql: "SELECT sum(amount) OVER \"W\" AS x FROM orders WINDOW w AS (ORDER BY id)",
            expected_findings: &[("E232", "Unknown named window 'W'", 11)],
        },
        QueryFindingsTestCase {
            description: "a quoted window name read by the same quoted name",
            sql: "SELECT sum(amount) OVER \"W\" AS x FROM orders WINDOW \"W\" AS (ORDER BY id)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unquoted name folds to the quoted lower-case window",
            sql: "SELECT sum(amount) OVER (W ORDER BY id) AS x FROM orders WINDOW \"w\" AS (PARTITION BY nope)",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'orders'", 85)],
        },
    ];
    let schema = duckdb_shop_schema();
    for test_case in test_cases {
        let statement = sqlbabel_syntax_postgres::parse_strict(test_case.sql)
            .unwrap_or_else(|failure| panic!("{}: {failure:?}", test_case.description))
            .statements
            .remove(0);
        let context = LineageContext {
            profile: &POSTGRES,
            schema: &schema,
            sql: Some(test_case.sql),
        };
        let native: Vec<(&'static str, String, usize)> = statement_findings(&statement, context)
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
            found_findings(test_case.sql, (Dialect::PostgreSQL, &POSTGRES, &schema)),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
        assert_eq!(
            native,
            owned_findings(test_case.expected_findings),
            "{}, PostgreSQL's parser",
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
            description: "an ON condition reading a USING key only a later join merges (18: column does not exist)",
            sql: "SELECT 1 FROM exports a JOIN exports b ON id IS NOT NULL JOIN orders c ON true JOIN customers d USING (id)",
            expected_findings: &[(
                "E201",
                "Unknown column 'id' (not found in any referenced table)",
                42,
            )],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading a key a later join widens past an item offering the name (18: ambiguous)",
            sql: "SELECT 1 FROM orders x JOIN (orders a JOIN customers b USING (id)) ON true JOIN exports c ON id IS NOT NULL JOIN customers d USING (id)",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'id' found in 3 referenced tables",
                93,
            )],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading a USING key a later join merges again (18: accepted)",
            sql: "SELECT 1 FROM orders a JOIN customers b USING (id) JOIN exports c ON id IS NOT NULL JOIN customers d USING (id)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading a NATURAL key a later join merges again (18: accepted)",
            sql: "SELECT 1 FROM orders a NATURAL JOIN customers b JOIN exports c ON id IS NOT NULL NATURAL JOIN customers d",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading an earlier comma group's item (18: invalid reference)",
            sql: "SELECT 1 FROM orders a, customers b JOIN customers c ON a.id = c.id",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'a' referenced by column 'id'",
                56,
            )],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading an earlier comma group's column (18: cannot be referenced)",
            sql: "SELECT 1 FROM orders a, customers b JOIN customers c ON customer_id = c.id",
            expected_findings: &[(
                "E201",
                "Unknown column 'customer_id' (not found in any referenced table)",
                56,
            )],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading a later comma group's item (18: missing FROM entry)",
            sql: "SELECT 1 FROM orders a JOIN customers c ON b.id = c.id, customers b",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'b' referenced by column 'id'",
                43,
            )],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading a later item of its own join chain (18: missing FROM entry)",
            sql: "SELECT 1 FROM orders a JOIN customers b ON c.id = a.id JOIN customers c ON true",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'c' referenced by column 'id'",
                43,
            )],
        },
        QueryFindingsTestCase {
            description: "a parenthesised join's ON condition reading an earlier comma item (18: invalid reference)",
            sql: "SELECT 1 FROM orders a, (customers b JOIN customers c ON a.id = c.id)",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'a' referenced by column 'id'",
                57,
            )],
        },
        QueryFindingsTestCase {
            description: "a subquery in an ON condition reading an earlier comma group's item (18: invalid reference)",
            sql: "SELECT 1 FROM orders a, customers b JOIN customers c ON (SELECT a.id) = c.id",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'a' referenced by column 'id'",
                64,
            )],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading its own comma group (18: accepted)",
            sql: "SELECT 1 FROM orders a, customers b JOIN customers c ON b.id = c.id",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an ON condition reading its group's merged key, an earlier group offering the name (18: accepted)",
            sql: "SELECT 1 FROM customers a, customers b JOIN customers c USING (name) JOIN orders d ON name = d.status",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a USING key read unqualified beside a comma item offering it (18: ambiguous)",
            sql: "SELECT id FROM orders a JOIN customers b USING (id), customers c",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'id' found in 3 referenced tables",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a USING key read unqualified beside a later ON join offering it (18: ambiguous)",
            sql: "SELECT id FROM orders a JOIN customers b USING (id) JOIN customers c ON c.id = a.id",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'id' found in 3 referenced tables",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a USING key read unqualified beside an earlier comma item offering it (18: ambiguous)",
            sql: "SELECT id FROM orders a, customers b JOIN customers c USING (id)",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'id' found in 3 referenced tables",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a NATURAL key read unqualified beside a comma item offering it (18: ambiguous)",
            sql: "SELECT id FROM orders a NATURAL JOIN customers b, customers c",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'id' found in 3 referenced tables",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a USING key of a parenthesised join beside a later item offering it (18: ambiguous)",
            sql: "SELECT id FROM (orders a JOIN customers b USING (id)) JOIN customers c ON true",
            expected_findings: &[(
                "E221",
                "Ambiguous unqualified column 'id' found in 3 referenced tables",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a USING key a later USING join merges again (18: accepted)",
            sql: "SELECT id FROM orders a JOIN customers b USING (id) JOIN customers c USING (id)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a USING key outer joins merge again (18: accepted)",
            sql: "SELECT id FROM orders a LEFT JOIN customers b USING (id) RIGHT JOIN customers c USING (id)",
            expected_findings: &[],
        },
    ];
    let schema = duckdb_shop_schema();
    for test_case in test_cases {
        let statement = sqlbabel_syntax_postgres::parse_strict(test_case.sql)
            .unwrap_or_else(|failure| panic!("{}: {failure:?}", test_case.description))
            .statements
            .remove(0);
        let context = LineageContext {
            profile: &POSTGRES,
            schema: &schema,
            sql: Some(test_case.sql),
        };
        let native: Vec<(&'static str, String, usize)> = statement_findings(&statement, context)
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
            native,
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

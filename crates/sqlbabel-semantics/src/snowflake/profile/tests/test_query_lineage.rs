use sqlbabel_parse::parse_statements_with;
use sqlbabel_syntax::{CallMode, Dialect, ParseOptions};

use crate::dialects::constants::SNOWFLAKE;
use crate::lineage::main::query_lineage::query_lineage;
use crate::lineage::main::statement_lineage::statement_lineage;
use crate::lineage::main::statement_lineage_and_findings::statement_lineage_and_findings;
use crate::lineage::main::statement_name_findings::statement_name_findings;
use crate::lineage::models::{LineageContext, TransformKind};
use crate::lineage::tests::helpers::{shop_schema, typed_shop_schema};
use crate::lineage::tests::test_types::{QueryLineageTestCase, TypedShopSchema};
use crate::snowflake::profile::tests::test_types::{AliasReadTestCase, ResolvedReadTestCase};

#[test]
fn given_a_query_when_tracing_lineage_then_each_output_names_its_sources_and_transform() {
    let test_cases = [
        QueryLineageTestCase {
            description: "a qualified column is direct and an arithmetic one an expression",
            sql: "SELECT o.id, amount * 2 AS doubled FROM orders o",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[
                ("id", TransformKind::Direct, &["ORDERS.ID"]),
                ("doubled", TransformKind::Expression, &["ORDERS.AMOUNT"]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a star in a CTE carries the schema's columns to a cast outside",
            sql: "WITH c AS (SELECT * FROM orders) SELECT id::INT AS id FROM c",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[("id", TransformKind::Cast, &["ORDERS.ID"])],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "aggregates are aggregations, COUNT(*) without sources",
            sql: "SELECT customer_id, SUM(amount) AS total, COUNT(*) AS n FROM orders GROUP BY 1",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[
                (
                    "customer_id",
                    TransformKind::Direct,
                    &["ORDERS.CUSTOMER_ID"],
                ),
                ("total", TransformKind::Aggregation, &["ORDERS.AMOUNT"]),
                ("n", TransformKind::Aggregation, &[]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a relation the schema does not know offers any column by its written name",
            sql: "SELECT ticket_id FROM support.tickets",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[(
                "ticket_id",
                TransformKind::Direct,
                &["SUPPORT.TICKETS.ticket_id"],
            )],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a union output reads every branch's column at its position, an expression of several",
            sql: "SELECT id FROM orders UNION ALL SELECT sku FROM shop.products",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[(
                "id",
                TransformKind::Expression,
                &["ORDERS.ID", "SHOP.PRODUCTS.SKU"],
            )],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "an unqualified column resolves to the joined relation that has it",
            sql: "SELECT name, o.id FROM orders o JOIN customers c ON c.id = o.customer_id",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[
                ("name", TransformKind::Direct, &["CUSTOMERS.NAME"]),
                ("id", TransformKind::Direct, &["ORDERS.ID"]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a FLATTEN column derives from the flattened input",
            sql: "SELECT f.value:sku::VARCHAR AS sku FROM orders, LATERAL FLATTEN(input => orders.items) f",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[("sku", TransformKind::Expression, &["ORDERS.ITEMS"])],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a correlated scalar subquery reads what its output reads",
            sql: "SELECT id, (SELECT MAX(amount) FROM orders o2 WHERE o2.customer_id = c.id) AS top \
                  FROM customers c",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[
                ("id", TransformKind::Direct, &["CUSTOMERS.ID"]),
                ("top", TransformKind::Aggregation, &["ORDERS.AMOUNT"]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a union by name matches columns by name, not position",
            sql: "SELECT id, status FROM orders UNION ALL BY NAME SELECT country AS status, id FROM customers",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[
                (
                    "id",
                    TransformKind::Expression,
                    &["CUSTOMERS.ID", "ORDERS.ID"],
                ),
                (
                    "status",
                    TransformKind::Expression,
                    &["CUSTOMERS.COUNTRY", "ORDERS.STATUS"],
                ),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a window value reads its partition and order columns too",
            sql: "SELECT ROW_NUMBER() OVER (PARTITION BY customer_id ORDER BY amount) AS rank_in_customer, \
                  SUM(amount) OVER (PARTITION BY customer_id) AS customer_total FROM orders",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[
                (
                    "rank_in_customer",
                    TransformKind::Expression,
                    &["ORDERS.AMOUNT", "ORDERS.CUSTOMER_ID"],
                ),
                (
                    "customer_total",
                    TransformKind::Aggregation,
                    &["ORDERS.AMOUNT", "ORDERS.CUSTOMER_ID"],
                ),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a cast of COUNT(*) stays an aggregation",
            sql: "SELECT COUNT(*)::INT AS n FROM orders",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[("n", TransformKind::Aggregation, &[])],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a PIVOT passes other columns through and aggregates into each value",
            sql: "SELECT p.customer_id, p.open_amount FROM (SELECT customer_id, status, amount FROM orders) \
                  PIVOT (SUM(amount) FOR status IN ('open', 'shipped')) AS p(customer_id, open_amount, shipped_amount)",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[
                (
                    "customer_id",
                    TransformKind::Direct,
                    &["ORDERS.CUSTOMER_ID"],
                ),
                (
                    "open_amount",
                    TransformKind::Aggregation,
                    &["ORDERS.AMOUNT"],
                ),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a comment before a projection does not hide it",
            sql: "WITH c AS (SELECT id FROM orders) SELECT\n  -- keys\n  id\nFROM c",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[("id", TransformKind::Direct, &["ORDERS.ID"])],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a star read as a value reads every column it selects",
            sql: "SELECT OBJECT_CONSTRUCT(c.* EXCLUDE (country)) AS payload FROM customers c",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[(
                "payload",
                TransformKind::Expression,
                &["CUSTOMERS.ID", "CUSTOMERS.NAME"],
            )],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a comment between union branches does not hide them",
            sql: "SELECT id FROM orders UNION ALL SELECT id FROM customers\n-- products\nUNION ALL SELECT sku FROM shop.products",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[(
                "id",
                TransformKind::Expression,
                &["CUSTOMERS.ID", "ORDERS.ID", "SHOP.PRODUCTS.SKU"],
            )],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "SPLIT_TO_TABLE columns derive from the split text",
            sql: "SELECT s.value AS tag, s.index AS position FROM orders, LATERAL SPLIT_TO_TABLE(orders.status, ',') AS s",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[
                ("tag", TransformKind::Expression, &["ORDERS.STATUS"]),
                ("position", TransformKind::Expression, &["ORDERS.STATUS"]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a user table function's columns come from the function",
            sql: "SELECT r.ticket_id FROM TABLE(support_tickets_for(1)) AS r",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[(
                "ticket_id",
                TransformKind::Direct,
                &["SUPPORT_TICKETS_FOR.ticket_id"],
            )],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a quoted stored column matches only its exact quoted spelling; a column the relation lacks is still read from it",
            sql: "SELECT e.\"listingId\" AS listing, e.listingid AS unmatched, e.listing_status FROM exports e",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[
                ("listing", TransformKind::Direct, &["EXPORTS.listingId"]),
                ("unmatched", TransformKind::Direct, &["EXPORTS.listingid"]),
                (
                    "listing_status",
                    TransformKind::Direct,
                    &["EXPORTS.LISTING_STATUS"],
                ),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "EXCEPT outputs carry only the left branch's values",
            sql: "SELECT id FROM orders EXCEPT SELECT id FROM customers",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[("id", TransformKind::Direct, &["ORDERS.ID"])],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "UNPIVOT passes other columns through and its value reads every unpivoted one",
            sql: "SELECT u.id, u.field, u.reading FROM customers UNPIVOT (reading FOR field IN (name, country)) AS u",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[
                ("id", TransformKind::Direct, &["CUSTOMERS.ID"]),
                ("field", TransformKind::Constant, &[]),
                (
                    "reading",
                    TransformKind::Expression,
                    &["CUSTOMERS.COUNTRY", "CUSTOMERS.NAME"],
                ),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a PIVOT over ANY values has columns not known by name",
            sql: "SELECT * FROM (SELECT customer_id, status, amount FROM orders) PIVOT (SUM(amount) FOR status IN (ANY ORDER BY status))",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[(
                "customer_id",
                TransformKind::Direct,
                &["ORDERS.CUSTOMER_ID"],
            )],
            expected_open_star: true,
        },
        QueryLineageTestCase {
            description: "a pivoted column is named by its value exactly, quotes included",
            sql: "SELECT p.\"'open'\" AS open_amount FROM (SELECT customer_id, status, amount FROM orders) \
                  PIVOT (SUM(amount) FOR status IN ('open')) AS p",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[(
                "open_amount",
                TransformKind::Aggregation,
                &["ORDERS.AMOUNT"],
            )],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a literal is a constant",
            sql: "SELECT 1 AS one",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[("one", TransformKind::Constant, &[])],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a star expands the schema's columns less EXCLUDE, with RENAME",
            sql: "SELECT * EXCLUDE (country) RENAME (name AS customer_name) FROM customers",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[
                ("ID", TransformKind::Direct, &["CUSTOMERS.ID"]),
                ("customer_name", TransformKind::Direct, &["CUSTOMERS.NAME"]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a star over an unknown relation is left open",
            sql: "SELECT * FROM support.tickets",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[],
            expected_open_star: true,
        },
        QueryLineageTestCase {
            description: "a select alias read by a later projection keeps its lineage",
            sql: "SELECT amount * 2 AS doubled, doubled + 1 AS next FROM orders",
            dialect: Dialect::Snowflake,
            profile: &SNOWFLAKE,
            expected_outputs: &[
                ("doubled", TransformKind::Expression, &["ORDERS.AMOUNT"]),
                ("next", TransformKind::Expression, &["ORDERS.AMOUNT"]),
            ],
            expected_open_star: false,
        },
    ];
    let schema = shop_schema();
    for test_case in test_cases {
        let context = LineageContext {
            profile: test_case.profile,
            schema: &schema,
            sql: None,
        };
        let lineage = query_lineage(
            test_case.sql,
            test_case.dialect,
            &ParseOptions::default(),
            context,
        )
        .unwrap_or_else(|error| panic!("{}: {error}", test_case.description));
        let outputs: Vec<(String, TransformKind, Vec<String>)> = lineage
            .outputs
            .iter()
            .map(|output| {
                (
                    output.name.clone(),
                    output.kind,
                    output
                        .sources
                        .iter()
                        .map(|source| format!("{}.{}", source.relation, source.column))
                        .collect(),
                )
            })
            .collect();
        let expected: Vec<(String, TransformKind, Vec<String>)> = test_case
            .expected_outputs
            .iter()
            .map(|(name, kind, sources)| {
                (
                    (*name).to_owned(),
                    *kind,
                    sources.iter().map(|source| (*source).to_owned()).collect(),
                )
            })
            .collect();
        assert_eq!(outputs, expected, "{}", test_case.description);
        assert_eq!(
            lineage.open_star, test_case.expected_open_star,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_column_its_relation_lacks_when_tracing_lineage_then_one_stored_relation_is_read_untraced()
 {
    let test_cases = [
        ResolvedReadTestCase {
            description: "a qualified column a stored relation lacks",
            sql: "SELECT o.qty FROM orders o",
            expected_sources: &["ORDERS.qty"],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "a qualified column of a derived table it lacks",
            sql: "SELECT d.qty FROM (SELECT id FROM orders) d",
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "an unqualified column the one stored relation lacks",
            sql: "SELECT qty FROM orders",
            expected_sources: &["ORDERS.qty"],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "an unqualified column two stored relations lack",
            sql: "SELECT qty FROM orders, orders AS other",
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "a qualified column a stored relation has",
            sql: "SELECT o.id FROM orders o",
            expected_sources: &["ORDERS.ID"],
            expected_resolved: true,
        },
    ];
    let schema = shop_schema();
    for test_case in test_cases {
        let context = LineageContext {
            profile: &SNOWFLAKE,
            schema: &schema,
            sql: None,
        };
        let lineage = query_lineage(
            test_case.sql,
            Dialect::Snowflake,
            &ParseOptions::default(),
            context,
        )
        .unwrap_or_else(|error| panic!("{}: {error:?}", test_case.description));
        let output = &lineage.outputs[0];
        let sources: Vec<String> = output
            .sources
            .iter()
            .map(|source| format!("{}.{}", source.relation, source.column))
            .collect();
        assert_eq!(
            (sources, output.resolved),
            (
                test_case
                    .expected_sources
                    .iter()
                    .map(|source| (*source).to_owned())
                    .collect::<Vec<String>>(),
                test_case.expected_resolved
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_dotted_name_of_three_parts_when_tracing_lineage_then_it_reads_a_column_of_the_table_its_prefix_names()
 {
    let test_cases = [
        ResolvedReadTestCase {
            description: "the schema-qualified table wins over an alias of the same name, as Snowflake reads no struct field by a dot",
            sql: "SELECT shop.products.sku FROM shop.products, orders AS shop",
            expected_sources: &["SHOP.PRODUCTS.SKU"],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "unresolved when no table in scope has the prefix, rather than a field of the alias's column",
            sql: "SELECT o.status.x FROM orders AS o",
            expected_sources: &[],
            expected_resolved: false,
        },
    ];
    let schema = shop_schema();
    for test_case in test_cases {
        let context = LineageContext {
            profile: &SNOWFLAKE,
            schema: &schema,
            sql: None,
        };
        let lineage = query_lineage(
            test_case.sql,
            Dialect::Snowflake,
            &ParseOptions::default(),
            context,
        )
        .unwrap_or_else(|error| panic!("{}: {error:?}", test_case.description));
        let output = &lineage.outputs[0];
        let sources: Vec<String> = output
            .sources
            .iter()
            .map(|source| format!("{}.{}", source.relation, source.column))
            .collect();
        assert_eq!(
            (sources, output.resolved),
            (
                test_case
                    .expected_sources
                    .iter()
                    .map(|source| (*source).to_owned())
                    .collect::<Vec<String>>(),
                test_case.expected_resolved
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_select_aliases_read_in_later_clauses_and_nested_levels_when_analysing_together_then_lineage_and_findings_match_separate_runs()
 {
    let test_cases = [
        AliasReadTestCase {
            description: "WHERE reads a projection's alias",
            sql: "SELECT amount * 2 AS doubled FROM orders WHERE doubled > 10",
            expected_sources: &[("doubled", &["ORDERS.AMOUNT"])],
            expected_findings: &[],
        },
        AliasReadTestCase {
            description: "GROUP BY and HAVING read aliases",
            sql: "SELECT status AS s, COUNT(*) AS n FROM orders GROUP BY s HAVING n > 1",
            expected_sources: &[("s", &["ORDERS.STATUS"]), ("n", &[])],
            expected_findings: &[],
        },
        AliasReadTestCase {
            description: "QUALIFY reads a window's alias",
            sql: "SELECT id, ROW_NUMBER() OVER (ORDER BY amount) AS rn FROM orders QUALIFY rn = 1",
            expected_sources: &[("id", &["ORDERS.ID"]), ("rn", &["ORDERS.AMOUNT"])],
            expected_findings: &[],
        },
        AliasReadTestCase {
            description: "an unknown column beside an alias read in one expression",
            sql: "SELECT amount AS total, total + missing_col AS bad FROM orders",
            expected_sources: &[
                ("total", &["ORDERS.AMOUNT"]),
                ("bad", &["ORDERS.AMOUNT", "ORDERS.missing_col"]),
            ],
            expected_findings: &["E201 missing_col"],
        },
        AliasReadTestCase {
            description: "aliases read twice in one expression and again in the next",
            sql: "SELECT amount AS a, a + a AS b, b * a AS c FROM orders",
            expected_sources: &[
                ("a", &["ORDERS.AMOUNT"]),
                ("b", &["ORDERS.AMOUNT"]),
                ("c", &["ORDERS.AMOUNT"]),
            ],
            expected_findings: &[],
        },
        AliasReadTestCase {
            description: "an alias spelled like a column of a nested level, read in WHERE; the nested level reads its own column",
            sql: "SELECT status AS name, name || '!' AS shout, (SELECT name FROM customers LIMIT 1) AS customer_name FROM orders WHERE shout <> name",
            expected_sources: &[
                ("name", &["ORDERS.STATUS"]),
                ("shout", &["ORDERS.STATUS"]),
                ("customer_name", &["CUSTOMERS.NAME"]),
            ],
            expected_findings: &[],
        },
        AliasReadTestCase {
            description: "a CASE whose scalar subquery reads the enclosing alias, beside an unknown column",
            sql: "SELECT amount AS v, CASE WHEN v > 1 THEN (SELECT v + c.id FROM customers AS c LIMIT 1) ELSE nope END AS w FROM orders",
            expected_sources: &[
                ("v", &["ORDERS.AMOUNT"]),
                ("w", &["CUSTOMERS.ID", "ORDERS.AMOUNT", "ORDERS.nope"]),
            ],
            expected_findings: &["E201 nope"],
        },
        AliasReadTestCase {
            description: "an alias a source column shadows at its own level and two levels down",
            sql: "SELECT name AS id, (SELECT (SELECT id + 1 FROM orders WHERE customer_id = c.id LIMIT 1)) AS nested_id, id AS outer_id FROM customers AS c",
            expected_sources: &[
                ("id", &["CUSTOMERS.NAME"]),
                ("nested_id", &["ORDERS.ID"]),
                ("outer_id", &["CUSTOMERS.ID"]),
            ],
            expected_findings: &[],
        },
        AliasReadTestCase {
            description: "an alias a source column shadows inside a CTE, read again from a scalar subquery",
            sql: "WITH t AS (SELECT amount AS customer_id, customer_id + 1 AS bumped FROM orders WHERE customer_id > 0) SELECT bumped, (SELECT bumped + id FROM customers LIMIT 1) AS mixed FROM t",
            expected_sources: &[
                ("bumped", &["ORDERS.CUSTOMER_ID"]),
                ("mixed", &["CUSTOMERS.ID", "ORDERS.CUSTOMER_ID"]),
            ],
            expected_findings: &[],
        },
    ];
    let schema: TypedShopSchema = typed_shop_schema();
    for test_case in test_cases {
        let statement = parse_statements_with(
            test_case.sql,
            Dialect::Snowflake,
            &ParseOptions::default(),
            CallMode::FaithfulLocated,
        )
        .unwrap_or_else(|error| panic!("{}: {error}", test_case.description))
        .remove(0);
        let context = LineageContext {
            profile: &SNOWFLAKE,
            schema: &schema,
            sql: Some(test_case.sql),
        };
        let separate = (
            statement_lineage(&statement, context),
            statement_name_findings(&statement, context),
        );
        let together = statement_lineage_and_findings(&statement, context);
        assert_eq!(together, separate, "{}", test_case.description);
        let sources: Vec<(String, Vec<String>)> = together
            .0
            .outputs
            .iter()
            .map(|output| {
                (
                    output.name.clone(),
                    output
                        .sources
                        .iter()
                        .map(|source| format!("{}.{}", source.relation, source.column))
                        .collect(),
                )
            })
            .collect();
        let expected_sources: Vec<(String, Vec<String>)> = test_case
            .expected_sources
            .iter()
            .map(|(name, columns)| {
                (
                    (*name).to_owned(),
                    columns.iter().map(|column| (*column).to_owned()).collect(),
                )
            })
            .collect();
        let findings: Vec<String> = together
            .1
            .iter()
            .map(|finding| format!("{} {}", finding.code, finding.written))
            .collect();
        assert_eq!(
            (sources, findings),
            (
                expected_sources,
                test_case
                    .expected_findings
                    .iter()
                    .map(|finding| (*finding).to_owned())
                    .collect()
            ),
            "{}",
            test_case.description
        );
    }
}

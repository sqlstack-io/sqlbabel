use crate::bigquery::profile::tests::helpers::bigquery_lineage;
use crate::bigquery::profile::tests::helpers::typed_bigquery_shop_schema;
use crate::bigquery::profile::tests::test_types::BigqueryLineageTestCase;
use crate::lineage::models::TransformKind;
use crate::lineage::tests::helpers::written;

/// Graph queries are opaque: what they return is untraced, never read from nothing.
#[test]
fn given_a_graph_query_when_tracing_lineage_then_its_values_are_untraced() {
    let test_cases = [
        BigqueryLineageTestCase {
            description: "a star over GRAPH_TABLE leaves its unknown columns out",
            sql: "SELECT * FROM GRAPH_TABLE(g1 MATCH (n) COLUMNS (n.id AS x, n.name AS y))",
            expected_outputs: &[],
            expected_open_star: true,
            expected_row_sources: &[],
            expected_rows_resolved: true,
        },
        BigqueryLineageTestCase {
            description: "a GRAPH_TABLE column is untraced and a join on it decides rows untraced",
            sql: "SELECT t.x, o.status FROM GRAPH_TABLE(g1 MATCH (n) COLUMNS (n.id AS x)) AS t JOIN orders AS o ON o.id = t.x",
            expected_outputs: &[
                ("x", TransformKind::Constant, &[], false),
                ("status", TransformKind::Direct, &["orders.status"], true),
            ],
            expected_open_star: false,
            expected_row_sources: &["orders.id"],
            expected_rows_resolved: false,
        },
        BigqueryLineageTestCase {
            description: "a graph subquery's value is untraced, and so are the rows a graph decides",
            sql: "SELECT id, ARRAY { GRAPH g1 MATCH (n) RETURN n.id } AS v FROM orders WHERE EXISTS { GRAPH g1 MATCH (n) RETURN n }",
            expected_outputs: &[
                ("id", TransformKind::Direct, &["orders.id"], true),
                ("v", TransformKind::Constant, &[], false),
            ],
            expected_open_star: false,
            expected_row_sources: &[],
            expected_rows_resolved: false,
        },
        BigqueryLineageTestCase {
            description: "a GRAPH statement's outputs are unknown",
            sql: "GRAPH g1 MATCH (n) RETURN n.id AS x",
            expected_outputs: &[],
            expected_open_star: true,
            expected_row_sources: &[],
            expected_rows_resolved: true,
        },
    ];
    let schema = typed_bigquery_shop_schema();
    for test_case in test_cases {
        let lineage = bigquery_lineage(test_case.sql, &schema);
        let outputs: Vec<(String, TransformKind, Vec<String>, bool)> = lineage
            .outputs
            .iter()
            .map(|output| {
                (
                    output.name.clone(),
                    output.kind,
                    output.sources.iter().map(written).collect(),
                    output.resolved,
                )
            })
            .collect();
        let expected: Vec<(String, TransformKind, Vec<String>, bool)> = test_case
            .expected_outputs
            .iter()
            .map(|(name, kind, sources, resolved)| {
                (
                    (*name).to_owned(),
                    *kind,
                    sources.iter().map(|source| (*source).to_owned()).collect(),
                    *resolved,
                )
            })
            .collect();
        let rows: Vec<String> = lineage.row_sources.iter().map(written).collect();
        assert_eq!(outputs, expected, "{}", test_case.description);
        assert_eq!(
            (lineage.open_star, rows, lineage.rows_resolved),
            (
                test_case.expected_open_star,
                test_case
                    .expected_row_sources
                    .iter()
                    .map(|source| (*source).to_owned())
                    .collect(),
                test_case.expected_rows_resolved
            ),
            "{}",
            test_case.description
        );
    }
}

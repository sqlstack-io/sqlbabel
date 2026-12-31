use crate::duckdb::profile::tests::test_types::{
    AliasReadTestCase, ExpansionTestCase, ResolvedReadTestCase, SingleAnalysisTestCase,
};

use crate::lineage::main::statement_lineage::statement_lineage;
use std::collections::HashMap;

use crate::lineage::tests::helpers::{typed_column, typed_duckdb_shop_schema};
use crate::lineage::tests::test_types::TypedShopSchema;

use sqlbabel_parse::parse_statements_with;
use sqlbabel_syntax::{CallMode, Dialect, ParseOptions};

use crate::dialects::constants::DUCKDB;
use crate::lineage::_helpers::tracing::reuse::work_done;
use crate::lineage::main::query_lineage::query_lineage;
use crate::lineage::main::statement_lineage_and_findings::statement_lineage_and_findings;
use crate::lineage::main::statement_name_findings::statement_name_findings;
use crate::lineage::models::{LineageContext, TransformKind};
use crate::lineage::tests::helpers::shop_schema;
use crate::lineage::tests::test_types::QueryLineageTestCase;

#[test]
fn given_a_query_when_tracing_lineage_then_each_output_names_its_sources_and_transform() {
    let test_cases = [
        QueryLineageTestCase {
            description: "a derived table without LATERAL reads the item before it, as DuckDB runs it",
            sql: "SELECT k.n FROM orders AS p, (SELECT p.status AS n) AS k",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[("n", TransformKind::Direct, &["orders.status"])],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "DuckDB names a pivoted column by its value's text, without quotes",
            sql: "SELECT * FROM (SELECT customer_id, status, amount FROM orders) PIVOT (SUM(amount) FOR status IN ('open', 'shipped'))",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[
                (
                    "customer_id",
                    TransformKind::Direct,
                    &["orders.customer_id"],
                ),
                ("open", TransformKind::Aggregation, &["orders.amount"]),
                ("shipped", TransformKind::Aggregation, &["orders.amount"]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a DuckDB PIVOT with GROUP BY passes only the grouped columns through",
            sql: "SELECT * FROM (SELECT id, customer_id, status, amount FROM orders) \
                  PIVOT (SUM(amount) FOR status IN ('open') GROUP BY customer_id)",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[
                (
                    "customer_id",
                    TransformKind::Direct,
                    &["orders.customer_id"],
                ),
                ("open", TransformKind::Aggregation, &["orders.amount"]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a DuckDB PIVOT statement keeps its GROUP BY columns; its pivoted ones are unnamed",
            sql: "PIVOT (SELECT id, customer_id, status, amount FROM orders) ON status USING SUM(amount) \
                  GROUP BY customer_id",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[(
                "customer_id",
                TransformKind::Direct,
                &["orders.customer_id"],
            )],
            expected_open_star: true,
        },
        QueryLineageTestCase {
            description: "DuckDB names VALUES columns col0 onwards and ignores case",
            sql: "SELECT v.col0 AS first, id FROM (VALUES (1)) v, ORDERS",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[
                ("first", TransformKind::Constant, &[]),
                ("id", TransformKind::Direct, &["ORDERS.ID"]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a three-part name reads the longest relation prefix in scope, as DuckDB's binder does, not the alias",
            sql: "SELECT shop.products.sku FROM shop.products, orders AS shop",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[("sku", TransformKind::Direct, &["shop.products.sku"])],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "DuckDB names an unaliased number by its text",
            sql: "SELECT 1, id FROM ORDERS",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[
                ("1", TransformKind::Constant, &[]),
                ("id", TransformKind::Direct, &["ORDERS.ID"]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a struct opens into fields even when UNNEST has an alias",
            sql: "SELECT UNNEST({'a': 1, 'b': 2}) AS opened",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[
                ("a", TransformKind::Constant, &[]),
                ("b", TransformKind::Constant, &[]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "an unaliased struct opens into its fields in declaration order",
            sql: "SELECT UNNEST({'a': 1, 'b': 2})",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[
                ("a", TransformKind::Constant, &[]),
                ("b", TransformKind::Constant, &[]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "each field retains its own source between neighboring outputs",
            sql: "SELECT id, UNNEST({'Z': status, 'a': amount}), customer_id FROM orders",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[
                ("id", TransformKind::Direct, &["orders.id"]),
                ("Z", TransformKind::Direct, &["orders.status"]),
                ("a", TransformKind::Direct, &["orders.amount"]),
                (
                    "customer_id",
                    TransformKind::Direct,
                    &["orders.customer_id"],
                ),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "COLUMNS(*) projects the columns offered by a CTE",
            sql: "WITH pair AS (SELECT 1 AS a, 2 AS b) SELECT COLUMNS(*) FROM pair",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[
                ("a", TransformKind::Constant, &[]),
                ("b", TransformKind::Constant, &[]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a CTE preserves the fields of a literal struct",
            sql: "WITH t AS (SELECT {'a': 1, 'b': 2} AS items) SELECT UNNEST(items) AS opened FROM t",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[
                ("a", TransformKind::Constant, &[]),
                ("b", TransformKind::Constant, &[]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "an untyped CTE field leaves the entire expansion open",
            sql: "WITH t AS (SELECT {'a': 1, 'b': col} AS items FROM untyped) SELECT UNNEST(items) AS opened FROM t",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[],
            expected_open_star: true,
        },
        QueryLineageTestCase {
            description: "COLUMNS(*) leaves an unknown input open",
            sql: "SELECT COLUMNS(*) FROM missing_table",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[],
            expected_open_star: true,
        },
        QueryLineageTestCase {
            description: "COLUMNS(*) does not invent a name for an unnamed scalar",
            sql: "WITH pair AS (SELECT 1::INT, 2 AS b) SELECT COLUMNS(*) FROM pair",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[("b", TransformKind::Constant, &[])],
            expected_open_star: true,
        },
        QueryLineageTestCase {
            description: "list UNNEST still produces one aliased column",
            sql: "SELECT UNNEST([1, 2]) AS item",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[("item", TransformKind::Constant, &[])],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "positional CTE aliases still name scalar outputs",
            sql: "WITH pair(x, y) AS (SELECT amount::INT, id FROM orders) SELECT * FROM pair",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[
                ("x", TransformKind::Cast, &["orders.amount"]),
                ("y", TransformKind::Direct, &["orders.id"]),
            ],
            expected_open_star: false,
        },
        QueryLineageTestCase {
            description: "a scalar cast keeps its unmodeled name and position",
            sql: "SELECT amount::INT FROM orders",
            dialect: Dialect::DuckDB,
            profile: &DUCKDB,
            expected_outputs: &[("", TransformKind::Cast, &["orders.amount"])],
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
fn given_duckdb_expansions_when_tracing_outputs_then_only_known_positions_are_named() {
    let test_cases = [
        ExpansionTestCase {
            description: "a typed list produces one output",
            sql: "SELECT UNNEST(ls) AS item FROM src",
            expected_outputs: &[("item", true, &["ls"])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "a list literal through a CTE produces one output",
            sql: "WITH t AS (SELECT [1,2] ls) SELECT UNNEST(ls) AS item FROM t",
            expected_outputs: &[("item", true, &[])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "a range produces one output",
            sql: "SELECT UNNEST(range(3)) AS item",
            expected_outputs: &[("item", true, &[])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "concatenated lists produce one output",
            sql: "SELECT UNNEST([1,2] || [3]) AS item",
            expected_outputs: &[("item", true, &[])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "an untyped column retains its alias",
            sql: "SELECT UNNEST(col) AS item FROM untyped",
            expected_outputs: &[("item", true, &["col"])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "an untyped column through a CTE retains its alias",
            sql: "WITH t AS (SELECT col FROM untyped) SELECT UNNEST(col) AS item FROM t",
            expected_outputs: &[("item", true, &["col"])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "a declared struct is not one aliased output",
            sql: "SELECT UNNEST(st) AS item FROM src",
            expected_outputs: &[("z", true, &["st"]), ("a", true, &["st"])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "an unknown nested field leaves even known siblings open",
            sql: "SELECT UNNEST(st) AS item FROM incomplete",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "recursive struct expansion does not claim the alias",
            sql: "SELECT UNNEST({'s': {'a': 1, 'b': 2}}, recursive := true) AS opened",
            expected_outputs: &[("a", true, &[]), ("b", true, &[])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "a recursive struct with an untyped child stays open",
            sql: "SELECT UNNEST({'s': {'a': 1, 'b': col}}, recursive := true) AS opened FROM untyped",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "depth-limited struct expansion does not claim an unnamed output",
            sql: "SELECT UNNEST({'s': {'a': 1, 'b': 2}}, max_depth := 2)",
            expected_outputs: &[("a", true, &[]), ("b", true, &[])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "a depth-limited struct with a computed child stays open",
            sql: "SELECT UNNEST({'s': {'a': 1, 'b': 2 + 3}}, max_depth := 2)",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "a computed constant behind a CTE alias is not a literal field",
            sql: "WITH q AS (SELECT 1+2 AS i), t AS (SELECT {'a': i, 'b': 1} AS st FROM q) SELECT UNNEST(st) FROM t",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "recursive list expansion follows field order",
            sql: "SELECT UNNEST([{'v': 1, 'u': 2}], recursive := true) AS elem",
            expected_outputs: &[("v", true, &[]), ("u", true, &[])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "an unknown list element prevents recursive expansion",
            sql: "SELECT UNNEST([{'v': 1, 'u': col}], recursive := true) FROM untyped",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "one level of a list of structs returns a single struct",
            sql: "SELECT UNNEST(items) AS elem FROM upstream",
            expected_outputs: &[("elem", true, &["items"])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "a subquery retains the list element fields at depth two",
            sql: "SELECT UNNEST(items, max_depth := 2) FROM (SELECT items FROM upstream) t",
            expected_outputs: &[("v", true, &["items"]), ("u", true, &["items"])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "an untyped CTE list field prevents expansion",
            sql: "WITH t AS (SELECT [{'a': col}] AS items FROM untyped) SELECT UNNEST(items, recursive := true) FROM t",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "duplicate struct keys do not produce duplicate outputs",
            sql: "SELECT UNNEST({'a': 1, 'a': 2})",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "an alias over multiple selected columns is not a single output",
            sql: "SELECT COLUMNS(*) AS opened FROM src",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "a pattern leaves the selection open",
            sql: "SELECT COLUMNS('^i') FROM src",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "a lambda leaves the selection open",
            sql: "SELECT COLUMNS(lambda c: c != 'id') FROM src",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "parentheses preserve star selection",
            sql: "SELECT (COLUMNS(*)) FROM src",
            expected_outputs: &[
                ("st", true, &["st"]),
                ("id", true, &["id"]),
                ("amount", true, &["amount"]),
                ("ls", true, &["ls"]),
            ],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "the first positional alias reads the first struct field",
            sql: "WITH t(x,y,z) AS (SELECT UNNEST(st), id FROM src) SELECT x FROM t",
            expected_outputs: &[("x", true, &["st"])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "an unknown width cannot move id into the first slot",
            sql: "WITH t(x,y,z) AS (SELECT UNNEST(st), id FROM incomplete) SELECT x FROM t",
            expected_outputs: &[("x", false, &[])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "an unnamed scalar still occupies its position under COLUMNS",
            sql: "WITH t(x,y,z) AS (SELECT COLUMNS(*) FROM (SELECT amount::INT, id, ls FROM src)) SELECT x FROM t",
            expected_outputs: &[("x", true, &["amount"])],
            expected_open: false,
        },
        ExpansionTestCase {
            description: "a computed field in one branch leaves the list shape open",
            sql: "WITH t AS (SELECT [{'x': 1, 'z': 2}] s UNION ALL SELECT [{'x': 1+2, 'z': 2}] FROM src) SELECT UNNEST(s, recursive := true) AS expanded FROM t",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "an untyped field in one branch leaves the list shape open",
            sql: "WITH t AS (SELECT [{'x': 1, 'z': 2}] s UNION ALL SELECT [{'x': col, 'z': 2}] FROM untyped) SELECT UNNEST(s, recursive := true) AS expanded FROM t",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "reordered list fields do not establish an output order",
            sql: "WITH t AS (SELECT [{'x': 1, 'z': 2}] s UNION ALL SELECT [{'z': 2, 'x': 1}]) SELECT UNNEST(s, recursive := true) AS expanded FROM t",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "an extra list field in a branch leaves the output width open",
            sql: "WITH t AS (SELECT [{'x': 1, 'z': 2}] s UNION ALL SELECT [{'x': 1, 'z': 2, 'y': 3}]) SELECT UNNEST(s, recursive := true) AS expanded FROM t",
            expected_outputs: &[],
            expected_open: true,
        },
        ExpansionTestCase {
            description: "matching branches preserve the list fields in order",
            sql: "WITH t AS (SELECT [{'x': 1, 'z': 2}] s UNION ALL SELECT [{'x': 3, 'z': 4}]) SELECT UNNEST(s, recursive := true) AS expanded FROM t",
            expected_outputs: &[("x", true, &[]), ("z", true, &[])],
            expected_open: false,
        },
    ];
    let schema = TypedShopSchema {
        closed: HashMap::from([
            (
                "incomplete".to_owned(),
                vec![
                    typed_column("st", "STRUCT(z INT, a STRUCT(x UNKNOWN))"),
                    typed_column("id", "INT"),
                ],
            ),
            (
                "upstream".to_owned(),
                vec![typed_column("items", "STRUCT(v INT, u VARCHAR)[]")],
            ),
            (
                "src".to_owned(),
                vec![
                    typed_column("st", "STRUCT(z INT, a INT)"),
                    typed_column("id", "INT"),
                    typed_column("amount", "INT"),
                    typed_column("ls", "INT[]"),
                ],
            ),
        ]),
        ..TypedShopSchema::default()
    };
    for test_case in test_cases {
        let query = query_lineage(
            test_case.sql,
            Dialect::DuckDB,
            &ParseOptions::default(),
            LineageContext {
                profile: &DUCKDB,
                schema: &schema,
                sql: None,
            },
        )
        .unwrap_or_else(|error| panic!("{}: {error}", test_case.description));
        assert_eq!(
            query.open_star, test_case.expected_open,
            "{}",
            test_case.description
        );
        assert_eq!(
            query.outputs.len(),
            test_case.expected_outputs.len(),
            "{}",
            test_case.description
        );
        for (output, (name, resolved, sources)) in
            query.outputs.iter().zip(test_case.expected_outputs)
        {
            let columns: Vec<&str> = output
                .sources
                .iter()
                .map(|source| source.column.as_str())
                .collect();
            assert_eq!(
                (output.name.as_str(), output.resolved, columns.as_slice()),
                (*name, *resolved, *sources),
                "{}",
                test_case.description
            );
        }
    }
}

#[test]
fn given_a_duckdb_value_keyword_beside_an_open_relation_when_tracing_lineage_then_it_reads_no_column()
 {
    let test_cases = [
        ResolvedReadTestCase {
            description: "CURRENT_TIMESTAMP is DuckDB's function, not a column of a star over an open relation",
            sql: "WITH src AS (SELECT * FROM raw_orders) SELECT CURRENT_TIMESTAMP AS loaded_at FROM src",
            expected_sources: &[],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "current_date in lower case is the function too",
            sql: "WITH src AS (SELECT * FROM raw_orders) SELECT current_date AS loaded_on FROM src",
            expected_sources: &[],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "a qualified keyword is a column of the star over the open relation",
            sql: "WITH src AS (SELECT * FROM raw_orders) SELECT src.current_date AS loaded_on FROM src",
            expected_sources: &["raw_orders.current_date"],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "an ordinary name is a column of the star over the open relation",
            sql: "WITH src AS (SELECT * FROM raw_orders) SELECT status FROM src",
            expected_sources: &["raw_orders.status"],
            expected_resolved: true,
        },
    ];
    let mut schema: TypedShopSchema = typed_duckdb_shop_schema();
    schema.open.insert("raw_orders".to_owned(), Vec::new());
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
        let lineage = statement_lineage(&statement, context);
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
fn given_ctes_when_analysing_lineage_and_findings_together_then_the_lineage_reuses_the_resolved_ctes()
 {
    let test_cases = [
        SingleAnalysisTestCase {
            description: "a chain of CTEs read through a join and a union",
            sql: "WITH a AS (SELECT id, amount FROM orders), \
                  b AS (SELECT a.id, a.amount + 1 AS amount FROM a JOIN customers AS c ON c.id = a.id), \
                  u AS (SELECT id, amount FROM a UNION ALL SELECT id, amount FROM b) \
                  SELECT id, SUM(amount) AS total FROM u GROUP BY id",
            expected_outputs: &["id", "total"],
            expected_finding_count: 0,
        },
        SingleAnalysisTestCase {
            description: "a query reading a column its CTE lacks, so there is a finding to keep",
            sql: "WITH a AS (SELECT id, amount FROM orders), \
                  b AS (SELECT a.id, a.amount FROM a JOIN customers AS c ON c.id = a.id) \
                  SELECT id, missing FROM b",
            expected_outputs: &["id", "missing"],
            expected_finding_count: 1,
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
        work_done();
        let findings = statement_name_findings(&statements[0], context);
        let findings_work: usize = work_done();
        let lineage = statement_lineage(&statements[0], context);
        let lineage_work: usize = work_done();
        let together = statement_lineage_and_findings(&statements[0], context);
        let together_work: usize = work_done();
        assert_eq!(together, (lineage, findings), "{}", test_case.description);
        assert_eq!(
            (
                together
                    .0
                    .outputs
                    .iter()
                    .map(|output| output.name.as_str())
                    .collect::<Vec<&str>>(),
                together.1.len()
            ),
            (
                test_case.expected_outputs.to_vec(),
                test_case.expected_finding_count
            ),
            "{}",
            test_case.description
        );
        assert!(
            (together_work - findings_work) * 2 <= lineage_work,
            "{}: lineage alone {lineage_work}, after the findings {}",
            test_case.description,
            together_work - findings_work
        );
    }
}

#[test]
fn given_select_aliases_read_at_several_levels_when_analysing_together_then_lineage_and_findings_match_separate_runs()
 {
    let test_cases = [
        AliasReadTestCase {
            description: "a later projection reads an earlier alias at the top level",
            sql: "SELECT price * 2 AS doubled, doubled + 1 AS again FROM orders",
            expected_sources: &[("doubled", &["orders.price"]), ("again", &["orders.price"])],
            expected_finding_count: 0,
        },
        AliasReadTestCase {
            description: "an alias spelled like a source column, which the source column shadows",
            sql: "SELECT quantity + 1 AS id, id * 2 AS twice FROM orders",
            expected_sources: &[("id", &["orders.quantity"]), ("twice", &["orders.id"])],
            expected_finding_count: 0,
        },
        AliasReadTestCase {
            description: "a text alias read in arithmetic inside a CTE body",
            sql: "WITH c AS (SELECT status AS label, label + 1 AS bumped FROM orders) SELECT bumped FROM c",
            expected_sources: &[("bumped", &["orders.status"])],
            expected_finding_count: 0,
        },
        AliasReadTestCase {
            description: "a scalar subquery reads the enclosing level's alias",
            sql: "SELECT price AS cost, (SELECT cost + c.id FROM customers AS c LIMIT 1) AS nested FROM orders",
            expected_sources: &[
                ("cost", &["orders.price"]),
                ("nested", &["customers.id", "orders.price"]),
            ],
            expected_finding_count: 0,
        },
        AliasReadTestCase {
            description: "a derived table's alias read by its later projection and by the level above",
            sql: "SELECT again FROM (SELECT price AS cost, cost * 2 AS again FROM orders) AS d WHERE again > 1",
            expected_sources: &[("again", &["orders.price"])],
            expected_finding_count: 0,
        },
    ];
    let schema: TypedShopSchema = typed_duckdb_shop_schema();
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
        assert_eq!(
            (sources, together.1.len()),
            (expected_sources, test_case.expected_finding_count),
            "{}: findings {:?}",
            test_case.description,
            together.1
        );
    }
}

#[test]
fn given_union_branches_of_one_type_spelled_two_ways_when_tracing_duckdb_lineage_then_no_cast_is_reported()
 {
    let test_cases = [QueryLineageTestCase {
        description: "INT4 and INTEGER spell one DuckDB type, so the union converts nothing",
        sql: "SELECT id FROM orders UNION ALL SELECT customer_id FROM orders",
        dialect: Dialect::DuckDB,
        profile: &DUCKDB,
        expected_outputs: &[(
            "id",
            TransformKind::Direct,
            &["orders.customer_id", "orders.id"],
        )],
        expected_open_star: false,
    }];
    let schema = TypedShopSchema {
        closed: HashMap::from([(
            "orders".to_owned(),
            vec![
                typed_column("id", "INT4"),
                typed_column("customer_id", "INTEGER"),
            ],
        )]),
        ..TypedShopSchema::default()
    };
    for test_case in test_cases {
        let context = LineageContext {
            profile: test_case.profile,
            schema: &schema,
            sql: None,
        };
        let traced: Vec<(String, TransformKind, Vec<String>)> = query_lineage(
            test_case.sql,
            test_case.dialect,
            &ParseOptions::default(),
            context,
        )
        .unwrap_or_else(|error| panic!("{}: {error}", test_case.description))
        .outputs
        .iter()
        .map(|output| {
            let sources = output.sources.iter();
            (
                output.name.clone(),
                output.kind,
                sources
                    .map(|source| format!("{}.{}", source.relation, source.column))
                    .collect(),
            )
        })
        .collect();
        let traced: Vec<(&str, TransformKind, Vec<&str>)> = traced
            .iter()
            .map(|(name, kind, sources)| {
                (
                    name.as_str(),
                    *kind,
                    sources.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            traced,
            test_case
                .expected_outputs
                .iter()
                .map(|(name, kind, sources)| (*name, *kind, sources.to_vec()))
                .collect::<Vec<_>>(),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_dotted_name_of_three_parts_when_tracing_lineage_then_it_binds_as_duckdbs_binder_does() {
    let test_cases = [
        ResolvedReadTestCase {
            description: "the schema-qualified table wins over an alias whose columns are not known",
            sql: "SELECT shop.products.sku AS v FROM shop.products, orders AS shop",
            expected_sources: &["shop.products.sku"],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "unresolved when the alias reading also names a known column",
            sql: "SELECT shop.status.x AS v FROM shop.status, orders AS shop",
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "an alias's struct column reads its field beside a relation named like the column",
            sql: "SELECT o.status.x AS v FROM shop.status, orders AS o",
            expected_sources: &["orders.status"],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "unresolved when `memory` names the catalog a FROM item omits, as only an in-memory database's catalog is `memory`",
            sql: "SELECT memory.shop.products.sku AS v FROM shop.products",
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "the default schema fills in for a FROM item that omits it",
            sql: "SELECT main.orders.status AS v FROM orders",
            expected_sources: &["orders.status"],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "unresolved when `memory` and `main` name what a FROM item omits, as a file-backed database raises a Binder Error on it",
            sql: "SELECT memory.main.orders.status AS v FROM orders",
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "unresolved when `memory` names the catalog of a table in the default schema",
            sql: "SELECT memory.orders.status AS v FROM orders",
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "the catalog-qualified table resolves when the FROM item names the catalog too",
            sql: "SELECT memory.shop.products.sku AS v FROM memory.shop.products",
            expected_sources: &["memory.shop.products.sku"],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "the catalog and table name a FROM item that writes its catalog and default schema",
            sql: "SELECT memory.orders.status AS v FROM memory.main.orders",
            expected_sources: &["memory.main.orders.status"],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "a correlated subquery reads the catalog and table of the outer FROM item",
            sql: "SELECT (SELECT memory.orders.status) AS v FROM memory.main.orders",
            expected_sources: &["memory.main.orders.status"],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "a file-backed database's catalog and table name a FROM item that writes them",
            sql: "SELECT shop_db.orders.status AS v FROM shop_db.main.orders",
            expected_sources: &["shop_db.main.orders.status"],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "the catalog and table name a FROM item in a schema other than the default",
            sql: "SELECT memory.products.sku AS v FROM memory.shop.products",
            expected_sources: &["memory.shop.products.sku"],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "unresolved when a file-backed database's catalog names the default schema's table",
            sql: "SELECT shop_db.main.orders.status AS v FROM orders",
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "unresolved when a file-backed database's catalog names a table directly",
            sql: "SELECT shop_db.orders.status AS v FROM orders",
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "unresolved beside an alias named like a file catalog, which DuckDB reads as the catalog",
            sql: "SELECT shop_db.main.orders.status AS v FROM orders, customers AS shop_db",
            expected_sources: &["customers.main"],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "unresolved when the leading part is another catalog",
            sql: "SELECT other.shop.products.sku AS v FROM shop.products",
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "unresolved when the default schema stands for a written schema",
            sql: "SELECT main.shop.products.sku AS v FROM shop.products",
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "unresolved when an alias hides the table's name",
            sql: "SELECT main.orders.status AS v FROM orders AS o, customers AS orders",
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "a CTE takes no default schema",
            sql: "WITH orders AS (SELECT 1 AS status) SELECT main.orders.status AS v FROM orders",
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "a table whose catalog joins two parts is not traced",
            sql: r#"SELECT c1 AS v FROM m1."a.b".c1.t1"#,
            expected_sources: &[],
            expected_resolved: false,
        },
        ResolvedReadTestCase {
            description: "a table with a single catalog part still resolves",
            sql: "SELECT c1 AS v FROM m1.c1.t1",
            expected_sources: &["m1.c1.t1.c1"],
            expected_resolved: true,
        },
        ResolvedReadTestCase {
            description: "a field of an alias's struct column when no relation has the prefix",
            sql: "SELECT o.status.x AS v FROM orders AS o",
            expected_sources: &["orders.status"],
            expected_resolved: true,
        },
    ];
    let schema: TypedShopSchema = typed_duckdb_shop_schema();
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
        let lineage = statement_lineage(&statement, context);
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

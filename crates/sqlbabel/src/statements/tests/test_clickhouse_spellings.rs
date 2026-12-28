use crate::statements::_helpers::clickhouse_spellings::clickhouse_token_spellings;
use crate::statements::_helpers::spellings::tree_spellings;
use crate::statements::tests::test_types::SqliteSpellingsTestCase;
use sqlbabel_policy::policy::models::EvidenceDialect;

#[test]
fn given_clickhouse_query_shapes_when_reading_spellings_then_each_keys_its_own_form() {
    use sqlbabel_parse::clickhouse::parse::main::parse::parse;

    let test_cases = [
        SqliteSpellingsTestCase {
            description: "the outer grouping clause is required by its projection",
            sql: "SELECT GROUPING(x1) AS r FROM input GROUP BY x1",
            expected_keys: &["spelling:grouping_call"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "a count does not identify a grouping call",
            sql: "SELECT count() AS r FROM input GROUP BY x1",
            expected_keys: &[],
            expected_absent_keys: &["spelling:grouping_call"],
        },
        SqliteSpellingsTestCase {
            description: "the nested grouping call is unrelated to the outer group",
            sql: "SELECT (SELECT GROUPING(y) FROM t GROUP BY y) FROM input GROUP BY x1",
            expected_keys: &[],
            expected_absent_keys: &["spelling:grouping_call"],
        },
        SqliteSpellingsTestCase {
            description: "the view supplies the outer input",
            sql: "SELECT * FROM view(SELECT 3 AS x)",
            expected_keys: &["node:from", "spelling:view_query"],
            expected_absent_keys: &["spelling:from_subquery"],
        },
        SqliteSpellingsTestCase {
            description: "an outer derived table hides the view",
            sql: "SELECT count() FROM (SELECT * FROM view(SELECT 3 AS x) LIMIT 2)",
            expected_keys: &["spelling:from_subquery"],
            expected_absent_keys: &["spelling:view_query"],
        },
        SqliteSpellingsTestCase {
            description: "a table CTE names a query",
            sql: "WITH q AS (SELECT 1) SELECT * FROM q",
            expected_keys: &["spelling:with_table", "spelling:plain_star"],
            expected_absent_keys: &["spelling:with_scalar"],
        },
        SqliteSpellingsTestCase {
            description: "an exclusion is not a plain star",
            sql: "SELECT * EXCEPT (x) FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:plain_star"],
        },
        SqliteSpellingsTestCase {
            description: "an applied star is not a plain star",
            sql: "SELECT * APPLY(x -> x + 1) FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:plain_star"],
        },
        SqliteSpellingsTestCase {
            description: "a plain star beside an applied star still counts",
            sql: "SELECT *, * APPLY(x -> x + 1) FROM t",
            expected_keys: &["spelling:plain_star"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "a replacement is not a plain star",
            sql: "SELECT * REPLACE (x + 1 AS x) FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:plain_star"],
        },
        SqliteSpellingsTestCase {
            description: "a scalar WITH binds an expression",
            sql: "WITH 3 AS x SELECT x",
            expected_keys: &["spelling:with_scalar"],
            expected_absent_keys: &["spelling:with_table"],
        },
        SqliteSpellingsTestCase {
            description: "comma sources differ from an explicit join",
            sql: "SELECT x FROM a, b",
            expected_keys: &["spelling:from_comma"],
            expected_absent_keys: &["spelling:with_table"],
        },
        SqliteSpellingsTestCase {
            description: "a derived source carries the FROM key",
            sql: "SELECT x FROM (SELECT 1 AS x) AS t",
            expected_keys: &["node:from", "spelling:from_subquery"],
            expected_absent_keys: &["spelling:from_comma"],
        },
        SqliteSpellingsTestCase {
            description: "a scalar subquery does not supply the input relation",
            sql: "SELECT (SELECT 1) FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:from_subquery"],
        },
        SqliteSpellingsTestCase {
            description: "scalar formatting over a different table function",
            sql: "SELECT format('{}', number) FROM numbers(2)",
            expected_keys: &["spelling:format_scalar"],
            expected_absent_keys: &["spelling:format_table"],
        },
        SqliteSpellingsTestCase {
            description: "an aliased format source supplies rows",
            sql: "SELECT * FROM format(CSV, 'x UInt8', '1') AS t",
            expected_keys: &["spelling:format_table"],
            expected_absent_keys: &["spelling:format_scalar"],
        },
        SqliteSpellingsTestCase {
            description: "a framed window over an explicit join",
            sql: "SELECT count() OVER (ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM a JOIN b ON a.x = b.x",
            expected_keys: &["spelling:window_frame"],
            expected_absent_keys: &["spelling:from_comma"],
        },
        SqliteSpellingsTestCase {
            description: "the parameterized spelling preserves the selected alias",
            sql: "SELECT lttb(3)(x, y) FROM a",
            expected_keys: &["spelling:parameterized_lttb"],
            expected_absent_keys: &["spelling:parameterized_largesttrianglethreebuckets"],
        },
    ];
    for test_case in test_cases {
        let parsed = parse(test_case.sql).expect("valid ClickHouse query");
        let keys = tree_spellings(&parsed.statements[0], EvidenceDialect::ClickHouse);
        let present: Vec<&str> = test_case
            .expected_keys
            .iter()
            .chain(test_case.expected_absent_keys)
            .copied()
            .filter(|key| keys.contains(*key))
            .collect();
        assert_eq!(
            present, test_case.expected_keys,
            "{}: {keys:?}",
            test_case.description
        );
    }
}

#[test]
fn given_clickhouse_spellings_the_tree_reads_as_one_when_reading_spellings_then_each_keys_its_own_form()
 {
    let test_cases = [
        SqliteSpellingsTestCase {
            description: "CAST with AS keys the AS spelling",
            sql: "SELECT CAST(x AS Int32) FROM t",
            expected_keys: &["spelling:cast_as"],
            expected_absent_keys: &["spelling:cast_comma"],
        },
        SqliteSpellingsTestCase {
            description: "CAST with a comma keys the comma spelling, not an AS inside a nested call",
            sql: "SELECT CAST(f(CAST(y AS String)), 'Int32') FROM t",
            expected_keys: &["spelling:cast_as", "spelling:cast_comma"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "a tuple element by index after a column keys the dot index",
            sql: "SELECT x.1 FROM t",
            expected_keys: &["spelling:dot_index"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "a qualified column and a decimal are no dot index",
            sql: "SELECT t.x, .5 FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:dot_index"],
        },
        SqliteSpellingsTestCase {
            description: "UNSIGNED after a type name keys the signed alias",
            sql: "SELECT CAST(x AS INT UNSIGNED) FROM t",
            expected_keys: &["spelling:signed_alias"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "a bare SIGNED type after AS is no alias suffix",
            sql: "SELECT CAST(x AS SIGNED) FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:signed_alias"],
        },
        SqliteSpellingsTestCase {
            description: "an empty array keys its own spelling, a filled one does not",
            sql: "SELECT [], [1] FROM t",
            expected_keys: &["spelling:empty_array"],
            expected_absent_keys: &["spelling:json_array_path"],
        },
        SqliteSpellingsTestCase {
            description: "JSON path brackets do not construct an empty array",
            sql: "SELECT c1.a.b [ ] . c FROM t",
            expected_keys: &["spelling:json_array_path"],
            expected_absent_keys: &["spelling:empty_array"],
        },
        SqliteSpellingsTestCase {
            description: "a filled array keys no empty array",
            sql: "SELECT [1], x[1] FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:empty_array"],
        },
        SqliteSpellingsTestCase {
            description: "a comma limit writes the offset first",
            sql: "SELECT x FROM t LIMIT 1, 3",
            expected_keys: &["spelling:limit_comma"],
            expected_absent_keys: &["spelling:limit_offset", "spelling:limit_count"],
        },
        SqliteSpellingsTestCase {
            description: "a count with an explicit offset is not a comma limit",
            sql: "SELECT x FROM t LIMIT 3 OFFSET 1",
            expected_keys: &["spelling:limit_offset"],
            expected_absent_keys: &["spelling:limit_comma", "spelling:limit_count"],
        },
        SqliteSpellingsTestCase {
            description: "a per-group limit is distinct from a global one",
            sql: "SELECT x FROM t LIMIT 2 BY x",
            expected_keys: &["spelling:limit_by"],
            expected_absent_keys: &["spelling:limit_count"],
        },
    ];
    for test_case in test_cases {
        let keys = clickhouse_token_spellings(test_case.sql);
        let present: Vec<&str> = test_case
            .expected_keys
            .iter()
            .chain(test_case.expected_absent_keys)
            .copied()
            .filter(|key| keys.contains(*key))
            .collect();
        assert_eq!(
            present, test_case.expected_keys,
            "{}: {keys:?}",
            test_case.description
        );
    }
}

//! BigQuery keywords written as a table's name, read the way the engine reads them.

use serde_json::Value;
use sqlbabel_syntax::Parsed;

use crate::parse::main::parse_strict::parse_strict;
use crate::parse::tests::test_types::ValueTestCase;

#[test]
fn given_values_as_a_table_name_when_a_bare_alias_or_join_condition_follows_then_it_names_the_table()
 {
    let test_cases = [
        ValueTestCase {
            description: "VALUES before a bare alias names a table, as BigQuery reads it",
            sql: "SELECT v.x FROM values v",
            pointer: "/0/select/from/expressions/0/table/name/name",
            expected_json: "\"values\"",
        },
        ValueTestCase {
            description: "VALUES before AS and an alias names a table, as BigQuery reads it",
            sql: "SELECT v.x FROM values AS v",
            pointer: "/0/select/from/expressions/0/table/name/name",
            expected_json: "\"values\"",
        },
        ValueTestCase {
            description: "VALUES joined before AS, an alias and ON names the joined table",
            sql: "SELECT * FROM a JOIN values AS v ON TRUE",
            pointer: "/0/select/joins/0/this/table/name/name",
            expected_json: "\"values\"",
        },
        ValueTestCase {
            description: "VALUES joined before ON names the joined table",
            sql: "SELECT * FROM a JOIN values ON TRUE",
            pointer: "/0/select/joins/0/this/table/name/name",
            expected_json: "\"values\"",
        },
        ValueTestCase {
            description: "VALUES joined before USING names the joined table",
            sql: "SELECT * FROM a JOIN values USING (x)",
            pointer: "/0/select/joins/0/this/table/name/name",
            expected_json: "\"values\"",
        },
    ];
    for test_case in test_cases {
        let parsed: Parsed = parse_strict(test_case.sql).expect(test_case.description);
        assert!(parsed.gaps.is_empty(), "{}", test_case.description);
        let tree: Value = serde_json::to_value(&parsed.statements).expect(test_case.description);
        assert_eq!(
            tree.pointer(test_case.pointer)
                .map(Value::to_string)
                .as_deref(),
            Some(test_case.expected_json),
            "{}",
            test_case.description
        );
    }
}

//! Trees of BigQuery's EXTRACT: the shared Extract node with its part, source and time zone.

use serde_json::Value;
use sqlbabel_syntax::Parsed;

use crate::parse::main::parse_strict::parse_strict;
use crate::parse::tests::test_types::ValueTestCase;

#[test]
fn given_an_extract_when_parsing_then_the_tree_is_the_shared_extract_node() {
    let test_cases = [
        ValueTestCase {
            description: "EXTRACT is the shared Extract node, its part a field",
            sql: "SELECT EXTRACT(WEEK(SUNDAY) FROM d)",
            pointer: "/0/select/expressions/0/extract/field",
            expected_json: "{\"WeekWithModifier\":\"SUNDAY\"}",
        },
        ValueTestCase {
            description: "EXTRACT keeps its source as the node's operand",
            sql: "SELECT EXTRACT(HOUR FROM ts AT TIME ZONE 'UTC')",
            pointer: "/0/select/expressions/0/extract/this/column/name/name",
            expected_json: "\"ts\"",
        },
        ValueTestCase {
            description: "EXTRACT keeps its AT TIME ZONE as the node's time zone",
            sql: "SELECT EXTRACT(HOUR FROM ts AT TIME ZONE 'UTC')",
            pointer: "/0/select/expressions/0/extract/time_zone/literal/value",
            expected_json: "\"UTC\"",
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

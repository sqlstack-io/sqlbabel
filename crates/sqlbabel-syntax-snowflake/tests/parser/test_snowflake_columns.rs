use serde_json::json;

use crate::helpers::statement_at;
use crate::test_types::ProjectionTestCase;

#[test]
fn given_a_qualified_positional_column_when_parsing_then_its_position_is_structured() {
    let test_cases = [
        ProjectionTestCase {
            description: "a qualified $1 keeps its column number",
            sql: "SELECT v1 . $1 ;",
            pointer: "/0/select/expressions/0/column/position",
            expected_value: json!(1),
        },
        ProjectionTestCase {
            description: "a qualified $12 keeps its table",
            sql: "SELECT v1.$12 FROM t1 v1 ;",
            pointer: "/0/select/expressions/0/column/table/name",
            expected_value: json!("v1"),
        },
        ProjectionTestCase {
            description: "a qualified $12 keeps a column number of more than one digit",
            sql: "SELECT v1.$12 FROM t1 v1 ;",
            pointer: "/0/select/expressions/0/column/position",
            expected_value: json!(12),
        },
        ProjectionTestCase {
            description: "a quoted \"$1\" is a column name, not a position",
            sql: "SELECT v1 . \"$1\" ;",
            pointer: "/0/select/expressions/0/column/position",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a named column has no position",
            sql: "SELECT v1 . c1 ;",
            pointer: "/0/select/expressions/0/column/position",
            expected_value: json!(null),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

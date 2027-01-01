use crate::operations::main::sql::with_names::with_names;
use crate::operations::models::{FloatWidth, Operation, Replaces, WorkedOut};
use crate::tree::models::Node;
use crate::writing::main::write_sql::write_sql;
use crate::writing::models::Piece::{Operand, Sql};
use crate::writing::models::{Recipes, Warehouse};
use crate::writing::tests::helpers::{column, divide, nested};
use crate::writing::tests::test_types::HoldTestCase;

#[test]
fn given_a_recipe_that_repeats_an_operand_when_it_is_a_calculation_then_it_is_written_once() {
    let long = || column("a_column_with_a_long_name");
    let replaced = Node::Operation {
        operation: Operation::FloatReplace {
            width: FloatWidth::Double,
            replaces: Replaces::Nan,
            worked_out: WorkedOut::WhenNeeded,
        },
        operands: vec![divide(long(), column("b")), column("b")],
    };
    let test_cases = [
        HoldTestCase {
            description: "a column is repeated",
            node: divide(long(), column("b")),
            expected_sql: r#""a_column_with_a_long_name"/"b"+"a_column_with_a_long_name""#,
        },
        HoldTestCase {
            description: "a calculation is held",
            node: divide(divide(long(), column("b")), column("b")),
            expected_sql: r#"work_each_out_once(("a_column_with_a_long_name"/"b"+"a_column_with_a_long_name"),"b":l/r+l)"#,
        },
        HoldTestCase {
            description: "a calculation is repeated where holding it is longer",
            node: nested(2),
            expected_sql: r#"("a"/"b"+"a")/"b"+("a"/"b"+"a")"#,
        },
        HoldTestCase {
            description: "a replacement works its second operand out only where needed",
            node: replaced,
            expected_sql: r#"("a_column_with_a_long_name"/"b"+"a_column_with_a_long_name")/"b"+("a_column_with_a_long_name"/"b"+"a_column_with_a_long_name")"#,
        },
    ];
    let recipes = Recipes {
        operation: |_| Some(vec![Operand(0), Sql("/"), Operand(1), Sql("+"), Operand(0)]),
        both_sides: None,
        hold: Some(|_, recipe| {
            let mut pieces = vec![
                Sql("work_each_out_once("),
                Operand(0),
                Sql(","),
                Operand(1),
                Sql(":"),
            ];
            pieces.extend(with_names(recipe, ["l", "r"]));
            pieces.push(Sql(")"));
            Some(pieces)
        }),
    };

    for test_case in test_cases {
        assert_eq!(
            write_sql(&test_case.node, Warehouse::DuckDb, recipes),
            Ok(test_case.expected_sql.to_owned()),
            "{}",
            test_case.description
        );
    }
}

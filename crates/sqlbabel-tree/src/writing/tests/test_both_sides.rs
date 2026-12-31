use crate::operations::models::{FloatWidth, Operation, Replaces, WorkedOut};
use crate::tree::models::{DecimalConstant, Node, Value};
use crate::writing::main::write_sql::write_sql;
use crate::writing::models::Piece::{Operand, Sql};
use crate::writing::models::{Recipes, Warehouse};
use crate::writing::tests::helpers::{column, divide};
use crate::writing::tests::test_types::BothSidesTestCase;

#[test]
fn given_a_divide_that_can_fail_when_the_other_side_could_hide_it_then_both_are_worked_out() {
    let number = |number: i64| Node::Value(Value::Integer(number));
    let zero_point_zero = || {
        Node::Value(Value::Decimal(DecimalConstant {
            unscaled: 0,
            scale: 1,
        }))
    };
    let fails = || divide(column("a"), column("b"));
    let test_cases = [
        BothSidesTestCase {
            description: "a divide on its own",
            node: fails(),
            expected_sql: Ok(r#""a"/"b""#),
        },
        BothSidesTestCase {
            description: "beside a column, on the left",
            node: divide(fails(), column("c")),
            expected_sql: Ok(r#"both(("a"/"b")/"c")"#),
        },
        BothSidesTestCase {
            description: "beside a column, on the right",
            node: divide(column("c"), fails()),
            expected_sql: Ok(r#"both("c"/("a"/"b"))"#),
        },
        BothSidesTestCase {
            description: "beside a written number",
            node: divide(number(100), fails()),
            expected_sql: Ok(r#"100/("a"/"b")"#),
        },
        BothSidesTestCase {
            description: "beside a written zero",
            node: divide(zero_point_zero(), fails()),
            expected_sql: Ok(r#"both(0.0/("a"/"b"))"#),
        },
        BothSidesTestCase {
            description: "beside a number that is worked out",
            node: divide(fails(), divide(number(2), number(2))),
            expected_sql: Ok(r#"both(("a"/"b")/(2/2))"#),
        },
        BothSidesTestCase {
            description: "a written divisor never fails",
            node: divide(divide(column("a"), number(-3)), column("c")),
            expected_sql: Ok(r#"("a"/(-3))/"c""#),
        },
        BothSidesTestCase {
            description: "a written number protects only its own step",
            node: divide(divide(number(100), fails()), column("c")),
            expected_sql: Ok(r#"both((100/("a"/"b"))/"c")"#),
        },
        BothSidesTestCase {
            description: "a replacement runs only where it is needed",
            node: Node::Operation {
                operation: Operation::FloatReplace {
                    width: FloatWidth::Double,
                    replaces: Replaces::Nan,
                    worked_out: WorkedOut::WhenNeeded,
                },
                operands: vec![column("c"), fails()],
            },
            expected_sql: Ok(r#""c"/("a"/"b")"#),
        },
    ];
    let recipes = Recipes {
        operation: |_| Some(vec![Operand(0), Sql("/"), Operand(1)]),
        both_sides: Some(|_, recipe| {
            let mut pieces = vec![Sql("both(")];
            pieces.extend(recipe);
            pieces.push(Sql(")"));
            Some(pieces)
        }),
    };

    for test_case in test_cases {
        assert_eq!(
            write_sql(&test_case.node, Warehouse::DuckDb, recipes),
            test_case.expected_sql.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

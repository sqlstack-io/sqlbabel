use crate::operations::models::{
    DecimalType, FloatWidth, NumberType, OnZero, Operation, Operator, PastType, RemainderFails,
    RemainderSign, Replaces, WholeType, WorkedOut,
};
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
    let whole = |bits: u16| WholeType { bits, signed: true };
    let added = |result: WholeType| Node::Operation {
        operation: Operation::WholeArithmetic {
            operator: Operator::Add,
            left: whole(32),
            right: whole(32),
            result,
            past: PastType::Error,
        },
        operands: vec![column("a"), column("b")],
    };
    let left_over = |dividend: Node, on_zero: OnZero| Node::Operation {
        operation: Operation::Remainder {
            dividend: NumberType::Whole(whole(64)),
            divisor: NumberType::Whole(whole(64)),
            result: NumberType::Whole(whole(64)),
            sign: RemainderSign::Dividend,
            on_zero,
            fails: RemainderFails::Never,
        },
        operands: vec![dividend, column("c")],
    };
    let decimal = NumberType::Decimal(DecimalType {
        precision: 38,
        scale: 0,
    });
    let decimal_divide = |dividend: Node| Node::Operation {
        operation: Operation::WholeDivide {
            dividend: decimal,
            divisor: decimal,
            result: decimal,
            on_zero: OnZero::Null,
        },
        operands: vec![dividend, column("c")],
    };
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
        BothSidesTestCase {
            description: "an add that can be too large, over a zero that becomes NULL",
            node: left_over(added(whole(32)), OnZero::Null),
            expected_sql: Ok(r#"both(("a"/"b")/"c")"#),
        },
        BothSidesTestCase {
            description: "the same add, over a zero that fails anyway",
            node: left_over(added(whole(32)), OnZero::Error),
            expected_sql: Ok(r#"("a"/"b")/"c""#),
        },
        BothSidesTestCase {
            description: "an add whose type holds every answer, over a zero that becomes NULL",
            node: left_over(added(whole(64)), OnZero::Null),
            expected_sql: Ok(r#"("a"/"b")/"c""#),
        },
        BothSidesTestCase {
            description: "decimals only, over a zero that becomes NULL",
            node: decimal_divide(decimal_divide(column("a"))),
            expected_sql: Ok(r#"("a"/"c")/"c""#),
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
        hold: None,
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

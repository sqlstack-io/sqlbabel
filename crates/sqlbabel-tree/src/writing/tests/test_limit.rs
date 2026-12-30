use crate::operations::models::Operation;
use crate::tree::models::{Node, Value};
use crate::writing::errors::Refusal;
use crate::writing::main::write_sql::write_sql;
use crate::writing::models::Piece::{Number, Operand, Sql};
use crate::writing::models::{Piece, Warehouse};
use crate::writing::tests::helpers::{column, divide, nested};
use crate::writing::tests::test_types::LimitTestCase;

const DIVIDE: &str = "exact divide";
// 500 characters, and 500 two-byte characters.
const HALF: &str = "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";
const WIDE_HALF: &str = "éééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééé";

#[test]
fn given_recipes_when_writing_then_each_operation_adds_at_most_the_limit() {
    let long = "n".repeat(2_000);
    let long_length = long.len() + 2;
    let once: fn(Operation) -> Option<Vec<Piece>> =
        |_| Some(vec![Operand(0), Sql("/"), Operand(1)]);
    let repeated: fn(Operation) -> Option<Vec<Piece>> = |_| {
        Some(vec![
            Operand(0),
            Sql("/"),
            Operand(1),
            Sql("+"),
            Operand(0),
            Sql(HALF),
        ])
    };
    let pair = || divide(column("a"), column("b"));
    let test_cases = [
        LimitTestCase {
            description: "exactly 1,000 characters pass",
            recipe: |_| Some(vec![Operand(0), Sql(HALF), Sql(HALF), Operand(1)]),
            node: pair(),
            expected_length: Ok(1_006),
        },
        LimitTestCase {
            description: "1,001 characters are refused",
            recipe: |_| {
                Some(vec![
                    Operand(0),
                    Sql(HALF),
                    Sql(HALF),
                    Number(7),
                    Operand(1),
                ])
            },
            node: pair(),
            expected_length: Err(Refusal::TooLong {
                operation: DIVIDE,
                added: 1_001,
            }),
        },
        LimitTestCase {
            description: "characters count, not bytes",
            recipe: |_| Some(vec![Operand(0), Sql(WIDE_HALF), Sql(WIDE_HALF), Operand(1)]),
            node: pair(),
            expected_length: Ok(1_006),
        },
        LimitTestCase {
            description: "a long operand written once is free",
            recipe: |_| Some(vec![Operand(0), Sql("/"), Operand(1)]),
            node: divide(column(&long), column("b")),
            expected_length: Ok(long_length + 4),
        },
        LimitTestCase {
            description: "a long operand written twice counts once",
            recipe: |_| Some(vec![Operand(0), Sql("/"), Operand(1), Sql("/"), Operand(0)]),
            node: divide(column(&long), column("b")),
            expected_length: Err(Refusal::TooLong {
                operation: DIVIDE,
                added: long_length + 2,
            }),
        },
        LimitTestCase {
            description: "a long operand left out is refused, not taken off the count",
            recipe: |_| Some(vec![Operand(1), Sql(HALF), Sql(HALF), Sql(HALF)]),
            node: divide(column(&long), column("b")),
            expected_length: Err(Refusal::UnusedOperand {
                operation: DIVIDE,
                operand: 0,
            }),
        },
        LimitTestCase {
            description: "parentheses the tree adds count towards the operation",
            recipe: |_| Some(vec![Operand(0), Sql(HALF), Sql(HALF), Operand(1)]),
            node: divide(Node::Value(Value::Integer(-1)), column("b")),
            expected_length: Err(Refusal::TooLong {
                operation: DIVIDE,
                added: 1_002,
            }),
        },
        LimitTestCase {
            description: "an operand the operation lacks",
            recipe: |_| Some(vec![Operand(0), Operand(1), Operand(2)]),
            node: pair(),
            expected_length: Err(Refusal::UnknownOperand { operation: DIVIDE }),
        },
        LimitTestCase {
            description: "no recipe",
            recipe: |_| None,
            node: pair(),
            expected_length: Err(Refusal::NoRecipe { operation: DIVIDE }),
        },
        LimitTestCase {
            description: "two levels add a slash, a name and parentheses to the level below",
            recipe: once,
            node: nested(2),
            expected_length: Ok(13),
        },
        LimitTestCase {
            description: "three levels grow by the same six characters",
            recipe: once,
            node: nested(3),
            expected_length: Ok(19),
        },
        LimitTestCase {
            description: "four levels grow by the same six characters",
            recipe: once,
            node: nested(4),
            expected_length: Ok(25),
        },
        LimitTestCase {
            description: "one level of a repeating recipe fits",
            recipe: repeated,
            node: nested(1),
            expected_length: Ok(511),
        },
        LimitTestCase {
            description: "the second level pastes the first's 513 characters",
            recipe: repeated,
            node: nested(2),
            expected_length: Err(Refusal::TooLong {
                operation: DIVIDE,
                added: 1_017,
            }),
        },
        LimitTestCase {
            description: "three levels are refused at the second",
            recipe: repeated,
            node: nested(3),
            expected_length: Err(Refusal::TooLong {
                operation: DIVIDE,
                added: 1_017,
            }),
        },
        LimitTestCase {
            description: "four levels are refused at the second",
            recipe: repeated,
            node: nested(4),
            expected_length: Err(Refusal::TooLong {
                operation: DIVIDE,
                added: 1_017,
            }),
        },
    ];

    for test_case in test_cases {
        let written = write_sql(&test_case.node, Warehouse::DuckDb, test_case.recipe)
            .map(|sql| sql.chars().count());
        assert_eq!(
            written, test_case.expected_length,
            "{}",
            test_case.description
        );
    }
}

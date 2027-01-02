use sqlbabel_tree::operations::models::{
    DecimalsRule, FloatWidth, Operation, Operator, PastFloat, Rounding, ZeroSign,
};
use sqlbabel_tree::tree::main::shapes::single_round_digits::single_round_digits;
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::main::write::write;
use crate::writers::models::Differences;
use crate::writers::tests::helpers::plain_column;
use crate::writers::tests::test_types::HiddenErrorTestCase;

#[test]
fn given_a_32_bit_rounding_inside_a_sum_when_writing_then_it_returns_to_32_bits_first() {
    let plus = |rounded: Node| Node::Operation {
        operation: Operation::FloatArithmetic {
            operator: Operator::Add,
            width: FloatWidth::Single,
            past: PastFloat::InfinityOrZero,
        },
        operands: vec![rounded, plain_column("b")],
    };
    let own = || Node::Operation {
        operation: Operation::FloatRoundDecimals {
            width: FloatWidth::Single,
            decimals: 2,
            rounding: Rounding::HalfAwayFromZero,
            rule: DecimalsRule::Exact,
            zero: ZeroSign::Kept,
        },
        operands: vec![plain_column("a")],
    };
    let cut = || single_round_digits(plain_column("a"), 2, Rounding::TowardZero, ZeroSign::Kept);
    let test_cases = [
        HiddenErrorTestCase {
            description: "a cast is not left out beside another column",
            node: plus(cut()),
            warehouse: Warehouse::DuckDb,
            expected_sql: "(CAST((CASE WHEN isfinite(((trunc((\"a\" * 1e2))) / 1e2)) THEN ((trunc((\"a\" * 1e2))) / 1e2) ELSE (CAST(\"a\" AS DOUBLE)) END) AS FLOAT)) + \"b\"",
        },
        HiddenErrorTestCase {
            description: "the warehouse's own function answers in 32 bits",
            node: plus(own()),
            warehouse: Warehouse::DuckDb,
            expected_sql: "(round(\"a\", 2)) + \"b\"",
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            write(&test_case.node, test_case.warehouse, Differences::Refused)
                .map(|written| written.sql),
            Ok(test_case.expected_sql.to_owned()),
            "{}",
            test_case.description
        );
    }

    for warehouse in [Warehouse::Snowflake, Warehouse::BigQuery] {
        assert!(
            write(&own(), warehouse, Differences::Allowed).is_err(),
            "{warehouse:?} has no 32-bit numbers, and no difference allows 64-bit ones"
        );
        assert!(
            write(&cut(), warehouse, Differences::Allowed).is_err(),
            "{warehouse:?} has none to return to"
        );
    }
}

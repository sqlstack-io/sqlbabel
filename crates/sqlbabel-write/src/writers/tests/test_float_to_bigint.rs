use sqlbabel_tree::operations::models::{BigintEnds, Operation, Rounding};
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::main::write::write;
use crate::writers::models::Differences;
use crate::writers::tests::helpers::plain_column;
use crate::writers::tests::test_types::HiddenErrorTestCase;

#[test]
fn given_a_number_rounded_into_a_bigint_when_writing_then_its_ends_are_checked_only_where_possible()
{
    let rounded = |ends| Node::Operation {
        operation: Operation::FloatToBigint {
            rounding: Rounding::Down,
            ends,
        },
        operands: vec![plain_column("a")],
    };
    let test_cases = [
        HiddenErrorTestCase {
            description: "PostgreSQL fails past the ends, so they are answered first",
            node: rounded(BigintEnds::Possible),
            warehouse: Warehouse::Postgres,
            expected_sql: "CASE WHEN \"a\" = 'NaN' THEN 0 WHEN \"a\" >= 9223372036854775808 THEN 9223372036854775807 WHEN \"a\" < -9223372036854775808 THEN '-9223372036854775808' ELSE CAST(FLOOR(\"a\") AS bigint) END",
        },
        HiddenErrorTestCase {
            description: "a number that cannot reach them is only cast",
            node: rounded(BigintEnds::Never),
            warehouse: Warehouse::Postgres,
            expected_sql: "CAST(FLOOR(\"a\") AS bigint)",
        },
        HiddenErrorTestCase {
            description: "Databricks stops at the ends itself",
            node: rounded(BigintEnds::Possible),
            warehouse: Warehouse::Databricks,
            expected_sql: "FLOOR(`a`)",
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
}

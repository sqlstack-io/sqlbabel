use crate::analysis::tests::helpers::shop_first_outcome;
use crate::analysis::tests::test_types::FirstValueTestCase;

#[test]
fn given_h3_cells_when_reading_a_disk_then_only_order_free_reads_pass() {
    let test_cases = [
        FirstValueTestCase {
            description: "the first ring around a pentagon has five neighbours and its centre",
            sql: "SELECT ARRAY_SIZE(H3_GRID_DISK(576636674163867647, 1)) AS n",
            expected_outcome: Ok("6"),
        },
        FirstValueTestCase {
            description: "the disk cannot be projected in an unverified order",
            sql: "SELECT H3_GRID_DISK(617700169957507071, 1) AS cells",
            expected_outcome: Err("H3 cell order"),
        },
        FirstValueTestCase {
            description: "a large radius stops before expanding the disk",
            sql: "SELECT ARRAY_SIZE(H3_GRID_DISK(617700169957507071, 3)) AS n",
            expected_outcome: Err("Unproven H3 grid traversal"),
        },
        FirstValueTestCase {
            description: "an invalid cell never silently becomes NULL",
            sql: "SELECT H3_GRID_DISTANCE(0, 617700169957507071) AS steps",
            expected_outcome: Err("Expected a valid H3 cell"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            shop_first_outcome(test_case.sql, test_case.expected_outcome),
            test_case
                .expected_outcome
                .map(str::to_owned)
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

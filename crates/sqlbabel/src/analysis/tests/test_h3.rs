use crate::analysis::tests::helpers::shop_first_outcome;
use crate::analysis::tests::test_types::FirstValueTestCase;

#[test]
fn given_h3_cells_when_reading_sets_then_unverified_order_is_guarded() {
    let test_cases = [
        FirstValueTestCase {
            description: "two native outputs do not imply two inputs",
            sql: "SELECT GET(H3_COMPACT_CELLS(PARSE_JSON('[622203769584648191,622203769584680959,622203769584713727,622203769584746495,622203769584779263,622203769584812031,622203769584844799,622203769586221055]')::ARRAY), 0) AS first_cell",
            expected_outcome: Err("H3 cell order"),
        },
        FirstValueTestCase {
            description: "the same order restriction applies to hexadecimal cells",
            sql: r#"SELECT GET(H3_COMPACT_CELLS_STRINGS(PARSE_JSON('["8a2830828007fff","8a283082800ffff","8a2830828017fff","8a283082801ffff","8a2830828027fff","8a283082802ffff","8a2830828037fff","8a2830828187fff"]')::ARRAY), 0) AS first_cell"#,
            expected_outcome: Err("H3 cell order"),
        },
        FirstValueTestCase {
            description: "two inputs bypass native compaction and preserve their order",
            sql: "SELECT GET(H3_COMPACT_CELLS(PARSE_JSON('[622203769584648191,617700169957507071]')::ARRAY), 0) AS first_cell",
            expected_outcome: Ok("622203769584648191"),
        },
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

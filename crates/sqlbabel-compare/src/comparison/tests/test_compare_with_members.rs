use crate::comparison::models::{MismatchKind, RowOrder};
use crate::comparison::tests::helpers::{column, decimal, int64_lists, members_mismatch, text};
use crate::comparison::tests::test_types::MembersTestCase;

#[test]
fn given_a_member_column_when_comparing_then_each_value_must_be_one_its_own_group_holds() {
    let test_cases = [
        MembersTestCase {
            description: "the replay and the recording may hold different values of one group",
            recorded: vec![
                column("G", "VARCHAR(16777216)", text(&[Some("a")])),
                column("R", "NUMBER(38,0)", decimal(&[Some(2)], 38, 0)),
            ],
            replayed: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", decimal(&[Some(1)], 38, 0)),
            ],
            members: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", int64_lists(&[Some(&[Some(1), Some(2)])])),
            ],
            order: RowOrder::Ordered,
            expected_mismatch: None,
        },
        MembersTestCase {
            description: "a replayed value outside the group fails",
            recorded: vec![
                column("G", "VARCHAR(16777216)", text(&[Some("a")])),
                column("R", "NUMBER(38,0)", decimal(&[Some(2)], 38, 0)),
            ],
            replayed: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", decimal(&[Some(3)], 38, 0)),
            ],
            members: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", int64_lists(&[Some(&[Some(1), Some(2)])])),
            ],
            order: RowOrder::Ordered,
            expected_mismatch: Some(MismatchKind::Value),
        },
        MembersTestCase {
            description: "a recorded value outside the group fails",
            recorded: vec![
                column("G", "VARCHAR(16777216)", text(&[Some("a")])),
                column("R", "NUMBER(38,0)", decimal(&[Some(3)], 38, 0)),
            ],
            replayed: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", decimal(&[Some(1)], 38, 0)),
            ],
            members: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", int64_lists(&[Some(&[Some(1), Some(2)])])),
            ],
            order: RowOrder::Ordered,
            expected_mismatch: Some(MismatchKind::Value),
        },
        MembersTestCase {
            description: "NULL is a member where the group holds it beside a value",
            recorded: vec![
                column("G", "VARCHAR(16777216)", text(&[Some("a")])),
                column("R", "NUMBER(38,0)", decimal(&[None], 38, 0)),
            ],
            replayed: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", decimal(&[Some(1)], 38, 0)),
            ],
            members: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", int64_lists(&[Some(&[None, Some(1)])])),
            ],
            order: RowOrder::Ordered,
            expected_mismatch: None,
        },
        MembersTestCase {
            description: "NULL is no member of a group holding only values",
            recorded: vec![
                column("G", "VARCHAR(16777216)", text(&[Some("a")])),
                column("R", "NUMBER(38,0)", decimal(&[None], 38, 0)),
            ],
            replayed: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", decimal(&[Some(1)], 38, 0)),
            ],
            members: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", int64_lists(&[Some(&[Some(1)])])),
            ],
            order: RowOrder::Ordered,
            expected_mismatch: Some(MismatchKind::Value),
        },
        MembersTestCase {
            description: "a group of no values admits only NULL",
            recorded: vec![
                column("G", "VARCHAR(16777216)", text(&[Some("a")])),
                column("R", "NUMBER(38,0)", decimal(&[None], 38, 0)),
            ],
            replayed: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", decimal(&[Some(0)], 38, 0)),
            ],
            members: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", int64_lists(&[None])),
            ],
            order: RowOrder::Ordered,
            expected_mismatch: Some(MismatchKind::Value),
        },
        MembersTestCase {
            description: "a column outside the member columns still compares exactly",
            recorded: vec![
                column("G", "VARCHAR(16777216)", text(&[Some("b")])),
                column("R", "NUMBER(38,0)", decimal(&[Some(1)], 38, 0)),
            ],
            replayed: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", decimal(&[Some(1)], 38, 0)),
            ],
            members: vec![
                column("g", "", text(&[Some("a")])),
                column("r", "", int64_lists(&[Some(&[Some(1)])])),
            ],
            order: RowOrder::Ordered,
            expected_mismatch: Some(MismatchKind::Value),
        },
        MembersTestCase {
            description: "a bag pairs each row with its own group, whatever their order",
            recorded: vec![
                column("G", "VARCHAR(16777216)", text(&[Some("a"), Some("b")])),
                column("R", "NUMBER(38,0)", decimal(&[Some(1), Some(5)], 38, 0)),
            ],
            replayed: vec![
                column("g", "", text(&[Some("b"), Some("a")])),
                column("r", "", decimal(&[Some(5), Some(2)], 38, 0)),
            ],
            members: vec![
                column("g", "", text(&[Some("a"), Some("b")])),
                column(
                    "r",
                    "",
                    int64_lists(&[Some(&[Some(1), Some(2)]), Some(&[Some(5)])]),
                ),
            ],
            order: RowOrder::Bag,
            expected_mismatch: None,
        },
        MembersTestCase {
            description: "a value of another group fails even where that group holds it",
            recorded: vec![
                column("G", "VARCHAR(16777216)", text(&[Some("a"), Some("b")])),
                column("R", "NUMBER(38,0)", decimal(&[Some(1), Some(5)], 38, 0)),
            ],
            replayed: vec![
                column("g", "", text(&[Some("a"), Some("b")])),
                column("r", "", decimal(&[Some(5), Some(1)], 38, 0)),
            ],
            members: vec![
                column("g", "", text(&[Some("a"), Some("b")])),
                column(
                    "r",
                    "",
                    int64_lists(&[Some(&[Some(1), Some(2)]), Some(&[Some(5)])]),
                ),
            ],
            order: RowOrder::Bag,
            expected_mismatch: Some(MismatchKind::Value),
        },
        MembersTestCase {
            description: "a bag moves an earlier row to place a later one that fits only its group",
            recorded: vec![
                column("G", "VARCHAR(16777216)", text(&[Some("a"), Some("a")])),
                column("R", "NUMBER(38,0)", decimal(&[Some(2), Some(1)], 38, 0)),
            ],
            replayed: vec![
                column("g", "", text(&[Some("a"), Some("a")])),
                column("r", "", decimal(&[Some(2), Some(1)], 38, 0)),
            ],
            members: vec![
                column("g", "", text(&[Some("a"), Some("a")])),
                column(
                    "r",
                    "",
                    int64_lists(&[Some(&[Some(1), Some(2)]), Some(&[Some(2)])]),
                ),
            ],
            order: RowOrder::Bag,
            expected_mismatch: None,
        },
        MembersTestCase {
            description: "ordered rows pair by position",
            recorded: vec![
                column("G", "VARCHAR(16777216)", text(&[Some("b"), Some("a")])),
                column("R", "NUMBER(38,0)", decimal(&[Some(5), Some(1)], 38, 0)),
            ],
            replayed: vec![
                column("g", "", text(&[Some("b"), Some("a")])),
                column("r", "", decimal(&[Some(5), Some(1)], 38, 0)),
            ],
            members: vec![
                column("g", "", text(&[Some("a"), Some("b")])),
                column("r", "", int64_lists(&[Some(&[Some(1)]), Some(&[Some(5)])])),
            ],
            order: RowOrder::Ordered,
            expected_mismatch: Some(MismatchKind::Value),
        },
    ];
    for test_case in &test_cases {
        assert_eq!(
            members_mismatch(test_case),
            test_case.expected_mismatch,
            "{}",
            test_case.description
        );
    }
}

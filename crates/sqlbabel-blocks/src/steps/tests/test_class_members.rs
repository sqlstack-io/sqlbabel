use std::collections::BTreeSet;

use crate::steps::_helpers::proofs::classes::class_members;
use crate::steps::models::WidthThresholds;
use crate::steps::tests::test_types::ClassMembersTestCase;
use crate::steps::types::TypeTuple;

const NONE: WidthThresholds = WidthThresholds {
    precision: &[],
    scale: &[],
};

#[test]
fn given_a_class_when_choosing_its_members_then_take_extremes_each_side_of_a_spanned_width_and_equalities()
 {
    let test_cases = [
        ClassMembersTestCase {
            description: "the nearest tuple on each side of a spanned precision, not just any",
            tuples: vec![(2, 0), (3, 0), (4, 1), (5, 1), (6, 1), (7, 2), (8, 8)],
            widths: WidthThresholds {
                precision: &[4],
                scale: &[],
            },
            expected_members: vec![(2, 0), (4, 1), (5, 1), (8, 8)],
        },
        ClassMembersTestCase {
            description: "a width the class does not span adds nothing",
            tuples: vec![(2, 0), (3, 0), (4, 1), (5, 1), (6, 1), (7, 2), (8, 8)],
            widths: WidthThresholds {
                precision: &[10],
                scale: &[],
            },
            expected_members: vec![(2, 0), (8, 8)],
        },
        ClassMembersTestCase {
            description: "a scale width takes the nearest scale on each side, not the least tuple past it",
            tuples: vec![(10, 8), (11, 15), (12, 9), (14, 10), (20, 12), (38, 20)],
            widths: WidthThresholds {
                precision: &[],
                scale: &[9],
            },
            expected_members: vec![(10, 8), (12, 9), (14, 10), (38, 20)],
        },
        ClassMembersTestCase {
            description: "an equality the class holds gets a member where it holds and one where it fails",
            tuples: vec![(2, 0), (5, 5), (6, 1), (9, 7)],
            widths: NONE,
            expected_members: vec![(2, 0), (5, 5), (9, 7)],
        },
    ];
    for test_case in test_cases {
        let tuples: BTreeSet<TypeTuple> = test_case.tuples.iter().map(|t| vec![*t]).collect();
        let members: Vec<(u8, u8)> = class_members(&tuples, &test_case.widths)
            .into_iter()
            .map(|member| member[0])
            .collect();
        assert_eq!(
            members, test_case.expected_members,
            "{}",
            test_case.description
        );
    }
}

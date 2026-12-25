use crate::steps::main::all_steps::all_steps;
use crate::steps::main::step_classes::step_classes;
use crate::steps::models::WidthThresholds;
use crate::steps::tests::helpers::{split_writer, uniform_writer};
use crate::steps::tests::test_types::StepClassesTestCase;

const WIDTHS: WidthThresholds = WidthThresholds {
    precision: &[18],
    scale: &[],
};

#[test]
fn given_a_writer_whose_structure_changes_with_width_when_classing_a_number_step_then_the_domain_splits_there_and_refused_tuples_have_no_class()
 {
    let test_cases = [
        StepClassesTestCase {
            description: "a writer storing a left operand past 18 digits another way, refusing a left scale past 30",
            writer: split_writer,
            expected_classes: 2,
            expected_greatest_left_scale: 30,
            expected_widths_split: true,
        },
        StepClassesTestCase {
            description: "a writer of one structure everywhere",
            writer: uniform_writer,
            expected_classes: 1,
            expected_greatest_left_scale: 37,
            expected_widths_split: false,
        },
    ];
    let step = all_steps()
        .iter()
        .find(|step| step.id == "snowflake.multiply")
        .expect("registered");
    for test_case in test_cases {
        let classes = step_classes(step, &test_case.writer, &WIDTHS).expect("classes");
        let greatest = classes
            .iter()
            .flat_map(|class| class.tuples.iter().map(|tuple| tuple[0].1))
            .max();
        let split = classes.iter().all(|class| {
            let narrow = class.tuples.iter().filter(|tuple| tuple[0].0 <= 18).count();
            narrow == 0 || narrow == class.tuples.len()
        });
        let members_inside = classes.iter().all(|class| {
            class
                .members
                .iter()
                .all(|member| class.tuples.contains(member))
        });
        assert_eq!(
            (
                classes.len(),
                greatest,
                split && classes.len() > 1,
                members_inside
            ),
            (
                test_case.expected_classes,
                Some(test_case.expected_greatest_left_scale),
                test_case.expected_widths_split,
                true
            ),
            "{}",
            test_case.description
        );
    }
}

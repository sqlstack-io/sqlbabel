use std::collections::{BTreeMap, BTreeSet};

use crate::verify::tests::helpers::{relied_float_limits, relied_unordered_columns};
use crate::verify::tests::test_types::FloatToleranceTestCase;

#[test]
fn given_the_databricks_policy_when_a_conversion_relies_on_a_last_place_divergence_then_only_its_columns_widen()
 {
    let test_cases = [
        FloatToleranceTestCase {
            description: "no divergence keeps floats exact",
            relied: &[],
            family: None,
            expected_column_ulps: &[],
        },
        FloatToleranceTestCase {
            description: "a last-place divergence allows one unit in its own column only",
            relied: &[("sin_last_place", &[1])],
            family: None,
            expected_column_ulps: &[(1, 1)],
        },
        FloatToleranceTestCase {
            description: "two last-place divergences in one column still allow one unit",
            relied: &[("pow_last_place", &[0]), ("ln_last_place", &[0])],
            family: None,
            expected_column_ulps: &[(0, 1)],
        },
        FloatToleranceTestCase {
            description: "a divergence relied on outside every result column widens nothing",
            relied: &[("sin_last_place", &[])],
            family: None,
            expected_column_ulps: &[],
        },
        FloatToleranceTestCase {
            description: "an id the policy does not declare widens nothing",
            relied: &[("tan_last_place", &[0])],
            family: None,
            expected_column_ulps: &[],
        },
    ];
    for test_case in &test_cases {
        assert_eq!(
            relied_float_limits(test_case),
            (
                test_case
                    .expected_column_ulps
                    .iter()
                    .copied()
                    .collect::<BTreeMap<usize, u64>>(),
                0,
                0
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_the_databricks_policy_when_a_case_relies_on_a_per_family_divergence_then_only_its_own_familys_limit_applies()
 {
    let test_cases = [
        FloatToleranceTestCase {
            description: "three small integers allow their own one unit",
            relied: &[("moment_spread", &[0])],
            family: Some("small-integers"),
            expected_column_ulps: &[(0, 1)],
        },
        FloatToleranceTestCase {
            description: "six values sharing a large mean allow their own recorded spread",
            relied: &[("moment_spread", &[0])],
            family: Some("large-mean-six-rows"),
            expected_column_ulps: &[(0, 376_525_814)],
        },
        FloatToleranceTestCase {
            description: "more than 4,096 rows allow a limit beyond 2^32 units",
            relied: &[("moment_spread", &[1])],
            family: Some("many-rows"),
            expected_column_ulps: &[(1, 124_099_191_718)],
        },
        FloatToleranceTestCase {
            description: "a case of no family compares exactly",
            relied: &[("moment_spread", &[0])],
            family: None,
            expected_column_ulps: &[],
        },
        FloatToleranceTestCase {
            description: "a family the divergence does not declare compares exactly",
            relied: &[("moment_spread", &[0])],
            family: Some("orders"),
            expected_column_ulps: &[],
        },
        FloatToleranceTestCase {
            description: "a family never widens a divergence without per-family limits",
            relied: &[("sin_last_place", &[0])],
            family: Some("many-rows"),
            expected_column_ulps: &[(0, 1)],
        },
    ];
    for test_case in &test_cases {
        assert_eq!(
            relied_float_limits(test_case),
            (
                test_case
                    .expected_column_ulps
                    .iter()
                    .copied()
                    .collect::<BTreeMap<usize, u64>>(),
                0,
                0
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_relied_divergence_of_the_same_elements_when_comparing_then_only_its_own_columns_compare_unordered()
 {
    let cases: [(&str, &[(&str, &[usize])], &[usize]); 4] = [
        ("no divergence keeps every array ordered", &[], &[]),
        (
            "an elements divergence frees its own column only",
            &[("elements_test", &[1])],
            &[1],
        ),
        (
            "a loud divergence on the neighbouring column keeps it ordered",
            &[("elements_test", &[0]), ("collect_list_order", &[1])],
            &[0],
        ),
        (
            "a value divergence frees no column",
            &[("sin_last_place", &[0])],
            &[],
        ),
    ];
    for (description, relied, expected) in cases {
        assert_eq!(
            relied_unordered_columns(relied),
            expected.iter().copied().collect::<BTreeSet<usize>>(),
            "{description}"
        );
    }
}

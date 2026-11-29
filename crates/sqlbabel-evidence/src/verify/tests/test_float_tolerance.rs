use std::collections::{BTreeMap, BTreeSet};

use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::verify::_helpers::judge::relied_comparator;
use crate::verify::tests::test_types::FloatToleranceTestCase;

#[test]
fn given_the_databricks_policy_when_a_conversion_relies_on_a_last_place_divergence_then_only_its_columns_widen()
 {
    let test_cases = [
        FloatToleranceTestCase {
            description: "no divergence keeps floats exact",
            relied: &[],
            expected_column_ulps: &[],
        },
        FloatToleranceTestCase {
            description: "a last-place divergence allows one unit in its own column only",
            relied: &[("sin_last_place", &[1])],
            expected_column_ulps: &[(1, 1)],
        },
        FloatToleranceTestCase {
            description: "two last-place divergences in one column still allow one unit",
            relied: &[("pow_last_place", &[0]), ("ln_last_place", &[0])],
            expected_column_ulps: &[(0, 1)],
        },
        FloatToleranceTestCase {
            description: "a divergence relied on outside every result column widens nothing",
            relied: &[("sin_last_place", &[])],
            expected_column_ulps: &[],
        },
        FloatToleranceTestCase {
            description: "an id the policy does not declare widens nothing",
            relied: &[("tan_last_place", &[0])],
            expected_column_ulps: &[],
        },
    ];
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../sqlbabel-policy/policy-databricks.toml");
    let policy = load_policy(&path).expect("the Databricks policy loads");
    for test_case in test_cases {
        let divergences: BTreeMap<String, BTreeSet<String>> = test_case
            .relied
            .iter()
            .map(|(id, _)| ((*id).to_owned(), BTreeSet::new()))
            .collect();
        let column_divergences: BTreeMap<String, BTreeSet<usize>> = test_case
            .relied
            .iter()
            .filter(|(_, columns)| !columns.is_empty())
            .map(|(id, columns)| ((*id).to_owned(), columns.iter().copied().collect()))
            .collect();
        let provenance = Provenance {
            divergences,
            column_divergences,
            ..Provenance::default()
        };
        let comparator = relied_comparator(&policy, &provenance);
        assert_eq!(
            (
                comparator.float64_column_ulps.clone(),
                comparator.float_ulps.float64,
                comparator.float_ulps.float32
            ),
            (
                test_case
                    .expected_column_ulps
                    .iter()
                    .copied()
                    .collect::<BTreeMap<usize, u32>>(),
                0,
                0
            ),
            "{}",
            test_case.description
        );
    }
}

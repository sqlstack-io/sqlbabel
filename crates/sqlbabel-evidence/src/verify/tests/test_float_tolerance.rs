use std::collections::{BTreeMap, BTreeSet};

use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::verify::_helpers::judge::relied_comparator;
use crate::verify::tests::test_types::FloatToleranceTestCase;

#[test]
fn given_the_databricks_policy_when_a_conversion_relies_on_a_last_place_divergence_then_only_it_widens_floats()
 {
    let test_cases = [
        FloatToleranceTestCase {
            description: "no divergence keeps floats exact",
            relied: &[],
            expected_float64_ulps: 0,
        },
        FloatToleranceTestCase {
            description: "a last-place divergence allows one unit",
            relied: &["sin_last_place"],
            expected_float64_ulps: 1,
        },
        FloatToleranceTestCase {
            description: "two last-place divergences still allow one unit",
            relied: &["pow_last_place", "ln_last_place"],
            expected_float64_ulps: 1,
        },
        FloatToleranceTestCase {
            description: "an id the policy does not declare widens nothing",
            relied: &["tan_last_place"],
            expected_float64_ulps: 0,
        },
    ];
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../sqlbabel-policy/policy-databricks.toml");
    let policy = load_policy(&path).expect("the Databricks policy loads");
    for test_case in test_cases {
        let divergences: BTreeMap<String, BTreeSet<String>> = test_case
            .relied
            .iter()
            .map(|id| ((*id).to_owned(), BTreeSet::new()))
            .collect();
        let provenance = Provenance {
            divergences,
            ..Provenance::default()
        };
        let comparator = relied_comparator(&policy, &provenance);
        assert_eq!(
            (comparator.float_ulps.float64, comparator.float_ulps.float32),
            (test_case.expected_float64_ulps, 0),
            "{}",
            test_case.description
        );
    }
}

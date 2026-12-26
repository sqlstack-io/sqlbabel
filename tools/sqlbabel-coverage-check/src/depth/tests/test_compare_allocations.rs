use std::collections::BTreeMap;

use crate::depth::main::compare_allocations::compare_allocations;
use crate::depth::models::AllocationBudget;
use crate::depth::tests::test_types::AllocationsTestCase;

#[test]
fn given_recorded_peaks_when_comparing_a_probe_run_then_only_peaks_past_the_margin_fail() {
    let budget = AllocationBudget {
        profile: "gate".to_owned(),
        margin_bytes: 1_000,
        peaks: BTreeMap::from([
            ("duckdb analysed_joins".to_owned(), 36_000_000),
            ("sqlite analysed_case".to_owned(), 8_000_000),
        ]),
    };
    let test_cases = [
        AllocationsTestCase {
            description: "peaks inside the margin on both sides",
            measured: vec![
                ("duckdb analysed_joins", 36_001_000),
                ("sqlite analysed_case", 7_999_000),
            ],
            expected_problems: vec![],
        },
        AllocationsTestCase {
            description: "one byte past the margin above",
            measured: vec![
                ("duckdb analysed_joins", 36_001_001),
                ("sqlite analysed_case", 8_000_000),
            ],
            expected_problems: vec!["duckdb analysed_joins: allocated 36001001 bytes, 1001 over"],
        },
        AllocationsTestCase {
            description: "one byte past the margin below",
            measured: vec![
                ("duckdb analysed_joins", 36_000_000),
                ("sqlite analysed_case", 7_998_999),
            ],
            expected_problems: vec!["sqlite analysed_case: allocated 7998999 bytes, 1001 under"],
        },
        AllocationsTestCase {
            description: "a quadratic analysis far over its own peak, though under another construct's",
            measured: vec![
                ("duckdb analysed_joins", 36_000_000),
                ("sqlite analysed_case", 30_000_000),
            ],
            expected_problems: vec!["sqlite analysed_case: allocated 30000000 bytes"],
        },
        AllocationsTestCase {
            description: "a measured construct without a record",
            measured: vec![
                ("duckdb analysed_joins", 36_000_000),
                ("sqlite analysed_case", 8_000_000),
                ("postgres analysed_joins", 1),
            ],
            expected_problems: vec![
                "postgres analysed_joins: allocated 1 bytes, but has no recorded peak",
            ],
        },
        AllocationsTestCase {
            description: "a record the probe no longer measures",
            measured: vec![("duckdb analysed_joins", 36_000_000)],
            expected_problems: vec!["sqlite analysed_case: recorded, but not measured"],
        },
    ];
    for test_case in test_cases {
        let measured: BTreeMap<String, u64> = test_case
            .measured
            .iter()
            .map(|&(name, bytes)| (name.to_owned(), bytes))
            .collect();
        let problems: Vec<String> = compare_allocations(&budget, &measured);
        assert_eq!(
            problems.len(),
            test_case.expected_problems.len(),
            "{}: {problems:?}",
            test_case.description
        );
        for (problem, prefix) in problems.iter().zip(&test_case.expected_problems) {
            assert!(
                problem.starts_with(prefix),
                "{}: {problem}",
                test_case.description
            );
        }
    }
}

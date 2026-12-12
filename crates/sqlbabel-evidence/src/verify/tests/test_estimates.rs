use std::mem::discriminant;

use sqlbabel_compare::comparison::models::RowOrder;
use sqlbabel_diagnostics::provenance::models::Estimate;

use crate::verify::models::Verdict;
use crate::verify::tests::helpers::{judged_estimate, judged_receipt};
use crate::verify::tests::test_types::{EstimateTestCase, ReceiptTestCase};

const PERCENTILE: &[&str] = &["est", "exact", "n", "below", "at_or_below"];
const TOP_K: &[&str] = &["item", "approx_count", "exact_count", "n"];

#[test]
fn given_a_distinct_count_estimate_when_judged_then_only_values_within_relative_sd_pass() {
    let test_cases = [
        EstimateTestCase {
            description: "an estimate equal to the exact count passes as a plain match",
            recorded: &[(100, 100)],
            replayed: &[(100, 100)],
            order: RowOrder::Ordered,
            expected_verdict: Verdict::Passed,
        },
        EstimateTestCase {
            description: "an estimate 5 above an exact 100 lies on the bound at 0.05",
            recorded: &[(105, 100)],
            replayed: &[(100, 100)],
            order: RowOrder::Ordered,
            expected_verdict: Verdict::WithinEstimate,
        },
        EstimateTestCase {
            description: "an estimate 6 above an exact 100 lies past the bound",
            recorded: &[(106, 100)],
            replayed: &[(100, 100)],
            order: RowOrder::Ordered,
            expected_verdict: Verdict::Failed {
                reason: String::new(),
            },
        },
        EstimateTestCase {
            description: "an estimate 5 below an exact 100 lies on the bound, which is relative to the exact count",
            recorded: &[(95, 100)],
            replayed: &[(100, 100)],
            order: RowOrder::Ordered,
            expected_verdict: Verdict::WithinEstimate,
        },
        EstimateTestCase {
            description: "an estimate 6 below an exact 100 lies past the bound",
            recorded: &[(94, 100)],
            replayed: &[(100, 100)],
            order: RowOrder::Ordered,
            expected_verdict: Verdict::Failed {
                reason: String::new(),
            },
        },
        EstimateTestCase {
            description: "a column outside the estimate must match exactly, even within the bound",
            recorded: &[(100, 99)],
            replayed: &[(100, 100)],
            order: RowOrder::Ordered,
            expected_verdict: Verdict::Failed {
                reason: String::new(),
            },
        },
    ];
    for test_case in test_cases {
        let verdict = judged_estimate(test_case.recorded, test_case.replayed, test_case.order);

        assert_eq!(
            discriminant(&verdict),
            discriminant(&test_case.expected_verdict),
            "{}: {verdict:?}",
            test_case.description
        );
    }
}

#[test]
fn given_unordered_rows_when_an_estimate_differs_then_no_row_pairs_and_the_case_is_unproven() {
    let test_cases = [EstimateTestCase {
        description: "two unordered rows, one estimate differing within the bound",
        recorded: &[(105, 100), (52, 50)],
        replayed: &[(100, 100), (50, 50)],
        order: RowOrder::Bag,
        expected_verdict: Verdict::Unproven {
            reason: String::new(),
        },
    }];
    for test_case in test_cases {
        let verdict = judged_estimate(test_case.recorded, test_case.replayed, test_case.order);

        assert_eq!(
            discriminant(&verdict),
            discriminant(&test_case.expected_verdict),
            "{}: {verdict:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_percentile_estimate_when_judged_then_only_ranks_within_one_over_accuracy_pass() {
    let estimate = Estimate::Percentile {
        fractions: vec!["0.5".to_owned()],
        accuracy: "100".to_owned(),
    };
    // 100,003 values 0 to 100,002: the exact median 50,001 ranks 50,002, and 1/100 of them is 1,000.03 ranks.
    const EXACT: &[Option<i64>] = &[
        Some(50001),
        Some(50001),
        Some(100003),
        Some(50001),
        Some(50002),
    ];
    let test_cases = [
        ReceiptTestCase {
            description: "an estimate ranking 49,895, inside the bound",
            recorded: &[&[
                Some(49894),
                Some(50001),
                Some(100003),
                Some(49894),
                Some(49895),
            ]],
            replayed: &[EXACT],
            expected_verdict: Verdict::WithinEstimate,
        },
        ReceiptTestCase {
            description: "an estimate ranking 51,001, the last rank inside 0.51 * 100,003",
            recorded: &[&[
                Some(51000),
                Some(50001),
                Some(100003),
                Some(51000),
                Some(51001),
            ]],
            replayed: &[EXACT],
            expected_verdict: Verdict::WithinEstimate,
        },
        ReceiptTestCase {
            description: "an estimate ranking 51,002, one past 0.51 * 100,003",
            recorded: &[&[
                Some(51001),
                Some(50001),
                Some(100003),
                Some(51001),
                Some(51002),
            ]],
            replayed: &[EXACT],
            expected_verdict: Verdict::Failed {
                reason: String::new(),
            },
        },
        ReceiptTestCase {
            description: "an estimate ranking 49,000, one short of 0.49 * 100,003",
            recorded: &[&[
                Some(48999),
                Some(50001),
                Some(100003),
                Some(48999),
                Some(49000),
            ]],
            replayed: &[EXACT],
            expected_verdict: Verdict::Failed {
                reason: String::new(),
            },
        },
        ReceiptTestCase {
            description: "a tie straddling the low bound: ranks 48,990 to 49,010 meet it",
            recorded: &[&[
                Some(48989),
                Some(50001),
                Some(100003),
                Some(48989),
                Some(49010),
            ]],
            replayed: &[EXACT],
            expected_verdict: Verdict::WithinEstimate,
        },
        ReceiptTestCase {
            description: "a recorded exact percentile DuckDB does not return",
            recorded: &[&[
                Some(49894),
                Some(50000),
                Some(100003),
                Some(49894),
                Some(49895),
            ]],
            replayed: &[EXACT],
            expected_verdict: Verdict::Failed {
                reason: String::new(),
            },
        },
        ReceiptTestCase {
            description: "a different count of values",
            recorded: &[&[
                Some(49894),
                Some(50001),
                Some(100002),
                Some(49894),
                Some(49895),
            ]],
            replayed: &[EXACT],
            expected_verdict: Verdict::Failed {
                reason: String::new(),
            },
        },
    ];
    for test_case in test_cases {
        let verdict = judged_receipt(
            PERCENTILE,
            test_case.recorded,
            test_case.replayed,
            estimate.clone(),
        );

        assert_eq!(
            discriminant(&verdict),
            discriminant(&test_case.expected_verdict),
            "{}: {verdict:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_top_k_estimate_when_judged_then_only_counts_within_two_rows_over_tracked_pass() {
    let estimate = Estimate::TopK {
        k: "2".to_owned(),
        max_items: "100".to_owned(),
    };
    // 1,000,000 rows tracking 100 items: each count may lie 20,000 from the exact count.
    const DUCKDB: &[&[Option<i64>]] = &[
        &[Some(1), Some(150000), Some(150000), Some(1000000)],
        &[None, Some(140000), Some(140000), Some(1000000)],
    ];
    let test_cases = [
        ReceiptTestCase {
            description: "counts under the exact counts, NULL an item, inside the bound",
            recorded: &[
                &[Some(1), Some(149999), Some(150000), Some(1000000)],
                &[None, Some(120000), Some(140000), Some(1000000)],
            ],
            replayed: DUCKDB,
            expected_verdict: Verdict::WithinEstimate,
        },
        ReceiptTestCase {
            description: "a count 20,001 under its exact count",
            recorded: &[
                &[Some(1), Some(149999), Some(150000), Some(1000000)],
                &[None, Some(119999), Some(140000), Some(1000000)],
            ],
            replayed: DUCKDB,
            expected_verdict: Verdict::Failed {
                reason: String::new(),
            },
        },
        ReceiptTestCase {
            description: "an item DuckDB leaves out, counted within the bound of DuckDB's least",
            recorded: &[
                &[Some(1), Some(150000), Some(150000), Some(1000000)],
                &[Some(7), Some(139000), Some(125000), Some(1000000)],
            ],
            replayed: DUCKDB,
            expected_verdict: Verdict::WithinEstimate,
        },
        ReceiptTestCase {
            description: "an item DuckDB leaves out, counted 20,001 under DuckDB's least",
            recorded: &[
                &[Some(1), Some(150000), Some(150000), Some(1000000)],
                &[Some(7), Some(119999), Some(119999), Some(1000000)],
            ],
            replayed: DUCKDB,
            expected_verdict: Verdict::Failed {
                reason: String::new(),
            },
        },
        ReceiptTestCase {
            description: "DuckDB counting an item 10 short of its exact count, though the recording lies inside the bound",
            recorded: &[
                &[Some(1), Some(149999), Some(150000), Some(1000000)],
                &[None, Some(140000), Some(140000), Some(1000000)],
            ],
            replayed: &[
                &[Some(1), Some(149990), Some(150000), Some(1000000)],
                &[None, Some(140000), Some(140000), Some(1000000)],
            ],
            expected_verdict: Verdict::Failed {
                reason: String::new(),
            },
        },
        ReceiptTestCase {
            description: "fewer items than DuckDB returns",
            recorded: &[&[Some(1), Some(150000), Some(150000), Some(1000000)]],
            replayed: DUCKDB,
            expected_verdict: Verdict::Failed {
                reason: String::new(),
            },
        },
        ReceiptTestCase {
            description: "a different count of rows",
            recorded: &[
                &[Some(1), Some(149999), Some(150000), Some(999999)],
                &[None, Some(140000), Some(140000), Some(999999)],
            ],
            replayed: DUCKDB,
            expected_verdict: Verdict::Failed {
                reason: String::new(),
            },
        },
    ];
    for test_case in test_cases {
        let verdict = judged_receipt(
            TOP_K,
            test_case.recorded,
            test_case.replayed,
            estimate.clone(),
        );

        assert_eq!(
            discriminant(&verdict),
            discriminant(&test_case.expected_verdict),
            "{}: {verdict:?}",
            test_case.description
        );
    }
}

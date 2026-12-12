use crate::duckdb::constants::POLICY_TEXT;
use crate::duckdb::tests::test_types::{DecimalTestCase, PolicyFactTestCase};
use crate::policy::main::matching_type_equality::matching_type_equality;
use crate::policy::main::parse_policy_text::parse_policy_text;

#[test]
fn given_the_compiled_in_duckdb_policy_when_parsing_then_it_compares_exactly_in_duckdbs_order() {
    let policy = parse_policy_text(POLICY_TEXT)
        .unwrap_or_else(|error| panic!("policy-duckdb.toml must parse: {error}"));
    let test_cases = [
        PolicyFactTestCase {
            description: "the cases are DuckDB SQL",
            fact: |policy| format!("{:?}", policy.source_dialect),
            expected_fact: "Duckdb",
        },
        PolicyFactTestCase {
            description: "NULLs order last, as the conversion writes NULLS LAST",
            fact: |policy| format!("{:?}", policy.comparator.null_order),
            expected_fact: "NullsLast",
        },
        PolicyFactTestCase {
            description: "floats compare exactly",
            fact: |policy| {
                let ulps = &policy.comparator.float_ulps;
                format!("{} {}", ulps.float32, ulps.float64)
            },
            expected_fact: "0 0",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            (test_case.fact)(&policy),
            test_case.expected_fact,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_duckdb_decimal_when_bigquery_returns_numeric_then_only_decimals_within_numerics_scale_compare()
 {
    let policy = parse_policy_text(POLICY_TEXT)
        .unwrap_or_else(|error| panic!("policy-duckdb.toml must parse: {error}"));
    let test_cases = [
        DecimalTestCase {
            description: "a decimal BigQuery's NUMERIC holds",
            duckdb_type: "DECIMAL(18,3)",
            expected_match: true,
        },
        DecimalTestCase {
            description: "no digit before the point",
            duckdb_type: "DECIMAL(1,1)",
            expected_match: true,
        },
        DecimalTestCase {
            description: "NUMERIC's own precision and scale",
            duckdb_type: "DECIMAL(38,9)",
            expected_match: true,
        },
        DecimalTestCase {
            description: "the most digits before the point NUMERIC holds",
            duckdb_type: "DECIMAL(29,0)",
            expected_match: true,
        },
        DecimalTestCase {
            description: "one digit before the point beyond NUMERIC, where BigQuery raises on a wider value",
            duckdb_type: "DECIMAL(30,0)",
            expected_match: true,
        },
        DecimalTestCase {
            description: "a DECIMAL sum's 38 digits, where BigQuery raises on a wider value",
            duckdb_type: "DECIMAL(38,2)",
            expected_match: true,
        },
        DecimalTestCase {
            description: "a scale beyond NUMERIC's 9",
            duckdb_type: "DECIMAL(20,10)",
            expected_match: false,
        },
        DecimalTestCase {
            description: "a DECIMAL sum's 38 digits with a scale beyond NUMERIC's 9",
            duckdb_type: "DECIMAL(38,10)",
            expected_match: false,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            matching_type_equality(
                &policy.comparator.type_equality,
                "NUMERIC",
                test_case.duckdb_type
            )
            .is_some(),
            test_case.expected_match,
            "{}",
            test_case.description
        );
    }
}

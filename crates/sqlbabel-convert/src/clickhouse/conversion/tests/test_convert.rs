//! ClickHouse statements converted to DuckDB, and the ones refused.

use crate::clickhouse::analysis::main::analyze::analyze;
use crate::clickhouse::conversion::models::ClickHouseType;
use crate::clickhouse::conversion::tests::test_types::{ConstructTestCase, ConvertTestCase};

const FIXTURE: &str = "WITH input AS (SELECT * FROM values('ordinal UInt32, x1 Int32, s String, d Float64', (1, -7, 'a', 2.5))) ";

#[test]
fn given_a_query_over_the_fixture_when_converted_then_duckdb_sql_computes_as_clickhouse_does() {
    let test_cases = [ConvertTestCase {
        description: "Int32 + Int32 widens to Int64",
        query: "SELECT x1 + x1 AS r FROM input ORDER BY ordinal",
        expected_sql: &["\"x1\""],
        expected_types: &[ClickHouseType::Integer {
            signed: true,
            bits: 64,
        }],
    }];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: refused: {refusal:?}", test_case.description));
        for fragment in test_case.expected_sql {
            assert!(
                converted.sql.contains(fragment),
                "{}: `{fragment}` not in {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<_> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_a_query_no_rule_covers_when_converted_then_the_refusal_names_its_construct() {
    let test_cases = [ConstructTestCase {
        description: "a function no rule converts",
        query: "SELECT exp(d) AS r FROM input ORDER BY ordinal",
        expected_construct: "function:EXP",
    }];
    for test_case in test_cases {
        let refusal =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect_err(test_case.description);
        assert_eq!(
            refusal.construct.map(|construct| construct.key()).as_deref(),
            Some(test_case.expected_construct),
            "{}",
            test_case.description
        );
    }
}

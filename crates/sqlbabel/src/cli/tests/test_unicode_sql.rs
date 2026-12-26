use crate::cli::main::convert_report::convert_report;
use crate::cli::tests::helpers::{arguments, unicode_failures};
use crate::cli::tests::test_types::{MarkerTestCase, UnicodeSqlTestCase};

#[test]
fn given_a_marked_step_beside_a_subquery_when_scanning_lambdas_then_conversion_succeeds() {
    let test_cases = [MarkerTestCase {
        description: "DATEADD binds its subquery outside a lambda beside ARRAY_SIZE step markers",
        sql: "SELECT DATEADD(day, ARRAY_SIZE(PARSE_JSON('[1]')), (SELECT '2020-01-01'::DATE)) AS d",
        expected_converted: true,
    }];
    for test_case in test_cases {
        assert_eq!(
            convert_report(&arguments(), test_case.sql).is_ok_and(
                |report| report.converted && !report.sql.contains(['\u{e000}', '\u{e001}'])
            ),
            test_case.expected_converted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_unicode_sql_when_parsing_checking_and_converting_then_each_input_has_a_verdict() {
    let test_cases = [UnicodeSqlTestCase {
        description: "generated SQL must convert or return a diagnostic",
        seed: 0,
        expected_failures: vec![],
    }];
    for test_case in test_cases {
        assert_eq!(
            unicode_failures(test_case.seed),
            test_case.expected_failures,
            "{}",
            test_case.description
        );
    }
}

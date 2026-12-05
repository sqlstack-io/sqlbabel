use crate::postgres::analysis::main::analyze::analyze;
use crate::postgres::conversion::tests::test_types::DivergenceTestCase;

const FIXTURE: &str = "WITH input AS (SELECT * FROM (VALUES (1, CAST(2 AS integer), CAST(-1 AS integer))) \
     AS input(ordinal, x1, x2)) ";

#[test]
fn given_a_bit_string_substring_when_converted_then_it_guards_zero_bits_only_where_they_may_occur()
{
    let test_cases = [
        DivergenceTestCase {
            description: "a start and length from columns: NULL first, a negative length raising, zero bits loud",
            query: "SELECT substring(B'101' FROM x1 FOR x2) AS r FROM input",
            divergence: "empty_bit_string",
            expected_constructs: Some(&["fn:SUBSTRING"]),
            expected_sql: "(CASE WHEN \"x1\" IS NULL OR \"x2\" IS NULL THEN NULL WHEN \"x2\" < 0 THEN CAST(error(",
        },
        DivergenceTestCase {
            description: "a start from a column, counted from 1 when below it, may pass the end",
            query: "SELECT substring(B'101' FROM x1) AS r FROM input",
            divergence: "empty_bit_string",
            expected_constructs: Some(&["fn:SUBSTRING"]),
            expected_sql: "substr(CAST(CAST('101' AS BIT) AS VARCHAR), (CASE WHEN \"x1\" < 1 THEN 1 ELSE \"x1\" END)) = '' THEN CAST(error('empty_bit_string: ",
        },
        DivergenceTestCase {
            description: "a literal start below 1 shortens a literal length, and folds with no guard when bits are kept",
            query: "SELECT substring(B'101' FROM -1 FOR 4) AS r FROM input",
            divergence: "empty_bit_string",
            expected_constructs: None,
            expected_sql: "SELECT CAST(CAST(substr(CAST(CAST('101' AS BIT) AS VARCHAR), 1, 2) AS BIT) AS VARCHAR)",
        },
        DivergenceTestCase {
            description: "a literal length past a bit(n)'s end keeps bits, so it needs no guard",
            query: "SELECT substring(CAST(B'101' AS bit(3)) FROM 2 FOR 9) AS r FROM input",
            divergence: "empty_bit_string",
            expected_constructs: None,
            expected_sql: ", 2, 9) AS BIT)",
        },
        DivergenceTestCase {
            description: "a literal start past the end gives zero bits, which raises",
            query: "SELECT substring(B'101' FROM 4) AS r FROM input",
            divergence: "empty_bit_string",
            expected_constructs: Some(&["fn:SUBSTRING"]),
            expected_sql: "error('empty_bit_string: ",
        },
        DivergenceTestCase {
            description: "a negative literal length folds to PostgreSQL's error, after NULL for a NULL start",
            query: "SELECT substring(B'101' FROM x1 FOR -1) AS r FROM input",
            divergence: "empty_bit_string",
            expected_constructs: None,
            expected_sql: "(CASE WHEN \"x1\" IS NULL THEN NULL ELSE CAST(error('argument rejected: negative substring length not allowed') AS BIT) END)",
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(&format!("{FIXTURE}{}", test_case.query)).unwrap_or_else(|refusal| {
                panic!("{}: refused: {}", test_case.description, refusal.reason)
            });
        let constructs = converted
            .provenance
            .divergences
            .get(test_case.divergence)
            .map(|constructs| constructs.iter().cloned().collect::<Vec<_>>());
        assert_eq!(
            constructs,
            test_case.expected_constructs.map(|expected| expected
                .iter()
                .map(|construct| (*construct).to_owned())
                .collect()),
            "{}",
            test_case.description
        );
        assert!(
            converted.sql.contains(test_case.expected_sql),
            "{}: expected `{}` in {}",
            test_case.description,
            test_case.expected_sql,
            converted.sql
        );
    }
}

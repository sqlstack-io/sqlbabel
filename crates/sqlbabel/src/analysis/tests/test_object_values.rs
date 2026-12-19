use crate::analysis::tests::helpers::shop_first_outcome;
use crate::analysis::tests::test_types::FirstValueTestCase;

#[test]
fn given_star_modifiers_when_projecting_then_each_target_names_one_selected_input() {
    let test_cases = [
        FirstValueTestCase {
            description: "filter before replacing, then rename the replaced column",
            sql: "SELECT total FROM (SELECT o.* ILIKE 'a_o%' REPLACE (amount + 2 AS amount)
                  RENAME amount AS total FROM orders o) ORDER BY total",
            expected_outcome: Ok("4.50"),
        },
        FirstValueTestCase {
            description: "an excluded column cannot be replaced",
            sql: "SELECT * EXCLUDE amount REPLACE (1 AS amount) FROM orders",
            expected_outcome: Err("REPLACE needs exactly one"),
        },
        FirstValueTestCase {
            description: "a quoted replacement target keeps its case",
            sql: "SELECT * REPLACE (1 AS \"amount\") FROM orders",
            expected_outcome: Err("REPLACE needs exactly one"),
        },
        FirstValueTestCase {
            description: "two inputs supply the same name",
            sql: "SELECT * RENAME amount AS total FROM orders o CROSS JOIN orders p",
            expected_outcome: Err("RENAME needs exactly one"),
        },
        FirstValueTestCase {
            description: "renames cannot chain through the new name",
            sql: "SELECT * RENAME (amount AS total, total AS subtotal) FROM orders",
            expected_outcome: Err("RENAME needs exactly one"),
        },
        FirstValueTestCase {
            description: "no name matches the filter",
            sql: "SELECT * ILIKE 'missing%' FROM orders",
            expected_outcome: Err("matches no column"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            shop_first_outcome(test_case.sql, test_case.expected_outcome),
            test_case
                .expected_outcome
                .map(str::to_owned)
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_star_or_a_scaled_number_when_building_an_object_then_it_converts_as_recorded() {
    let test_cases = [
        FirstValueTestCase {
            description: "a star with EXCLUDE takes the other columns as keys named as resolved",
            sql: "SELECT OBJECT_CONSTRUCT_KEEP_NULL(o.* EXCLUDE (amount))::VARCHAR AS v \
                  FROM orders AS o ORDER BY o.customer_id",
            expected_outcome: Ok("{\"CUSTOMER_ID\":1}"),
        },
        FirstValueTestCase {
            description: "a quoted EXCLUDE name, whose quoting the tree drops, is refused",
            sql: "SELECT OBJECT_CONSTRUCT(o.* EXCLUDE (\"customer_id\"))::VARCHAR AS v \
                  FROM orders AS o",
            expected_outcome: Err("quotes a name"),
        },
        FirstValueTestCase {
            description: "a block comment before a quoted EXCLUDE list does not hide it",
            sql: "SELECT OBJECT_CONSTRUCT(o.* EXCLUDE /* c */ (\"customer_id\"))::VARCHAR AS v \
                  FROM orders AS o",
            expected_outcome: Err("quotes a name"),
        },
        FirstValueTestCase {
            description: "a line comment before a quoted EXCLUDE list does not hide it",
            sql: "SELECT OBJECT_CONSTRUCT(o.* EXCLUDE -- c\n (\"customer_id\"))::VARCHAR AS v \
                  FROM orders AS o",
            expected_outcome: Err("quotes a name"),
        },
        FirstValueTestCase {
            description: "a quote inside a comment after EXCLUDE is not a quoted name",
            sql: "SELECT OBJECT_CONSTRUCT(o.* EXCLUDE /* \" */ (customer_id))::VARCHAR AS v \
                  FROM orders AS o",
            expected_outcome: Ok("{\"AMOUNT\":5}"),
        },
        FirstValueTestCase {
            description: "a quoted upper-case EXCLUDE name is refused too",
            sql: "SELECT OBJECT_CONSTRUCT(o.* EXCLUDE \"CUSTOMER_ID\")::VARCHAR AS v FROM orders AS o",
            expected_outcome: Err("quotes a name"),
        },
        FirstValueTestCase {
            description: "an EXCLUDE entry the star does not read is refused",
            sql: "SELECT OBJECT_CONSTRUCT(o.* EXCLUDE (missing_column)) AS v FROM orders AS o",
            expected_outcome: Err("EXCLUDE names"),
        },
        FirstValueTestCase {
            description: "boxed decimals compare across scales without rounding",
            sql: "SELECT (-87.50)::NUMBER(5,2)::VARIANT = (-87.501)::NUMBER(6,3) AS v",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "an equal scaled number on the left ignores trailing fraction zeros",
            sql: "SELECT 0.125::NUMBER(3,3) = TO_VARIANT(0.1250::NUMBER(5,4)) AS v",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a whole NUMBER with a scale is written without a point",
            sql: "SELECT OBJECT_CONSTRUCT('a', 100.00::NUMBER(5,2))::VARCHAR AS v",
            expected_outcome: Ok("{\"a\":100}"),
        },
        FirstValueTestCase {
            description: "a NUMBER with a scale drops trailing fraction zeros",
            sql: "SELECT OBJECT_CONSTRUCT('a', (-87.50)::NUMBER(5,2))::VARCHAR AS v",
            expected_outcome: Ok("{\"a\":-87.5}"),
        },
        FirstValueTestCase {
            description: "TYPEOF where a NUMBER with a scale entered is refused",
            sql: "SELECT TYPEOF(OBJECT_CONSTRUCT('a', 1.50::NUMBER(5,2)):a) AS v",
            expected_outcome: Err("whole NUMBER with a scale"),
        },
        FirstValueTestCase {
            description: "a whole NUMBER with a scale equals the VARIANT integer, as recorded",
            sql: "SELECT OBJECT_CONSTRUCT('a', 100.00::NUMBER(5,2)):a = PARSE_JSON('100') AS v",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "intersection preserves multiplicity when only one array has a missing slot",
            sql: "SELECT ARRAY_SIZE(ARRAY_INTERSECTION(ARRAY_CONSTRUCT(NULL, 1, 1, 1), \
                  ARRAY_CONSTRUCT(1, 1, '1'))) AS v",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "a shared missing slot cannot be returned as JSON null",
            sql: "SELECT ARRAY_INTERSECTION(ARRAY_CONSTRUCT(NULL, 1), ARRAY_CONSTRUCT(NULL)) AS v",
            expected_outcome: Err("json_fidelity"),
        },
        FirstValueTestCase {
            description: "a missing slot differs from JSON null and both marker strings",
            sql: "SELECT ARRAY_SIZE(ARRAY_DISTINCT(ARRAY_CONSTRUCT(NULL, NULL, \
                  PARSE_JSON('null'), 'null', 'undefined'))) AS v",
            expected_outcome: Ok("4"),
        },
        FirstValueTestCase {
            description: "a column named pair is bound outside the search lambda",
            sql: "SELECT ARRAY_POSITION(pair::VARIANT, ARRAY_CONSTRUCT('undefined', \
                  PARSE_JSON('null'), pair, pair)) AS v FROM (SELECT NULL::VARCHAR AS pair) p",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "compaction removes missing values before comparing arrays",
            sql: "SELECT ARRAYS_OVERLAP(ARRAY_CONSTRUCT_COMPACT(NULL, 'undefined'), \
                  ARRAY_CONSTRUCT(NULL)) AS v",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "a missing needle returns NULL if only JSON null is present",
            sql: "SELECT ARRAY_CONTAINS(NULL::VARIANT, ARRAY_CONSTRUCT(PARSE_JSON('null'))) IS NULL AS v",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "an integer is not found among fractions that are not whole, as recorded",
            sql: "SELECT ARRAY_CONTAINS(PARSE_JSON('-7'), ARRAY_CONSTRUCT(87.50::NUMBER(5,2))) AS v",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "ARRAY_POSITION finds a whole decimal among fractions, as recorded",
            sql: "SELECT ARRAY_POSITION(PARSE_JSON('0'), \
                  ARRAY_CONSTRUCT(87.50::NUMBER(5,2), 0.00::NUMBER(5,2))) AS v",
            expected_outcome: Ok("1"),
        },
        FirstValueTestCase {
            description: "a fraction looked for in an array still raises",
            sql: "SELECT ARRAY_CONTAINS(OBJECT_CONSTRUCT('a', 1.5::NUMBER(5,2)):a, \
                  ARRAY_CONSTRUCT(1)) AS v",
            expected_outcome: Err("json_fidelity"),
        },
        FirstValueTestCase {
            description: "a NUMBER with a scale beside a FLOAT in one VARIANT is refused",
            sql: "SELECT OBJECT_CONSTRUCT('a', 1.50::NUMBER(5,2), 'b', 2.5::FLOAT) AS v",
            expected_outcome: Err("beside a FLOAT"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            shop_first_outcome(test_case.sql, test_case.expected_outcome),
            test_case
                .expected_outcome
                .map(str::to_owned)
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

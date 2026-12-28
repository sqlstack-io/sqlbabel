use crate::analysis::tests::helpers::{placed_steps, shop_first_outcome, shop_result, sorted_rows};
use crate::analysis::tests::test_types::{
    FirstValueTestCase, PlacedStepsTestCase, SetResultTestCase,
};
use sqlbabel_semantics::schemas::models::Holding;

#[test]
fn given_a_conditional_object_when_flattened_then_float_keys_keep_their_exact_text() {
    let keys = |values: &str, query: &str| {
        format!(
        "WITH items AS (SELECT column1::VARCHAR AS id, column2::FLOAT AS qty FROM VALUES {values}),
        keys AS (SELECT f.value:kind::VARCHAR AS kind, TO_JSON(f.value:parts)::VARCHAR AS k
            FROM items i, LATERAL FLATTEN(INPUT => ARRAY_CONSTRUCT_COMPACT(
                IFF(i.qty > 0, OBJECT_CONSTRUCT('kind','qty','parts',
                    ARRAY_CONSTRUCT(i.id,'unit',i.qty)), NULL),
                OBJECT_CONSTRUCT('kind','item','parts',ARRAY_CONSTRUCT(i.id,'unit')))) f)
        {query}")
    };
    let mixed = "('a',1.5),('a',1.5),('a',2.5),('b',NULL)";
    let nulls = "('a',NULL::FLOAT),('a',NULL::FLOAT),('a',NULL::FLOAT),('b',NULL::FLOAT)";
    let by_key = "SELECT kind, k, COUNT(*) AS n FROM keys GROUP BY kind, k ORDER BY kind, k";
    let counts = "SELECT kind, COUNT(*) AS n, COUNT(DISTINCT k) AS distinct_keys FROM keys GROUP BY kind ORDER BY kind";
    let test_cases = [
        SetResultTestCase {
            description: "Snowflake serializes the FLOATs with fifteen fractional digits",
            sql: keys(mixed, by_key),
            expected_columns: vec!["KIND VARCHAR", "K VARCHAR", "N DECIMAL(18,0)"],
            expected_rows: sorted_rows(&[
                &["item", r#"["a","unit"]"#, "3"],
                &["item", r#"["b","unit"]"#, "1"],
                &["qty", r#"["a","unit",1.500000000000000e+00]"#, "2"],
                &["qty", r#"["a","unit",2.500000000000000e+00]"#, "1"],
            ]),
        },
        SetResultTestCase {
            description: "the original grouped counts include duplicate and distinct keys",
            sql: keys(mixed, counts),
            expected_columns: vec![
                "KIND VARCHAR",
                "N DECIMAL(18,0)",
                "DISTINCT_KEYS DECIMAL(18,0)",
            ],
            expected_rows: sorted_rows(&[&["item", "4", "2"], &["qty", "3", "2"]]),
        },
        SetResultTestCase {
            description: "all NULL control skips the undefined array element in the unchosen object",
            sql: keys(nulls, by_key),
            expected_columns: vec!["KIND VARCHAR", "K VARCHAR", "N DECIMAL(18,0)"],
            expected_rows: sorted_rows(&[
                &["item", r#"["a","unit"]"#, "3"],
                &["item", r#"["b","unit"]"#, "1"],
            ]),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            shop_result(&test_case.sql),
            Ok((
                test_case
                    .expected_columns
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                test_case.expected_rows
            )),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_variant_containers_when_ordered_then_only_recorded_comparisons_succeed() {
    let test_cases = [
        FirstValueTestCase {
            description: "integer array prefixes compare numerically",
            sql: "WITH t AS (SELECT PARSE_JSON('[1,10]') AS v UNION ALL SELECT PARSE_JSON('[1,2]')) SELECT TO_JSON(MIN(v)) AS result FROM t",
            expected_outcome: Ok("[1,2]"),
        },
        FirstValueTestCase {
            description: "a lone nested array needs only its kind even beside distinct objects",
            sql: r#"WITH t AS (SELECT PARSE_JSON('[[1]]') AS v UNION ALL SELECT PARSE_JSON('{"a":1}') UNION ALL SELECT PARSE_JSON('{}')) SELECT TO_JSON(MAX(v)) AS result FROM t"#,
            expected_outcome: Ok("[[1]]"),
        },
        FirstValueTestCase {
            description: "distinct nested arrays cannot rely on JSON spelling",
            sql: "WITH t AS (SELECT PARSE_JSON('[[1]]') AS v UNION ALL SELECT PARSE_JSON('[[2]]')) SELECT TO_JSON(MAX(v)) AS result FROM t",
            expected_outcome: Err("array_sort_order"),
        },
        FirstValueTestCase {
            description: "an object with several keys cannot sort by its first key alone",
            sql: r#"WITH t AS (SELECT PARSE_JSON('{"a":1,"b":2}') AS v UNION ALL SELECT PARSE_JSON('{}')) SELECT TO_JSON(v) AS result FROM t ORDER BY v"#,
            expected_outcome: Err("array_sort_order"),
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
fn given_typed_builds_holding_a_float_when_converting_then_results_leave_as_snowflake_json() {
    let test_cases = [
        FirstValueTestCase {
            description: "two boxed numbers compare as doubles",
            sql: "SELECT TO_VARIANT(1.25::FLOAT) <> TO_VARIANT(1.5::FLOAT) AS v",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "an integer exactly representable in a double compares on either side",
            sql: "SELECT 12 = TO_VARIANT(12::FLOAT) AND TO_VARIANT(13::FLOAT) <> 12 AS v",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "two integers beyond the exact range must not collapse to one double",
            sql: "SELECT TO_VARIANT(9007199254740992::FLOAT) = 9007199254740993 AS v",
            expected_outcome: Err("a VARIANT built from a FLOAT"),
        },
        FirstValueTestCase {
            description: "a projected object can be read by path and GET",
            sql: "WITH t AS (SELECT OBJECT_CONSTRUCT('n',1.5::FLOAT) AS o) SELECT o:n = GET(o,'n') AND GET(o,'n') = 1.5::FLOAT AS v FROM t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a missing element compares as SQL NULL",
            sql: "SELECT (ARRAY_CONSTRUCT(1.5::FLOAT)[2] = 1.5::FLOAT) IS NULL AS v",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "AS_DOUBLE reads a projected FLOAT without parsing a numeric string",
            sql: "WITH t AS (SELECT OBJECT_CONSTRUCT('n',1.5::FLOAT,'s','1.5') AS o) SELECT AS_DOUBLE(GET(o,'n')) = 1.5::FLOAT AND AS_DOUBLE(o:s) IS NULL AS v FROM t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "IS_DOUBLE distinguishes JSON null from an absent key",
            sql: "WITH t AS (SELECT OBJECT_CONSTRUCT_KEEP_NULL('n',1.5::FLOAT,'k',NULL) AS o) SELECT IS_DOUBLE(o:n) AND NOT IS_DOUBLE(o:k) AND IS_DOUBLE(o:missing) IS NULL AS v FROM t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "REAL aliases inspect an element at a computed index",
            sql: "WITH t AS (SELECT ARRAY_CONSTRUCT(2,1.5::FLOAT)[column1] AS n FROM VALUES (1)) SELECT IS_REAL(n) AND AS_REAL(n) = 1.5::FLOAT AS v FROM t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "adjacent doubles still differ with the box on the right",
            sql: "SELECT 1.0::FLOAT <> TO_VARIANT(1.0000000000000002::FLOAT) AS v",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a mixed object does not prove the selected key is numeric",
            sql: "SELECT OBJECT_CONSTRUCT('k','1','x',2::FLOAT):k = 1::FLOAT AS v",
            expected_outcome: Err("a VARIANT built from a FLOAT"),
        },
        FirstValueTestCase {
            description: "a FLOAT read from a held object is present",
            sql: "SELECT OBJECT_CONSTRUCT_KEEP_NULL('n',1.5::FLOAT):n IS NULL AS v",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "a missing field is SQL NULL, a retained null is JSON null",
            sql: "WITH t AS (SELECT OBJECT_CONSTRUCT_KEEP_NULL('n',1.5::FLOAT,'k',NULL) AS o) SELECT o:missing IS NULL AND GET(o,'k') IS NOT NULL AND IS_NULL_VALUE(o:k) AS v FROM t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a computed object key preserves a whole-valued FLOAT's type",
            sql: "SELECT TYPEOF(GET(OBJECT_CONSTRUCT('n',2::FLOAT),column1)) AS v FROM VALUES ('n')",
            expected_outcome: Ok("DOUBLE"),
        },
        FirstValueTestCase {
            description: "a computed subscript keeps the FLOAT through a projection",
            sql: "WITH t AS (SELECT ARRAY_CONSTRUCT(2,1.5::FLOAT)[column1] AS n FROM VALUES (1)) SELECT TO_JSON(n) AS v FROM t",
            expected_outcome: Ok("1.500000000000000e+00"),
        },
        FirstValueTestCase {
            description: "an out-of-range computed index gives SQL NULL",
            sql: "SELECT GET(ARRAY_CONSTRUCT(1.5::FLOAT),column1) IS NULL AS v FROM VALUES (1)",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "an array holding a FLOAT is written with the double as %.15e",
            sql: "SELECT ARRAY_CONSTRUCT(1.5::FLOAT, 2) AS v",
            expected_outcome: Ok("[1.500000000000000e+00,2]"),
        },
        FirstValueTestCase {
            description: "a held object passes through a CTE and leaves as JSON",
            sql: "WITH t AS (SELECT OBJECT_CONSTRUCT('k', 0.5::FLOAT) AS o) SELECT o FROM t",
            expected_outcome: Ok("{\"k\":5.000000000000000e-01}"),
        },
        FirstValueTestCase {
            description: "a held object passes through a star and leaves as JSON",
            sql: "WITH t AS (SELECT OBJECT_CONSTRUCT('k', 0.5::FLOAT) AS o) SELECT * FROM t",
            expected_outcome: Ok("{\"k\":5.000000000000000e-01}"),
        },
        FirstValueTestCase {
            description: "DISTINCT over a star keeps a homogeneous FLOAT array",
            sql: "WITH t AS (SELECT ARRAY_CONSTRUCT(0.5::FLOAT) AS v) SELECT DISTINCT * FROM t",
            expected_outcome: Ok("[5.000000000000000e-01]"),
        },
        FirstValueTestCase {
            description: "a held value from a scalar subquery keeps its type",
            sql: "SELECT (SELECT TO_VARIANT(0.5::FLOAT)) AS v",
            expected_outcome: Ok("5.000000000000000e-01"),
        },
        FirstValueTestCase {
            description: "TO_VARCHAR of a held double raises float_text, as ::VARCHAR does",
            sql: "SELECT TO_VARCHAR(TO_VARIANT(0.5::FLOAT)) AS v",
            expected_outcome: Err("float_text"),
        },
        FirstValueTestCase {
            description: "a held FLOAT that is negative zero raises json_fidelity",
            sql: "SELECT TO_VARIANT(-0.0::FLOAT) AS v",
            expected_outcome: Err("json_fidelity"),
        },
        FirstValueTestCase {
            description: "an unchosen object never evaluates the guarded FLOAT",
            sql: "SELECT COALESCE(TO_JSON(IFF(FALSE, OBJECT_CONSTRUCT('a', -0.0::FLOAT), NULL)), 'absent') AS v",
            expected_outcome: Ok("absent"),
        },
        FirstValueTestCase {
            description: "choosing the same object still guards negative zero",
            sql: "SELECT TO_JSON(IFF(TRUE, OBJECT_CONSTRUCT('a', -0.0::FLOAT), NULL)) AS v",
            expected_outcome: Err("json_fidelity"),
        },
        FirstValueTestCase {
            description: "a NULL condition picks the nested FLOAT on the false branch",
            sql: "WITH t AS (SELECT ARRAY_CONSTRUCT(1.5::FLOAT) AS a) \
                  SELECT TO_JSON(IFF(NULL,NULL,a[0])) AS v FROM t",
            expected_outcome: Ok("1.500000000000000e+00"),
        },
        FirstValueTestCase {
            description: "a true condition skips the guarded false branch",
            sql: "SELECT COALESCE(TO_JSON(IFF(TRUE,NULL,OBJECT_CONSTRUCT('a',-0.0::FLOAT))), 'absent') AS v",
            expected_outcome: Ok("absent"),
        },
        FirstValueTestCase {
            description: "a false condition preserves the guard on the selected branch",
            sql: "SELECT TO_JSON(IFF(FALSE,NULL,OBJECT_CONSTRUCT('a',-0.0::FLOAT))) AS v",
            expected_outcome: Err("json_fidelity"),
        },
        FirstValueTestCase {
            description: "an object on the other branch is not a NULL alternative",
            sql: "SELECT TO_JSON(IFF(TRUE, OBJECT_CONSTRUCT('a', 1.5::FLOAT), OBJECT_CONSTRUCT('a', 2))) AS v",
            expected_outcome: Err("a VARIANT built from a FLOAT"),
        },
        FirstValueTestCase {
            description: "a held negative infinity is written as -Infinity, as recorded",
            sql: "SELECT TO_JSON(TO_VARIANT('-inf'::FLOAT)) AS v",
            expected_outcome: Ok("-Infinity"),
        },
        FirstValueTestCase {
            description: "an array holding negative infinity is written with it, as recorded",
            sql: "SELECT TO_JSON(ARRAY_CONSTRUCT('-inf'::FLOAT)) AS v",
            expected_outcome: Ok("[-Infinity]"),
        },
        FirstValueTestCase {
            description: "a held NaN is written as NaN, as recorded",
            sql: "SELECT TO_JSON(TO_VARIANT('nan'::FLOAT)) AS v",
            expected_outcome: Ok("NaN"),
        },
        FirstValueTestCase {
            description: "a held infinity is written as Infinity, as recorded",
            sql: "SELECT TO_JSON('inf'::FLOAT::VARIANT) AS v",
            expected_outcome: Ok("Infinity"),
        },
        FirstValueTestCase {
            description: "a held infinity keeps its type, as recorded",
            sql: "SELECT TYPEOF(TO_VARIANT('inf'::FLOAT)) AS v",
            expected_outcome: Ok("DOUBLE"),
        },
        FirstValueTestCase {
            description: "an object holding NaN beside a number is written with both, as recorded",
            sql: "SELECT TO_JSON(OBJECT_CONSTRUCT('x', 'nan'::FLOAT::VARIANT, 'y', 1.5::FLOAT::VARIANT)) AS v",
            expected_outcome: Ok("{\"x\":NaN,\"y\":1.500000000000000e+00}"),
        },
        FirstValueTestCase {
            description: "an object field holding NaN reads back as text, as recorded",
            sql: "SELECT OBJECT_CONSTRUCT('a', 'nan'::FLOAT::VARIANT):a::VARCHAR AS v",
            expected_outcome: Ok("NaN"),
        },
        FirstValueTestCase {
            description: "an object field holding infinity reads back as a FLOAT, as recorded",
            sql: "SELECT OBJECT_CONSTRUCT('a', 'inf'::FLOAT::VARIANT):a::FLOAT::VARCHAR AS v",
            expected_outcome: Ok("inf"),
        },
        FirstValueTestCase {
            description: "DISTINCT keeps a directly constructed FLOAT array",
            sql: "SELECT DISTINCT ARRAY_CONSTRUCT(0.5::FLOAT) AS v",
            expected_outcome: Ok("[5.000000000000000e-01]"),
        },
        FirstValueTestCase {
            description: "ORDER BY the position of a held output is refused",
            sql: "SELECT TO_VARIANT(0.5::FLOAT) AS v ORDER BY 1",
            expected_outcome: Err("a VARIANT built from a FLOAT"),
        },
        FirstValueTestCase {
            description: "IN over a held subquery column is refused",
            sql: "SELECT PARSE_JSON('1') IN (SELECT TO_VARIANT(0.5::FLOAT)) AS v",
            expected_outcome: Err("a VARIANT built from a FLOAT"),
        },
        FirstValueTestCase {
            description: "an object field holding a FLOAT has the FLOAT's text, as recorded",
            sql: "SELECT OBJECT_CONSTRUCT('k', 0.30000000000000004::FLOAT):k::VARCHAR AS v",
            expected_outcome: Ok("0.3"),
        },
        FirstValueTestCase {
            description: "an array element holding a FLOAT has the FLOAT's text, as recorded",
            sql: "SELECT ARRAY_CONSTRUCT(1e15::FLOAT)[0]::VARCHAR AS v",
            expected_outcome: Ok("1e+15"),
        },
        FirstValueTestCase {
            description: "an element's text keeps the FLOAT's ten significant digits below one, as recorded",
            sql: "SELECT OBJECT_CONSTRUCT('k', 3.141592653589793::FLOAT):k::VARCHAR AS v",
            expected_outcome: Ok("3.141592654"),
        },
        FirstValueTestCase {
            description: "a whole FLOAT element is written without a point, as recorded",
            sql: "SELECT ARRAY_CONSTRUCT(123456789::FLOAT)[0]::VARCHAR AS v",
            expected_outcome: Ok("123456789"),
        },
        FirstValueTestCase {
            description: "an element with two whole digits is written with eleven, as recorded",
            sql: "SELECT OBJECT_CONSTRUCT('k', 12.345678901234567::FLOAT):k::VARCHAR AS v",
            expected_outcome: Ok("12.345678901"),
        },
        FirstValueTestCase {
            description: "a subnormal element has ten significant digits, as recorded",
            sql: "SELECT ARRAY_CONSTRUCT(5e-324::FLOAT)[0]::VARCHAR AS v",
            expected_outcome: Ok("4.940656458e-324"),
        },
        FirstValueTestCase {
            description: "a FLOAT near one is written with ten significant digits, as recorded",
            sql: "SELECT 3.141592653589793::FLOAT::VARCHAR AS v",
            expected_outcome: Ok("3.141592654"),
        },
        FirstValueTestCase {
            description: "a FLOAT below a million is written with fifteen, as recorded",
            sql: "SELECT 123456.78901234567::FLOAT::VARCHAR AS v",
            expected_outcome: Ok("123456.789012346"),
        },
        FirstValueTestCase {
            description: "a FLOAT past 2^53 is written with fifteen, as recorded",
            sql: "SELECT 9007199254740992::FLOAT::VARCHAR AS v",
            expected_outcome: Ok("9.00719925474099e+15"),
        },
        FirstValueTestCase {
            description: "the text of a held double at the root still raises, as Snowflake may fold it",
            sql: "SELECT TO_VARIANT(1e15::FLOAT)::VARCHAR AS v",
            expected_outcome: Err("float_text"),
        },
        FirstValueTestCase {
            description: "OBJECT_AGG of a FLOAT made a VARIANT writes the double as %.15e, as recorded",
            sql: "SELECT TO_JSON(OBJECT_AGG('x', 1.0::FLOAT::VARIANT)) AS v",
            expected_outcome: Ok("{\"x\":1.000000000000000e+00}"),
        },
        FirstValueTestCase {
            description: "a key of OBJECT_AGG over a FLOAT made a VARIANT keeps the DOUBLE",
            sql: "SELECT TYPEOF(OBJECT_AGG('x', 1.0::FLOAT::VARIANT):x) AS v",
            expected_outcome: Ok("DOUBLE"),
        },
        FirstValueTestCase {
            description: "OBJECT_AGG of a negative zero FLOAT made a VARIANT raises json_fidelity",
            sql: "SELECT OBJECT_AGG('y', '-0.0'::FLOAT::VARIANT) AS v",
            expected_outcome: Err("json_fidelity"),
        },
        FirstValueTestCase {
            description: "a date-shaped string beside a DATE has no uniform leaf kind",
            sql: "SELECT TYPEOF(OBJECT_CONSTRUCT('day','2025-01-01'::DATE,'s','2025-01-02'):s) AS v",
            expected_outcome: Err("variant_typed_values"),
        },
        FirstValueTestCase {
            description: "IFF does not coerce a held array and a JSON array to one storage type",
            sql: "SELECT TO_JSON(IFF(TRUE,ARRAY_CONSTRUCT(1.5::FLOAT),ARRAY_CONSTRUCT(2))) AS v",
            expected_outcome: Err("a VARIANT built from a FLOAT"),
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
fn given_typed_operands_when_converting_then_only_proved_step_sites_are_placed() {
    let test_cases = [
        PlacedStepsTestCase {
            description: "a comparison marks the single digit cast, not the predicate",
            sql: "WITH t AS (SELECT 1 AS n) SELECT COVAR_POP(n,n) AS r FROM t WHERE n < 0",
            holding: Holding::Json,
            expected_steps: &[
                "snowflake.number_to_float",
                "snowflake.covar_pop",
                "snowflake.one_digit",
            ],
        },
        PlacedStepsTestCase {
            description: "a scaled zero is outside the integer proof",
            sql: "WITH t AS (SELECT 1 AS n) SELECT COVAR_POP(n,n) AS r FROM t WHERE n < 0.0",
            holding: Holding::Json,
            expected_steps: &["snowflake.number_to_float", "snowflake.covar_pop"],
        },
        PlacedStepsTestCase {
            description: "an outer filter does not supply a nested covariance",
            sql: "WITH t AS (SELECT 1 AS n) SELECT (SELECT COVAR_POP(n,n) AS c FROM t) AS r FROM t WHERE n < 0",
            holding: Holding::Json,
            expected_steps: &["snowflake.number_to_float", "snowflake.covar_pop"],
        },
        PlacedStepsTestCase {
            description: "the same predicate outside a pair aggregate stays unmarked",
            sql: "WITH t AS (SELECT 1 AS n) SELECT n FROM t WHERE n < 0",
            holding: Holding::Json,
            expected_steps: &[],
        },
        PlacedStepsTestCase {
            description: "a base-table VARIANT is JSON text as DuckDB writes it, so its output is a step site",
            sql: "SELECT payload FROM events",
            holding: Holding::Json,
            expected_steps: &["snowflake.json_output"],
        },
        PlacedStepsTestCase {
            description: "a chained VARIANT keeps the upstream model's spelling, so its output is no step site",
            sql: "SELECT payload FROM events",
            holding: Holding::Chained,
            expected_steps: &[],
        },
        PlacedStepsTestCase {
            description: "::VARCHAR of a base-table VARIANT is a step site",
            sql: "SELECT payload::VARCHAR AS t FROM events",
            holding: Holding::Json,
            expected_steps: &["snowflake.variant_text"],
        },
        PlacedStepsTestCase {
            description: "two equal ::VARCHAR reads are one site written alike, so a DISTINCT aggregate ordered by its own value converts, its array a VARIANT output",
            sql: "SELECT ARRAY_AGG(DISTINCT payload::VARCHAR) WITHIN GROUP (ORDER BY payload::VARCHAR) AS t FROM events",
            holding: Holding::Json,
            expected_steps: &["snowflake.variant_text", "snowflake.json_output"],
        },
        PlacedStepsTestCase {
            description: "::VARCHAR of a chained VARIANT is no step site",
            sql: "SELECT payload::VARCHAR AS t FROM events",
            holding: Holding::Chained,
            expected_steps: &[],
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            placed_steps(test_case.sql, test_case.holding),
            Ok(test_case
                .expected_steps
                .iter()
                .map(|step| (*step).to_owned())
                .collect()),
            "{}",
            test_case.description
        );
    }
}

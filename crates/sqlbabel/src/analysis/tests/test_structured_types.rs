use crate::analysis::tests::helpers::{
    shop_first_outcome, shop_result, shop_row_count, sorted_rows,
};
use crate::analysis::tests::test_types::{
    FirstValueTestCase, SetResultTestCase, StructuredTypeTestCase,
};

#[test]
fn given_structured_casts_when_reading_scalars_then_the_declared_types_survive() {
    let test_cases = [SetResultTestCase {
        description: "structured scalar reads preserve precision and null positions",
        sql: r#"SELECT PARSE_JSON('["1e2",null]')::ARRAY(NUMBER)[0] AS n,
        ARRAY_SIZE(PARSE_JSON('[1,null]')::ARRAY(VARCHAR)) AS len,
        PARSE_JSON('{"01":"a"}')::MAP(NUMBER,VARCHAR)[1] AS label,
        (PARSE_JSON('{"x":-1.5}')::OBJECT(x NUMBER)):x AS x"#
            .to_owned(),
        expected_columns: vec![
            "N DECIMAL(38,0)",
            "LEN DECIMAL(9,0)",
            "LABEL VARCHAR",
            "X DECIMAL(38,0)",
        ],
        expected_rows: sorted_rows(&[&["100", "2", "a", "-2"]]),
    }];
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
fn given_invalid_siblings_when_reading_a_scalar_then_the_whole_cast_is_checked() {
    let test_cases = [
        FirstValueTestCase {
            description: "the size keeps a typed NULL position",
            sql: "SELECT ARRAY_SIZE(ARRAY_CONSTRUCT_STRUCTURED(3, NULL::NUMBER, 7)) AS n",
            expected_outcome: Ok("3"),
        },
        FirstValueTestCase {
            description: "a typed NULL field survives the VARIANT cast",
            sql: "SELECT ARRAY_SIZE(OBJECT_KEYS(OBJECT_CONSTRUCT_KEEP_NULL_STRUCTURED('id', 3, 'note', NULL::VARCHAR)::VARIANT)) AS n",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "JSON cannot represent an undefined element",
            sql: "SELECT ARRAY_CONSTRUCT_STRUCTURED(3, NULL::NUMBER)::VARIANT AS a",
            expected_outcome: Err("json_fidelity"),
        },
        FirstValueTestCase {
            description: "invalid unselected array element",
            sql: r#"SELECT PARSE_JSON('[1,"abc"]')::ARRAY(NUMBER)[0] AS n"#,
            expected_outcome: Err("sqlbabel:220000"),
        },
        FirstValueTestCase {
            description: "colliding numeric keys never silently overwrite",
            sql: r#"SELECT PARSE_JSON('{"01":"a","1":"b"}')::MAP(NUMBER,VARCHAR)[1] AS v"#,
            expected_outcome: Err("json_fidelity"),
        },
        FirstValueTestCase {
            description: "invalid unselected object field",
            sql: r#"SELECT (PARSE_JSON('{"a":1,"b":"bad"}')::OBJECT(a NUMBER,b NUMBER)):a AS n"#,
            expected_outcome: Err("sqlbabel:220000"),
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
fn given_a_cast_to_a_structured_type_when_converting_then_it_is_refused_as_not_supported_yet() {
    let test_cases = [
        StructuredTypeTestCase {
            description: "a cast to ARRAY of a type",
            sql: "SELECT note::ARRAY(VARCHAR) AS a FROM customers",
            expected_refusal: Err(vec![
                "casting to the structured type ARRAY(VARCHAR) is not supported yet".to_owned()
            ]),
        },
        StructuredTypeTestCase {
            description: "a CAST to OBJECT with fields",
            sql: "SELECT CAST(payload AS OBJECT(a VARCHAR NOT NULL, b NUMBER(10,2))) AS o FROM events",
            expected_refusal: Err(vec![
                "casting to the structured type OBJECT(a VARCHAR NOT NULL, b NUMBER(10, 2)) is not supported yet".to_owned()
            ]),
        },
        StructuredTypeTestCase {
            description: "a TRY_CAST to MAP",
            sql: "SELECT TRY_CAST(payload AS MAP(VARCHAR, NUMBER)) AS m FROM events",
            expected_refusal: Err(vec![
                "casting to the structured type MAP(VARCHAR, NUMBER) is not supported yet".to_owned()
            ]),
        },
        StructuredTypeTestCase {
            description: "a nested structured type",
            sql: "SELECT payload::ARRAY(OBJECT(k ARRAY(INT))) AS n FROM events",
            expected_refusal: Err(vec![
                "casting to the structured type ARRAY(OBJECT(k ARRAY(INT))) is not supported yet".to_owned()
            ]),
        },
        StructuredTypeTestCase {
            description: "a structured result cannot escape through a projection",
            sql: "SELECT PARSE_JSON(note)::ARRAY(NUMBER) AS a FROM customers",
            expected_refusal: Err(vec![
                "casting to the structured type ARRAY(NUMBER) is not supported yet".to_owned()
            ]),
        },
        StructuredTypeTestCase {
            description: "an undeclared field fails even when there are no input rows",
            sql: "SELECT (PARSE_JSON(note)::OBJECT(city VARCHAR)):zip AS n FROM customers WHERE FALSE",
            expected_refusal: Err(vec![
                "the structured OBJECT does not declare field zip; Snowflake rejects this read before execution".to_owned()
            ]),
        },
        StructuredTypeTestCase {
            description: "a plain ARRAY stays the semi-structured type",
            sql: "SELECT payload::ARRAY AS a FROM events",
            expected_refusal: Ok(2),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            shop_row_count(test_case.sql),
            test_case.expected_refusal,
            "{}",
            test_case.description
        );
    }
}

use crate::macros::tests::helpers::{Outcome, helpers, read, shown};
use crate::macros::tests::test_types::JsonReadTestCase;

#[test]
fn given_text_when_trying_to_read_it_as_json_then_version_2_reads_what_version_1_reads() {
    let fidelity = "json_fidelity#s: text DuckDB does not read as JSON, which Snowflake may read";
    let test_cases = [
        JsonReadTestCase {
            description: "JSON",
            text: r#"{"a":[1,"x"]}"#,
            expected_outcome: Ok(Some(r#"{"a":[1,"x"]}"#)),
        },
        JsonReadTestCase {
            description: "blank text",
            text: "  ",
            expected_outcome: Ok(None),
        },
        JsonReadTestCase {
            description: "an unfinished object",
            text: "{bad",
            expected_outcome: Ok(None),
        },
        JsonReadTestCase {
            description: "an unfinished array",
            text: "[1,",
            expected_outcome: Ok(None),
        },
        JsonReadTestCase {
            description: "a word without brackets, which Snowflake may read",
            text: "abc",
            expected_outcome: Err(fidelity),
        },
        JsonReadTestCase {
            description: "a closed array followed by an open one",
            text: "[][",
            expected_outcome: Err(fidelity),
        },
        JsonReadTestCase {
            description: "markup",
            text: "<p>",
            expected_outcome: Ok(None),
        },
    ];
    let connection = helpers();
    for test_case in test_cases {
        let outcomes: Vec<Outcome> = [
            "sqlbabel.json_read_v1('#s', ?, true)",
            "sqlbabel.json_read_v2('#s', ?, true)",
            "sqlbabel.json_checked_v2('#s', ?, true, []::VARCHAR[], []::VARCHAR[])",
        ]
        .into_iter()
        .map(|call| read(&connection, (call, test_case.text)))
        .collect();

        assert_eq!(
            shown(&outcomes),
            [test_case.expected_outcome; 3],
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_json_numbers_when_read_for_databricks_then_exponents_and_zero_fractions_read_as_duckdb_reads_them()
 {
    let snowflake_numbers = "json_fidelity#s: JSON with a number, word or comma DuckDB may read differently from Snowflake";
    let databricks_numbers = "json_fidelity#s: JSON with a number, word or comma DuckDB may read differently from Databricks";
    let below_normal = "json_fidelity#s: JSON with a number below the least normal double, which no recording shows Databricks reading";
    let test_cases = [
        (
            JsonReadTestCase {
                description: "an exponent past the largest double, recorded reading as Infinity",
                text: r#"{"x":1e400,"y":true}"#,
                expected_outcome: Ok(Some(r#"{"x":1e400,"y":true}"#)),
            },
            Err(snowflake_numbers),
        ),
        (
            JsonReadTestCase {
                description: "an exponent within the double range",
                text: r#"[1.5e0,-2E+3]"#,
                expected_outcome: Ok(Some("[1.5,-2000.0]")),
            },
            Err(snowflake_numbers),
        ),
        (
            JsonReadTestCase {
                description: "negative zero, recorded keeping its sign",
                text: r#"{"x":-0.0,"y":1}"#,
                expected_outcome: Ok(Some(r#"{"x":-0.0,"y":1}"#)),
            },
            Err(snowflake_numbers),
        ),
        (
            JsonReadTestCase {
                description: "a zero fraction, which Snowflake reads as a whole number",
                text: r#"{"x":2.00}"#,
                expected_outcome: Ok(Some(r#"{"x":2.0}"#)),
            },
            Ok(Some(r#"{"x":2}"#)),
        ),
        (
            JsonReadTestCase {
                description: "an exponent below the least normal double",
                text: r#"{"x":1e-400}"#,
                expected_outcome: Err(below_normal),
            },
            Err(snowflake_numbers),
        ),
        (
            JsonReadTestCase {
                description: "a trailing comma after an admitted number",
                text: r#"[1e2,]"#,
                expected_outcome: Err(databricks_numbers),
            },
            Err(snowflake_numbers),
        ),
        (
            JsonReadTestCase {
                description: "a word outside a string beside an admitted number",
                text: r#"[1e2,NaN]"#,
                expected_outcome: Err(databricks_numbers),
            },
            Err(snowflake_numbers),
        ),
    ];
    let connection = helpers();
    for (test_case, snowflake_outcome) in test_cases {
        let outcomes: Vec<Outcome> = [
            "sqlbabel.databricks_json_read_v1('#s', ?, false)",
            "sqlbabel.databricks_json_checked_v1('#s', ?, false, []::VARCHAR[], []::VARCHAR[])",
            "sqlbabel.json_checked_v2('#s', ?, false, []::VARCHAR[], []::VARCHAR[])",
        ]
        .into_iter()
        .map(|call| read(&connection, (call, test_case.text)))
        .collect();

        assert_eq!(
            shown(&outcomes),
            [
                test_case.expected_outcome,
                test_case.expected_outcome,
                snowflake_outcome
            ],
            "{}",
            test_case.description
        );
    }
}

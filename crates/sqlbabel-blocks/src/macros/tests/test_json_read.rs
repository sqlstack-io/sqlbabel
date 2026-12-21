use crate::macros::tests::helpers::{Outcome, helpers, read, shown};
use crate::macros::tests::test_types::{
    CollectionReadTestCase, JacksonReadTestCase, JsonReadTestCase, VersionedJsonReadTestCase,
};

#[test]
fn given_text_when_trying_to_read_it_as_json_then_version_2_reads_what_version_1_reads() {
    let fidelity = "json_fidelity#s: text DuckDB does not read as JSON, which Snowflake may read";
    let test_cases = [
        VersionedJsonReadTestCase {
            description: "JSON",
            text: r#"{"a":[1,"x"]}"#,
            expected_outcome: Ok(Some(r#"{"a":[1,"x"]}"#)),
            expected_v1_outcome: None,
        },
        VersionedJsonReadTestCase {
            description: "blank text",
            text: "  ",
            expected_outcome: Ok(None),
            expected_v1_outcome: None,
        },
        VersionedJsonReadTestCase {
            description: "an unfinished object",
            text: "{bad",
            expected_outcome: Ok(None),
            expected_v1_outcome: None,
        },
        VersionedJsonReadTestCase {
            description: "an unfinished array",
            text: "[1,",
            expected_outcome: Ok(None),
            expected_v1_outcome: None,
        },
        VersionedJsonReadTestCase {
            description: "a word without brackets, which Snowflake may read",
            text: "abc",
            expected_outcome: Err(fidelity),
            // DuckDB 2.0.1 splits an empty string by an empty delimiter into no characters
            // (DuckDB 3838f6bfc0), so v1's bracket count, which starts from the first bracket,
            // reduces an empty list for text holding none. Its released body stays as it is;
            // v2 counts from an initial value and raises the fidelity message.
            expected_v1_outcome: Some(Err(
                "Parameter Not Allowed Error: Cannot perform list_reduce on an empty input list",
            )),
        },
        VersionedJsonReadTestCase {
            description: "a closed array followed by an open one",
            text: "[][",
            expected_outcome: Err(fidelity),
            expected_v1_outcome: None,
        },
        VersionedJsonReadTestCase {
            description: "markup",
            text: "<p>",
            expected_outcome: Ok(None),
            expected_v1_outcome: None,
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

        let v1 = test_case
            .expected_v1_outcome
            .unwrap_or(test_case.expected_outcome);
        assert_eq!(
            shown(&outcomes),
            [v1, test_case.expected_outcome, test_case.expected_outcome],
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_whole_tokens_when_trying_json_then_only_proven_invalid_forms_become_null() {
    let test_cases = [
        JsonReadTestCase {
            description: "two bare words",
            text: "bad text",
            expected_outcome: Ok(None),
        },
        JsonReadTestCase {
            description: "a boolean followed by letters",
            text: "truex",
            expected_outcome: Ok(None),
        },
        JsonReadTestCase {
            description: "an integer followed by letters",
            text: "123abc",
            expected_outcome: Ok(None),
        },
        JsonReadTestCase {
            description: "a date outside quotes",
            text: "2025-01-01",
            expected_outcome: Ok(None),
        },
        JsonReadTestCase {
            description: "a missing value",
            text: "{a:}",
            expected_outcome: Ok(None),
        },
        JsonReadTestCase {
            description: "a single-quoted word",
            text: "'abc'",
            expected_outcome: Ok(Some(r#""abc""#)),
        },
        JsonReadTestCase {
            description: "a quoted word is already valid JSON",
            text: r#""truex""#,
            expected_outcome: Ok(Some(r#""truex""#)),
        },
        JsonReadTestCase {
            description: "an unquoted object key may be valid in Snowflake",
            text: "{x:1}",
            expected_outcome: Err(
                "json_fidelity#s: text DuckDB does not read as JSON, which Snowflake may read",
            ),
        },
    ];
    let connection = helpers();
    let call = "sqlbabel.json_checked_v4('#s', ?, true, []::VARCHAR[], []::VARCHAR[])";
    for test_case in test_cases {
        let outcome = read(&connection, (call, test_case.text));
        assert_eq!(
            shown(&[outcome]),
            [test_case.expected_outcome],
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_unquoted_keys_when_trying_json_then_only_a_single_integer_field_is_normalized() {
    let test_cases = [
        JsonReadTestCase {
            description: "a bare word as an object key",
            text: "{status:1}",
            expected_outcome: Ok(Some(r#"{"status":1}"#)),
        },
        JsonReadTestCase {
            description: "a single bare key preserves case and sign",
            text: " { Count_2 : -17 } ",
            expected_outcome: Ok(Some(r#"{"Count_2":-17}"#)),
        },
        JsonReadTestCase {
            description: "a string containing the same text remains a string",
            text: r#""{a:1}""#,
            expected_outcome: Ok(Some(r#""{a:1}""#)),
        },
        JsonReadTestCase {
            description: "multiple fields still go through the fidelity guard",
            text: "{a:1,b:2}",
            expected_outcome: Err(
                "json_fidelity#s: text DuckDB does not read as JSON, which Snowflake may read",
            ),
        },
    ];
    let connection = helpers();
    let call = "sqlbabel.json_checked_v5('#s', ?, true, []::VARCHAR[], []::VARCHAR[])";
    for test_case in test_cases {
        let outcome = read(&connection, (call, test_case.text));
        assert_eq!(
            shown(&[outcome]),
            [test_case.expected_outcome],
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_lenient_json_when_normalizing_then_quoted_and_nested_tokens_are_not_rewritten() {
    let test_cases = [
        JsonReadTestCase {
            description: "a whole hexadecimal integer",
            text: "0x2A",
            expected_outcome: Ok(Some("42")),
        },
        JsonReadTestCase {
            description: "an object keeps an undefined member as JSON null",
            text: r#"{"units":undefined}"#,
            expected_outcome: Ok(Some(r#"{"units":null}"#)),
        },
        JsonReadTestCase {
            description: "a trailing comma ends an object without adding a member",
            text: r#"{"units":-7,}"#,
            expected_outcome: Ok(Some(r#"{"units":-7}"#)),
        },
        JsonReadTestCase {
            description: "a quoted hexadecimal value retains its spelling",
            text: r#""0x2A""#,
            expected_outcome: Ok(Some(r#""0x2A""#)),
        },
        JsonReadTestCase {
            description: "a leading decimal point gains the zero",
            text: ".25",
            expected_outcome: Ok(Some("0.25")),
        },
        JsonReadTestCase {
            description: "a quoted token stays text",
            text: r#""undefined""#,
            expected_outcome: Ok(Some(r#""undefined""#)),
        },
        JsonReadTestCase {
            description: "only the complete token becomes SQL NULL",
            text: "undefined",
            expected_outcome: Ok(None),
        },
        JsonReadTestCase {
            description: "an undefined slot is not JSON null",
            text: "[undefined]",
            expected_outcome: Err(
                "json_fidelity#s: text DuckDB does not read as JSON, which Snowflake may read",
            ),
        },
    ];
    let connection = helpers();
    for call in [
        "sqlbabel.json_checked_v7('#s', ?, true, []::VARCHAR[], []::VARCHAR[])",
        "sqlbabel.json_checked_v7('#s', ?, false, []::VARCHAR[], []::VARCHAR[])",
    ] {
        for test_case in &test_cases {
            let outcome = read(&connection, (call, test_case.text));
            assert_eq!(
                shown(&[outcome]),
                [test_case.expected_outcome],
                "{}",
                test_case.description
            );
        }
    }
}

#[test]
fn given_json_numbers_when_read_for_databricks_then_exponents_and_zero_fractions_read_as_duckdb_reads_them()
 {
    let snowflake_numbers = "json_fidelity#s: JSON with a number, word or comma DuckDB may read differently from Snowflake";
    let databricks_numbers = "json_fidelity#s: JSON with a number, word or comma DuckDB may read differently from Databricks";
    let below_normal = "json_fidelity#s: JSON with a number below the least normal double, which no recording shows Databricks reading";
    let test_cases = [
        JacksonReadTestCase {
            description: "an exponent past the largest double, recorded reading as Infinity",
            text: r#"{"x":1e400,"y":true}"#,
            expected_outcome: Ok(Some(r#"{"x":1e400,"y":true}"#)),
            expected_snowflake_outcome: Err(snowflake_numbers),
        },
        JacksonReadTestCase {
            description: "an exponent within the double range",
            text: r#"[1.5e0,-2E+3]"#,
            expected_outcome: Ok(Some("[1.5,-2000.0]")),
            expected_snowflake_outcome: Err(snowflake_numbers),
        },
        JacksonReadTestCase {
            description: "negative zero, recorded keeping its sign",
            text: r#"{"x":-0.0,"y":1}"#,
            expected_outcome: Ok(Some(r#"{"x":-0.0,"y":1}"#)),
            expected_snowflake_outcome: Err(snowflake_numbers),
        },
        JacksonReadTestCase {
            description: "a zero fraction, which Snowflake reads as a whole number",
            text: r#"{"x":2.00}"#,
            expected_outcome: Ok(Some(r#"{"x":2.0}"#)),
            expected_snowflake_outcome: Ok(Some(r#"{"x":2}"#)),
        },
        JacksonReadTestCase {
            description: "an exponent below the least normal double",
            text: r#"{"x":1e-400}"#,
            expected_outcome: Err(below_normal),
            expected_snowflake_outcome: Err(snowflake_numbers),
        },
        JacksonReadTestCase {
            description: "a trailing comma after an admitted number",
            text: r#"[1e2,]"#,
            expected_outcome: Err(databricks_numbers),
            expected_snowflake_outcome: Err(snowflake_numbers),
        },
        JacksonReadTestCase {
            description: "a word outside a string beside an admitted number",
            text: r#"[1e2,NaN]"#,
            expected_outcome: Err(databricks_numbers),
            expected_snowflake_outcome: Err(snowflake_numbers),
        },
    ];
    let connection = helpers();
    for test_case in test_cases {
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
                test_case.expected_snowflake_outcome
            ],
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_repeated_keys_when_read_for_a_databricks_array_then_only_the_top_level_object_may_repeat_one()
 {
    let repeated = "json_fidelity#s: JSON with a key repeated in one object";
    let below_normal = "json_fidelity#s: JSON with a number below the least normal double, which no recording shows Databricks reading";
    let test_cases = [
        CollectionReadTestCase {
            description: "a key the top-level object repeats, an object Databricks reads as NULL into an ARRAY",
            text: r#"{"b":1,"a":2,"a":3}"#,
            expected_outcome: Ok(Some(r#"{"b":1,"a":2,"a":3}"#)),
            expected_struct_outcome: Err(repeated),
        },
        CollectionReadTestCase {
            description: "a key repeated in a nested object",
            text: r#"{"a":{"x":1,"x":2}}"#,
            expected_outcome: Err(repeated),
            expected_struct_outcome: Err(repeated),
        },
        CollectionReadTestCase {
            description: "a repeated top-level key whose value repeats a key of its own",
            text: r#"{"a":1,"a":{"x":1,"x":2}}"#,
            expected_outcome: Err(repeated),
            expected_struct_outcome: Err(repeated),
        },
        CollectionReadTestCase {
            description: "a key repeated in an object inside a top-level array",
            text: r#"[{"x":1,"x":2}]"#,
            expected_outcome: Err(repeated),
            expected_struct_outcome: Err(repeated),
        },
        CollectionReadTestCase {
            description: "a key repeated in an object inside a nested array",
            text: r#"{"a":[{"y":1},{"y":2,"y":3}]}"#,
            expected_outcome: Err(repeated),
            expected_struct_outcome: Err(repeated),
        },
        CollectionReadTestCase {
            description: "a repeated top-level key beside an exponent below the least normal double",
            text: r#"{"x":1e-400,"x":1}"#,
            expected_outcome: Err(below_normal),
            expected_struct_outcome: Err(below_normal),
        },
    ];
    let connection = helpers();
    for test_case in test_cases {
        let outcomes: Vec<Outcome> = [
            "sqlbabel.databricks_json_read_v2('#s', ?, false)",
            "sqlbabel.databricks_json_checked_v2('#s', ?, false)",
            "sqlbabel.databricks_json_read_v1('#s', ?, false)",
        ]
        .into_iter()
        .map(|call| read(&connection, (call, test_case.text)))
        .collect();

        assert_eq!(
            shown(&outcomes),
            [
                test_case.expected_outcome,
                test_case.expected_outcome,
                test_case.expected_struct_outcome
            ],
            "{}",
            test_case.description
        );
    }
}

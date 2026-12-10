//! Where a Databricks conversion records the divergence of a runtime guard it writes: on the construct whose rule wrote it.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::tests::test_types::GuardConstructTestCase;

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_a_runtime_guard_when_converting_then_its_divergence_is_recorded_on_the_construct_whose_rule_wrote_it()
 {
    let test_cases = [
        GuardConstructTestCase {
            description: "MINUTE of a text column: its reading of the text is MINUTE's, not the whole query's",
            query: "SELECT minute(s) AS a FROM input",
            expected_constructs: &[("timestamp_text", &["fn:MINUTE"])],
        },
        GuardConstructTestCase {
            description: "ABS around MINUTE: the guard MINUTE wrote stays MINUTE's, ABS adds none",
            query: "SELECT abs(minute(s)) AS a FROM input",
            expected_constructs: &[("timestamp_text", &["fn:MINUTE"])],
        },
        GuardConstructTestCase {
            description: "an IP function of a column relies on the guard itself",
            query: "SELECT ip_prefix_length(s) AS a FROM input",
            expected_constructs: &[("ip_text", &["fn:IP_PREFIX_LENGTH"])],
        },
        GuardConstructTestCase {
            description: "a text column cast to a timestamp: the guard is the cast's",
            query: "SELECT CAST(s AS TIMESTAMP) AS a FROM input",
            expected_constructs: &[("timestamp_text", &["cast:TIMESTAMPTZ"])],
        },
        GuardConstructTestCase {
            description: "TIMESTAMP of a text column, a function named after its type: the guard is the function's",
            query: "SELECT timestamp(s) AS a FROM input",
            expected_constructs: &[("timestamp_text", &["fn:TIMESTAMP"])],
        },
        GuardConstructTestCase {
            description: "a GEOMETRY result column: its writing is the type's, its reading the function's",
            query: "SELECT st_geomfromtext(s) AS a FROM input",
            expected_constructs: &[("shape_text", &["cast:GEOMETRY", "fn:ST_GEOMFROMTEXT"])],
        },
    ];
    for test_case in test_cases {
        let converted =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect("the query converts");
        let recorded: Vec<(&str, Vec<&str>)> = converted
            .provenance
            .divergences
            .iter()
            .map(|(divergence, constructs)| {
                (
                    divergence.as_str(),
                    constructs.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            recorded,
            test_case
                .expected_constructs
                .iter()
                .map(|(divergence, constructs)| (*divergence, constructs.to_vec()))
                .collect::<Vec<_>>(),
            "{}",
            test_case.description
        );
    }
}

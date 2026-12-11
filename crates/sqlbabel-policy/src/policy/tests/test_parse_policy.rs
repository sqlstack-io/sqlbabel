use crate::policy::tests::helpers::observed_error;
use crate::policy::tests::test_types::PolicyTestCase;

#[test]
fn given_policy_text_when_parsing_then_schema_and_rules_are_enforced() {
    let test_cases = [
        PolicyTestCase {
            description: "the base policy is valid",
            replace: "",
            with: "",
            expected_error: None,
        },
        PolicyTestCase {
            description: "a case listed as expecting a declared divergence",
            replace: "failure = \"value\"\n",
            with: "failure = \"value\"\n\n[expected_divergences]\n\"a.toml#x\" = \"hash\"\n",
            expected_error: None,
        },
        PolicyTestCase {
            description: "a case listed as expecting a divergence the policy does not declare",
            replace: "failure = \"value\"\n",
            with: "failure = \"value\"\n\n[expected_divergences]\n\"a.toml#x\" = \"hsah\"\n",
            expected_error: Some("expected_divergences: a.toml#x names unknown divergence `hsah`"),
        },
        PolicyTestCase {
            description: "an unknown top-level key is rejected",
            replace: "schema_version = 2",
            with: "schema_version = 2\noverrides = true",
            expected_error: Some("unknown field `overrides`"),
        },
        PolicyTestCase {
            description: "a misspelt divergence id names the one it is near",
            replace: "failure = \"value\"\n",
            with: "failure = \"value\"\n\n[divergences.hsah]\nreplay = \"warn\"\n",
            expected_error: Some(
                "unknown divergence `hsah` in [divergences.hsah]; did you mean `hash`?",
            ),
        },
        PolicyTestCase {
            description: "a partial divergence entry names the fields it lacks",
            replace: "failure = \"value\"\n",
            with: "failure = \"value\"\n\n[divergences.json_fidelity]\nreplay = \"warn\"\n",
            expected_error: Some(
                "[divergences.json_fidelity] is missing fields `constructs`, `default`, `reason`, `failure`",
            ),
        },
        PolicyTestCase {
            description: "an unknown comparator key is rejected",
            replace: "timestamp_tz = \"instant\"",
            with: "timestamp_tz = \"instant\"\nfloat_tolerance = 0.5",
            expected_error: Some("unknown field `float_tolerance`"),
        },
        PolicyTestCase {
            description: "an unknown conversion budget key is rejected",
            replace: "size_ratio = 2000",
            with: "size_ratio = 2000\nseconds = 120",
            expected_error: Some("unknown field `seconds`"),
        },
        PolicyTestCase {
            description: "an unknown enumeration value is rejected",
            replace: "column_names = \"case_insensitive\"",
            with: "column_names = \"loose\"",
            expected_error: Some("unknown variant `loose`"),
        },
        PolicyTestCase {
            description: "another schema version is rejected",
            replace: "schema_version = 2",
            with: "schema_version = 3",
            expected_error: Some(
                "the policy file is invalid: schema_version is 3, but this build reads version 2",
            ),
        },
        PolicyTestCase {
            description: "a DuckDB pattern may leave a parameter free within a range",
            replace: "duckdb = \"VARCHAR\"",
            with: "duckdb = \"VARCHAR(m)\"\nfree = { m = [1, 10] }",
            expected_error: None,
        },
        PolicyTestCase {
            description: "a free key may not name a parameter the Snowflake side binds",
            replace: "duckdb = \"VARCHAR\"",
            with: "duckdb = \"VARCHAR(n)\"\nfree = { n = [1, 10] }",
            expected_error: Some(
                "frees `n`, which is not one or the difference of two parameters only the DuckDB side names",
            ),
        },
        PolicyTestCase {
            description: "a free range may not be empty",
            replace: "duckdb = \"VARCHAR\"",
            with: "duckdb = \"VARCHAR(m)\"\nfree = { m = [10, 1] }",
            expected_error: Some("frees `m` over the empty range [10, 1]"),
        },
        PolicyTestCase {
            description: "a DuckDB pattern may not use unbound parameters",
            replace: "duckdb = \"VARCHAR\"",
            with: "duckdb = \"VARCHAR(m)\"",
            expected_error: Some(
                "the policy file is invalid: type_equality `VARCHAR(n)` = `VARCHAR(m)` uses \
                 parameters the Snowflake side does not bind: m",
            ),
        },
        PolicyTestCase {
            description: "a built-in default allows or refuses, and is no replay mode",
            replace: "default = \"refuse\"",
            with: "default = \"warn\"",
            expected_error: Some("unknown variant `warn`, expected `allow` or `refuse`"),
        },
        PolicyTestCase {
            description: "a divergence needs construct keys",
            replace: "constructs = [\"fn:HASH\"]",
            with: "constructs = [\"HASH\"]",
            expected_error: Some(
                "the policy file is invalid: divergence `hash` has an invalid construct key `HASH`",
            ),
        },
        PolicyTestCase {
            description: "a session profile must run DuckDB in UTC",
            replace: "duckdb_time_zone = \"UTC\"",
            with: "duckdb_time_zone = \"Europe/London\"",
            expected_error: Some(
                "the policy file is invalid: session profile `utc-v1` needs duckdb_time_zone = \"UTC\" or \"Etc/UTC\"",
            ),
        },
        PolicyTestCase {
            description: "a session profile may pin UTC rather than set it",
            replace: "TIMEZONE = \"UTC\"\nWEEK_START = 0",
            with: "WEEK_START = 0\n\n[session_profiles.utc-v1.pinned]\nTIMEZONE = \"UTC\"",
            expected_error: None,
        },
        PolicyTestCase {
            description: "a fixture-schema default needs a parameter name",
            replace: "TIMEZONE = \"UTC\"\nWEEK_START = 0",
            with: "TIMEZONE = \"UTC\"\nWEEK_START = 0\n\n[session_profiles.utc-v1.fixture_schema]\n\"default collation\" = \"UTF8_BINARY\"",
            expected_error: Some(
                "the policy file is invalid: session profile `utc-v1` has an invalid fixture-schema default name `default collation`",
            ),
        },
        PolicyTestCase {
            description: "a pinned time zone must be UTC too",
            replace: "TIMEZONE = \"UTC\"\nWEEK_START = 0",
            with: "WEEK_START = 0\n\n[session_profiles.utc-v1.pinned]\nTIMEZONE = \"Europe/London\"",
            expected_error: Some(
                "the policy file is invalid: session profile `utc-v1` needs TIMEZONE = \"UTC\"",
            ),
        },
        PolicyTestCase {
            description: "a session profile must run Snowflake in UTC, spelled canonically",
            replace: "TIMEZONE = \"UTC\"",
            with: "TIMEZONE = \"utc\"",
            expected_error: Some(
                "the policy file is invalid: session profile `utc-v1` needs TIMEZONE = \"UTC\"",
            ),
        },
        PolicyTestCase {
            description: "a divergence must declare how it fails",
            replace: "failure = \"value\"\n",
            with: "",
            expected_error: Some("missing field `failure`"),
        },
        PolicyTestCase {
            description: "an assumption, whose failure is a wrong value, cannot be loud",
            replace: "failure = \"value\"",
            with: "failure = \"loud\"\nassumption = true",
            expected_error: Some(
                "the policy file is invalid: divergence `hash` is an assumption, whose failure is \
                 a wrong value, so it cannot be loud",
            ),
        },
        PolicyTestCase {
            description: "a divergence may let 64-bit floats differ by one unit in the last place",
            replace: "failure = \"value\"",
            with: "failure = \"value\"\nfloat64_ulps = 1",
            expected_error: None,
        },
        PolicyTestCase {
            description: "a divergence may let floats differ in their last 4 bits",
            replace: "failure = \"value\"",
            with: "failure = \"value\"\nfloat64_ulps = 16",
            expected_error: None,
        },
        PolicyTestCase {
            description: "no divergence lets floats differ by more than 16 units in the last place",
            replace: "failure = \"value\"",
            with: "failure = \"value\"\nfloat64_ulps = 17",
            expected_error: Some(
                "the policy file is invalid: divergence `hash` lets floats differ by 17 units in the \
                 last place; the most is 16",
            ),
        },
        PolicyTestCase {
            description: "a divergence letting floats differ returns a different value, so is not loud",
            replace: "failure = \"value\"",
            with: "failure = \"loud\"\nfloat64_ulps = 1",
            expected_error: Some(
                "the policy file is invalid: divergence `hash` lets floats differ, whose failure is \
                 a different value, so it cannot be loud",
            ),
        },
        PolicyTestCase {
            description: "an edge-case category must require something",
            replace: "required = [\"null\", \"zero\"]",
            with: "required = []",
            expected_error: Some(
                "the policy file is invalid: edge-case category `numeric` requires no input",
            ),
        },
        PolicyTestCase {
            description: "a tagless edge-case category cannot require an input",
            replace: "required = [\"null\", \"zero\"]",
            with: "required = [\"null\", \"zero\"]\ntagless = true",
            expected_error: Some(
                "the policy file is invalid: edge-case category `numeric` is tagless and cannot \
                 require an input",
            ),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            observed_error(test_case.replace, test_case.with, test_case.expected_error).as_deref(),
            test_case.expected_error,
            "{}",
            test_case.description
        );
    }
}

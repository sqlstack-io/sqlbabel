//! SQLite journals imported and verified: which recorded cells support the result types a conversion claims.

use crate::sqlite::journal::tests::helpers::sqlite_round_trip;
use crate::sqlite::journal::tests::test_types::{SqliteClaimTestCase, SqliteClaimsForTests};

const VALUE_CASE: &str = r#"
[[case]]
id = "value"
description = "An integer."
columns = [{ name = "x1", type = "integer" }]
rows = [["7"]]
query = "SELECT CAST(x1 AS BIGINT) AS r FROM input"
order = "ordered"
tags = ["type-combination"]
"#;

const NULL_CASE: &str = r#"
[[case]]
id = "null"
description = "A NULL, which SQLite records with no storage class."
columns = [{ name = "x1", type = "integer" }]
rows = [["NULL"]]
query = "SELECT CAST(x1 AS BIGINT) AS r FROM input"
order = "ordered"
tags = ["type-combination"]
"#;

const OVERFLOW_CASE: &str = r#"
[[case]]
id = "overflow"
description = "A product past 64 bits, a REAL in SQLite and an error in DuckDB."
columns = [{ name = "x1", type = "integer" }]
rows = [["9223372036854775807"]]
query = "SELECT CAST(x1 AS BIGINT) * 2 AS r FROM input"
order = "ordered"
tags = ["type-combination"]
expected_divergence = "integer_overflow_real"
"#;

const OTHER_ERROR_CASE: &str = r#"
[[case]]
id = "other_error"
description = "A case expecting the overflow divergence where DuckDB raises a conversion error."
columns = [{ name = "x1", type = "integer" }]
rows = [["300"]]
query = "SELECT CAST(x1 AS TINYINT) AS r FROM input"
order = "ordered"
tags = ["type-combination"]
expected_divergence = "integer_overflow_real"
"#;

#[test]
fn given_sqlite_recordings_when_a_conversion_claims_types_then_only_cells_of_that_type_support_the_claim()
 {
    let test_cases = [
        SqliteClaimTestCase {
            description: "an INTEGER claim against a recorded TEXT cell fails",
            cases: &[VALUE_CASE],
            answers: &[("value", Some("text:7"))],
            claimed: "INTEGER",
            expected_verdicts: &["failed"],
            expected_reasons: &["claims result types INTEGER where the recording has TEXT"],
        },
        SqliteClaimTestCase {
            description: "a NULL column admits the claim another case of the form shows with a value",
            cases: &[VALUE_CASE, NULL_CASE],
            answers: &[("value", Some("integer:7")), ("null", None)],
            claimed: "INTEGER",
            expected_verdicts: &["passed", "passed"],
            expected_reasons: &["", ""],
        },
        SqliteClaimTestCase {
            description: "a form whose only case is NULL fails, naming the column",
            cases: &[NULL_CASE],
            answers: &[("null", None)],
            claimed: "INTEGER",
            expected_verdicts: &["failed"],
            expected_reasons: &["`r` as INTEGER"],
        },
        SqliteClaimTestCase {
            description: "a claim only a diverged case records with a value fails the NULL case",
            cases: &[NULL_CASE, OVERFLOW_CASE],
            answers: &[
                ("null", None),
                ("overflow", Some("real:1.8446744073709552e19")),
            ],
            claimed: "REAL",
            expected_verdicts: &["failed", "diverged"],
            expected_reasons: &["`r` as REAL", ""],
        },
        SqliteClaimTestCase {
            description: "a diverged case keeps the claim check skipped under its declared divergence",
            cases: &[OVERFLOW_CASE],
            answers: &[("overflow", Some("real:1.8446744073709552e19"))],
            claimed: "INTEGER",
            expected_verdicts: &["diverged"],
            expected_reasons: &[""],
        },
        SqliteClaimTestCase {
            description: "a case expecting the divergence fails where DuckDB raises an undeclared error",
            cases: &[OTHER_ERROR_CASE],
            answers: &[("other_error", Some("integer:300"))],
            claimed: "INTEGER",
            expected_verdicts: &["failed"],
            expected_reasons: &["DuckDB raised another error"],
        },
    ];
    for test_case in test_cases {
        let verdicts = sqlite_round_trip(
            (test_case.cases, test_case.answers),
            &SqliteClaimsForTests {
                claimed: test_case.claimed,
            },
        );
        let names: Vec<&str> = verdicts.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names, test_case.expected_verdicts,
            "{}: {verdicts:?}",
            test_case.description
        );
        assert!(
            verdicts
                .iter()
                .zip(test_case.expected_reasons)
                .all(|((_, reason), expected)| reason.contains(expected)),
            "{}: expected reasons {:?} in {verdicts:?}",
            test_case.description,
            test_case.expected_reasons
        );
    }
}

//! The recorded Databricks result types a conversion claims, without nullability markers.

use crate::databricks::profile::main::databricks_evidence::databricks_evidence;
use crate::databricks::profile::tests::test_types::ClaimableTypeTestCase;
use crate::dialects::types::EvidenceProfile;

#[test]
fn given_a_recorded_databricks_type_when_claimed_then_only_its_not_null_markers_drop() {
    let test_cases = [
        ClaimableTypeTestCase {
            description: "a scalar type is claimed as recorded",
            recorded: "DECIMAL(10,2)",
            expected_claim: "DECIMAL(10,2)",
        },
        ClaimableTypeTestCase {
            description: "a struct field without NULLs drops its marker",
            recorded: "STRUCT<x1: INT NOT NULL>",
            expected_claim: "STRUCT<x1: INT>",
        },
        ClaimableTypeTestCase {
            description: "only the marked fields of a struct change",
            recorded: "STRUCT<x1: INT, x2: STRING NOT NULL>",
            expected_claim: "STRUCT<x1: INT, x2: STRING>",
        },
        ClaimableTypeTestCase {
            description: "markers inside an array of structs drop too",
            recorded: "ARRAY<STRUCT<item: STRING, count: BIGINT NOT NULL>>",
            expected_claim: "ARRAY<STRUCT<item: STRING, count: BIGINT>>",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            databricks_evidence().claimable_type(test_case.recorded),
            test_case.expected_claim,
            "{}",
            test_case.description
        );
    }
}

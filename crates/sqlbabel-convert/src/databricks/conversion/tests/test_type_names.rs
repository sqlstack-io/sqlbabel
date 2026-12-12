//! TYPEOF, written as Spark's catalogString.

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::models::DatabricksType;
use crate::databricks::conversion::tests::test_types::{
    CatalogNameTestCase, ConvertTestCase, RefuseTestCase,
};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)) \
     AS input(ordinal, x1, s)) ";

#[test]
fn given_typeof_of_a_nested_value_when_converted_then_it_is_spark_catalog_string() {
    let test_cases = [
        ConvertTestCase {
            description: "a struct keeps its field names' case, with no spaces, as recorded",
            query: "SELECT typeof(named_struct('A', x1, 'b', s)) AS r FROM input",
            expected_sql: &["'struct<A:int,b:string>' AS \"r\""],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "an array of structs names its element struct in Spark's spelling, as recorded",
            query: "SELECT typeof(array(named_struct('a', x1))) AS r FROM input",
            expected_sql: &["'array<struct<a:int>>' AS \"r\""],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "a map has no space after its comma, as recorded",
            query: "SELECT typeof(map(x1, 'v')) AS r FROM input",
            expected_sql: &["'map<int,string>' AS \"r\""],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "an array names its element type in lower case",
            query: "SELECT typeof(array(x1)) AS r FROM input",
            expected_sql: &["'array<int>' AS \"r\""],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "a map of DECIMAL values names their precision and scale, as recorded",
            query: "SELECT typeof(map('k', CAST(x1 AS DECIMAL(10, 2)))) AS r FROM input",
            expected_sql: &["'map<string,decimal(10,2)>' AS \"r\""],
            expected_types: &[DatabricksType::String],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        for expected in test_case.expected_sql {
            assert!(
                converted.sql.contains(expected),
                "{}: {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<DatabricksType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_typeof_of_a_type_no_recording_spells_when_converted_then_it_is_refused() {
    let test_cases = [
        RefuseTestCase {
            description: "a field named with a space, which Spark may quote",
            query: "SELECT typeof(named_struct('a b', x1)) AS r FROM input",
            expected_reason: "TYPEOF",
        },
        RefuseTestCase {
            description: "text collated UTF8_BINARY explicitly, whose collation Spark may name",
            query: "SELECT typeof(s COLLATE UTF8_BINARY) AS r FROM input",
            expected_reason: "TYPEOF",
        },
    ];
    for test_case in test_cases {
        let reason = analyze(&format!("{FIXTURE}{}", test_case.query))
            .expect_err(test_case.description)
            .reason;
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
}

#[test]
fn given_a_string_type_with_an_explicit_collation_when_naming_it_for_typeof_then_it_has_no_name() {
    let test_cases = [
        CatalogNameTestCase {
            description: "a column of a schema collated UTF8_LCASE",
            data_type: DatabricksType::LowerCaseString,
            expected_name: None,
        },
        CatalogNameTestCase {
            description: "text collated UTF8_BINARY explicitly",
            data_type: DatabricksType::BinaryString,
            expected_name: None,
        },
        CatalogNameTestCase {
            description: "a plain STRING, which Spark names string",
            data_type: DatabricksType::String,
            expected_name: Some("string"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            test_case.data_type.catalog_name().as_deref(),
            test_case.expected_name,
            "{}",
            test_case.description
        );
    }
}

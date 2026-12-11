use crate::helpers::databricks_column;
use crate::test_types::ChainValueTestCase;

#[test]
fn given_a_subscript_by_an_index_of_another_type_when_run_then_duckdb_reads_it_as_databricks_does()
{
    let test_cases = [
        ChainValueTestCase {
            description: "an array by a BIGINT index counts from 0",
            sql: "SELECT array(3, 1, 2)[CAST(2 AS BIGINT)] AS r",
            expected_value: "Int(2)",
        },
        ChainValueTestCase {
            description: "a STRING-keyed map by an integer whose text is no key is NULL",
            sql: "SELECT map('a', 1, 'b', 2)[0] AS r",
            expected_value: "Null",
        },
        ChainValueTestCase {
            description: "a NULL map by an integer is NULL",
            sql: "SELECT CAST(NULL AS MAP<STRING, INT>)[1] AS r",
            expected_value: "Null",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            databricks_column(test_case.sql).as_deref(),
            Ok(test_case.expected_value),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_subscript_no_recording_shows_when_run_then_duckdb_raises() {
    let test_cases = [
        ChainValueTestCase {
            description: "an array by a BIGINT index past the array raises as an INT index does",
            sql: "SELECT array(1)[CAST(3 AS BIGINT)] AS r",
            expected_value: "the index is outside the array",
        },
        ChainValueTestCase {
            description: "an array by a BIGINT index outside INT's range, which Databricks narrows to an INT",
            sql: "SELECT array(1)[CAST(4294967296 AS BIGINT)] AS r",
            expected_value: "a BIGINT array index outside the range of INT",
        },
        ChainValueTestCase {
            description: "a STRING-keyed map by an integer whose text is a key",
            sql: "SELECT map('1', 5)[1] AS r",
            expected_value: "an integer that names a key",
        },
    ];
    for test_case in test_cases {
        let result = databricks_column(test_case.sql);
        assert!(
            result
                .as_ref()
                .is_err_and(|error| error.contains(test_case.expected_value)),
            "{}: {result:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_dot_on_a_string_keyed_map_when_run_then_it_reads_the_key_the_name_spells() {
    let test_cases = [
        ChainValueTestCase {
            description: "the dot reads the value of the key the name spells",
            sql: "SELECT map('three', 3).three AS r",
            expected_value: "Int(3)",
        },
        ChainValueTestCase {
            description: "a key the map lacks is NULL",
            sql: "SELECT map('three', 3).four AS r",
            expected_value: "Null",
        },
        ChainValueTestCase {
            description: "a NULL map is NULL",
            sql: "SELECT CAST(NULL AS MAP<STRING, INT>).three AS r",
            expected_value: "Null",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            databricks_column(test_case.sql).as_deref(),
            Ok(test_case.expected_value),
            "{}",
            test_case.description
        );
    }
    let result = databricks_column("SELECT map('Three', 3).three AS r");
    assert!(
        result
            .as_ref()
            .is_err_and(|error| error.contains("differs from the name in letter case")),
        "a key only in another letter case raises: {result:?}"
    );
}

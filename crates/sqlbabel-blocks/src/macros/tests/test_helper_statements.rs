use crate::macros::main::all_helper_statements::all_helper_statements;
use crate::macros::main::explain_helper::explain_helper;
use crate::macros::main::helper_statements::helper_statements;
use crate::macros::tests::helpers::helpers;
use crate::macros::tests::test_types::{
    CreationTestCase, EpochDateTestCase, ExplainTestCase, HelperListTestCase,
    PinnedDefinitionTestCase, UnsitedRaiseTestCase,
};

#[test]
fn given_epoch_text_when_the_unit_changes_then_both_date_parsers_return_the_whole_day() {
    let test_cases = [
        EpochDateTestCase {
            description: "last millisecond count",
            input: "31535999999999",
            expected_date: "2969-05-02",
        },
        EpochDateTestCase {
            description: "first microsecond count",
            input: "31536000000000",
            expected_date: "1971-01-01",
        },
        EpochDateTestCase {
            description: "last microsecond count",
            input: "31535999999999999",
            expected_date: "2969-05-02",
        },
        EpochDateTestCase {
            description: "first nanosecond count",
            input: "31536000000000000",
            expected_date: "1971-01-01",
        },
    ];
    let connection = helpers();
    for test_case in test_cases {
        let dates: (String,String) = connection.query_row(
            "SELECT sqlbabel.date_text_v2('#s', ?)::VARCHAR, sqlbabel.try_date_text_v2('#s', ?)::VARCHAR",
            [test_case.input;2], |row| Ok((row.get(0)?,row.get(1)?)),
        ).expect("both parsers return dates");
        assert_eq!(
            (dates.0.as_str(), dates.1.as_str()),
            (test_case.expected_date, test_case.expected_date),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_sql_when_listing_helpers_then_only_called_ones_come_dependencies_first() {
    let test_cases = [
        HelperListTestCase {
            description: "SQL calling no helper needs no statement",
            sql: r#"SELECT CAST("P" AS VARCHAR)"#,
            expected_heads: vec![],
        },
        HelperListTestCase {
            description: "H3 calls share an explicit load without automatic installation",
            sql: "SELECT h3_cell_to_lat(c), h3_cell_to_lng(c) FROM cells",
            expected_heads: vec!["SET autoinstall_known_extensions = false; LOAD h3"],
        },
        HelperListTestCase {
            description: "H3 spellings in data, identifiers and comments never load code",
            sql: r#"SELECT 'h3_grid_distance(', "h3_cell_to_lat(" /* h3_cell_to_lng( */"#,
            expected_heads: vec![],
        },
        HelperListTestCase {
            description: "variant_text_v1 calls json_escaped_v1, so its definition comes first",
            sql: r#"SELECT sqlbabel.variant_text_v1('#1', "P")"#,
            expected_heads: vec![
                "CREATE SCHEMA IF NOT EXISTS sqlbabel",
                "CREATE OR REPLACE MACRO sqlbabel.json_escaped_v1",
                "CREATE OR REPLACE MACRO sqlbabel.variant_text_v1",
            ],
        },
        HelperListTestCase {
            description: "a line break between a helper's name and its parenthesis is still a call",
            sql: "SELECT sqlbabel.json_escaped_v1\n    (\"P\")",
            expected_heads: vec![
                "CREATE SCHEMA IF NOT EXISTS sqlbabel",
                "CREATE OR REPLACE MACRO sqlbabel.json_escaped_v1",
            ],
        },
        HelperListTestCase {
            description: "a longer name beginning with a helper's name is not a call of it",
            sql: r#"SELECT sqlbabel.json_escaped_v10("P")"#,
            expected_heads: vec![],
        },
    ];
    for test_case in test_cases {
        let statements = helper_statements(&[test_case.sql]);
        let heads: Vec<&str> = statements
            .iter()
            .map(|statement| statement.split('(').next().unwrap_or_default())
            .collect();
        assert_eq!(heads, test_case.expected_heads, "{}", test_case.description);
    }
}

#[test]
fn given_every_helper_when_created_in_duckdb_then_each_run_succeeds() {
    let test_cases = [
        CreationTestCase {
            description: "every helper is created on a fresh connection",
            runs: 1,
            expected_failures: vec![],
        },
        CreationTestCase {
            description: "creating every helper again replaces it",
            runs: 2,
            expected_failures: vec![],
        },
    ];
    for test_case in test_cases {
        let connection = duckdb::Connection::open_in_memory().expect("DuckDB opens");
        let failures: Vec<String> = std::iter::repeat_n(all_helper_statements(), test_case.runs)
            .flatten()
            .filter_map(|statement| {
                connection
                    .execute_batch(&statement)
                    .err()
                    .map(|error| format!("{statement}: {error}"))
            })
            .collect();
        assert_eq!(
            failures, test_case.expected_failures,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_name_when_explaining_then_only_helper_macros_explain_with_or_without_schema() {
    let test_cases = [
        ExplainTestCase {
            description: "a helper macro's bare name",
            key: "variant_number_v1",
            expected_first_line: Some(
                "sqlbabel.variant_number_v1(babel_site, babel_value, babel_type, babel_largest): \
                 helper macro",
            ),
        },
        ExplainTestCase {
            description: "a helper macro's name with its schema",
            key: "sqlbabel.variant_number_v1",
            expected_first_line: Some(
                "sqlbabel.variant_number_v1(babel_site, babel_value, babel_type, babel_largest): \
                 helper macro",
            ),
        },
        ExplainTestCase {
            description: "a version no helper macro has",
            key: "variant_number_v2",
            expected_first_line: None,
        },
        ExplainTestCase {
            description: "a diagnostic code",
            key: "SBL0203",
            expected_first_line: None,
        },
    ];
    for test_case in test_cases {
        let explained = explain_helper(test_case.key);
        assert_eq!(
            explained.as_deref().and_then(|text| text.lines().next()),
            test_case.expected_first_line,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_every_helper_when_defined_then_each_raise_takes_the_call_site() {
    let test_cases = [UnsitedRaiseTestCase {
        description: "no raise in a helper body stays unidentified",
        marker: "#?: ",
        expected_unsited: vec![],
    }];
    for test_case in test_cases {
        let unsited: Vec<String> = all_helper_statements()
            .into_iter()
            .filter(|statement| statement.contains(test_case.marker))
            .collect();
        assert_eq!(
            unsited, test_case.expected_unsited,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_released_helper_when_defined_then_its_definition_is_unchanged() {
    let connection = duckdb::Connection::open_in_memory().expect("DuckDB opens");
    let test_cases = [
        PinnedDefinitionTestCase {
            description: "json_exponent_v1's released definition is unchanged; a change takes a new version",
            name: "json_exponent_v1",
            expected_md5: Some("b42394f515e312f46739f53b8dde2127"),
        },
        PinnedDefinitionTestCase {
            description: "json_read_v1's released definition is unchanged; a change takes a new version",
            name: "json_read_v1",
            expected_md5: Some("6e7bc1434c3616170e100d80a1ded22d"),
        },
        PinnedDefinitionTestCase {
            description: "json_checked_v1's released definition is unchanged; a change takes a new version",
            name: "json_checked_v1",
            expected_md5: Some("bc444c4563a3b55facaf64398c1d435d"),
        },
        PinnedDefinitionTestCase {
            description: "json_read_v2's released definition is unchanged; a change takes a new version",
            name: "json_read_v2",
            expected_md5: Some("7e40d2fba3e6599bd32cea395aeea8cb"),
        },
        PinnedDefinitionTestCase {
            description: "json_checked_v2's released definition is unchanged; a change takes a new version",
            name: "json_checked_v2",
            expected_md5: Some("6c4414e24f78dc756f2e61e73b77277f"),
        },
        PinnedDefinitionTestCase {
            description: "json_checked_v3's released definition is unchanged; a change takes a new version",
            name: "json_checked_v3",
            expected_md5: Some("95e84dcadd7522e7cfa1b1fc5813847a"),
        },
        PinnedDefinitionTestCase {
            description: "json_checked_v4's released definition is unchanged; a change takes a new version",
            name: "json_checked_v4",
            expected_md5: Some("2817c697a95f00937d504889e8d80074"),
        },
        PinnedDefinitionTestCase {
            description: "json_checked_v5's released definition is unchanged; a change takes a new version",
            name: "json_checked_v5",
            expected_md5: Some("429e44821d26f1b14f37332637796af9"),
        },
        PinnedDefinitionTestCase {
            description: "json_checked_v6's definition is unchanged; a change takes a new version",
            name: "json_checked_v6",
            expected_md5: Some("21a4d043da41274cfa7a1c24f7ebe8c5"),
        },
        PinnedDefinitionTestCase {
            description: "json_checked_v7's definition is unchanged; a change takes a new version",
            name: "json_checked_v7",
            expected_md5: Some("3b36d0e0ad3b87cb7817a59a063996b4"),
        },
        PinnedDefinitionTestCase {
            description: "json_escaped_v1's released definition is unchanged; a change takes a new version",
            name: "json_escaped_v1",
            expected_md5: Some("27cc44a9e1e289c447b597db64904cc5"),
        },
        PinnedDefinitionTestCase {
            description: "variant_text_v1's released definition is unchanged; a change takes a new version",
            name: "variant_text_v1",
            expected_md5: Some("a31298c5645c1643d0f90ff7d8059a73"),
        },
        PinnedDefinitionTestCase {
            description: "variant_json_text_v1's released definition is unchanged; a change takes a new version",
            name: "variant_json_text_v1",
            expected_md5: Some("50059298c3bfc1a2c279e4408ccf9209"),
        },
        PinnedDefinitionTestCase {
            description: "variant_text_v2's released definition is unchanged; a change takes a new version",
            name: "variant_text_v2",
            expected_md5: Some("7f20362ba472be48cc10bfc47fea490c"),
        },
        PinnedDefinitionTestCase {
            description: "variant_json_text_v2's released definition is unchanged; a change takes a new version",
            name: "variant_json_text_v2",
            expected_md5: Some("d55a6b01cf2e86aed11b334ccc470e2c"),
        },
        PinnedDefinitionTestCase {
            description: "variant_number_v1's released definition is unchanged; a change takes a new version",
            name: "variant_number_v1",
            expected_md5: Some("2ab1c5b5abfe77501e4f834b4ad24230"),
        },
        PinnedDefinitionTestCase {
            description: "variant_float_v1's released definition is unchanged; a change takes a new version",
            name: "variant_float_v1",
            expected_md5: Some("341be6e5bc4bdda42a6ed3b450d8f414"),
        },
        PinnedDefinitionTestCase {
            description: "variant_float_v2's definition is unchanged; a change takes a new version",
            name: "variant_float_v2",
            expected_md5: Some("18d09df6d7c97349bc49c8de705a72ca"),
        },
        PinnedDefinitionTestCase {
            description: "variant_boolean_v1's released definition is unchanged; a change takes a new version",
            name: "variant_boolean_v1",
            expected_md5: Some("d5b0885f71609c1398f52fca89aa7f50"),
        },
        PinnedDefinitionTestCase {
            description: "variant_date_v1's released definition is unchanged; a change takes a new version",
            name: "variant_date_v1",
            expected_md5: Some("d1a615dac1452077907b92501bcee958"),
        },
        PinnedDefinitionTestCase {
            description: "variant_timestamp_ntz_v1's released definition is unchanged; a change takes a new version",
            name: "variant_timestamp_ntz_v1",
            expected_md5: Some("8ac2f2aa0702b3161d6cf031f86456dd"),
        },
        PinnedDefinitionTestCase {
            description: "timestamp_text_v1's released definition is unchanged; a change takes a new version",
            name: "timestamp_text_v1",
            expected_md5: Some("4b8fe8e644e915815495e562f81d1a0c"),
        },
        PinnedDefinitionTestCase {
            description: "try_timestamp_text_v1's released definition is unchanged; a change takes a new version",
            name: "try_timestamp_text_v1",
            expected_md5: Some("2775b3ec701c2bef6f9db6f764f2e150"),
        },
        PinnedDefinitionTestCase {
            description: "date_text_v1's released definition is unchanged; a change takes a new version",
            name: "date_text_v1",
            expected_md5: Some("ebd6804f64c689172728802a42ea7fa3"),
        },
        PinnedDefinitionTestCase {
            description: "try_date_text_v1's released definition is unchanged; a change takes a new version",
            name: "try_date_text_v1",
            expected_md5: Some("a9d37e32dbcfd3f07b918a8f629ddf1a"),
        },
        PinnedDefinitionTestCase {
            description: "date_text_v2 keeps the wide epoch divisors",
            name: "date_text_v2",
            expected_md5: Some("3e94e586144386f1a20151be273eaed2"),
        },
        PinnedDefinitionTestCase {
            description: "try_date_text_v2 keeps the wide epoch divisors",
            name: "try_date_text_v2",
            expected_md5: Some("80ab860c1b55786c9880714789b2d883"),
        },
        PinnedDefinitionTestCase {
            description: "zoned_text_v1's released definition is unchanged; a change takes a new version",
            name: "zoned_text_v1",
            expected_md5: Some("fa53c3a38ee4945824951f7a0b72427b"),
        },
        PinnedDefinitionTestCase {
            description: "try_zoned_text_v1's released definition is unchanged; a change takes a new version",
            name: "try_zoned_text_v1",
            expected_md5: Some("4bf37c4c0642800977043d3d0b916ae4"),
        },
        PinnedDefinitionTestCase {
            description: "utc_zoned_text_v1's released definition is unchanged; a change takes a new version",
            name: "utc_zoned_text_v1",
            expected_md5: Some("d093fd34d3fb314e025ffb9aae15a823"),
        },
        PinnedDefinitionTestCase {
            description: "try_utc_zoned_text_v1's released definition is unchanged; a change takes a new version",
            name: "try_utc_zoned_text_v1",
            expected_md5: Some("347fae6a67a4380dfcad9d88c49b0203"),
        },
        PinnedDefinitionTestCase {
            description: "time_zone_v1's released definition is unchanged; a change takes a new version",
            name: "time_zone_v1",
            expected_md5: Some("17487887c2d4e96a8ec7d5ad3ce1afe1"),
        },
        PinnedDefinitionTestCase {
            description: "decimal_quotient_v1's released definition is unchanged; a change takes a new version",
            name: "decimal_quotient_v1",
            expected_md5: Some("2f07c6291c02adcc4d8de21d9d9576b3"),
        },
        PinnedDefinitionTestCase {
            description: "decimal_quotient_v2's definition is unchanged; a change takes a new version",
            name: "decimal_quotient_v2",
            expected_md5: Some("741ddcf4f9f542404c9688ec5b8de3e0"),
        },
        PinnedDefinitionTestCase {
            description: "variant_written_v1's released definition is unchanged; a change takes a new version",
            name: "variant_written_v1",
            expected_md5: Some("ef8366e88b3de5df9a6eb67ed8921286"),
        },
        PinnedDefinitionTestCase {
            description: "variant_order_v1's definition is unchanged; a change takes a new version",
            name: "variant_order_v1",
            expected_md5: Some("702e4f7686e115d159b1c7df448e3586"),
        },
    ];
    for test_case in test_cases {
        let opening = format!("CREATE OR REPLACE MACRO sqlbabel.{}(", test_case.name);
        let md5 = all_helper_statements()
            .into_iter()
            .find(|statement| statement.starts_with(&opening))
            .map(|statement| {
                connection
                    .query_row("SELECT md5(?)", [statement], |row| row.get::<_, String>(0))
                    .expect("DuckDB hashes the definition")
            });
        assert_eq!(
            md5.as_deref(),
            test_case.expected_md5,
            "{}",
            test_case.description
        );
    }
}

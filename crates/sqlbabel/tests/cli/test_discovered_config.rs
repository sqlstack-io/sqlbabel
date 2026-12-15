use crate::helpers::run_with_input;
use crate::test_types::DiscoveredConfigTestCase;

/// One `[allow]` naming known differences of Snowflake, Databricks and PostgreSQL.
const SHARED_ALLOW: &str =
    "[allow]\nhash = true\nsin_last_place = false\nempty_bit_string = false\n";
/// A PostgreSQL cast whose conversion relies on `empty_bit_string`.
const BIT_STRING_CAST: &str = "WITH input AS (SELECT * FROM (VALUES (1, CAST('abc' AS text))) AS input(ordinal, x1)) SELECT CAST(x1 AS bit varying) AS r FROM input ORDER BY ordinal";

#[test]
fn given_a_sqlbabel_toml_in_the_folder_when_converting_any_dialect_then_each_applies_the_allowances_and_settings_it_knows()
 {
    let test_cases = [
        DiscoveredConfigTestCase {
            description: "all enables a refused Snowflake difference and credits the file",
            config: "[allow]\nall = true\n",
            sql: "SELECT HASH(1) AS h",
            flags: &["--json"],
            mention: "\"allowed_by\": \"the project's sqlbabel.toml\"",
            expected_exit_code: Some(0),
        },
        DiscoveredConfigTestCase {
            description: "a named refusal before all still wins",
            config: "[allow]\nhash = false\nall = true\n",
            sql: "SELECT HASH(1) AS h",
            flags: &[],
            mention: "hash = false under [allow] in the project's sqlbabel.toml refuses it",
            expected_exit_code: Some(1),
        },
        DiscoveredConfigTestCase {
            description: "the command line overrides the veto and owns the reported allowance",
            config: "[allow]\nall = true\nhash = false\n",
            sql: "SELECT HASH(1) AS h",
            flags: &["--allow-differences", "--json"],
            mention: "\"allowed_by\": \"--allow-differences\"",
            expected_exit_code: Some(0),
        },
        DiscoveredConfigTestCase {
            description: "a Databricks veto wins over all",
            config: "[allow]\nall = true\nsin_last_place = false\n",
            sql: "SELECT sin(1.0) AS r",
            flags: &["--dialect", "databricks"],
            mention: "`sin_last_place`, which the policy refuses",
            expected_exit_code: Some(1),
        },
        DiscoveredConfigTestCase {
            description: "the flag overrides a Databricks veto and names its source",
            config: SHARED_ALLOW,
            sql: "SELECT sin(1.0) AS r",
            flags: &["--dialect", "databricks", "--allow-differences", "--json"],
            mention: "\"allowed_by\": \"--allow-differences\"",
            expected_exit_code: Some(0),
        },
        DiscoveredConfigTestCase {
            description: "Databricks applies its own name from a shared [allow]",
            config: SHARED_ALLOW,
            sql: "SELECT sin(1.0) AS r",
            flags: &["--dialect", "databricks"],
            mention: "`sin_last_place`, which the policy refuses",
            expected_exit_code: Some(1),
        },
        DiscoveredConfigTestCase {
            description: "PostgreSQL applies its own name from the same [allow]",
            config: SHARED_ALLOW,
            sql: BIT_STRING_CAST,
            flags: &["--dialect", "postgres"],
            mention: "`empty_bit_string`, which the policy refuses",
            expected_exit_code: Some(1),
        },
        DiscoveredConfigTestCase {
            description: "Snowflake applies hash from the same [allow] and ignores the other dialects' names",
            config: SHARED_ALLOW,
            sql: "SELECT HASH(1) AS h",
            flags: &[],
            mention: "1 known difference allowed: hash",
            expected_exit_code: Some(0),
        },
        DiscoveredConfigTestCase {
            description: "--no-config ignores the folder's file",
            config: SHARED_ALLOW,
            sql: "SELECT sin(1.0) AS r",
            flags: &["--dialect", "databricks", "--no-config"],
            mention: "1 known difference allowed: sin_last_place",
            expected_exit_code: Some(0),
        },
        DiscoveredConfigTestCase {
            description: "the report names the discovered file as what allowed a difference",
            config: "[allow]\nsin_last_place = true\n",
            sql: "SELECT sin(1.0) AS r",
            flags: &["--dialect", "databricks", "--json"],
            mention: "\"allowed_by\": \"the project's sqlbabel.toml\"",
            expected_exit_code: Some(0),
        },
        DiscoveredConfigTestCase {
            description: "--strict refuses what the file allows",
            config: "[allow]\nsin_last_place = true\n",
            sql: "SELECT sin(1.0) AS r",
            flags: &["--dialect", "databricks", "--strict"],
            mention: "`sin_last_place`, which the policy refuses",
            expected_exit_code: Some(1),
        },
        DiscoveredConfigTestCase {
            description: "a name no dialect knows is refused with the nearest one",
            config: "[allow]\nsin_last_plcae = true\n",
            sql: "SELECT sin(1.0) AS r",
            flags: &["--dialect", "databricks"],
            mention: "[allow] names no known difference `sin_last_plcae`; did you mean `sin_last_place`?",
            expected_exit_code: Some(2),
        },
        DiscoveredConfigTestCase {
            description: "a session setting the dialect declares confirms its assumption under --strict",
            config: "[project.session]\nTIMEZONE = \"UTC\"\nWEEK_START = 1\n",
            sql: "SELECT current_timezone() AS z",
            flags: &["--dialect", "databricks", "--strict"],
            mention: "done, converted",
            expected_exit_code: Some(0),
        },
        DiscoveredConfigTestCase {
            description: "a declared session setting the dialect refuses names the file and the key",
            config: "[project.session]\nTIMEZONE = \"America/New_York\"\n",
            sql: "SELECT 1 AS r",
            flags: &["--dialect", "databricks"],
            mention: "the project's sqlbabel.toml sets [project.session] TIMEZONE = America/New_York: \
                      Databricks conversions are proven only in UTC; give UTC or Etc/UTC, as the \
                      Databricks session reports it, or pass --no-config, or --config with another file",
            expected_exit_code: Some(2),
        },
        DiscoveredConfigTestCase {
            description: "a --config file the dialect refuses a setting of is named by its path",
            config: "[project.session]\nTIMEZONE = \"America/New_York\"\n",
            sql: "SELECT 1 AS r",
            flags: &["--dialect", "databricks", "--config", "./sqlbabel.toml"],
            mention: "./sqlbabel.toml sets [project.session] TIMEZONE = America/New_York",
            expected_exit_code: Some(2),
        },
        DiscoveredConfigTestCase {
            description: "session settings a dialect does not declare are ignored",
            config: "[project.session]\nTIMEZONE = \"UTC\"\nWEEK_START = 1\n",
            sql: BIT_STRING_CAST,
            flags: &["--dialect", "postgres"],
            mention: "done, converted",
            expected_exit_code: Some(0),
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("temporary directory");
        std::fs::write(directory.path().join("sqlbabel.toml"), test_case.config)
            .expect("configuration written");
        let arguments: Vec<&str> = ["convert"]
            .into_iter()
            .chain(test_case.flags.iter().copied())
            .collect();

        let (exit_code, stdout, stderr) =
            run_with_input(directory.path(), &arguments, test_case.sql);

        assert_eq!(
            (
                exit_code,
                format!("{stdout}{stderr}").contains(test_case.mention)
            ),
            (test_case.expected_exit_code, true),
            "{}: {stdout}{stderr}",
            test_case.description
        );
    }
}

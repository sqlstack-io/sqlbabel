use crate::helpers::{
    convert_outcome, convert_streams, databricks_column, databricks_script_rows, run_beside_policy,
    run_convert, run_with_input,
};
use crate::test_types::{
    CaseMappingTestCase, ChainValueTestCase, ConvertTestCase, DialectReportTestCase,
    DiscoveredConfigTestCase, EpochCountTestCase, JsonNumberTestCase, JvmLimitTestCase,
    RunErrorTestCase, ScriptTestCase, StrictModeTestCase, ZoneScriptTestCase,
};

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

#[test]
fn given_a_databricks_string_column_where_a_number_is_wanted_when_running_then_duckdb_reads_it_as_databricks_casts_it()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "TRY_ADD reads text holding a whole number as BIGINT",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('3' AS STRING)) AS input(s)) SELECT try_add(s, 1) AS r FROM input",
            expected_value: "BigInt(4)",
        },
        ChainValueTestCase {
            description: "TRY_ADD gives NULL for text no number reads, as Databricks records",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('x' AS STRING)) AS input(s)) SELECT try_add(s, 1) AS r FROM input",
            expected_value: "Null",
        },
        ChainValueTestCase {
            description: "TRY_MULTIPLY gives NULL for a fraction, which the BIGINT reading rejects",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('-2.5' AS STRING)) AS input(s)) SELECT try_multiply(s, 2) AS r FROM input",
            expected_value: "Null",
        },
        ChainValueTestCase {
            description: "TRY_DIVIDE reads the text as BIGINT and divides as DOUBLE",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('3' AS STRING)) AS input(s)) SELECT try_divide(s, 2) AS r FROM input",
            expected_value: "Double(1.5)",
        },
        ChainValueTestCase {
            description: "ABS reads text as DOUBLE, keeping its fraction",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('-2.5' AS STRING)) AS input(s)) SELECT abs(s) AS r FROM input",
            expected_value: "Double(2.5)",
        },
        ChainValueTestCase {
            description: "unary minus reads text as DOUBLE",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('3' AS STRING)) AS input(s)) SELECT -s AS r FROM input",
            expected_value: "Double(-3.0)",
        },
        ChainValueTestCase {
            description: "DECIMAL(10,2) * INT is exact in DECIMAL(21,2), past the 18 digits DuckDB's own product keeps",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(99999999.99 AS DECIMAL(10,2)), CAST(2147483647 AS INT)) AS input(d, i)) SELECT d * i AS r FROM input",
            expected_value: "Decimal(Decimal { width: 21, scale: 2, value: 21474836467852516353 })",
        },
        ChainValueTestCase {
            description: "DECIMAL(10,2) / INT rounds a tie half up at scale 13",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(0.01 AS DECIMAL(10,2)), CAST(1600000000 AS INT)) AS input(d, i)) SELECT d / i AS r FROM input",
            expected_value: "Decimal(Decimal { width: 21, scale: 13, value: 63 })",
        },
        ChainValueTestCase {
            description: "a negative tie rounds away from zero",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(-0.01 AS DECIMAL(10,2)), CAST(1600000000 AS INT)) AS input(d, i)) SELECT d / i AS r FROM input",
            expected_value: "Decimal(Decimal { width: 21, scale: 13, value: -63 })",
        },
        ChainValueTestCase {
            description: "TRY_DIVIDE of a decimal by zero is NULL",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(3.25 AS DECIMAL(10,2)), CAST(0 AS INT)) AS input(d, i)) SELECT try_divide(d, i) AS r FROM input",
            expected_value: "Null",
        },
        ChainValueTestCase {
            description: "text cast to DECIMAL(10,0) rounds half up, away from zero",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(' -2.5 ' AS STRING)) AS input(s)) SELECT CAST(s AS DECIMAL(10,0)) AS r FROM input",
            expected_value: "Decimal(Decimal { width: 10, scale: 0, value: -3 })",
        },
        ChainValueTestCase {
            description: "text cast to FLOAT rounds straight to FLOAT, not through DOUBLE",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('1.00000017881393432617187499' AS STRING)) AS input(s)) SELECT float(s) AS r FROM input",
            expected_value: "Float(1.0000001)",
        },
        ChainValueTestCase {
            description: "an INT shifted by a BIGINT count stays INT, the count masked to 31",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(-7 AS INT), CAST(-7 AS BIGINT)) AS input(x, n)) SELECT x << n AS r FROM input",
            expected_value: "Int(-234881024)",
        },
        ChainValueTestCase {
            description: "a decimal DIV an integer truncates toward zero as BIGINT",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(3.25 AS DECIMAL(10,2)), CAST(-2 AS INT)) AS input(d, i)) SELECT d DIV i AS r FROM input",
            expected_value: "BigInt(-1)",
        },
        ChainValueTestCase {
            description: "SUM of DOUBLE values every order adds exactly is their total",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(0.5 AS DOUBLE)), (CAST(-2.25 AS DOUBLE)), (CAST(4 AS DOUBLE)) AS input(d)) SELECT sum(d) AS r FROM input",
            expected_value: "Double(2.25)",
        },
        ChainValueTestCase {
            description: "SUM of text reads it as DOUBLE before the exact sum",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('1.5' AS STRING)), (CAST(' 2 ' AS STRING)) AS input(s)) SELECT sum(s) AS r FROM input",
            expected_value: "Double(3.5)",
        },
        ChainValueTestCase {
            description: "MEDIAN of two DOUBLEs is lo + 0.5 * (hi - lo), as Spark interpolates, not DuckDB's quantile",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(0.1 AS DOUBLE)), (CAST(0.7 AS DOUBLE)) AS input(d)) SELECT median(d) AS r FROM input",
            expected_value: "Double(0.4)",
        },
        ChainValueTestCase {
            description: "an array cast to STRING is written as Spark writes it, NULL elements as null",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1 AS INT)) AS input(x)) SELECT string(array(x, NULL, 3)) AS r FROM input",
            expected_value: "Text(\"[1, null, 3]\")",
        },
        ChainValueTestCase {
            description: "CONV of a decimal reads its text up to the point",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(-3.25 AS DECIMAL(10,2))) AS input(d)) SELECT conv(d, 10, -2) AS r FROM input",
            expected_value: "Text(\"-11\")",
        },
        ChainValueTestCase {
            description: "LIKE with ESCAPE reads the escaped wildcard as itself, as Databricks does",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('abc' AS STRING)), (CAST('a_c' AS STRING)) AS input(s)) SELECT s LIKE 'a/_c' ESCAPE '/' AS r FROM input",
            expected_value: "Boolean(false), Boolean(true)",
        },
        ChainValueTestCase {
            description: "PI() is Java's Math.PI, the DOUBLE nearest pi",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1 AS INT)) AS input(x)) SELECT pi() AS r FROM input",
            expected_value: "Double(3.141592653589793)",
        },
        ChainValueTestCase {
            description: "E() is Java's Math.E, the DOUBLE nearest e",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1 AS INT)) AS input(x)) SELECT e() AS r FROM input",
            expected_value: "Double(2.718281828459045)",
        },
        ChainValueTestCase {
            description: "a 16-digit decimal literal cast to DOUBLE is the DOUBLE nearest its digits, as Java's BigDecimal.doubleValue",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1 AS INT)) AS input(x)) SELECT CAST(0.1234567890123456789 AS DOUBLE) AS r FROM input",
            expected_value: "Double(0.12345678901234568)",
        },
        ChainValueTestCase {
            description: "AVG of text reads it as DOUBLE and divides the exact sum by the count",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('1' AS STRING)), (CAST('2.5' AS STRING)), (CAST(NULL AS STRING)) AS input(s)) SELECT avg(s) AS r FROM input",
            expected_value: "Double(1.75)",
        },
        ChainValueTestCase {
            description: "MEAN of DOUBLE values whose sum no order changes is that sum over the count",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(-2.5 AS DOUBLE)), (CAST(0.0 AS DOUBLE)), (CAST(1e-300 AS DOUBLE)) AS input(d)) SELECT mean(d) AS r FROM input",
            expected_value: "Double(-0.8333333333333334)",
        },
        ChainValueTestCase {
            description: "?:: to INT reads a whole number and gives NULL for text no number reads and for a number outside INT",
            sql: "WITH input AS (SELECT * FROM VALUES (1, CAST('12' AS STRING)), (2, CAST('x' AS STRING)), (3, CAST('3000000000' AS STRING)) AS input(o, s)) SELECT s?::INT AS r FROM input ORDER BY o",
            expected_value: "Int(12), Null, Null",
        },
        ChainValueTestCase {
            description: "DATE - DATE is the days between them, an INTERVAL DAY that a DATE plus it undoes, across a leap day",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(DATE'2024-03-01' AS DATE), CAST(DATE'2024-02-27' AS DATE)) AS input(a, b)) SELECT b + (a - b) AS r FROM input",
            expected_value: "Date32(19783)",
        },
        ChainValueTestCase {
            description: "MODE with the flag TRUE picks the least of the values tying as the most frequent, skipping NULLs",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('b' AS STRING)), (CAST('a' AS STRING)), (CAST('b' AS STRING)), (CAST('a' AS STRING)), (CAST(NULL AS STRING)), (CAST(NULL AS STRING)), (CAST(NULL AS STRING)) AS input(s)) SELECT mode(s, true) AS r FROM input",
            expected_value: "Text(\"a\")",
        },
        ChainValueTestCase {
            description: "TIME_TRUNC to MINUTE cuts the seconds and fractions of the last time of day",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(TIME'23:59:59.999999' AS TIME)) AS input(t)) SELECT time_trunc('MINUTE', t) AS r FROM input",
            expected_value: "Time64(Microsecond, 86340000000)",
        },
        ChainValueTestCase {
            description: "+ beside an integer reads the text as BIGINT",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('3' AS STRING)) AS input(s)) SELECT s + 1 AS r FROM input",
            expected_value: "BigInt(4)",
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
fn given_databricks_decode_collations_positions_and_pipelines_when_running_then_duckdb_returns_the_recorded_values()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "DECODE with key and result pairs returns the default for a value no key matches",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('c' AS STRING)) AS input(s)) SELECT decode(s, 'a', 'one', 'b', 'two', 'other') AS r FROM input",
            expected_value: "Text(\"other\")",
        },
        ChainValueTestCase {
            description: "NOT IN a subquery holding NULL reads as false, as Databricks returns it",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1 AS INT)) AS input(x)) SELECT x NOT IN (SELECT y FROM VALUES (CAST(2 AS INT)), (CAST(NULL AS INT)) AS u(y)) AS r FROM input",
            expected_value: "Boolean(false)",
        },
        ChainValueTestCase {
            description: "a comparison under COLLATE UTF8_BINARY tells the cases apart",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('A' AS STRING)) AS input(s)) SELECT s COLLATE UTF8_BINARY = 'a' AS r FROM input",
            expected_value: "Boolean(false)",
        },
        ChainValueTestCase {
            description: "GROUP BY 2 groups by the second output",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('a' AS STRING)), (CAST('a' AS STRING)) AS input(s)) SELECT count(*) AS n, s FROM input GROUP BY 2",
            expected_value: "BigInt(2)",
        },
        ChainValueTestCase {
            description: "a pipeline starting TABLE a relation filters its rows",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(3 AS INT)), (CAST(-1 AS INT)) AS input(x1)) SELECT x1 FROM (TABLE input |> WHERE x1 > 0) AS q",
            expected_value: "Int(3)",
        },
        ChainValueTestCase {
            description: "SEQUENCE reads a STRING start beside an INT stop as BIGINT, spaces trimmed",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(' 2' AS STRING)) AS input(s)) SELECT size(sequence(s, 4)) AS r FROM input",
            expected_value: "Int(3)",
        },
        ChainValueTestCase {
            description: "a DECIMAL cast to BIGINT truncates toward zero",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(-3.75 AS DECIMAL(10,2))) AS input(d)) SELECT CAST(d AS BIGINT) AS r FROM input",
            expected_value: "BigInt(-3)",
        },
        ChainValueTestCase {
            description: "VECTOR_L2_DISTANCE of two FLOAT vectors is the FLOAT root of the summed squared differences",
            sql: "WITH input AS (SELECT * FROM VALUES (array(CAST(1 AS FLOAT), CAST(-2 AS FLOAT)), array(CAST(4 AS FLOAT), CAST(2 AS FLOAT))) AS input(a, b)) SELECT vector_l2_distance(a, b) AS r FROM input",
            expected_value: "Float(5.0)",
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
fn given_ip_blocks_and_addresses_as_bytes_when_running_then_duckdb_returns_what_databricks_returned()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "IP_CIDR of a block's bytes, its address then one byte of prefix length, gives the network's bytes",
            sql: "SELECT hex(ip_cidr(x)) AS r FROM VALUES (X'C0A8016418'), (X'20010DB800000000000000000000000140') AS t(x)",
            expected_value: r#"Text("C0A8010018"), Text("20010DB800000000000000000000000040")"#,
        },
        ChainValueTestCase {
            description: "IP_NETWORK_FIRST and IP_NETWORK_LAST of a block's bytes give the first and last address's bytes",
            sql: "SELECT hex(ip_network_first(x)) || '-' || hex(ip_network_last(x)) AS r FROM VALUES (X'0A01020308') AS t(x)",
            expected_value: r#"Text("0A000000-0AFFFFFF")"#,
        },
        ChainValueTestCase {
            description: "IP_PREFIX_LENGTH of a block's bytes reads its last byte",
            sql: "SELECT ip_prefix_length(x) AS r FROM VALUES (X'C0A8016418'), (X'20010DB800000000000000000000000140') AS t(x)",
            expected_value: "Int(24), Int(64)",
        },
        ChainValueTestCase {
            description: "IP_CIDR_CONTAINS of a block's bytes and an address's text, and of a block's text and an address's bytes",
            sql: "SELECT ip_cidr_contains(X'C0A8010018', '192.168.1.77') AND ip_cidr_contains('10.0.0.0/8', X'0A000001') AND NOT ip_cidr_contains('10.0.0.0/8', X'C0A80101') AS r",
            expected_value: "Boolean(true)",
        },
        ChainValueTestCase {
            description: "IP_AS_BINARY of a network block's text gives its address and prefix bytes, and of address bytes gives them back",
            sql: "SELECT hex(ip_as_binary('10.0.0.0/8')) || '-' || hex(ip_as_binary(X'C0A80105')) AS r",
            expected_value: r#"Text("0A00000008-C0A80105")"#,
        },
        ChainValueTestCase {
            description: "IP_AS_STRING of an address's text gives its canonical text",
            sql: "SELECT ip_as_string(x) AS r FROM VALUES ('192.168.1.5'), ('2001:DB8:0:0:0:0:0:1') AS t(x)",
            expected_value: r#"Text("192.168.1.5"), Text("2001:db8::1")"#,
        },
        ChainValueTestCase {
            description: "the TRY_ functions are NULL for five bytes whose last byte is past IPv4's bits, as Databricks reads them",
            sql: "SELECT coalesce(try_ip_cidr(x), try_ip_host(x), try_ip_as_binary(x), CAST(try_ip_as_string(x) AS BINARY)) IS NULL AS r FROM VALUES (X'537061726B') AS t(x)",
            expected_value: "Boolean(true)",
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
fn given_ip_functions_over_columns_named_like_their_lambda_parameters_when_running_then_duckdb_reads_the_columns()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "IP_AS_BINARY of a column ip of a relation ip reads the column, not the lambda's address",
            sql: "WITH ip AS (SELECT * FROM VALUES (CAST('10.0.0.1' AS STRING)) AS ip(ip)) SELECT hex(ip_as_binary(ip)) AS r FROM ip",
            expected_value: "Text(\"0A000001\")",
        },
        ChainValueTestCase {
            description: "IP_HOST of a column ip_a reads the column inside the address reading",
            sql: "WITH ip_a AS (SELECT * FROM VALUES (CAST('10.0.0.1' AS STRING)) AS ip_a(ip_a)) SELECT ip_host(ip_a) AS r FROM ip_a",
            expected_value: "Text(\"10.0.0.1\")",
        },
        ChainValueTestCase {
            description: "IP_CIDR_CONTAINS of an address column ip_b reads the column, not the block",
            sql: "WITH ip_h AS (SELECT * FROM VALUES (CAST('10.0.0.0/8' AS STRING), CAST('11.0.0.1' AS STRING)) AS ip_h(ip_h, ip_b)) SELECT ip_cidr_contains(ip_h, ip_b) AS r FROM ip_h",
            expected_value: "Boolean(false)",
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
fn given_databricks_json_text_no_variant_reads_when_running_then_duckdb_raises_as_databricks_does()
{
    let test_cases = [
        RunErrorTestCase {
            description: "PARSE_JSON raises a malformed-JSON error where Databricks rejects the record",
            sql: "SELECT parse_json(s) AS r FROM VALUES ('2016-07-30') AS t(s)",
            expected_mention: "Malformed JSON",
        },
        RunErrorTestCase {
            description: "text that starts with a JSON value and goes on raises, as Databricks reads only that value",
            sql: "SELECT try_parse_json(s) AS r FROM VALUES ('true]') AS t(s)",
            expected_mention: "json_fidelity",
        },
        RunErrorTestCase {
            description: "FROM_JSON raises for a TIMESTAMP field at hour 24, which Databricks reads as malformed",
            sql: "SELECT from_json(s, 't TIMESTAMP') AS r FROM VALUES ('{\"t\":\"2024-01-01 24:00:00\"}') AS t(s)",
            expected_mention: "FROM_JSON of a field holding JSON no recording shows",
        },
        RunErrorTestCase {
            description: "FROM_JSON raises for a DATE field in year 0000",
            sql: "SELECT from_json(s, 'd DATE') AS r FROM VALUES ('{\"d\":\"0000-01-01\"}') AS t(s)",
            expected_mention: "FROM_JSON of a field holding JSON no recording shows",
        },
    ];
    for test_case in test_cases {
        let error = databricks_column(test_case.sql).err();

        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_from_csv_with_a_separator_or_typed_fields_when_running_then_duckdb_reads_what_databricks_reads()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "a sep option splits fields at it, leaving a comma inside a field",
            sql: "SELECT from_csv('1;x,y', 'a INT, b STRING', map('sep', ';')).b AS r",
            expected_value: "Text(\"x,y\")",
        },
        ChainValueTestCase {
            description: "a BOOLEAN field reads true or false in any case",
            sql: "SELECT from_csv('FALSE', 'b BOOLEAN').b AS r",
            expected_value: "Boolean(false)",
        },
        ChainValueTestCase {
            description: "a DATE field reads a one-digit month",
            sql: "SELECT CAST(from_csv('2024-2-29', 'd DATE').d AS STRING) AS r",
            expected_value: "Text(\"2024-02-29\")",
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
    let raising = [
        RunErrorTestCase {
            description: "a BOOLEAN field of other text raises, as no recording shows Databricks reading it",
            sql: "SELECT from_csv('yes', 'b BOOLEAN') AS r",
            expected_mention: "no recording shows how Databricks reads or writes this CSV",
        },
        RunErrorTestCase {
            description: "a DATE field of a day the month lacks raises",
            sql: "SELECT from_csv('2023-02-29', 'd DATE') AS r",
            expected_mention: "no recording shows how Databricks reads or writes this CSV",
        },
        RunErrorTestCase {
            description: "a DATE field in year 0000 raises",
            sql: "SELECT from_csv('0000-01-01', 'd DATE') AS r",
            expected_mention: "no recording shows how Databricks reads or writes this CSV",
        },
        RunErrorTestCase {
            description: "a TIMESTAMP field at hour 24 raises",
            sql: "SELECT from_csv('2024-01-01 24:00:00', 't TIMESTAMP') AS r",
            expected_mention: "no recording shows how Databricks reads or writes this CSV",
        },
    ];
    for test_case in raising {
        let error = databricks_column(test_case.sql).err();

        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_struct_of_a_date_or_timestamp_outside_years_1_to_9999_when_running_then_duckdb_raises()
 {
    let test_cases = [
        RunErrorTestCase {
            description: "a DATE field in year 10000 raises rather than writing five digits",
            sql: "SELECT named_struct('d', date_add(DATE'9999-12-31', 1)) AS r",
            expected_mention: "the year of the time is outside",
        },
        RunErrorTestCase {
            description: "a TIMESTAMP field in year 10000 raises",
            sql: "SELECT named_struct('t', timestamp_seconds(253402300800)) AS r",
            expected_mention: "the year of the time is outside",
        },
        RunErrorTestCase {
            description: "a TIMESTAMP field in 45 BC raises, though DuckDB's year of it is 45",
            sql: "SELECT named_struct('t', make_timestamp(-44, 3, 15, 12, 0, 0)) AS r",
            expected_mention: "the year of the time is outside",
        },
    ];
    for test_case in test_cases {
        let error = databricks_column(test_case.sql).err();

        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_to_xml_of_text_woodstox_escapes_when_running_then_duckdb_raises_and_writes_other_text_as_it_is()
 {
    let test_cases = [ChainValueTestCase {
        description: "a `>` inside the text, after no `]`, is written as it is, as the recordings show",
        sql: "SELECT contains(to_xml(named_struct('a', 'a>b')), '<a>a>b</a>') AS r",
        expected_value: "Boolean(true)",
    }];
    for test_case in test_cases {
        assert_eq!(
            databricks_column(test_case.sql).as_deref(),
            Ok(test_case.expected_value),
            "{}",
            test_case.description
        );
    }
    let raising = [
        RunErrorTestCase {
            description: "a `>` that starts the text, which Woodstox writes `&gt;`",
            sql: "SELECT to_xml(named_struct('a', '>a')) AS r",
            expected_mention: "no recording shows how Databricks reads or writes this CSV or XML value",
        },
        RunErrorTestCase {
            description: "a `>` after `]`, which Woodstox writes `&gt;`",
            sql: "SELECT to_xml(named_struct('a', 'a]>b')) AS r",
            expected_mention: "no recording shows how Databricks reads or writes this CSV or XML value",
        },
        RunErrorTestCase {
            description: "an array element starting with `>`",
            sql: "SELECT to_xml(named_struct('a', array('x', '>y'))) AS r",
            expected_mention: "no recording shows how Databricks reads or writes this CSV or XML value",
        },
        RunErrorTestCase {
            description: "a C1 control in element text, which Woodstox writes as a character reference",
            sql: "SELECT to_xml(named_struct('a', 'a\u{85}b')) AS r",
            expected_mention: "no recording shows how Databricks reads or writes this CSV or XML value",
        },
        RunErrorTestCase {
            description: "a noncharacter in an attribute, which Woodstox writes as a character reference",
            sql: "SELECT to_xml(named_struct('_id', 'a\u{ffff}b', 'b', 1)) AS r",
            expected_mention: "no recording shows how Databricks reads or writes this CSV or XML value",
        },
    ];
    for test_case in raising {
        let error = databricks_column(test_case.sql).err();

        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_to_xml_of_a_date_or_timestamp_outside_years_1_to_9999_when_running_then_duckdb_raises()
 {
    let test_cases = [
        RunErrorTestCase {
            description: "a DATE field in 1 BC raises rather than writing a BC year",
            sql: "SELECT to_xml(named_struct('d', make_date(0, 1, 1))) AS r",
            expected_mention: "the year of the time is outside",
        },
        RunErrorTestCase {
            description: "a TIMESTAMP field in 45 BC raises, though DuckDB's year of it is 45",
            sql: "SELECT to_xml(named_struct('t', make_timestamp(-44, 3, 15, 12, 0, 0))) AS r",
            expected_mention: "the year of the time is outside",
        },
        RunErrorTestCase {
            description: "a TIMESTAMP field in year 10000 raises rather than writing five digits",
            sql: "SELECT to_xml(named_struct('t', timestamp_seconds(253402300800))) AS r",
            expected_mention: "the year of the time is outside",
        },
    ];
    for test_case in test_cases {
        let error = databricks_column(test_case.sql).err();

        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_string_column_no_number_reads_when_running_then_duckdb_raises_as_databricks_does()
 {
    let test_cases = [
        RunErrorTestCase {
            description: "ABS raises where Databricks's cast to DOUBLE rejects the text",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('x' AS STRING)) AS input(s)) SELECT abs(s) AS r FROM input",
            expected_mention: "the text cast to DOUBLE holds no number",
        },
        RunErrorTestCase {
            description: "a decimal / a zero integer raises, as Databricks's DIVIDE_BY_ZERO does",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(3.25 AS DECIMAL(10,2)), CAST(0 AS INT)) AS input(d, i)) SELECT d / i AS r FROM input",
            expected_mention: "Division by zero",
        },
        RunErrorTestCase {
            description: "text cast to DECIMAL raises where rounding passes the type",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('99999999.995' AS STRING)) AS input(s)) SELECT CAST(s AS DECIMAL(10,2)) AS r FROM input",
            expected_mention: "the text read as a decimal is out of range of its type",
        },
        RunErrorTestCase {
            description: "text cast to DECIMAL raises as malformed without a digit",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('x' AS STRING)) AS input(s)) SELECT decimal(s) AS r FROM input",
            expected_mention: "the text cast to DECIMAL holds no number",
        },
        RunErrorTestCase {
            description: "a BIGINT shift count outside INT raises rather than guessing how Databricks reads it",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1 AS INT), CAST(4294967296 AS BIGINT)) AS input(x, n)) SELECT x >> n AS r FROM input",
            expected_mention: "the shift count is outside INT",
        },
        RunErrorTestCase {
            description: "SUM of DOUBLE values whose total depends on the order of addition raises",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(0.1 AS DOUBLE)), (CAST(0.2 AS DOUBLE)), (CAST(0.3 AS DOUBLE)) AS input(d)) SELECT try_sum(d) AS r FROM input",
            expected_mention: "a FLOAT sum whose value depends on the order of addition",
        },
        RunErrorTestCase {
            description: "TRY_AVG raises where Databricks's cast of the text to DOUBLE rejects it, as the cast is outside the TRY",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('x' AS STRING)) AS input(s)) SELECT try_avg(s) AS r FROM input",
            expected_mention: "the text cast to DOUBLE holds no number",
        },
        RunErrorTestCase {
            description: "AVG of DOUBLE values whose total depends on the order of addition raises",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(0.1 AS DOUBLE)), (CAST(0.2 AS DOUBLE)), (CAST(0.3 AS DOUBLE)) AS input(d)) SELECT avg(d) AS r FROM input",
            expected_mention: "a FLOAT sum whose value depends on the order of addition",
        },
        RunErrorTestCase {
            description: "MODE without its flag raises where two values tie as the most frequent",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(3 AS INT)), (CAST(1 AS INT)), (CAST(3 AS INT)), (CAST(1 AS INT)) AS input(x)) SELECT mode(x) AS r FROM input",
            expected_mention: "several values tying as the most frequent",
        },
        RunErrorTestCase {
            description: "TIME_TRUNC rejects a unit it does not name",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(TIME'12:34:56' AS TIME)) AS input(t)) SELECT time_trunc('DAY', t) AS r FROM input",
            expected_mention: "argument rejected: the unit is none of",
        },
        RunErrorTestCase {
            description: "IP_CIDR of a block with a second slash raises rather than reading the text before it",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('10.1.2.3/8/9' AS STRING)) AS input(s)) SELECT ip_cidr(s) AS r FROM input",
            expected_mention: "no recording shows how Databricks reads this IP address or CIDR block",
        },
        RunErrorTestCase {
            description: "IP_PREFIX_LENGTH of block bytes whose prefix byte is past the address's bits rejects them as no block",
            sql: "SELECT ip_prefix_length(X'0A01020321') AS r",
            expected_mention: "the value is no IP address or CIDR block",
        },
        RunErrorTestCase {
            description: "IP_AS_BINARY of a block's text with host bits set raises, as no recording shows its bytes",
            sql: "SELECT ip_as_binary('10.1.0.0/8') AS r",
            expected_mention: "no recording shows how Databricks reads this IP address or CIDR block",
        },
        RunErrorTestCase {
            description: "IP_AS_STRING of a block's text raises, as no recording shows its text",
            sql: "SELECT ip_as_string('10.0.0.0/8') AS r",
            expected_mention: "no recording shows how Databricks reads this IP address or CIDR block",
        },
        RunErrorTestCase {
            description: "TRY_IP_HOST of an address ending in a newline raises rather than giving NULL, as Databricks's trimming is unrecorded",
            sql: "WITH input AS (SELECT * FROM VALUES (CONCAT('1.2.3.4', CHAR(10))) AS input(s)) SELECT try_ip_host(s) AS r FROM input",
            expected_mention: "no recording shows how Databricks reads this IP address or CIDR block",
        },
        RunErrorTestCase {
            description: "SEQUENCE of BIGINT bounds further apart than BIGINT holds raises",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(-9000000000000000000 AS BIGINT), CAST(9000000000000000000 AS BIGINT)) AS input(a, b)) SELECT sequence(a, b, b) AS r FROM input",
            expected_mention: "no recording shows SEQUENCE of bounds further apart than BIGINT holds",
        },
        RunErrorTestCase {
            description: "SUM raises where Databricks's cast of the text to DOUBLE rejects it",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('x' AS STRING)) AS input(s)) SELECT sum(s) AS r FROM input",
            expected_mention: "the text cast to DOUBLE holds no number",
        },
        RunErrorTestCase {
            description: "MEDIAN raises where its middle zero's sign depends on how -0.0 and 0.0 order",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('-0.0' AS DOUBLE)), (CAST(0 AS DOUBLE)), (CAST(1 AS DOUBLE)) AS input(d)) SELECT median(d) AS r FROM input",
            expected_mention: "the median is a zero whose sign depends",
        },
        RunErrorTestCase {
            description: "LIKE of a column pattern raises as a rejected argument where Databricks rejects its escape",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('ab' AS STRING), CAST('a\\\\b' AS STRING)) AS input(s, p)) SELECT s LIKE p AS r FROM input",
            expected_mention: "argument rejected: the LIKE pattern has an escape Databricks rejects",
        },
        RunErrorTestCase {
            description: "+ raises where Databricks's cast to BIGINT rejects the text",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('x' AS STRING)) AS input(s)) SELECT s + 1 AS r FROM input",
            expected_mention: "text rejected as a number",
        },
        RunErrorTestCase {
            description: "SEQUENCE raises for a STRING bound holding a fraction, as Databricks's cast to BIGINT does",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('3.5' AS STRING)) AS input(s)) SELECT size(sequence(s, 5)) AS r FROM input",
            expected_mention: "text rejected as a number",
        },
    ];
    for test_case in test_cases {
        let error = databricks_column(test_case.sql).err();

        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_dialect_other_than_snowflake_when_converting_then_strict_allow_and_session_hold_as_for_snowflake()
 {
    let test_cases = [
        ConvertTestCase {
            description: "--strict refuses a Databricks known difference the defaults allow",
            sql: "SELECT sin(1.0) AS r",
            flags: &["--dialect", "databricks", "--strict"],
            mention: "`sin_last_place`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "[allow] in --config refuses a Databricks known difference",
            sql: "SELECT sin(1.0) AS r",
            flags: &[
                "--dialect",
                "databricks",
                "--config",
                "tests/cli/fixtures/refuse_sin_last_place.toml",
            ],
            mention: "`sin_last_place`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "[allow] naming no Databricks known difference is refused",
            sql: "SELECT sin(1.0) AS r",
            flags: &[
                "--dialect",
                "databricks",
                "--config",
                "tests/cli/fixtures/allow_typo.toml",
            ],
            mention: "[allow] names no known difference `hsah`",
            expected_outcome: convert_outcome(2, false),
        },
        ConvertTestCase {
            description: "--strict refuses a known difference that raises rather than return a wrong value",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('ab' AS STRING), CAST('a.' AS STRING)) AS input(s, p)) SELECT s RLIKE p AS r FROM input",
            flags: &["--dialect", "databricks", "--strict"],
            mention: "`regex_column_pattern`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "--strict converts TIMESTAMP_SECONDS of an INT, which stays inside the epoch bound",
            sql: "WITH input AS (SELECT CAST(1 AS INT) AS x) SELECT timestamp_seconds(x) AS r FROM input",
            flags: &["--dialect", "databricks", "--strict"],
            mention: "sqlbabel convert: done, converted",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "--strict refuses TIMESTAMP_SECONDS of a BIGINT, which raises beyond the epoch bound",
            sql: "WITH input AS (SELECT CAST(1 AS BIGINT) AS x) SELECT timestamp_seconds(x) AS r FROM input",
            flags: &["--dialect", "databricks", "--strict"],
            mention: "`epoch_count_range`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "--strict converts PARSE_TIMESTAMP of text, which never reaches the epoch bound",
            sql: "WITH input AS (SELECT CAST('2024-01-01' AS STRING) AS x) SELECT parse_timestamp(x) AS r FROM input",
            flags: &["--dialect", "databricks", "--strict"],
            mention: "sqlbabel convert: done, converted",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "--strict refuses PARSE_TIMESTAMP of a BIGINT, which raises beyond the epoch bound",
            sql: "WITH input AS (SELECT CAST(1 AS BIGINT) AS x) SELECT parse_timestamp(x) AS r FROM input",
            flags: &["--dialect", "databricks", "--strict"],
            mention: "`epoch_count_range`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "--strict refuses LPAD to a length read from a column, which can reach the bytes Databricks fails in",
            sql: "WITH input AS (SELECT CAST(5 AS INT) AS n) SELECT lpad('Spark', n) AS r FROM input",
            flags: &["--dialect", "databricks", "--strict"],
            mention: "`lpad_jvm_window`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "--strict converts LPAD to a literal length too short to reach that window",
            sql: "SELECT lpad('Spark', 536870907) AS r",
            flags: &["--dialect", "databricks", "--strict"],
            mention: "sqlbabel convert: done, converted",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "a Databricks function's type condition helps without a Snowflake cast",
            sql: "WITH input AS (SELECT * FROM VALUES (array(1)) AS input(x)) SELECT upper(x) AS r FROM input",
            flags: &["--dialect", "databricks"],
            mention: "help: the label names the operand types this function covers; cast the operand to one of them where that keeps the statement's meaning\n",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "CURRENT_TIMEZONE converts with a warning naming the session zone it assumes",
            sql: "SELECT current_timezone() AS r",
            flags: &["--dialect", "databricks"],
            mention: "assumes `databricks_session_zone`",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "--strict refuses CURRENT_TIMEZONE when no session zone is confirmed",
            sql: "SELECT current_timezone() AS r",
            flags: &["--dialect", "databricks", "--strict"],
            mention: "`databricks_session_zone`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "--strict converts CURRENT_TIMEZONE once --session confirms the zone",
            sql: "SELECT current_timezone() AS r",
            flags: &[
                "--dialect",
                "databricks",
                "--strict",
                "--session",
                "TIMEZONE=Etc/UTC",
            ],
            mention: "sqlbabel convert: done, converted",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "a session zone spelled in a way the engines read differently is refused",
            sql: "SELECT current_timezone() AS r",
            flags: &["--dialect", "databricks", "--session", "TIMEZONE=utc"],
            mention: "--session TIMEZONE=utc: Databricks conversions are proven only in UTC",
            expected_outcome: convert_outcome(2, false),
        },
        ConvertTestCase {
            description: "a session zone other than UTC is refused, as Databricks conversions are proven only in UTC",
            sql: "SELECT current_timezone() AS r",
            flags: &[
                "--dialect",
                "databricks",
                "--strict",
                "--session",
                "TIMEZONE=Asia/Kolkata",
            ],
            mention: "--session TIMEZONE=Asia/Kolkata: Databricks conversions are proven only in UTC",
            expected_outcome: convert_outcome(2, false),
        },
        ConvertTestCase {
            description: "a session parameter Databricks does not declare is refused by name",
            sql: "SELECT current_timezone() AS r",
            flags: &["--dialect", "databricks", "--session", "QUERY_TAG=x"],
            mention: "--dialect databricks takes no session parameter `QUERY_TAG`; it takes only TIMEZONE",
            expected_outcome: convert_outcome(2, false),
        },
        ConvertTestCase {
            description: "--strict refuses a PostgreSQL known difference the defaults allow",
            sql: "WITH input AS (SELECT * FROM (VALUES (1, CAST('abc' AS text))) AS input(ordinal, x1)) SELECT CAST(x1 AS bit varying) AS r FROM input ORDER BY ordinal",
            flags: &["--dialect", "postgres", "--strict"],
            mention: "`empty_bit_string`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "[allow] in --config refuses a PostgreSQL known difference",
            sql: "WITH input AS (SELECT * FROM (VALUES (1, CAST('abc' AS text))) AS input(ordinal, x1)) SELECT CAST(x1 AS bit varying) AS r FROM input ORDER BY ordinal",
            flags: &[
                "--dialect",
                "postgres",
                "--config",
                "tests/cli/fixtures/refuse_empty_bit_string.toml",
            ],
            mention: "`empty_bit_string`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "PostgreSQL declares no session parameter",
            sql: "WITH input AS (SELECT * FROM (VALUES (1, CAST('abc' AS text))) AS input(ordinal, x1)) SELECT CAST(x1 AS bit varying) AS r FROM input ORDER BY ordinal",
            flags: &["--dialect", "postgres", "--session", "TIMEZONE=UTC"],
            mention: "--dialect postgres takes no session parameter `TIMEZONE`; it takes none",
            expected_outcome: convert_outcome(2, false),
        },
        ConvertTestCase {
            description: "SQLite arithmetic that may leave 64 bits names the overflow difference it relies on",
            sql: "SELECT a + b AS r FROM (SELECT 9223372036854775807 AS a, 1 AS b)",
            flags: &["--dialect", "sqlite", "--verbose"],
            mention: "integer_overflow_real",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "--strict refuses SQLite arithmetic that relies on the overflow difference",
            sql: "SELECT a + b AS r FROM (SELECT 9223372036854775807 AS a, 1 AS b)",
            flags: &["--dialect", "sqlite", "--strict"],
            mention: "`integer_overflow_real`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "BigQuery converts with the BigQuery rules and relies on no difference",
            sql: "SELECT CAST(0.1 + 0.2 AS STRING) AS r",
            flags: &["--dialect", "bigquery", "--strict"],
            mention: "sqlbabel convert: done, converted\n",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "BigQuery NUMERIC logarithms, which DuckDB rounds otherwise, are refused",
            sql: "SELECT LN(NUMERIC '2') AS r",
            flags: &["--dialect", "bigquery"],
            mention: "BigQuery computes LN of a NUMERIC in decimal",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "BigQuery takes no Snowflake project option",
            sql: "SELECT 1 AS r",
            flags: &["--dialect", "bigquery", "--python-runtime"],
            mention: "--dialect bigquery takes no project",
            expected_outcome: convert_outcome(2, false),
        },
        ConvertTestCase {
            description: "DuckDB writes BigQuery, checking a SMALLINT sum within its type as DuckDB does",
            sql: "WITH input AS (SELECT 1 AS ordinal, CAST(7 AS SMALLINT) AS x1) SELECT x1 + 1 AS r FROM input ORDER BY ordinal",
            flags: &["--dialect", "duckdb", "--target", "bigquery", "--strict"],
            mention: "sqlbabel convert: done, converted\n",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "--strict refuses a DuckDB float function over a column, which BigQuery raises for outside its domain",
            sql: "WITH input AS (SELECT 1 AS ordinal, CAST(2 AS DOUBLE) AS x1) SELECT sqrt(x1) AS r FROM input ORDER BY ordinal",
            flags: &["--dialect", "duckdb", "--target", "bigquery", "--strict"],
            mention: "`float_raise`, which the policy refuses",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "DuckDB converts only to BigQuery",
            sql: "SELECT 1 AS r",
            flags: &["--dialect", "duckdb"],
            mention: "--dialect duckdb takes --target bigquery",
            expected_outcome: convert_outcome(2, false),
        },
        ConvertTestCase {
            description: "only DuckDB converts to BigQuery",
            sql: "SELECT 1 AS r",
            flags: &["--dialect", "bigquery", "--target", "bigquery"],
            mention: "--target bigquery takes --dialect duckdb",
            expected_outcome: convert_outcome(2, false),
        },
        ConvertTestCase {
            description: "--strict converts SQLite literals past 64 bits, which fold and rely on no difference",
            sql: "SELECT 9223372036854775807 + 1 AS r",
            flags: &["--dialect", "sqlite", "--strict"],
            mention: "sqlbabel convert: done, converted\n",
            expected_outcome: convert_outcome(0, true),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_metadata_duckdb_does_not_store_when_converting_then_the_defaults_convert_it_and_strict_refuses_it()
 {
    let test_cases = [
        StrictModeTestCase {
            description: "a schema's comment",
            sql: "CREATE SCHEMA s COMMENT 'orders'",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "STMT CREATE SCHEMA needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a database's comment",
            sql: "CREATE DATABASE s COMMENT 'orders'",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "STMT CREATE DATABASE needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a catalog's comment",
            sql: "CREATE CATALOG c COMMENT 'orders'",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "STMT CREATE CATALOG needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a column's primary key",
            sql: "CREATE TABLE p (a INT NOT NULL CONSTRAINT pk PRIMARY KEY)",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "STMT COLUMN CONSTRAINT needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a table's primary key",
            sql: "CREATE TABLE p (a INT NOT NULL, CONSTRAINT pk PRIMARY KEY (a))",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "STMT TABLE CONSTRAINT needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a column's foreign key, to a key the table declares",
            sql: "CREATE TABLE p (a INT NOT NULL, CONSTRAINT pk PRIMARY KEY (a)); \
                  CREATE TABLE f (b INT REFERENCES p)",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "STMT COLUMN CONSTRAINT needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a table's foreign key, to a key the column declares",
            sql: "CREATE TABLE p (a INT NOT NULL CONSTRAINT pk PRIMARY KEY); \
                  CREATE TABLE f (b INT, CONSTRAINT fk FOREIGN KEY (b) REFERENCES p)",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "STMT TABLE CONSTRAINT needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a primary key ALTER TABLE adds",
            sql: "CREATE TABLE p (a INT NOT NULL); ALTER TABLE p ADD CONSTRAINT pk PRIMARY KEY (a)",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "STMT ALTER TABLE ADD CONSTRAINT needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a foreign key ALTER TABLE adds",
            sql: "CREATE TABLE p (a INT NOT NULL CONSTRAINT pk PRIMARY KEY); CREATE TABLE f (b INT); \
                  ALTER TABLE f ADD CONSTRAINT fk FOREIGN KEY (b) REFERENCES p",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "STMT ALTER TABLE ADD CONSTRAINT needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a column's comment in CREATE TABLE",
            sql: "CREATE TABLE t (a INT COMMENT 'orders')",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "STMT CREATE TABLE needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a column's comment in ADD COLUMN",
            sql: "CREATE TABLE t (a INT); ALTER TABLE t ADD COLUMN b INT COMMENT 'orders'",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "STMT ALTER TABLE ADD COLUMN needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a column's comment in ADD COLUMNS",
            sql: "CREATE TABLE t (a INT); ALTER TABLE t ADD COLUMNS (b INT COMMENT 'orders', c INT)",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "STMT ALTER TABLE ADD COLUMNS needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a view column's comment",
            sql: "CREATE TABLE t (a INT); CREATE VIEW v (x COMMENT 'orders') AS SELECT a FROM t",
            expected_default_mention: "1 known difference allowed: script_only_metadata",
            expected_default_exit_code: 0,
            expected_strict_mention: "CREATE VIEW needs known divergence `script_only_metadata`, which the policy refuses",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a view naming its columns without comments",
            sql: "CREATE TABLE t (a INT); CREATE VIEW v (x) AS SELECT a FROM t",
            expected_default_mention: "sqlbabel convert: done, converted\n",
            expected_default_exit_code: 0,
            expected_strict_mention: "sqlbabel convert: done, converted\n",
            expected_strict_exit_code: 0,
        },
        StrictModeTestCase {
            description: "ALTER COLUMN COMMENT, which DuckDB stores",
            sql: "CREATE TABLE t (a INT); ALTER TABLE t ALTER COLUMN a COMMENT 'orders'",
            expected_default_mention: "sqlbabel convert: done, converted\n",
            expected_default_exit_code: 0,
            expected_strict_mention: "sqlbabel convert: done, converted\n",
            expected_strict_exit_code: 0,
        },
        StrictModeTestCase {
            description: "COMMENT ON TABLE, which DuckDB stores",
            sql: "CREATE TABLE t (a INT); COMMENT ON TABLE t IS 'orders'",
            expected_default_mention: "sqlbabel convert: done, converted\n",
            expected_default_exit_code: 0,
            expected_strict_mention: "sqlbabel convert: done, converted\n",
            expected_strict_exit_code: 0,
        },
        StrictModeTestCase {
            description: "a table refused after its keys and comment, which relies on no known difference",
            sql: "CREATE TABLE p (a INT NOT NULL CONSTRAINT pk PRIMARY KEY); \
                  CREATE TABLE f (b INT COMMENT 'orders', CONSTRAINT fk FOREIGN KEY (b) REFERENCES p, \
                  CONSTRAINT pk1 PRIMARY KEY (b))",
            expected_default_mention: "= note: `b` is no NOT NULL column, which a Databricks primary key needs\n\
                 sqlbabel convert: refused, 1 refusal\n",
            expected_default_exit_code: 1,
            expected_strict_mention: "= note: `b` is no NOT NULL column, which a Databricks primary key needs\n\
                 sqlbabel convert: refused, 1 refusal\n",
            expected_strict_exit_code: 1,
        },
        StrictModeTestCase {
            description: "a schema without a comment",
            sql: "CREATE SCHEMA s",
            expected_default_mention: "sqlbabel convert: done, converted\n",
            expected_default_exit_code: 0,
            expected_strict_mention: "sqlbabel convert: done, converted\n",
            expected_strict_exit_code: 0,
        },
        StrictModeTestCase {
            description: "a catalog without a comment",
            sql: "CREATE CATALOG c",
            expected_default_mention: "sqlbabel convert: done, converted\n",
            expected_default_exit_code: 0,
            expected_strict_mention: "sqlbabel convert: done, converted\n",
            expected_strict_exit_code: 0,
        },
        StrictModeTestCase {
            description: "a table without keys",
            sql: "CREATE TABLE p (a INT NOT NULL)",
            expected_default_mention: "sqlbabel convert: done, converted\n",
            expected_default_exit_code: 0,
            expected_strict_mention: "sqlbabel convert: done, converted\n",
            expected_strict_exit_code: 0,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_convert(
                test_case.sql,
                &["--dialect", "databricks"],
                test_case.expected_default_mention
            ),
            convert_outcome(test_case.expected_default_exit_code, false),
            "the defaults: {}",
            test_case.description
        );
        assert_eq!(
            run_convert(
                test_case.sql,
                &["--dialect", "databricks", "--strict"],
                test_case.expected_strict_mention
            ),
            convert_outcome(test_case.expected_strict_exit_code, false),
            "--strict: {}",
            test_case.description
        );
    }
}

#[test]
fn given_a_dialect_other_than_snowflake_when_reporting_as_json_then_assumptions_and_what_allowed_each_difference_show()
 {
    let test_cases = [
        DialectReportTestCase {
            description: "a session zone left unconfirmed is an assumption the defaults allow",
            sql: "SELECT current_timezone() AS r",
            flags: &["--dialect", "databricks", "--json", "--no-config"],
            expected_assumptions: serde_json::json!(["databricks_session_zone"]),
            expected_allowed_by: serde_json::json!(["default"]),
        },
        DialectReportTestCase {
            description: "a session zone --session confirms names that setting",
            sql: "SELECT current_timezone() AS r",
            flags: &[
                "--dialect",
                "databricks",
                "--json",
                "--session",
                "TIMEZONE=Etc/UTC",
            ],
            expected_assumptions: serde_json::json!(["databricks_session_zone"]),
            expected_allowed_by: serde_json::json!(["--session TIMEZONE"]),
        },
        DialectReportTestCase {
            description: "a known difference [allow] allows names the configuration file",
            sql: "SELECT sin(1.0) AS r",
            flags: &[
                "--dialect",
                "databricks",
                "--json",
                "--config",
                "tests/cli/fixtures/allow_sin_last_place.toml",
            ],
            expected_assumptions: serde_json::json!([]),
            expected_allowed_by: serde_json::json!([
                "tests/cli/fixtures/allow_sin_last_place.toml"
            ]),
        },
    ];
    for test_case in test_cases {
        let (stdout, _) = convert_streams(test_case.sql, test_case.flags);
        let report: serde_json::Value = serde_json::from_str(&stdout).unwrap_or_default();
        let allowed_by: Vec<serde_json::Value> = report["known_differences"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|used| used["allowed_by"].clone())
            .collect();

        assert_eq!(
            (
                report["assumptions"].clone(),
                serde_json::Value::from(allowed_by)
            ),
            (
                test_case.expected_assumptions,
                test_case.expected_allowed_by
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_default_databricks_session_when_current_timezone_runs_then_duckdb_in_the_profile_zone_spells_it_as_databricks()
 {
    let test_cases = [ChainValueTestCase {
        description: "a default warehouse session reports Etc/UTC, as the DuckDB session of its profile does",
        sql: "SELECT current_timezone() AS r",
        expected_value: r#"Text("Etc/UTC")"#,
    }];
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
fn given_databricks_sql_when_converting_with_the_dialect_then_proven_forms_convert_and_others_refuse()
 {
    let test_cases = [
        ConvertTestCase {
            description: "a function the Databricks rules prove converts",
            sql: "SELECT abs(-7) AS r",
            flags: &["--dialect", "databricks"],
            mention: "sqlbabel convert: done, converted\n",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "a function whose last bit may differ names the known difference it relies on",
            sql: "SELECT sin(1.0) AS r",
            flags: &["--dialect", "databricks"],
            mention: "done, converted (1 known difference allowed: sin_last_place — sqlbabel explain sin_last_place)\n",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "a DOUBLE sum names the order-of-addition difference, in Databricks's words",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(0.5 AS DOUBLE)) AS input(d)) SELECT sum(d) AS r FROM input",
            flags: &["--dialect", "databricks", "--verbose"],
            mention: "Databricks adds DOUBLE values in an order DuckDB does not share",
            expected_outcome: convert_outcome(0, true),
        },
        ConvertTestCase {
            description: "LIKE with an ESCAPE Databricks rejects before a character other than a wildcard is refused",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST('ab' AS STRING)) AS input(s)) SELECT s LIKE 'a/b' ESCAPE '/' AS r FROM input",
            flags: &["--dialect", "databricks"],
            mention: "every escape Databricks accepts",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a function no Databricks rule proves is refused by name",
            sql: "SELECT tan(1.0) AS r",
            flags: &["--dialect", "databricks"],
            mention: "no rule converts the function TAN",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a project is rejected rather than ignored",
            sql: "SELECT 1 AS r",
            flags: &["--dialect", "databricks", "--project", "."],
            mention: "--dialect databricks takes no project, schema, override",
            expected_outcome: convert_outcome(2, false),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_script_of_statements_when_converting_with_a_dialect_then_each_reads_what_the_ones_before_it_defined()
 {
    let test_cases = [
        ScriptTestCase {
            description: "a databricks table created, then a row inserted into it",
            dialect: "databricks",
            sql: "CREATE TABLE t (a INT); INSERT INTO t VALUES (1)",
            expected_stdout: "CREATE TABLE \"t\" (\"a\" INTEGER);\nINSERT INTO \"t\" VALUES (1)\n",
            expected_mention: "sqlbabel convert: done, converted\n",
        },
        ScriptTestCase {
            description: "a databricks insert into a table the script never defines, whose column types are unknown",
            dialect: "databricks",
            sql: "INSERT INTO t VALUES (1)",
            expected_stdout: "",
            expected_mention: "can't convert TABLE yet",
        },
        ScriptTestCase {
            description: "a script cut off inside a comment after its first statement is refused whole, not converted in part",
            dialect: "databricks",
            sql: "CREATE TABLE t (a INT); INSERT INTO t VALUES (1) /* unclosed; DELETE FROM t",
            expected_stdout: "",
            expected_mention: "Unclosed bracketed comment",
        },
        ScriptTestCase {
            description: "a postgres table created, then a row inserted into it",
            dialect: "postgres",
            sql: "CREATE TABLE t (a INT); INSERT INTO t VALUES (1)",
            expected_stdout: "CREATE TABLE \"t\" (\"a\" INTEGER);\nINSERT INTO \"t\" VALUES (1)\n",
            expected_mention: "sqlbabel convert: done, converted\n",
        },
        ScriptTestCase {
            description: "a postgres insert into a table the script never defines, whose column types are unknown",
            dialect: "postgres",
            sql: "INSERT INTO t VALUES (1)",
            expected_stdout: "",
            expected_mention: "can't convert TABLE yet",
        },
        ScriptTestCase {
            description: "a sqlite table created, then a row inserted into it",
            dialect: "sqlite",
            sql: "CREATE TABLE t (a INT); INSERT INTO t VALUES (1)",
            expected_stdout: "CREATE TABLE \"t\" (\"a\" BIGINT);\nINSERT INTO \"t\" VALUES (1)\n",
            expected_mention: "sqlbabel convert: done, converted\n",
        },
        ScriptTestCase {
            description: "a sqlite insert into a table the script never defines, whose column types are unknown",
            dialect: "sqlite",
            sql: "INSERT INTO t VALUES (1)",
            expected_stdout: "",
            expected_mention: "can't convert INSERT yet",
        },
    ];
    for test_case in test_cases {
        let (stdout, stderr) = convert_streams(
            test_case.sql,
            &["--no-config", "--dialect", test_case.dialect],
        );
        assert_eq!(
            stdout, test_case.expected_stdout,
            "{}",
            test_case.description
        );
        assert!(
            stderr.contains(test_case.expected_mention),
            "{}: {stderr}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_json_text_when_parsed_as_a_variant_and_run_then_duckdb_returns_what_databricks_returned()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "an object is written with its keys in byte order and its numbers as Databricks writes them",
            sql: r#"SELECT parse_json('{"b":1.50,"B":[-12.0,0.1],"a":null}') AS r"#,
            expected_value: r#"Text("{\"B\":[-12,0.1],\"a\":null,\"b\":1.5}")"#,
        },
        ChainValueTestCase {
            description: "TRY_PARSE_JSON is NULL for text that starts with no complete JSON value",
            sql: r#"SELECT try_parse_json(s) AS r FROM VALUES ('Spark SQL'), ('2016-07-30'), ('1x'), ('"a'), ('nul'), (''), ('7') AS t(s)"#,
            expected_value: r#"Null, Null, Null, Null, Null, Null, Text("7")"#,
        },
        ChainValueTestCase {
            description: "IS_VARIANT_NULL is true for JSON null and false for a NULL VARIANT",
            sql: "SELECT is_variant_null(v) AS r FROM VALUES (parse_json('null')), (CAST(NULL AS VARIANT)) AS t(v)",
            expected_value: "Boolean(true), Boolean(false)",
        },
        ChainValueTestCase {
            description: "VARIANT_GET into DECIMAL(5,2) rounds half away from zero, and TRY_VARIANT_GET is NULL where it overflows",
            sql: "SELECT try_variant_get(parse_json(s), '$', 'DECIMAL(5,2)') AS r FROM VALUES ('12.345'), ('-12.345'), ('1.5'), ('7'), ('999.995'), ('null') AS t(s)",
            expected_value: "Decimal(Decimal { width: 5, scale: 2, value: 1235 }), Decimal(Decimal { width: 5, scale: 2, value: -1235 }), Decimal(Decimal { width: 5, scale: 2, value: 150 }), Decimal(Decimal { width: 5, scale: 2, value: 700 }), Null, Null",
        },
        ChainValueTestCase {
            description: "VARIANT_GET into DOUBLE reads a whole number or plain decimal, NULL for JSON null",
            sql: "SELECT variant_get(parse_json(s), '$', 'DOUBLE') AS r FROM VALUES ('1.5'), ('-7'), ('12.25'), ('null') AS t(s)",
            expected_value: "Double(1.5), Double(-7.0), Double(12.25), Null",
        },
        ChainValueTestCase {
            description: "VARIANT_GET into BOOLEAN reads a boolean, NULL where the path finds nothing",
            sql: r#"SELECT variant_get(parse_json(s), '$.t', 'BOOLEAN') AS r FROM VALUES ('{"t":true}'), ('{"t":false}'), ('{}') AS t(s)"#,
            expected_value: "Boolean(true), Boolean(false), Null",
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
fn given_databricks_variant_get_of_a_value_it_cannot_read_when_running_then_duckdb_raises() {
    let test_cases = [
        RunErrorTestCase {
            description: "VARIANT_GET into DECIMAL(5,2) of a number past its precision raises Databricks's invalid-cast error",
            sql: "SELECT variant_get(parse_json('123456.7'), '$', 'DECIMAL(5,2)') AS r",
            expected_mention: "the variant value cannot be cast to the type asked for",
        },
        RunErrorTestCase {
            description: "VARIANT_GET into DOUBLE of a string raises, as no recording shows Databricks casting it",
            sql: "SELECT variant_get(parse_json('\"1.5\"'), '$', 'DOUBLE') AS r",
            expected_mention: "no recording shows Databricks casting to DOUBLE",
        },
        RunErrorTestCase {
            description: "VARIANT_GET into DOUBLE of an array raises, as no recording shows Databricks casting it",
            sql: "SELECT variant_get(parse_json('[1]'), '$', 'DOUBLE') AS r",
            expected_mention: "no recording shows Databricks casting to DOUBLE",
        },
        RunErrorTestCase {
            description: "VARIANT_GET into BOOLEAN of a number raises, as no recording shows Databricks casting it",
            sql: "SELECT variant_get(parse_json('1'), '$', 'BOOLEAN') AS r",
            expected_mention: "no recording shows Databricks casting to BOOLEAN",
        },
        RunErrorTestCase {
            description: "VARIANT_GET into DECIMAL of a string raises, as no recording shows Databricks casting it",
            sql: "SELECT variant_get(parse_json('\"1.5\"'), '$', 'DECIMAL(5,2)') AS r",
            expected_mention: "no recording shows Databricks casting to DECIMAL(5,2)",
        },
    ];
    for test_case in test_cases {
        let error = databricks_column(test_case.sql).err();

        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_decimal_whose_precision_equals_its_scale_as_a_string_when_running_then_duckdb_keeps_the_leading_zero()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "CAST to STRING of a positive DECIMAL(2,2)",
            sql: "SELECT CAST(CAST(0.5 AS DECIMAL(2,2)) AS STRING) AS r",
            expected_value: "Text(\"0.50\")",
        },
        ChainValueTestCase {
            description: "CAST to STRING of a negative DECIMAL(3,3)",
            sql: "SELECT CAST(CAST(-0.5 AS DECIMAL(3,3)) AS STRING) AS r",
            expected_value: "Text(\"-0.500\")",
        },
        ChainValueTestCase {
            description: "|| with a DECIMAL(2,2)",
            sql: "SELECT 'x' || CAST(0.5 AS DECIMAL(2,2)) AS r",
            expected_value: "Text(\"x0.50\")",
        },
        ChainValueTestCase {
            description: "CONCAT_WS with a negative DECIMAL(3,3)",
            sql: "SELECT concat_ws('-', 'x', CAST(-0.5 AS DECIMAL(3,3))) AS r",
            expected_value: "Text(\"x--0.500\")",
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
fn given_a_length_past_the_longest_string_the_jvm_allocates_when_running_then_duckdb_raises_as_databricks_does()
 {
    const VM_LIMIT: &str = "the string would hold more bytes than the JVM allocates";
    const INT_OVERFLOW: &str = "the length in bytes of the string is out of range of INT";
    const LPAD_WINDOW: &str =
        "Databricks fails unpredictably between 2^31-17 bytes and the JVM limit";
    let test_cases = [
        JvmLimitTestCase {
            description: "SPACE of INT's maximum, recorded raising",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(2147483647 AS INT)) AS input(n)) SELECT space(n) AS r FROM input",
            expected_raise: Some(VM_LIMIT),
        },
        JvmLimitTestCase {
            description: "LPAD to INT's maximum, recorded raising",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(2147483647 AS INT)) AS input(n)) SELECT lpad('Spark SQL', n) AS r FROM input",
            expected_raise: Some(VM_LIMIT),
        },
        JvmLimitTestCase {
            description: "RPAD to one past the JVM's limit",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(2147483646 AS INT)) AS input(n)) SELECT rpad('Spark SQL', n, ' ') AS r FROM input",
            expected_raise: Some(VM_LIMIT),
        },
        JvmLimitTestCase {
            description: "LPAD to 2^31-8 bytes, which Databricks returned for this text, raises in the window it fails in for others",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(2147483640 AS INT)) AS input(n)) SELECT lpad('Spark SQL', n) AS r FROM input",
            expected_raise: Some(LPAD_WINDOW),
        },
        JvmLimitTestCase {
            description: "LPAD with a two-byte pad to 2^31-15 bytes, recorded failing below the JVM's limit",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1073741817 AS INT)) AS input(n)) SELECT lpad('x', n, '\u{e9}') AS r FROM input",
            expected_raise: Some(LPAD_WINDOW),
        },
        JvmLimitTestCase {
            description: "LPAD with an empty pad cuts the text and allocates nothing",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(2147483647 AS INT)) AS input(n)) SELECT lpad('Spark SQL', n, '') AS r FROM input",
            expected_raise: None,
        },
        JvmLimitTestCase {
            description: "FORMAT_NUMBER of INT's maximum places, recorded raising",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(-7 AS INT), CAST(2147483647 AS INT)) AS input(x, d)) SELECT format_number(x, d) AS r FROM input",
            expected_raise: Some(VM_LIMIT),
        },
        JvmLimitTestCase {
            description: "FORMAT_NUMBER with places whose pattern just fits writes 340 of them",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(-7 AS INT), CAST(2147483619 AS INT)) AS input(x, d)) SELECT format_number(x, d) AS r FROM input",
            expected_raise: None,
        },
        JvmLimitTestCase {
            description: "FORMAT_NUMBER with one place more raises",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(-7 AS INT), CAST(2147483620 AS INT)) AS input(x, d)) SELECT format_number(x, d) AS r FROM input",
            expected_raise: Some(VM_LIMIT),
        },
        JvmLimitTestCase {
            description: "RPAD with a two-byte pad to one character past the JVM's limit in bytes, recorded raising",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1073741824 AS INT)) AS input(n)) SELECT rpad('x', n, '\u{e9}') AS r FROM input",
            expected_raise: Some(VM_LIMIT),
        },
        JvmLimitTestCase {
            description: "LPAD with a two-byte pad to more bytes than INT holds, recorded as an integer overflow",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1100000000 AS INT)) AS input(n)) SELECT lpad('x', n, '\u{e9}') AS r FROM input",
            expected_raise: Some(INT_OVERFLOW),
        },
        JvmLimitTestCase {
            description: "LPAD of text longer than its length cuts it, whatever the pad",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(2 AS INT)) AS input(n)) SELECT lpad('Spark', n, '\u{e9}') AS r FROM input",
            expected_raise: None,
        },
        JvmLimitTestCase {
            description: "REPEAT of one byte one past the JVM's limit, recorded raising",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(2147483646 AS INT)) AS input(n)) SELECT repeat('a', n) AS r FROM input",
            expected_raise: Some(VM_LIMIT),
        },
        JvmLimitTestCase {
            description: "REPEAT of two bytes two bytes past the JVM's limit, recorded raising",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1073741823 AS INT)) AS input(n)) SELECT repeat('\u{e9}', n) AS r FROM input",
            expected_raise: Some(VM_LIMIT),
        },
        JvmLimitTestCase {
            description: "REPEAT of two bytes to more bytes than INT holds, recorded as an integer overflow",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1073741824 AS INT)) AS input(n)) SELECT repeat('\u{e9}', n) AS r FROM input",
            expected_raise: Some(INT_OVERFLOW),
        },
        JvmLimitTestCase {
            description: "REPEAT once returns the text, as Spark does without allocating",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1 AS INT)) AS input(n)) SELECT repeat('ab', n) AS r FROM input",
            expected_raise: None,
        },
    ];
    for test_case in test_cases {
        let outcome = databricks_column(test_case.sql);
        assert_eq!(
            outcome
                .as_ref()
                .err()
                .and_then(|error| [VM_LIMIT, INT_OVERFLOW, LPAD_WINDOW]
                    .into_iter()
                    .find(|message| error.contains(message))),
            test_case.expected_raise,
            "{}: {outcome:?}",
            test_case.description
        );
        assert!(
            test_case.expected_raise.is_some() || outcome.is_ok(),
            "{}: {outcome:?}",
            test_case.description
        );
    }
}

#[test]
fn given_an_epoch_count_at_either_side_of_duckdbs_timestamps_when_running_then_duckdb_returns_it_or_raises_loudly()
 {
    let test_cases = [
        EpochCountTestCase {
            description: "TIMESTAMP_SECONDS of the last second DuckDB holds the same count of seconds back and forth",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(9223372022400 AS BIGINT)) AS input(x)) SELECT timestamp_seconds(x) AS r FROM input",
            expected_value: Ok("Timestamp(Microsecond, 9223372022400000000)"),
        },
        EpochCountTestCase {
            description: "TIMESTAMP_SECONDS of DuckDB's earliest second, 290309-12-22 BC",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(-9223372022400 AS BIGINT)) AS input(x)) SELECT timestamp_seconds(x) AS r FROM input",
            expected_value: Ok("Timestamp(Microsecond, -9223372022400000000)"),
        },
        EpochCountTestCase {
            description: "TIMESTAMP_SECONDS of one second more raises",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(9223372022401 AS BIGINT)) AS input(x)) SELECT timestamp_seconds(x) AS r FROM input",
            expected_value: Err(true),
        },
        EpochCountTestCase {
            description: "TIMESTAMP_SECONDS of one second earlier raises",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(-9223372022401 AS BIGINT)) AS input(x)) SELECT timestamp_seconds(x) AS r FROM input",
            expected_value: Err(true),
        },
        EpochCountTestCase {
            description: "TIMESTAMP_SECONDS of a DOUBLE just inside truncates its product with 1e6, as Java's toLong does",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(9223372022399.5 AS DOUBLE)) AS input(x)) SELECT timestamp_seconds(x) AS r FROM input",
            expected_value: Ok("Timestamp(Microsecond, 9223372022399500288)"),
        },
        EpochCountTestCase {
            description: "TIMESTAMP_SECONDS of the recorded DOUBLE 1e13 raises where Databricks saturates",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(1e13 AS DOUBLE)) AS input(x)) SELECT timestamp_seconds(x) AS r FROM input",
            expected_value: Err(true),
        },
        EpochCountTestCase {
            description: "TIMESTAMP_MILLIS of the recorded 9e15, in the year 287168",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(9000000000000000 AS BIGINT)) AS input(x)) SELECT timestamp_millis(x) AS r FROM input",
            expected_value: Ok("Timestamp(Microsecond, 9000000000000000000)"),
        },
        EpochCountTestCase {
            description: "TIMESTAMP_MILLIS of one millisecond past the bound raises",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(9223372022400001 AS BIGINT)) AS input(x)) SELECT timestamp_millis(x) AS r FROM input",
            expected_value: Err(true),
        },
        EpochCountTestCase {
            description: "PARSE_TIMESTAMP of the last second DuckDB holds",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(9223372022400 AS BIGINT)) AS input(x)) SELECT parse_timestamp(x) AS r FROM input",
            expected_value: Ok("Timestamp(Microsecond, 9223372022400000000)"),
        },
        EpochCountTestCase {
            description: "PARSE_TIMESTAMP of one second more raises",
            sql: "WITH input AS (SELECT * FROM VALUES (CAST(9223372022401 AS BIGINT)) AS input(x)) SELECT parse_timestamp(x) AS r FROM input",
            expected_value: Err(true),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            databricks_column(test_case.sql)
                .as_deref()
                .map_err(|error| error.contains("epoch_count_range")),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_script_setting_a_zone_when_run_on_duckdb_then_it_stores_what_databricks_recorded()
 {
    let test_cases = [
        ZoneScriptTestCase {
            description: "FROM_UNIXTIME in Asia/Kolkata",
            sql: "CREATE TABLE log (z STRING); SET TIME ZONE 'Asia/Kolkata'; INSERT INTO log SELECT from_unixtime(0) AS z",
            table: "log",
            expected_rows: &["1970-01-01 05:30:00"],
        },
        ZoneScriptTestCase {
            description: "HOUR of an epoch instant in Asia/Kolkata",
            sql: "CREATE TABLE log (n INT); SET TIME ZONE 'Asia/Kolkata'; INSERT INTO log SELECT hour(timestamp_seconds(0)) AS n",
            table: "log",
            expected_rows: &["5"],
        },
        ZoneScriptTestCase {
            description: "TO_DATE of an instant an hour before the epoch in Asia/Kolkata",
            sql: "CREATE TABLE log (d STRING); SET TIME ZONE 'Asia/Kolkata'; INSERT INTO log SELECT CAST(to_date(timestamp_seconds(-3600)) AS STRING) AS d",
            table: "log",
            expected_rows: &["1970-01-01"],
        },
        ZoneScriptTestCase {
            description: "TIMESTAMP of a number against TIMESTAMP of a date in Asia/Kolkata",
            sql: "CREATE TABLE flags (b BOOLEAN); SET TIME ZONE 'Asia/Kolkata'; INSERT INTO flags SELECT timestamp(0) = timestamp(DATE '1970-01-01') AS b",
            table: "flags",
            expected_rows: &["false"],
        },
        ZoneScriptTestCase {
            description: "a column default reading FROM_UNIXTIME in Asia/Kolkata",
            sql: "CREATE TABLE log (id INT, z STRING DEFAULT from_unixtime(0)) TBLPROPERTIES ('delta.feature.allowColumnDefaults' = 'supported'); SET TIME ZONE 'Asia/Kolkata'; INSERT INTO log (id) VALUES (1)",
            table: "log",
            expected_rows: &["1|1970-01-01 05:30:00"],
        },
        ZoneScriptTestCase {
            description: "a variable reset to a default reading FROM_UNIXTIME in Asia/Kolkata",
            sql: "CREATE TABLE log (z STRING); DECLARE VARIABLE v STRING DEFAULT from_unixtime(0); SET TIME ZONE 'Asia/Kolkata'; SET VAR v = DEFAULT; INSERT INTO log SELECT v AS z",
            table: "log",
            expected_rows: &["1970-01-01 05:30:00"],
        },
        ZoneScriptTestCase {
            description: "a variable set from FROM_UNIXTIME in America/New_York",
            sql: "CREATE TABLE log (z STRING); DECLARE VARIABLE v STRING; SET TIME ZONE 'America/New_York'; SET VAR v = from_unixtime(0); INSERT INTO log SELECT v AS z",
            table: "log",
            expected_rows: &["1969-12-31 19:00:00"],
        },
        ZoneScriptTestCase {
            description: "FROM_UNIXTIME in America/New_York",
            sql: "CREATE TABLE log (z STRING); SET TIME ZONE 'America/New_York'; INSERT INTO log SELECT from_unixtime(0) AS z",
            table: "log",
            expected_rows: &["1969-12-31 19:00:00"],
        },
    ];
    for test_case in test_cases {
        let rows = databricks_script_rows(test_case.sql, test_case.table);

        assert_eq!(
            rows.as_deref(),
            Ok(test_case
                .expected_rows
                .iter()
                .map(|row| (*row).to_owned())
                .collect::<Vec<_>>()
                .as_slice()),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_zone_spelling_no_recording_covers_when_converting_strictly_then_it_is_refused()
 {
    let test_cases = [
        ConvertTestCase {
            description: "LOCAL, the server's zone",
            sql: "CREATE TABLE log (z STRING); SET TIME ZONE LOCAL; INSERT INTO log SELECT from_unixtime(0) AS z",
            flags: &["--no-config", "--dialect", "databricks", "--strict"],
            mention: "no zone name Databricks and DuckDB read alike",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "an INTERVAL offset",
            sql: "CREATE TABLE log (z STRING); SET TIME ZONE INTERVAL 2 HOURS; INSERT INTO log SELECT from_unixtime(0) AS z",
            flags: &["--no-config", "--dialect", "databricks", "--strict"],
            mention: "no rule converts a time zone that is no zone name",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "an offset spelled as text",
            sql: "CREATE TABLE log (z STRING); SET TIME ZONE '+02:00'; INSERT INTO log SELECT from_unixtime(0) AS z",
            flags: &["--no-config", "--dialect", "databricks", "--strict"],
            mention: "`+02:00` is no zone name Databricks and DuckDB read alike",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "ICU's placeholder for an unknown zone, which DuckDB reads as UTC",
            sql: "CREATE TABLE log (z STRING); SET TIME ZONE 'Etc/Unknown'; INSERT INTO log SELECT from_unixtime(0) AS z",
            flags: &["--no-config", "--dialect", "databricks", "--strict"],
            mention: "`Etc/Unknown` is no zone Databricks knows",
            expected_outcome: convert_outcome(1, false),
        },
        ConvertTestCase {
            description: "a time read the recordings do not cover, after a recorded zone",
            sql: "CREATE TABLE log (z STRING); SET TIME ZONE 'Asia/Kolkata'; INSERT INTO log SELECT date_format(timestamp_seconds(0), 'HH') AS z",
            flags: &["--no-config", "--dialect", "databricks", "--strict"],
            mention: "session_zone: no rule converts a statement reading or writing times",
            expected_outcome: convert_outcome(1, false),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            run_convert(test_case.sql, test_case.flags, test_case.mention),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_duckdb_lower_and_upper_when_converting_to_bigquery_then_the_guard_stays_unless_case_mapping_is_allowed_outside_strict_mode()
 {
    let guarded = "SELECT IF(REGEXP_CONTAINS(x1, r'[";
    let test_cases = [
        CaseMappingTestCase {
            description: "the defaults guard each call and note the characters once",
            arguments: &["convert", "--dialect", "duckdb", "--target", "bigquery"],
            policy_file: None,
            expected_select: guarded,
            expected_notes: 1,
        },
        CaseMappingTestCase {
            description: "allowed case mapping writes plain LOWER and UPPER with no note",
            arguments: &[
                "convert",
                "--dialect",
                "duckdb",
                "--target",
                "bigquery",
                "--config",
                "sqlbabel.toml",
            ],
            policy_file: Some("crates/sqlbabel/tests/cli/fixtures/allow_case_mapping.toml"),
            expected_select: "SELECT LOWER(x1) AS a, UPPER(x1) AS b, LOWER(UPPER(x1)) AS c ",
            expected_notes: 0,
        },
        CaseMappingTestCase {
            description: "--strict keeps the guard over the allowance",
            arguments: &[
                "convert",
                "--dialect",
                "duckdb",
                "--target",
                "bigquery",
                "--strict",
                "--config",
                "sqlbabel.toml",
            ],
            policy_file: Some("crates/sqlbabel/tests/cli/fixtures/allow_case_mapping.toml"),
            expected_select: guarded,
            expected_notes: 1,
        },
    ];
    for test_case in test_cases {
        let (exit_code, stdout, stderr) = run_beside_policy(
            test_case.arguments,
            (
                test_case.policy_file,
                "WITH input AS (SELECT 1 AS ordinal, 'Ab' AS x1) SELECT lower(x1) AS a, upper(x1) AS b, lower(upper(x1)) AS c FROM input ORDER BY ordinal",
            ),
        );

        assert_eq!(exit_code, Some(0), "{}: {stderr}", test_case.description);
        assert!(
            stdout.contains(test_case.expected_select),
            "{}: {stdout}",
            test_case.description
        );
        assert_eq!(
            stderr.matches("note: lower and upper raise").count(),
            test_case.expected_notes,
            "{}: {stderr}",
            test_case.description
        );
    }
}

#[test]
fn given_a_duckdb_json_read_when_converting_to_bigquery_then_numbers_print_as_duckdbs_unless_json_number_text_is_allowed_outside_strict_mode()
 {
    let column = "WITH input AS (SELECT 1 AS ordinal, CAST('{\"a\": 2.50}' AS JSON) AS x1) SELECT x1 ->> '$.a' AS r FROM input ORDER BY ordinal";
    let literal = "WITH input AS (SELECT 1 AS ordinal) SELECT CAST('{\"a\": 2.50}' AS JSON) ->> '$.a' AS r FROM input ORDER BY ordinal";
    let allowed = &[
        "convert",
        "--dialect",
        "duckdb",
        "--target",
        "bigquery",
        "--config",
        "sqlbabel.toml",
    ];
    let test_cases = [
        JsonNumberTestCase {
            description: "the defaults rewrite each number of a column's JSON and note it once",
            arguments: &["convert", "--dialect", "duckdb", "--target", "bigquery"],
            policy_file: None,
            sql: column,
            expected_select: "CASE WHEN REGEXP_CONTAINS(p, r'^-?[0-9]')",
            expected_notes: 1,
        },
        JsonNumberTestCase {
            description: "allowed json_number_text reads the stored text with no rewrite and no note",
            arguments: allowed,
            policy_file: Some("crates/sqlbabel/tests/cli/fixtures/allow_json_number_text.toml"),
            sql: column,
            expected_select: "ARRAY(SELECT CASE WHEN STARTS_WITH(p, '\"')",
            expected_notes: 0,
        },
        JsonNumberTestCase {
            description: "--strict ignores the allowance: a literal document folds to the text DuckDB prints",
            arguments: &[
                "convert",
                "--dialect",
                "duckdb",
                "--target",
                "bigquery",
                "--strict",
                "--config",
                "sqlbabel.toml",
            ],
            policy_file: Some("crates/sqlbabel/tests/cli/fixtures/allow_json_number_text.toml"),
            sql: literal,
            expected_select: "SELECT '2.5' AS r ",
            expected_notes: 0,
        },
    ];
    for test_case in test_cases {
        let (exit_code, stdout, stderr) =
            run_beside_policy(test_case.arguments, (test_case.policy_file, test_case.sql));

        assert_eq!(exit_code, Some(0), "{}: {stderr}", test_case.description);
        assert!(
            stdout.contains(test_case.expected_select),
            "{}: {stdout}",
            test_case.description
        );
        assert_eq!(
            stderr.matches("note: JSON numbers are written").count(),
            test_case.expected_notes,
            "{}: {stderr}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_to_json_or_to_csv_of_a_date_or_timestamp_outside_years_1_to_9999_when_running_then_duckdb_raises()
 {
    let test_cases = [
        RunErrorTestCase {
            description: "TO_JSON of a DATE in 1 BC raises rather than writing a BC year",
            sql: "SELECT to_json(named_struct('d', make_date(0, 1, 1))) AS r",
            expected_mention: "the year of the time is outside",
        },
        RunErrorTestCase {
            description: "TO_JSON of a TIMESTAMP in 45 BC raises, though DuckDB's year of it is 45",
            sql: "SELECT to_json(named_struct('t', make_timestamp(-44, 3, 15, 12, 0, 0))) AS r",
            expected_mention: "the year of the time is outside",
        },
        RunErrorTestCase {
            description: "TO_JSON of a TIMESTAMP in year 10000 raises rather than writing five digits",
            sql: "SELECT to_json(named_struct('t', timestamp_seconds(253402300800))) AS r",
            expected_mention: "the year of the time is outside",
        },
        RunErrorTestCase {
            description: "TO_CSV of a DATE in year 10000 raises",
            sql: "SELECT to_csv(named_struct('d', date_add(DATE'9999-12-31', 1))) AS r",
            expected_mention: "the year of the time is outside",
        },
        RunErrorTestCase {
            description: "TO_CSV of a TIMESTAMP in 45 BC raises",
            sql: "SELECT to_csv(named_struct('t', make_timestamp(-44, 3, 15, 12, 0, 0))) AS r",
            expected_mention: "the year of the time is outside",
        },
    ];
    for test_case in test_cases {
        let error = databricks_column(test_case.sql).err();

        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains(test_case.expected_mention)),
            "{}: {error:?}",
            test_case.description
        );
    }
}

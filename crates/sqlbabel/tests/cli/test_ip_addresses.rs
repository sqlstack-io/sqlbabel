use crate::helpers::{convert_streams, converted_first_value, databricks_column};
use crate::test_types::{ChainValueTestCase, ConvertedSqlTestCase, RunErrorTestCase};

#[test]
fn given_invalid_dotted_text_with_colons_when_trying_a_snowflake_address_then_it_returns_null() {
    let test_cases = [
        ChainValueTestCase {
            description: "a port after an IPv4 address does not form a mixed IPv6 address",
            sql: "SELECT (TRY_TO_IPADDRESS('192.0.2.1:443') IS NULL)::VARCHAR AS r",
            expected_value: "true",
        },
        ChainValueTestCase {
            description: "malformed text remains NULL when formatted",
            sql: "SELECT (TO_VARCHAR(TRY_TO_IPADDRESS('not.an.ip:port')) IS NULL)::VARCHAR AS r",
            expected_value: "true",
        },
        ChainValueTestCase {
            description: "an embedded dotted address needs four valid octets",
            sql: "SELECT (TRY_TO_IPADDRESS('::ffff:999.0.2.1') IS NULL)::VARCHAR AS r",
            expected_value: "true",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_first_value(test_case.sql),
            test_case.expected_value,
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
fn given_ip_text_or_bytes_no_recording_shows_when_running_then_duckdb_raises() {
    let test_cases = [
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
fn given_parse_ip_of_closed_text_when_converting_to_databricks_then_each_literal_gets_snowflakes_object()
 {
    let test_cases = [
        ConvertedSqlTestCase {
            description: "an IPv4 prefix adds its unsigned range, keys in byte order",
            sql: "WITH input AS (SELECT '192.168.1.200/24' AS a UNION ALL SELECT '2001:db8::ff00:42:8329') SELECT PARSE_IP(a, 'INET') AS r FROM input",
            expected_sql: r#"'{"family":4,"host":"192.168.1.200","ip_fields":[3232235976,0,0,0],"ip_type":"inet","ipv4":3232235976,"ipv4_range_end":3232236031,"ipv4_range_start":3232235776,"netmask_prefix_length":24,"snowflake$type":"ip_address"}'"#,
        },
        ConvertedSqlTestCase {
            description: "IPv6 gives four unsigned 32-bit fields, most significant first",
            sql: "WITH input AS (SELECT '192.168.1.200/24' AS a UNION ALL SELECT '2001:db8::ff00:42:8329') SELECT PARSE_IP(a, 'INET') AS r FROM input",
            expected_sql: r#"'{"family":6,"hex_ipv6":"20010DB8000000000000FF0000428329","host":"2001:db8::ff00:42:8329","ip_fields":[536939960,0,65280,4358953],"ip_type":"inet","netmask_prefix_length":null,"snowflake$type":"ip_address"}'"#,
        },
        ConvertedSqlTestCase {
            description: "a CIDR block with host bits set raises as outside the supported domain",
            sql: "WITH input AS (SELECT '10.1.0.0/8' AS a UNION ALL SELECT '10.0.0.0/8') SELECT PARSE_IP(a, 'cidr') AS r FROM input",
            expected_sql: ": unsupported PARSE_IP spelling')",
        },
        ConvertedSqlTestCase {
            description: "permissive PARSE_IP of an octet past 255 gives an error object",
            sql: "WITH input AS (SELECT '300.1.2.3' AS a UNION ALL SELECT 'not an ip') SELECT PARSE_IP(a, 'INET', 1) AS r FROM input",
            expected_sql: r#"'{"error":"Invalid IPv4 address. One or more fields is higher than 255."}'"#,
        },
    ];
    for test_case in test_cases {
        let (sql, errors) = convert_streams(
            test_case.sql,
            &[
                "--dialect",
                "snowflake",
                "--target",
                "databricks",
                "--no-config",
            ],
        );
        let hex: String = test_case
            .expected_sql
            .trim_matches('\'')
            .bytes()
            .map(|b| format!("{b:02X}"))
            .collect();
        assert!(
            sql.contains(test_case.expected_sql) || sql.contains(&format!("UNHEX('{hex}')")),
            "{}: {sql}{errors}",
            test_case.description
        );
    }
}

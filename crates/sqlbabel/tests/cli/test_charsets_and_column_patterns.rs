use crate::helpers::databricks_column;
use crate::test_types::{ChainValueTestCase, RunErrorTestCase};

#[test]
fn given_text_coded_in_a_charset_named_by_a_column_when_running_then_duckdb_returns_what_databricks_returned()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "ENCODE in UTF-8, UTF-16BE and US-ASCII named in any case gives Java's bytes",
            sql: "SELECT hex(encode(x1, x2)) AS r FROM VALUES ('Spark', 'utf-8'), ('é', 'UTF-16BE'), ('', 'us-ascii'), ('Az', 'US-ASCII') AS t(x1, x2)",
            expected_value: r#"Text("537061726B"), Text("00E9"), Text(""), Text("417A")"#,
        },
        ChainValueTestCase {
            description: "ENCODE in UTF-16BE writes a character above U+FFFF as its two surrogates and an empty text as no bytes",
            sql: "SELECT hex(encode(x1, x2)) AS r FROM VALUES ('a😀', 'utf-16be'), ('', 'utf-16be') AS t(x1, x2)",
            expected_value: r#"Text("0061D83DDE00"), Text("")"#,
        },
        ChainValueTestCase {
            description: "DECODE of UTF-8 and of ASCII bytes in US-ASCII gives their text",
            sql: "SELECT decode(x1, x2) AS r FROM VALUES (X'537061726B', 'utf-8'), (X'C3A9', 'UTF-8'), (X'41', 'us-ascii'), (X'', 'us-ascii') AS t(x1, x2)",
            expected_value: r#"Text("Spark"), Text("é"), Text("A"), Text("")"#,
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
fn given_text_no_rule_codes_in_a_named_charset_when_running_then_duckdb_raises() {
    let test_cases = [
        RunErrorTestCase {
            description: "ENCODE of text outside ASCII in US-ASCII raises rather than writing Java's replacement",
            sql: "SELECT encode(x1, x2) AS r FROM VALUES ('é', 'us-ascii') AS t(x1, x2)",
            expected_mention: "no rule codes text in this charset as Databricks does",
        },
        RunErrorTestCase {
            description: "DECODE of bytes outside ASCII in US-ASCII raises rather than writing Java's replacement",
            sql: "SELECT decode(x1, x2) AS r FROM VALUES (X'C3A9', 'us-ascii') AS t(x1, x2)",
            expected_mention: "no rule codes text in this charset as Databricks does",
        },
        RunErrorTestCase {
            description: "DECODE in UTF-16BE, which only ENCODE writes, still raises",
            sql: "SELECT decode(x1, x2) AS r FROM VALUES (X'00E9', 'utf-16be') AS t(x1, x2)",
            expected_mention: "no rule codes text in this charset as Databricks does",
        },
        RunErrorTestCase {
            description: "ENCODE in UTF-16LE still raises",
            sql: "SELECT encode(x1, x2) AS r FROM VALUES ('é', 'utf-16le') AS t(x1, x2)",
            expected_mention: "no rule codes text in this charset as Databricks does",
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
fn given_a_column_pattern_java_and_re2_read_alike_when_extracting_then_duckdb_returns_what_databricks_returned()
 {
    let test_cases = [
        ChainValueTestCase {
            description: "REGEXP_EXTRACT of a column pattern with a group gives the group, as recorded",
            sql: "SELECT regexp_extract(x1, x2) AS r FROM VALUES ('abc123', '([0-9]+)'), ('aXb', '(X)') AS t(x1, x2)",
            expected_value: r#"Text("123"), Text("X")"#,
        },
        ChainValueTestCase {
            description: "REGEXP_EXTRACT_ALL of a column pattern with a group gives the group of each match, as recorded",
            sql: "SELECT array_join(regexp_extract_all(x1, x2), '|') AS r FROM VALUES ('a1b22c333', '([0-9]+)'), ('aXbX', '(X)') AS t(x1, x2)",
            expected_value: r#"Text("1|22|333"), Text("X|X")"#,
        },
        ChainValueTestCase {
            description: "an escaped parenthesis, one in a class and a non-capturing group open no group, so group 1 is the letters",
            sql: r"SELECT regexp_extract(x1, x2) AS r FROM VALUES ('f(ab)', '\\((?:[(]?)([a-z]+)\\)') AS t(x1, x2)",
            expected_value: r#"Text("ab")"#,
        },
        ChainValueTestCase {
            description: "a pattern without groups gives '' for group 1 where it does not match, as recorded",
            sql: "SELECT regexp_extract(x1, x2) AS r FROM VALUES ('xyz', 'a+') AS t(x1, x2)",
            expected_value: r#"Text("")"#,
        },
        ChainValueTestCase {
            description: "group 0 of a column pattern is the match, '' where there is none",
            sql: "SELECT regexp_extract(x1, x2, 0) AS r FROM VALUES ('baa', 'a{2}'), ('xyz', 'a+?') AS t(x1, x2)",
            expected_value: r#"Text("aa"), Text("")"#,
        },
        ChainValueTestCase {
            description: "a group outside the match of an alternation is '' in REGEXP_EXTRACT_ALL",
            sql: "SELECT array_join(regexp_extract_all(x1, x2), '|') AS r FROM VALUES ('ab', '(a)|b') AS t(x1, x2)",
            expected_value: r#"Text("a|")"#,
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
fn given_a_column_pattern_no_rule_reads_as_java_does_when_extracting_then_duckdb_raises() {
    let test_cases = [
        RunErrorTestCase {
            description: "a dot, which Java reads as no line terminator and RE2 as no newline, raises",
            sql: "SELECT regexp_extract(x1, x2) AS r FROM VALUES ('ab', '(a.)') AS t(x1, x2)",
            expected_mention: "the pattern holds a regular-expression metacharacter no rule converts",
        },
        RunErrorTestCase {
            description: "a quantified group raises",
            sql: "SELECT regexp_extract(x1, x2) AS r FROM VALUES ('abab', '(ab)+') AS t(x1, x2)",
            expected_mention: "the pattern holds a regular-expression metacharacter no rule converts",
        },
        RunErrorTestCase {
            description: "REGEXP_EXTRACT_ALL of a pattern matching empty text, after which Java steps on otherwise, raises",
            sql: "SELECT regexp_extract_all(x1, x2, 0) AS r FROM VALUES ('baa', 'a*') AS t(x1, x2)",
            expected_mention: "the pattern holds a regular-expression metacharacter no rule converts",
        },
        RunErrorTestCase {
            description: "group 1 of a match of a pattern without groups raises as Databricks does",
            sql: "SELECT regexp_extract(x1, x2) AS r FROM VALUES ('baa', 'a+') AS t(x1, x2)",
            expected_mention: "the group index is outside the pattern's groups",
        },
        RunErrorTestCase {
            description: "a negative group of a match raises as Databricks does",
            sql: "SELECT regexp_extract(x1, x2, -1) AS r FROM VALUES ('a', '(a)') AS t(x1, x2)",
            expected_mention: "the group index is outside the pattern's groups",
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

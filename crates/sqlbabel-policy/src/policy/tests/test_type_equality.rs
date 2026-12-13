use crate::policy::_helpers::type_patterns::parse_type_pattern;
use crate::policy::main::matching_type_equality::matching_type_equality;
use crate::policy::tests::helpers::quoted_equality;
use crate::policy::tests::helpers::{
    clickhouse_equality_reason, databricks_equality_reason, equality_reason,
    postgres_equality_reason,
};
use crate::policy::tests::test_types::{PatternTestCase, TypeEqualityTestCase};

#[test]
fn given_result_types_when_matching_then_only_declared_equalities_admit_them() {
    let test_cases = [
        TypeEqualityTestCase {
            description: "the same precision and scale",
            snowflake: "NUMBER(10,2)",
            duckdb: "DECIMAL(10,2)",
            expected_reason: Some("same values"),
        },
        TypeEqualityTestCase {
            description: "a different scale is not admitted",
            snowflake: "NUMBER(10,2)",
            duckdb: "DECIMAL(10,3)",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "an undeclared pair is not admitted",
            snowflake: "NUMBER(38,0)",
            duckdb: "BIGINT",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a bound parameter on one side only",
            snowflake: "VARCHAR(16777216)",
            duckdb: "VARCHAR",
            expected_reason: Some("length does not change values"),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            equality_reason(test_case.snowflake, test_case.duckdb).as_deref(),
            test_case.expected_reason,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_text_types_when_matching_then_only_the_rendered_types_admit_text() {
    let test_cases = [
        TypeEqualityTestCase {
            description: "an array of integers compares by its text",
            snowflake: "ARRAY<INT>",
            duckdb: "VARCHAR",
            expected_reason: Some("Databricks's text"),
        },
        TypeEqualityTestCase {
            description: "an array of doubles, whose text the engines write differently",
            snowflake: "ARRAY<DOUBLE>",
            duckdb: "VARCHAR",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a day-time interval compares by its text, its type name holding spaces",
            snowflake: "INTERVAL DAY TO SECOND",
            duckdb: "VARCHAR",
            expected_reason: Some("Databricks's text"),
        },
        TypeEqualityTestCase {
            description: "a day-time interval never compares with a DuckDB INTERVAL",
            snowflake: "INTERVAL DAY TO SECOND",
            duckdb: "INTERVAL",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a type name with a double space is no pattern",
            snowflake: "INTERVAL DAY  TO SECOND",
            duckdb: "VARCHAR",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a map compares by its text, its type name splitting key and value by a comma and a space",
            snowflake: "MAP<STRING, INT>",
            duckdb: "VARCHAR",
            expected_reason: Some("Databricks's text"),
        },
        TypeEqualityTestCase {
            description: "an array of structs compares by its text, the structs' lower-case field names kept",
            snowflake: "ARRAY<STRUCT<x1: INT, x2: STRING>>",
            duckdb: "VARCHAR",
            expected_reason: Some("Databricks's text"),
        },
        TypeEqualityTestCase {
            description: "a struct compares by its text, its lower-case field names kept",
            snowflake: "STRUCT<a: INT, b: STRING>",
            duckdb: "VARCHAR",
            expected_reason: Some("Databricks's text"),
        },
        TypeEqualityTestCase {
            description: "a struct of other field names is another type",
            snowflake: "STRUCT<b: INT, a: STRING>",
            duckdb: "VARCHAR",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a map never compares with a DuckDB MAP",
            snowflake: "MAP<STRING, INT>",
            duckdb: "MAP(VARCHAR, INTEGER)",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "an array never compares with a DuckDB list",
            snowflake: "ARRAY<INT>",
            duckdb: "INTEGER[]",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a GEOMETRY(ANY), whose keyword argument matches only itself, compares by its text",
            snowflake: "GEOMETRY(ANY)",
            duckdb: "VARCHAR",
            expected_reason: Some("returns a GEOMETRY value"),
        },
        TypeEqualityTestCase {
            description: "a GEOMETRY of another keyword is another type",
            snowflake: "GEOMETRY(SOME)",
            duckdb: "VARCHAR",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a GEOMETRY of an SRID no equality declares is another type",
            snowflake: "GEOMETRY(3857)",
            duckdb: "VARCHAR",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a GEOGRAPHY(4326) compares by its text",
            snowflake: "GEOGRAPHY(4326)",
            duckdb: "VARCHAR",
            expected_reason: Some("returns a GEOGRAPHY value"),
        },
    ];

    for test_case in test_cases {
        let reason = databricks_equality_reason(test_case.snowflake, test_case.duckdb);
        assert_eq!(
            reason.as_deref().map(|reason| test_case
                .expected_reason
                .is_some_and(|expected| reason.contains(expected))),
            test_case.expected_reason.map(|_| true),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_postgres_numerics_when_matching_then_only_a_scale_read_from_values_may_be_wider() {
    let test_cases = [
        TypeEqualityTestCase {
            description: "an unconstrained numeric at its widest value's scale",
            snowflake: "UNCONSTRAINED NUMERIC(38,4)",
            duckdb: "DECIMAL(38,4)",
            expected_reason: Some("trailing zeros"),
        },
        TypeEqualityTestCase {
            description: "an unconstrained numeric against a wider DuckDB scale",
            snowflake: "UNCONSTRAINED NUMERIC(38,4)",
            duckdb: "DECIMAL(38,20)",
            expected_reason: Some("trailing zeros"),
        },
        TypeEqualityTestCase {
            description: "a narrower DuckDB scale would round, so it is not admitted",
            snowflake: "UNCONSTRAINED NUMERIC(38,4)",
            duckdb: "DECIMAL(38,3)",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "an unconstrained numeric needs DuckDB's 38 digits",
            snowflake: "UNCONSTRAINED NUMERIC(38,4)",
            duckdb: "DECIMAL(18,4)",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a declared numeric's scale is part of its type, so a wider one is not admitted",
            snowflake: "NUMERIC(38,4)",
            duckdb: "DECIMAL(38,6)",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a declared numeric at its own precision and scale",
            snowflake: "NUMERIC(10,2)",
            duckdb: "DECIMAL(10,2)",
            expected_reason: Some("same precision and scale"),
        },
    ];

    for test_case in test_cases {
        let reason = postgres_equality_reason(test_case.snowflake, test_case.duckdb);
        assert_eq!(
            reason.as_deref().map(|reason| test_case
                .expected_reason
                .is_some_and(|expected| reason.contains(expected))),
            test_case.expected_reason.map(|_| true),
            "{}: {reason:?}",
            test_case.description
        );
    }
}

#[test]
fn given_clickhouse_result_types_when_matching_then_each_canonical_name_admits_its_duckdb_type() {
    let test_cases = [
        TypeEqualityTestCase {
            description: "an unsigned 64-bit integer",
            snowflake: "UINT64",
            duckdb: "UBIGINT",
            expected_reason: Some("64-bit unsigned"),
        },
        TypeEqualityTestCase {
            description: "an unsigned integer never compares with a signed one",
            snowflake: "UINT32",
            duckdb: "INTEGER",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a 128-bit integer",
            snowflake: "INT128",
            duckdb: "HUGEINT",
            expected_reason: Some("128-bit signed"),
        },
        TypeEqualityTestCase {
            description: "a decimal of the same precision and scale",
            snowflake: "DECIMAL(9,2)",
            duckdb: "DECIMAL(9,2)",
            expected_reason: Some("same values"),
        },
        TypeEqualityTestCase {
            description: "a decimal of another scale",
            snowflake: "DECIMAL(9,2)",
            duckdb: "DECIMAL(9,3)",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a fixed string of any length compares by its text",
            snowflake: "FIXEDSTRING(4)",
            duckdb: "VARCHAR",
            expected_reason: Some("zero bytes"),
        },
        TypeEqualityTestCase {
            description: "a Date32 is a DuckDB DATE",
            snowflake: "DATE32",
            duckdb: "DATE",
            expected_reason: Some("days since 1970"),
        },
        TypeEqualityTestCase {
            description: "a DateTime in the UTC session is a timestamp without a zone",
            snowflake: "DATETIME",
            duckdb: "TIMESTAMP",
            expected_reason: Some("whole seconds"),
        },
        TypeEqualityTestCase {
            description: "a DateTime never compares with a zoned timestamp",
            snowflake: "DATETIME",
            duckdb: "TIMESTAMPTZ",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a DateTime64 in Asia/Kolkata is the instant a TIMESTAMPTZ holds",
            snowflake: "DATETIME64(3,'ASIA/KOLKATA')",
            duckdb: "TIMESTAMPTZ",
            expected_reason: Some("instant"),
        },
        TypeEqualityTestCase {
            description: "a DateTime in Asia/Kolkata is the instant a TIMESTAMPTZ holds",
            snowflake: "DATETIME('ASIA/KOLKATA')",
            duckdb: "TIMESTAMPTZ",
            expected_reason: Some("instant"),
        },
        TypeEqualityTestCase {
            description: "a zoned DateTime never compares with a timestamp without a zone",
            snowflake: "DATETIME64(3,'ASIA/KOLKATA')",
            duckdb: "TIMESTAMP",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a zone the conversion does not take is admitted by no equality",
            snowflake: "DATETIME64(3,'EUROPE/BERLIN')",
            duckdb: "TIMESTAMPTZ",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a column of NULLs alone",
            snowflake: "NOTHING",
            duckdb: "VARCHAR",
            expected_reason: Some("NULLs alone"),
        },
    ];

    for test_case in test_cases {
        let reason = clickhouse_equality_reason(test_case.snowflake, test_case.duckdb);
        assert_eq!(
            reason.as_deref().map(|reason| test_case
                .expected_reason
                .is_some_and(|expected| reason.contains(expected))),
            test_case.expected_reason.map(|_| true),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_quoted_argument_when_matching_then_only_the_same_quoted_text_admits_it() {
    let test_cases = [
        TypeEqualityTestCase {
            description: "the same zone",
            snowflake: "DATETIME64(3,'ASIA/KOLKATA')",
            duckdb: "TIMESTAMPTZ",
            expected_reason: Some("one instant"),
        },
        TypeEqualityTestCase {
            description: "another zone",
            snowflake: "DATETIME64(3,'EUROPE/BERLIN')",
            duckdb: "TIMESTAMPTZ",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a zone with an underscore, kept whole however the arguments split",
            snowflake: "DATETIME64(6,'AMERICA/ARGENTINA/BUENOS_AIRES')",
            duckdb: "TIMESTAMPTZ",
            expected_reason: Some("one instant"),
        },
        TypeEqualityTestCase {
            description: "an unquoted keyword never matches a quoted one",
            snowflake: "DATETIME64(3,UTC)",
            duckdb: "TIMESTAMPTZ",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "a quoted argument never binds a variable",
            snowflake: "TIMESTAMP_ZONED('ASIA/KOLKATA')",
            duckdb: "TIMESTAMPTZ",
            expected_reason: None,
        },
        TypeEqualityTestCase {
            description: "unterminated quoting never parses",
            snowflake: "DATETIME64(3,'ASIA/KOLKATA)",
            duckdb: "TIMESTAMPTZ",
            expected_reason: None,
        },
    ];
    let equalities = [
        quoted_equality("DATETIME64(p,'ASIA/KOLKATA')"),
        quoted_equality("DATETIME64(p,'AMERICA/ARGENTINA/BUENOS_AIRES')"),
        quoted_equality("TIMESTAMP_ZONED(z)"),
    ];
    for test_case in test_cases {
        assert_eq!(
            matching_type_equality(&equalities, test_case.snowflake, test_case.duckdb)
                .map(|equality| equality.reason.as_str()),
            test_case.expected_reason,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_malformed_quoting_when_parsing_a_pattern_then_the_argument_is_invalid() {
    let test_cases = [
        PatternTestCase {
            description: "unterminated",
            pattern: "DATETIME64(3,'ASIA/KOLKATA)",
            expected_error: "has an invalid parameter `'ASIA/KOLKATA`",
        },
        PatternTestCase {
            description: "empty",
            pattern: "DATETIME64(3,'')",
            expected_error: "has an invalid parameter `''`",
        },
        PatternTestCase {
            description: "an embedded quote",
            pattern: "DATETIME64(3,'ASIA'KOLKATA')",
            expected_error: "has an invalid parameter `'ASIA'KOLKATA'`",
        },
        PatternTestCase {
            description: "a lone quote",
            pattern: "DATETIME64(3,')",
            expected_error: "has an invalid parameter `'`",
        },
    ];
    for test_case in test_cases {
        assert!(
            parse_type_pattern(test_case.pattern)
                .is_err_and(|error| error.contains(test_case.expected_error)),
            "{}",
            test_case.description
        );
    }
}

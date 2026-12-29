use crate::parser::models::Dialect;
use crate::parser::tests::helpers::decision;
use crate::parser::tests::helpers::first_token_text;
use crate::parser::tests::helpers::kind_at;
use crate::parser::tests::helpers::parse_error;
use crate::parser::tests::helpers::value_at;
use crate::parser::tests::test_types::Decision;
use crate::parser::tests::test_types::DecisionTestCase;
use crate::parser::tests::test_types::DialectTokenTestCase;
use crate::parser::tests::test_types::ParseErrorTestCase;
use crate::parser::tests::test_types::ParseKindTestCase;
use crate::parser::tests::test_types::ParseValueTestCase;
use crate::parser::tests::test_types::ReservedWordErrorTestCase;
use sqlbabel_syntax::tokens::models::DialectType;
use sqlbabel_syntax::tokens::models::TokenType;

use serde_json::json;

#[test]
fn given_flow_steps_when_reading_relations_then_only_prior_results_are_available() {
    let dialect = Some(DialectType::Snowflake);
    let rejected = Decision::Rejected {
        by_depth_guard: false,
    };
    let test_cases = [
        DecisionTestCase { description: "previous results with aliases", dialect, sql: "SELECT 17 AS n ->> SELECT n + 4 AS n FROM $1 ->> SELECT a.n, b.n FROM $2 AS a CROSS JOIN $1 AS b", expected_decision: Decision::Parsed },
        DecisionTestCase { description: "future result", dialect, sql: "SELECT 1 ->> SELECT * FROM $2", expected_decision: rejected },
        DecisionTestCase { description: "current result", dialect, sql: "SELECT 1 ->> SELECT * FROM $0", expected_decision: rejected },
        DecisionTestCase { description: "out of scope", dialect, sql: "SELECT 1 ->> SELECT * FROM $1; SELECT * FROM $1", expected_decision: rejected },
    ];
    for test_case in test_cases {
        assert_eq!(
            decision(test_case.dialect, test_case.sql),
            test_case.expected_decision,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_reserved_words_when_reading_columns_then_names_require_quotes() {
    let dialect = Some(DialectType::Snowflake);
    let rejected = Decision::Rejected {
        by_depth_guard: false,
    };
    let test_cases = [
        DecisionTestCase {
            description: "unqualified column",
            dialect,
            sql: "SELECT 1 + @ FROM t",
            expected_decision: rejected,
        },
        DecisionTestCase {
            description: "qualified column",
            dialect,
            sql: "SELECT t.@ FROM t",
            expected_decision: rejected,
        },
        DecisionTestCase {
            description: "column alias",
            dialect,
            sql: "SELECT 1 AS @",
            expected_decision: rejected,
        },
        DecisionTestCase {
            description: "table alias",
            dialect,
            sql: "SELECT 1 FROM t AS @",
            expected_decision: rejected,
        },
        DecisionTestCase {
            description: "table name",
            dialect,
            sql: "SELECT 1 FROM @",
            expected_decision: rejected,
        },
        DecisionTestCase {
            description: "qualified table name",
            dialect,
            sql: "SELECT 1 FROM t.@",
            expected_decision: rejected,
        },
        DecisionTestCase {
            description: "column definition",
            dialect,
            sql: "CREATE TABLE t (@ INT)",
            expected_decision: rejected,
        },
        DecisionTestCase {
            description: "quoted identifiers",
            dialect,
            sql: "SELECT \"@\", t.\"@\" AS \"@\" FROM t AS \"@\"",
            expected_decision: Decision::Parsed,
        },
    ];
    for test_case in test_cases {
        crate::parser::constants::SNOWFLAKE_RESERVED_KEYWORDS
            .iter()
            .filter(|word| **word != "NULL" || !test_case.sql.contains("+ @"))
            .filter(|word| {
                **word != "WINDOW"
                    || !(test_case.sql.ends_with("AS @")
                        || test_case.description.contains("table name"))
            })
            .for_each(|&word| {
                let sql = test_case.sql.replace('@', word);
                assert_eq!(
                    decision(test_case.dialect, &sql),
                    test_case.expected_decision,
                    "{}: {sql}",
                    test_case.description
                )
            });
    }
}

#[test]
fn given_connector_generated_snowflake_sql_when_parsing_then_each_is_one_statement() {
    let test_cases = [
        ParseKindTestCase {
            description: "recorded WINDOW aliases remain valid with explicit AS",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT window.x AS window FROM input AS window",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "the quoted sequence increment is a metadata column",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT LOWER(sequence_name) AS name, start_value, \"INCREMENT\", next_value, ordered, comment FROM information_schema.sequences WHERE sequence_schema = CURRENT_SCHEMA() AND LOWER(sequence_name) IN ('numbers', 'renamed') ORDER BY 1",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "TIMESTAMP_TZ takes a precision in a cast",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT '1987-01-30 23:59:59.123456789'::TIMESTAMP_TZ(9)",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "TIMESTAMP_NTZ takes a precision in a cast",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT '1987-01-30 23:59:59.123456789'::TIMESTAMP_NTZ(9)",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "TIMESTAMP_LTZ takes a precision in a cast",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT '1987-01-30 23:59:59.123456789'::TIMESTAMP_LTZ(9)",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "TIMESTAMPTZ takes a precision in a cast",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT '2024-01-01'::TIMESTAMPTZ(6)",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "a precise timestamp cast inside INSERT ... SELECT",
            dialect: Some(DialectType::Snowflake),
            sql: "INSERT INTO t (id, dt)
        SELECT seq4() + 0, '1987-01-30 23:59:59.123456789'::TIMESTAMP_TZ(9)
        FROM TABLE(GENERATOR(ROWCOUNT => 10000))",
            pointer: "/0",
            expected_kind: Ok("insert"),
        },
        ParseKindTestCase {
            description: "PUT of a quoted file URI to a stage",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT 'file:///tmp/file0.txt' @my_stage parallel=4 source_compression=auto_detect",
            pointer: "/0",
            expected_kind: Ok("put"),
        },
        ParseKindTestCase {
            description: "PUT to a placeholder stage",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT file:///tmp/data.csv ?",
            pointer: "/0",
            expected_kind: Ok("put"),
        },
        ParseKindTestCase {
            description: "PUT to a quoted stage",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT 'file:///tmp/data.csv' '@SYSTEM$BIND/1234/0/data_0_0_0.snappy.parquet' OVERWRITE=TRUE AUTO_COMPRESS=FALSE SOURCE_COMPRESSION=NONE",
            pointer: "/0",
            expected_kind: Ok("put"),
        },
        ParseKindTestCase {
            description: "PUT of a quoted file to a placeholder",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT 'file:///tmp/f.csv' ?",
            pointer: "/0",
            expected_kind: Ok("put"),
        },
        ParseKindTestCase {
            description: "COPY INTO from a placeholder",
            dialect: Some(DialectType::Snowflake),
            sql: "COPY INTO \"DB\".\"SCHEMA\".\"TABLE\" FROM ? FILE_FORMAT = (TYPE = CSV)",
            pointer: "/0",
            expected_kind: Ok("copy"),
        },
        ParseKindTestCase {
            description: "COPY INTO with ON_ERROR as a placeholder",
            dialect: Some(DialectType::Snowflake),
            sql: "COPY INTO identifier(?) (name,points)
        FROM (SELECT $1:name::TEXT,$1:points::NUMBER(38, 0)
        FROM '@SNOWPARK_TEMP_STAGE_ABC123')
        FILE_FORMAT=(TYPE=PARQUET USE_VECTORIZED_SCANNER=False
        COMPRESSION=auto BINARY_AS_TEXT=FALSE) PURGE=TRUE ON_ERROR=?",
            pointer: "/0",
            expected_kind: Ok("copy"),
        },
        ParseKindTestCase {
            description: "COPY INTO with USE_LOGICAL_TYPE",
            dialect: Some(DialectType::Snowflake),
            sql: "COPY INTO identifier(?) (\"DT\")
        FROM (SELECT $1:\"DT\" FROM '@\"STAGE_ABC\"')
        FILE_FORMAT=(TYPE=PARQUET USE_VECTORIZED_SCANNER=False
        COMPRESSION=auto USE_LOGICAL_TYPE = TRUE) PURGE=TRUE ON_ERROR=?",
            pointer: "/0",
            expected_kind: Ok("copy"),
        },
        ParseKindTestCase {
            description: "COPY INTO with ON_ERROR before PURGE",
            dialect: Some(DialectType::Snowflake),
            sql: "COPY INTO identifier(?) (\"A\")
        FROM (SELECT $1:\"A\" FROM '@\"STG\"')
        FILE_FORMAT=(TYPE=PARQUET COMPRESSION=auto) ON_ERROR=? PURGE=TRUE",
            pointer: "/0",
            expected_kind: Ok("copy"),
        },
        ParseKindTestCase {
            description: "a minimal COPY INTO from a placeholder",
            dialect: Some(DialectType::Snowflake),
            sql: "COPY INTO \"T\" FROM ?",
            pointer: "/0",
            expected_kind: Ok("copy"),
        },
        ParseKindTestCase {
            description: "the connector's write_pandas COPY INTO",
            dialect: Some(DialectType::Snowflake),
            sql: "COPY INTO identifier(?) /* Python:snowflake.connector.pandas_tools.write_pandas() */ (\"name\",\"points\") FROM (SELECT $1:\"name\"::TEXT,$1:\"points\"::NUMBER(38, 0) FROM '@\"SNOWPARK_TEMP_STAGE_A49SXIO2Z6\"') FILE_FORMAT=(TYPE=PARQUET USE_VECTORIZED_SCANNER=False COMPRESSION=auto BINARY_AS_TEXT=FALSE) PURGE=TRUE ON_ERROR=?",
            pointer: "/0",
            expected_kind: Ok("copy"),
        },
        ParseKindTestCase {
            description: "the connector's PUT to a placeholder stage",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT 'file:///var/folders/temp/file0.txt' ? parallel=4 source_compression=auto_detect",
            pointer: "/0",
            expected_kind: Ok("put"),
        },
        ParseKindTestCase {
            description: "the connector's precise timestamp insert",
            dialect: Some(DialectType::Snowflake),
            sql: "INSERT INTO test_timestamp_mixed_batches (id, dt) SELECT seq4() + 0, '1987-01-30 23:59:59.123456789'::TIMESTAMP_NTZ(9) FROM TABLE(GENERATOR(ROWCOUNT => 10000))",
            pointer: "/0",
            expected_kind: Ok("insert"),
        },
        ParseKindTestCase {
            description: "INSERT OVERWRITE ALL with WHEN branches",
            dialect: Some(DialectType::Snowflake),
            sql: "insert overwrite all when c1 > 20 then into test_tgt1 values (c1) when c1 > 10 then into test_tgt1 values (c1) into test_tgt2 values (c1) else into test_tgt2 values (c1) select c1 from test_src_multi",
            pointer: "/0",
            expected_kind: Ok("multitable_inserts"),
        },
        ParseKindTestCase {
            description: "PUT to a dollar-quoted stage",
            dialect: Some(DialectType::Snowflake),
            sql: "put file:///tmp/placeholder $$@%\"ice cream (nice)\"$$ overwrite=true",
            pointer: "/0",
            expected_kind: Ok("put"),
        },
        ParseKindTestCase {
            description: "SELECT from a dollar-quoted stage path",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT $1 FROM $$@%\"ice cream (nice)\"/$$",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "PUT to a user stage path with a UUID",
            dialect: Some(DialectType::Snowflake),
            sql: "put file:///tmp/placeholder @~/00626646-bb1e-4729-a1ab-d4b96aebbed5/testUploadStream overwrite=true",
            pointer: "/0",
            expected_kind: Ok("put"),
        },
        ParseKindTestCase {
            description: "PUT to another user stage path with a UUID",
            dialect: Some(DialectType::Snowflake),
            sql: "put file:///tmp/placeholder @~/00626646-bb1e-4729-a1ab-d4b96aebbed5/testCompressAndUploadStream overwrite=true",
            pointer: "/0",
            expected_kind: Ok("put"),
        },
        ParseKindTestCase {
            description: "PUT to a named stage UUID path without compression",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT file:///tmp/test_file.csv @teststage/c8b31cea-a6d1-4413-936d-bf8c9d63ab9f AUTO_COMPRESS=FALSE",
            pointer: "/0",
            expected_kind: Ok("put"),
        },
        ParseKindTestCase {
            description: "PUT to a named stage UUID path with compression",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT file:///tmp/test_file.csv @teststage/c8b31cea-a6d1-4413-936d-bf8c9d63ab9f AUTO_COMPRESS=TRUE",
            pointer: "/0",
            expected_kind: Ok("put"),
        },
        ParseKindTestCase {
            description: "PUT of a long path to a stage UUID path",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT file:///Users/test/projects/test_file.csv @testeb07cda9279e4320a061356c5a1eef53/c8b31cea-a6d1-4413-936d-bf8c9d63ab9f AUTO_COMPRESS=FALSE",
            pointer: "/0",
            expected_kind: Ok("put"),
        },
        ParseKindTestCase {
            description: "TIMESTAMP_TZ takes a precision in a cast is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT '1987-01-30 23:59:59.123456789'::TIMESTAMP_TZ(9)",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "TIMESTAMP_NTZ takes a precision in a cast is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT '1987-01-30 23:59:59.123456789'::TIMESTAMP_NTZ(9)",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "TIMESTAMP_LTZ takes a precision in a cast is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT '1987-01-30 23:59:59.123456789'::TIMESTAMP_LTZ(9)",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "TIMESTAMPTZ takes a precision in a cast is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT '2024-01-01'::TIMESTAMPTZ(6)",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "a precise timestamp cast inside INSERT ... SELECT is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "INSERT INTO t (id, dt)
        SELECT seq4() + 0, '1987-01-30 23:59:59.123456789'::TIMESTAMP_TZ(9)
        FROM TABLE(GENERATOR(ROWCOUNT => 10000))",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "PUT of a quoted file URI to a stage is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT 'file:///tmp/file0.txt' @my_stage parallel=4 source_compression=auto_detect",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "PUT to a placeholder stage is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT file:///tmp/data.csv ?",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "PUT to a quoted stage is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT 'file:///tmp/data.csv' '@SYSTEM$BIND/1234/0/data_0_0_0.snappy.parquet' OVERWRITE=TRUE AUTO_COMPRESS=FALSE SOURCE_COMPRESSION=NONE",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "PUT of a quoted file to a placeholder is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT 'file:///tmp/f.csv' ?",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "COPY INTO from a placeholder is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "COPY INTO \"DB\".\"SCHEMA\".\"TABLE\" FROM ? FILE_FORMAT = (TYPE = CSV)",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "COPY INTO with ON_ERROR as a placeholder is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "COPY INTO identifier(?) (name,points)
        FROM (SELECT $1:name::TEXT,$1:points::NUMBER(38, 0)
        FROM '@SNOWPARK_TEMP_STAGE_ABC123')
        FILE_FORMAT=(TYPE=PARQUET USE_VECTORIZED_SCANNER=False
        COMPRESSION=auto BINARY_AS_TEXT=FALSE) PURGE=TRUE ON_ERROR=?",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "COPY INTO with USE_LOGICAL_TYPE is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "COPY INTO identifier(?) (\"DT\")
        FROM (SELECT $1:\"DT\" FROM '@\"STAGE_ABC\"')
        FILE_FORMAT=(TYPE=PARQUET USE_VECTORIZED_SCANNER=False
        COMPRESSION=auto USE_LOGICAL_TYPE = TRUE) PURGE=TRUE ON_ERROR=?",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "COPY INTO with ON_ERROR before PURGE is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "COPY INTO identifier(?) (\"A\")
        FROM (SELECT $1:\"A\" FROM '@\"STG\"')
        FILE_FORMAT=(TYPE=PARQUET COMPRESSION=auto) ON_ERROR=? PURGE=TRUE",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "a minimal COPY INTO from a placeholder is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "COPY INTO \"T\" FROM ?",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "the connector's write_pandas COPY INTO is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "COPY INTO identifier(?) /* Python:snowflake.connector.pandas_tools.write_pandas() */ (\"name\",\"points\") FROM (SELECT $1:\"name\"::TEXT,$1:\"points\"::NUMBER(38, 0) FROM '@\"SNOWPARK_TEMP_STAGE_A49SXIO2Z6\"') FILE_FORMAT=(TYPE=PARQUET USE_VECTORIZED_SCANNER=False COMPRESSION=auto BINARY_AS_TEXT=FALSE) PURGE=TRUE ON_ERROR=?",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "the connector's PUT to a placeholder stage is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT 'file:///var/folders/temp/file0.txt' ? parallel=4 source_compression=auto_detect",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "the connector's precise timestamp insert is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "INSERT INTO test_timestamp_mixed_batches (id, dt) SELECT seq4() + 0, '1987-01-30 23:59:59.123456789'::TIMESTAMP_NTZ(9) FROM TABLE(GENERATOR(ROWCOUNT => 10000))",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "INSERT OVERWRITE ALL with WHEN branches is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "insert overwrite all when c1 > 20 then into test_tgt1 values (c1) when c1 > 10 then into test_tgt1 values (c1) into test_tgt2 values (c1) else into test_tgt2 values (c1) select c1 from test_src_multi",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "PUT to a dollar-quoted stage is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "put file:///tmp/placeholder $$@%\"ice cream (nice)\"$$ overwrite=true",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "SELECT from a dollar-quoted stage path is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT $1 FROM $$@%\"ice cream (nice)\"/$$",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "PUT to a user stage path with a UUID is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "put file:///tmp/placeholder @~/00626646-bb1e-4729-a1ab-d4b96aebbed5/testUploadStream overwrite=true",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "PUT to another user stage path with a UUID is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "put file:///tmp/placeholder @~/00626646-bb1e-4729-a1ab-d4b96aebbed5/testCompressAndUploadStream overwrite=true",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "PUT to a named stage UUID path without compression is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT file:///tmp/test_file.csv @teststage/c8b31cea-a6d1-4413-936d-bf8c9d63ab9f AUTO_COMPRESS=FALSE",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "PUT to a named stage UUID path with compression is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT file:///tmp/test_file.csv @teststage/c8b31cea-a6d1-4413-936d-bf8c9d63ab9f AUTO_COMPRESS=TRUE",
            pointer: "/1",
            expected_kind: Ok(""),
        },
        ParseKindTestCase {
            description: "PUT of a long path to a stage UUID path is one statement",
            dialect: Some(DialectType::Snowflake),
            sql: "PUT file:///Users/test/projects/test_file.csv @testeb07cda9279e4320a061356c5a1eef53/c8b31cea-a6d1-4413-936d-bf8c9d63ab9f AUTO_COMPRESS=FALSE",
            pointer: "/1",
            expected_kind: Ok(""),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            kind_at(test_case.dialect, test_case.sql, test_case.pointer),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_colon_path_after_an_aggregate_when_parsing_then_it_reads_the_aggregate() {
    let test_cases = [
        ParseKindTestCase {
            description: "a path after OBJECT_AGG reads its object",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT OBJECT_AGG(k, v):x::FLOAT FROM t GROUP BY g",
            pointer: "/0/select/expressions/0/cast/this",
            expected_kind: Ok("j_s_o_n_extract"),
        },
        ParseKindTestCase {
            description: "the path's base is the aggregate call",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT OBJECT_AGG(k, v):x FROM t GROUP BY g",
            pointer: "/0/select/expressions/0/j_s_o_n_extract/this",
            expected_kind: Ok("aggregate_function"),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            kind_at(test_case.dialect, test_case.sql, test_case.pointer),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_unquoted_reserved_name_when_parsing_then_the_error_points_at_it_and_suggests_quoting() {
    let test_cases = [
        ReservedWordErrorTestCase {
            description: "a table named by a reserved word on a later line",
            sql: "SELECT *\nFROM table",
            expected_message: "Reserved word TABLE cannot be an unquoted object name; quote it as \"TABLE\" to use it as a name",
            expected_line: 2,
            expected_column: 6,
            expected_start: 14,
        },
        ReservedWordErrorTestCase {
            description: "the reserved part of a qualified table name",
            sql: "SELECT * FROM sales.table",
            expected_message: "Reserved word TABLE cannot be an unquoted object name; quote it as \"TABLE\" to use it as a name",
            expected_line: 1,
            expected_column: 21,
            expected_start: 20,
        },
        ReservedWordErrorTestCase {
            description: "a column alias named by a reserved word",
            sql: "SELECT a AS values FROM orders",
            expected_message: "Reserved word VALUES cannot be an unquoted name part; quote it as \"VALUES\" to use it as a name",
            expected_line: 1,
            expected_column: 13,
            expected_start: 12,
        },
        ReservedWordErrorTestCase {
            description: "a cast to a type named by a reserved word",
            sql: "SELECT CAST(1 AS order)",
            expected_message: "Reserved word ORDER cannot be an unquoted type name; quote it as \"ORDER\" to use it as a name",
            expected_line: 1,
            expected_column: 18,
            expected_start: 17,
        },
    ];
    for test_case in test_cases {
        let error = Dialect::get(DialectType::Snowflake)
            .parse(test_case.sql)
            .expect_err(test_case.description);
        assert_eq!(
            (error.to_string(), error.start()),
            (
                format!(
                    "Parse error at line {}, column {}: {}",
                    test_case.expected_line, test_case.expected_column, test_case.expected_message
                ),
                Some(test_case.expected_start),
            ),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_unsupported_snowflake_sql_when_parsing_then_parsing_fails() {
    let test_cases = [
        ParseErrorTestCase {
            description: "two commas after a projection are rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT 1 AS value_column,, FROM a_relation",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a trailing comma in COALESCE is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT COALESCE(1, )",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a trailing comma in ARRAY_CONSTRUCT is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT ARRAY_CONSTRUCT(1, )",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "an empty argument between commas is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT CONCAT('a', , 'b')",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a trailing comma in TO_DECIMAL is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT TO_DECIMAL(1, )",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "an empty TIME precision is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT CAST(NULL AS TIME())",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "an empty VARBINARY length is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT CAST(NULL AS VARBINARY())",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a BINARY length cannot wrap to one byte",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT CAST('00' AS BINARY(4294967297))",
            expected_error: "Binary length out of range",
        },
        ParseErrorTestCase {
            description: "a VARBINARY length cannot wrap to two bytes",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT '00'::VARBINARY(4294967298)",
            expected_error: "Binary length out of range",
        },
        ParseErrorTestCase {
            description: "an empty NUMBER parameter list is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT CAST(NULL AS NUMBER())",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a trailing comma in NUMBER parameters is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT CAST(NULL AS NUMBER(9, ))",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a reserved word as a type name is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT CAST(NULL AS SELECT)",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a reserved word as a dropped table is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "DROP TABLE SELECT",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a reserved word as a qualified index part is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "DROP INDEX v1.SELECT",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a reserved word as an UNDROP rename target is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "UNDROP SNAPSHOT v1 RENAME TO SELECT",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a reserved word as a truncated table is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "TRUNCATE SELECT",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a reserved word as a USE target is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "USE SELECT.v1",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a reserved word as a declared name is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "DECLARE SELECT RESULTSET; BEGIN RETURN 1; END;",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a CTE name needs AS before its body",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH t (SELECT 1 AS c) SELECT c FROM t",
            expected_error: "Expected AS before the CTE body",
        },
        ParseErrorTestCase {
            description: "prose read as a CTE needs AS before its body",
            dialect: Some(DialectType::Snowflake),
            sql: " with the correct AST shape.",
            expected_error: "Expected AS before the CTE body",
        },
        ParseErrorTestCase {
            description: "a reserved word cannot name a CTE",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH all AS (SELECT 1 AS count) SELECT all.count FROM all",
            expected_error: "Reserved word ALL cannot be an unquoted object name",
        },
        ParseErrorTestCase {
            description: "a reserved word cannot name a truncated table",
            dialect: Some(DialectType::Snowflake),
            sql: "TRUNCATE TABLE table",
            expected_error: "Reserved word TABLE cannot be an unquoted object name",
        },
        ParseErrorTestCase {
            description: "an empty named argument between commas is rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT ROUND(SCALE => 1, EXPR => 2.25, , ROUNDING_MODE => 'HALF_TO_EVEN') AS value",
            expected_error: "Expected a function argument between commas",
        },
        ParseErrorTestCase {
            description: "a string is not a star's EXCLUDE name",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT HASH(* EXCLUDE 'v1') FROM t1",
            expected_error: "Snowflake EXCLUDE names columns, not strings",
        },
        ParseErrorTestCase {
            description: "a string later in an EXCLUDE list is not a name",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT * EXCLUDE (v1, 'v1') FROM t1",
            expected_error: "Snowflake EXCLUDE names columns, not strings",
        },
        ParseErrorTestCase {
            description: "empty parentheses are not a call argument",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT SEARCH((), 'm')",
            expected_error: "Expected an expression in the parentheses",
        },
        ParseErrorTestCase {
            description: "PRECEDING needs a value or UNBOUNDED",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT PERCENT_RANK() OVER (ORDER BY c1 RANGE PRECEDING) FROM t1",
            expected_error: "Snowflake frame bounds need a value or UNBOUNDED before PRECEDING",
        },
        ParseErrorTestCase {
            description: "the bare sequence increment is reserved (Snowflake 1003)",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT LOWER(sequence_name) AS name, start_value, increment, next_value, ordered, comment FROM information_schema.sequences WHERE sequence_schema = CURRENT_SCHEMA() AND LOWER(sequence_name) IN ('numbers', 'renamed') ORDER BY 1",
            expected_error: "Reserved word INCREMENT",
        },
        ParseErrorTestCase {
            description: "ROW alone is no frame bound value",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT PERCENT_RANK() OVER (ORDER BY c1 RANGE BETWEEN UNBOUNDED PRECEDING AND ROW) FROM t1",
            expected_error: "Reserved word ROW cannot be an unquoted name part",
        },
        ParseErrorTestCase {
            description: "a frame end needs PRECEDING or FOLLOWING after its value",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT PERCENT_RANK() OVER (ORDER BY c1 RANGE BETWEEN UNBOUNDED PRECEDING AND 2) FROM t1",
            expected_error: "Expected PRECEDING or FOLLOWING after a frame bound value",
        },
        ParseErrorTestCase {
            description: "an unclosed EXCLUDE list in COUNT stays rejected",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT COUNT(* EXCLUDE (v1) FROM t1",
            expected_error: "Expected RParen",
        },
        ParseErrorTestCase {
            description: "an anonymous procedure needs RETURNS",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () LANGUAGE SQL AS $$ BEGIN RETURN 1; END $$ CALL p1()",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a reserved word is not a procedure option value",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS INT LANGUAGE JAVA HANDLER = SELECT CALL p1()",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a handler-language anonymous procedure takes no null-input clause",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS INT LANGUAGE PYTHON RUNTIME_VERSION = '3.11' PACKAGES = ('snowflake-snowpark-python') HANDLER = 'run' CALLED ON NULL INPUT AS 'm' CALL p1()",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a Java anonymous procedure is not STRICT",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS INT LANGUAGE JAVA RUNTIME_VERSION = '11' PACKAGES = ('com.snowflake:snowpark:1.14.0') HANDLER = 'm' STRICT CALL p1()",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "an anonymous procedure is followed by CALL",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS INT LANGUAGE JAVASCRIPT AS 'm' SELECT 1",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a SQL procedure body must parse as a block",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS INT LANGUAGE SQL AS $$ BEGIN LOOP $$ CALL p1()",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a reserved word is not a procedure parameter",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE (SELECT INT) RETURNS INT LANGUAGE JAVASCRIPT AS 'm' CALL p1()",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a reserved word is not a RETURNS TABLE column",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS TABLE (SELECT INT) LANGUAGE JAVASCRIPT AS 'm' CALL p1()",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a handler option is given once",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS INT LANGUAGE PYTHON HANDLER = 'a' HANDLER = 'b' CALL p1()",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a following CTE needs AS",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS INT LANGUAGE JAVASCRIPT AS 'm', c1 (SELECT 1) CALL p1()",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a following CTE needs a name",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS INT LANGUAGE JAVASCRIPT AS 'm', AS (SELECT 1) CALL p1()",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "an unquoted name% column is a known limitation",
            dialect: Some(DialectType::Snowflake),
            sql: "CREATE TABLE IF NOT EXISTS identifier(?) (name% TEXT, points NUMBER(38, 0)) /* Python:snowflake.connector.pandas_tools.write_pandas() */",
            expected_error: "error",
        },
    ];

    for test_case in test_cases {
        let error = parse_error(test_case.dialect, test_case.sql);
        assert!(
            error.contains(test_case.expected_error),
            "{}: {error}",
            test_case.description
        );
    }
}

#[test]
fn given_neighbours_of_rejected_snowflake_sql_when_parsing_then_they_parse() {
    let test_cases = [
        ParseKindTestCase {
            description: "SELECT CAST(NULL AS VARCHAR()) parses",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT CAST(NULL AS VARCHAR())",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "SELECT CAST(NULL AS CHAR()) parses",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT CAST(NULL AS CHAR())",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "SELECT CAST(NULL AS TIME(9)) parses",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT CAST(NULL AS TIME(9))",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "SELECT CAST(NULL AS NUMBER(9, 2)) parses",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT CAST(NULL AS NUMBER(9, 2))",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "SELECT CAST(NULL AS VARBINARY(8)) parses",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT CAST(NULL AS VARBINARY(8))",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "DROP TABLE 'SELECT' parses",
            dialect: Some(DialectType::Snowflake),
            sql: "DROP TABLE \"SELECT\"",
            pointer: "/0",
            expected_kind: Ok("drop_table"),
        },
        ParseKindTestCase {
            description: "USE 'SELECT'.v1 parses",
            dialect: Some(DialectType::Snowflake),
            sql: "USE \"SELECT\".v1",
            pointer: "/0",
            expected_kind: Ok("use"),
        },
        ParseKindTestCase {
            description: "SELECT * FROM TABLE(FLATTEN(INPUT => ARRAY_CONSTRUCT(1))) parses",
            dialect: Some(DialectType::Snowflake),
            sql: "SELECT * FROM TABLE(FLATTEN(INPUT => ARRAY_CONSTRUCT(1)))",
            pointer: "/0",
            expected_kind: Ok("select"),
        },
        ParseKindTestCase {
            description: "CREATE PROCEDURE p1() RETURNS TABLE parses",
            dialect: Some(DialectType::Snowflake),
            sql: "CREATE PROCEDURE p1() RETURNS TABLE () LANGUAGE SQL AS $$ BEGIN RETURN 1; END $$",
            pointer: "/0",
            expected_kind: Ok("create_procedure"),
        },
        ParseKindTestCase {
            description: "DECLARE 'SELECT' RESULTSET; BEGIN RETURN 1; END; parses",
            dialect: Some(DialectType::Snowflake),
            sql: "DECLARE \"SELECT\" RESULTSET; BEGIN RETURN 1; END;",
            pointer: "/0",
            expected_kind: Ok("scripting_block"),
        },
        ParseKindTestCase {
            description: "WITH p1 AS PROCEDURE parses",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE (v1 INT, v2 INT DEFAULT 2) RETURNS INT NOT NULL LANGUAGE JAVASCRIPT CALLED ON NULL INPUT AS 'm', c1 AS (SELECT 1) CALL p1(v1 => 1) INTO :x",
            pointer: "/0",
            expected_kind: Ok("call"),
        },
        ParseKindTestCase {
            description: "WITH p1 AS PROCEDURE parses",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS INT LANGUAGE JAVA RUNTIME_VERSION = '11' PACKAGES = ('com.snowflake:snowpark:1.14.0') HANDLER = 'm' CALL p1()",
            pointer: "/0",
            expected_kind: Ok("call"),
        },
        ParseKindTestCase {
            description: "untyped parts, name option values and an expression CTE after a procedure parse",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE (v1) RETURNS TABLE (c1) LANGUAGE JAVA RUNTIME_VERSION = r1 IMPORTS = (m1) HANDLER = h1, c2 AS (1) CALL p1()",
            pointer: "/0/call/with/ctes/1/this",
            expected_kind: Ok("literal"),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            kind_at(test_case.dialect, test_case.sql, test_case.pointer),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_escapes_when_tokenizing_then_they_decode_as_documented() {
    let test_cases = [
        DialectTokenTestCase {
            description: "escaped quotes at both ends and in the middle of an identifier",
            dialect: DialectType::Snowflake,
            sql: r#"SELECT """Mixed""Case""""#,
            token_type: TokenType::QuotedIdentifier,
            expected_text: "\"Mixed\"Case\"",
        },
        DialectTokenTestCase {
            description: "leading quote without a trailing escaped quote",
            dialect: DialectType::Snowflake,
            sql: r#"SELECT """Name""#,
            token_type: TokenType::QuotedIdentifier,
            expected_text: "\"Name",
        },
        DialectTokenTestCase {
            description: "single-quoted text keeps every double quote",
            dialect: DialectType::Snowflake,
            sql: r#"SELECT '"""Name"""'"#,
            token_type: TokenType::String,
            expected_text: r#""""Name""""#,
        },
        DialectTokenTestCase {
            description: "dollar-quoted text keeps every double quote",
            dialect: DialectType::Snowflake,
            sql: r#"SELECT $$"""Name"""$$"#,
            token_type: TokenType::DollarString,
            expected_text: r#""""Name""""#,
        },
        DialectTokenTestCase {
            description: "documented control escapes decode",
            dialect: DialectType::Snowflake,
            sql: "SELECT '\\b\\f\\n\\r\\t\\0'",
            token_type: TokenType::String,
            expected_text: "\x08\x0C\n\r\t\0",
        },
        DialectTokenTestCase {
            description: "octal, hex and unicode escapes decode",
            dialect: DialectType::Snowflake,
            sql: "SELECT '\\041\\x21\\u26c4'",
            token_type: TokenType::String,
            expected_text: "!!\u{26c4}",
        },
        DialectTokenTestCase {
            description: "quote and backslash escapes decode",
            dialect: DialectType::Snowflake,
            sql: "SELECT '\\'\\\"\\\\'",
            token_type: TokenType::String,
            expected_text: "'\"\\",
        },
        DialectTokenTestCase {
            description: "unknown escapes drop the backslash",
            dialect: DialectType::Snowflake,
            sql: "SELECT '\\z\\a\\v\\Z\\%\\_'",
            token_type: TokenType::String,
            expected_text: "zavZ%_",
        },
        DialectTokenTestCase {
            description: "malformed numeric escapes drop only the backslash",
            dialect: DialectType::Snowflake,
            sql: "SELECT '\\x2-\\u26c-\\777'",
            token_type: TokenType::String,
            expected_text: "x2-u26c-777",
        },
        DialectTokenTestCase {
            description: "dollar-quoted strings keep escapes literally",
            dialect: DialectType::Snowflake,
            sql: "SELECT $$O\\'Reilly\\n\\x21\\u26c4$$",
            token_type: TokenType::DollarString,
            expected_text: "O\\'Reilly\\n\\x21\\u26c4",
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            first_token_text(test_case.dialect, test_case.sql, test_case.token_type),
            test_case.expected_text,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_anonymous_procedure_call_when_parsing_snowflake_then_its_parts_are_kept() {
    let test_cases = [
        ParseKindTestCase {
            description: "the statement is a call",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS VARCHAR LANGUAGE SQL AS $$ BEGIN AWAIT ALL; END; $$ CALL p1()",
            pointer: "/0",
            expected_kind: Ok("call"),
        },
        ParseKindTestCase {
            description: "the call keeps the procedure it names",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS VARCHAR LANGUAGE SQL AS $$ BEGIN AWAIT ALL; END; $$ CALL p1()",
            pointer: "/0/call/with/ctes/0/this",
            expected_kind: Ok("create_procedure"),
        },
        ParseKindTestCase {
            description: "a SQL body is parsed as a scripting block",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE () RETURNS VARCHAR LANGUAGE SQL AS $$ BEGIN AWAIT ALL; END; $$ CALL p1()",
            pointer: "/0/call/with/ctes/0/this/create_procedure/body/Statements/0",
            expected_kind: Ok("scripting_block"),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            kind_at(test_case.dialect, test_case.sql, test_case.pointer),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_alter_session_set_items_when_parsing_then_names_and_values_are_kept() {
    let test_cases = [
        ParseKindTestCase {
            description: "a keyword parameter name is a column",
            dialect: Some(DialectType::Snowflake),
            sql: "ALTER SESSION SET TIMEZONE = 'UTC'",
            pointer: "/0/alter_session/expressions/0/set_item/name",
            expected_kind: Ok("column"),
        },
        ParseKindTestCase {
            description: "a string value is a literal",
            dialect: Some(DialectType::Snowflake),
            sql: "ALTER SESSION SET QUERY_TAG = 'nightly'",
            pointer: "/0/alter_session/expressions/0/set_item/value",
            expected_kind: Ok("literal"),
        },
        ParseKindTestCase {
            description: "a number value after a comma is kept",
            dialect: Some(DialectType::Snowflake),
            sql: "ALTER SESSION SET QUERY_TAG = 'nightly', LOCK_TIMEOUT = 10",
            pointer: "/0/alter_session/expressions/1/set_item/value",
            expected_kind: Ok("literal"),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            kind_at(test_case.dialect, test_case.sql, test_case.pointer),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_malformed_alter_session_set_item_when_parsing_then_the_statement_fails() {
    let test_cases = [
        ParseErrorTestCase {
            description: "an unclosed parenthesized value fails",
            dialect: Some(DialectType::Snowflake),
            sql: "ALTER SESSION SET QUERY_TAG = (1",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a stray closing parenthesis as the value fails",
            dialect: Some(DialectType::Snowflake),
            sql: "ALTER SESSION SET QUERY_TAG = )",
            expected_error: "Parse error",
        },
        ParseErrorTestCase {
            description: "a missing parameter name fails",
            dialect: Some(DialectType::Snowflake),
            sql: "ALTER SESSION SET = 1",
            expected_error: "Parse error",
        },
    ];

    for test_case in test_cases {
        let error = parse_error(test_case.dialect, test_case.sql);
        assert!(
            error.contains(test_case.expected_error),
            "{}: {error}",
            test_case.description
        );
    }
}

#[test]
fn given_an_alter_session_set_item_written_with_two_equals_signs_when_parsing_then_the_parser_returns(
) {
    let test_cases = [
        DecisionTestCase {
            description: "a boolean parameter parses, as Snowflake reads == as =",
            dialect: Some(DialectType::Snowflake),
            sql: "ALTER SESSION SET AUTOCOMMIT == TRUE ;",
            expected_decision: Decision::Parsed,
        },
        DecisionTestCase {
            description: "a string parameter parses (recorded success)",
            dialect: Some(DialectType::Snowflake),
            sql: "ALTER SESSION SET QUERY_TAG == 'm' ;",
            expected_decision: Decision::Parsed,
        },
        DecisionTestCase {
            description: "a second item parses",
            dialect: Some(DialectType::Snowflake),
            sql: "ALTER SESSION SET QUERY_TAG = 'm' LOCK_TIMEOUT == 10 ;",
            expected_decision: Decision::Parsed,
        },
        DecisionTestCase {
            description: "a second item after a comma parses",
            dialect: Some(DialectType::Snowflake),
            sql: "ALTER SESSION SET QUERY_TAG = 'm' , LOCK_TIMEOUT == 10 ;",
            expected_decision: Decision::Parsed,
        },
        DecisionTestCase {
            description: "the statement inside a scripting block parses",
            dialect: Some(DialectType::Snowflake),
            sql: "BEGIN ALTER SESSION SET QUERY_TAG == 'm' ; END ;",
            expected_decision: Decision::Parsed,
        },
        DecisionTestCase {
            description: "the statement inside an anonymous procedure's body parses",
            dialect: Some(DialectType::Snowflake),
            sql: "WITH p1 AS PROCEDURE ( ) RETURNS VARCHAR LANGUAGE SQL AS $$ BEGIN ALTER SESSION SET QUERY_TAG == 'm' ; END $$ CALL p1 ( ) ;",
            expected_decision: Decision::Parsed,
        },
        DecisionTestCase {
            description: "items separated by a space still parse",
            dialect: Some(DialectType::Snowflake),
            sql: "ALTER SESSION SET QUERY_TAG = 'm' LOCK_TIMEOUT = 10 ;",
            expected_decision: Decision::Parsed,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            decision(test_case.dialect, test_case.sql),
            test_case.expected_decision,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_keyword_snowflake_takes_as_a_table_name_when_a_bare_alias_or_clause_follows_then_the_keyword_is_the_table(
) {
    let dialect = Some(DialectType::Snowflake);
    let first = "/0/select/from/expressions/0/table";
    let joined = "/0/select/joins/0/this/table";
    let test_cases = [
        ParseValueTestCase {
            description: "ONLY before a bare alias names the table, not a modifier on the alias",
            dialect,
            sql: "SELECT o.x FROM only o",
            pointer: first,
            expected_value: Ok(json!(["only", "o", false])),
        },
        ParseValueTestCase {
            description: "UNPIVOT before a bare alias names the table",
            dialect,
            sql: "SELECT u.x FROM unpivot u",
            pointer: first,
            expected_value: Ok(json!(["unpivot", "u", false])),
        },
        ParseValueTestCase {
            description: "EXCEPT before a bare alias names the table",
            dialect,
            sql: "SELECT e.x FROM except e",
            pointer: first,
            expected_value: Ok(json!(["except", "e", false])),
        },
        ParseValueTestCase {
            description: "ONLY joined before ON names the joined table",
            dialect,
            sql: "SELECT * FROM a JOIN only ON a.x = only.x",
            pointer: joined,
            expected_value: Ok(json!(["only", null, false])),
        },
        ParseValueTestCase {
            description: "UNPIVOT joined before USING names the joined table",
            dialect,
            sql: "SELECT * FROM a JOIN unpivot USING (x)",
            pointer: joined,
            expected_value: Ok(json!(["unpivot", null, false])),
        },
        ParseValueTestCase {
            description: "ONLY before GROUP BY names the table",
            dialect,
            sql: "SELECT x FROM only GROUP BY x",
            pointer: first,
            expected_value: Ok(json!(["only", null, false])),
        },
        ParseValueTestCase {
            description: "UNPIVOT before ORDER BY names the table",
            dialect,
            sql: "SELECT x FROM unpivot ORDER BY x",
            pointer: first,
            expected_value: Ok(json!(["unpivot", null, false])),
        },
        ParseValueTestCase {
            description: "PostgreSQL still reads ONLY before a table as the modifier",
            dialect: Some(DialectType::PostgreSQL),
            sql: "SELECT * FROM ONLY t",
            pointer: first,
            expected_value: Ok(json!(["t", null, true])),
        },
    ];
    for test_case in test_cases {
        let read = value_at(test_case.dialect, test_case.sql, test_case.pointer).map(|table| {
            json!([
                table.pointer("/name/name").cloned().unwrap_or_default(),
                table.pointer("/alias/name").cloned().unwrap_or_default(),
                table.pointer("/only").cloned().unwrap_or_default(),
            ])
        });
        assert_eq!(read, test_case.expected_value, "{}", test_case.description);
    }
}

#[test]
fn given_insert_into_a_table_named_function_when_parsing_then_the_rows_are_the_source() {
    let dialect = Some(DialectType::Snowflake);
    let test_cases = [
        ParseValueTestCase {
            description: "FUNCTION before VALUES is the target table, not INSERT INTO FUNCTION",
            dialect,
            sql: "INSERT INTO function VALUES (1)",
            pointer: "/0/insert/table/name/name",
            expected_value: Ok(json!("function")),
        },
        ParseValueTestCase {
            description: "VALUES after FUNCTION holds the inserted rows",
            dialect,
            sql: "INSERT INTO function VALUES (1)",
            pointer: "/0/insert/values/0/0/literal/value",
            expected_value: Ok(json!("1")),
        },
        ParseValueTestCase {
            description: "FUNCTION before a query is the target table",
            dialect,
            sql: "INSERT INTO function SELECT (1)",
            pointer: "/0/insert/table/name/name",
            expected_value: Ok(json!("function")),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            value_at(test_case.dialect, test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

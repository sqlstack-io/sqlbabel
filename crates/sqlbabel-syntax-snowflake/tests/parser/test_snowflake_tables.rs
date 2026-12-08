use serde_json::json;

use crate::helpers::snowflake_kind;
use crate::helpers::statement_at;
use crate::helpers::statements;
use crate::test_types::{ProjectionTestCase, SnowflakeVerdictTestCase, StatementTestCase};
use sqlbabel_syntax::{CallMode, Dialect};

#[test]
fn given_snowflake_table_policies_and_properties_when_parsing_then_recorded_verdicts_hold() {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "a table the table model holds stays a table (recorded OK)",
            sql: "CREATE TABLE v1 ( v1 INT ) ;",
            expected_kind: Some("create_table"),
        },
        SnowflakeVerdictTestCase {
            description: "a column masking policy keeps the statement as written (recorded OK)",
            sql: "CREATE TABLE v1 ( v1 INT MASKING POLICY v1 USING ( v1 , v1 ) ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "untyped columns with policies before AS (recorded OK)",
            sql: "CREATE TABLE v1 ( v1 MASKING POLICY v1 ) ROW ACCESS POLICY v1 ON ( v1 ) AS SELECT 1 ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a constant clustering key (recorded OK)",
            sql: "CREATE OR ALTER TABLE v1 ( v1 INT ) CLUSTER BY ( 1 , 1 ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "copy options after LIKE (recorded OK)",
            sql: "CREATE OR REPLACE TABLE v1 LIKE v1 CLUSTER BY ( 1 , 1 ) COPY GRANTS COPY TAGS COPY = ( COMMENTS , TAGS ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "join, aggregation and storage lifecycle policies (recorded OK)",
            sql: "CREATE TABLE v1 ( v1 INT ) JOIN POLICY v1 ALLOWED JOIN KEYS ( v1 , v1 ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a word comment and a word tag value (recorded OK)",
            sql: "CREATE TABLE v1 ( v1 INT ) TAG ( v1 = m1 ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "constraint properties (recorded OK)",
            sql: "CREATE TABLE v1 ( v1 INT UNIQUE , v1 INT REFERENCES v1 INITIALLY DEFERRED ) ;",
            expected_kind: Some("create_table"),
        },
        SnowflakeVerdictTestCase {
            description: "an untyped column without AS (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT , v1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a masking policy named by a string (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT MASKING POLICY 'v1' ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a storage lifecycle policy on no columns (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT ) STORAGE LIFECYCLE POLICY v1 ON ( ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "COPY with no option (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT ) COPY ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a contact whose steward is a string (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT ) WITH CONTACT ( STEWARD = 'v1' ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "an integer type with a length (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT ( 1 ) ) ;",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_incomplete_snowflake_constraint_clauses_when_parsing_then_they_are_refused() {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "MATCH with no match type (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT REFERENCES v1 MATCH ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "NO with no ACTION (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT , FOREIGN KEY ( v1 ) REFERENCES v1 ON DELETE NO ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "INITIALLY with no mode (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT , UNIQUE ( v1 ) INITIALLY ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a constraint COMMENT with no string (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT , UNIQUE ( v1 ) COMMENT ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a primary key on no columns (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT , PRIMARY KEY ( ) ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a reserved word as a tag name (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT TAG ( SELECT = 'm' ) ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a parenthesized property list after WITH (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT ) WITH ( STEWARD = v1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a complete match type stays a table (recorded OK)",
            sql: "CREATE TABLE v1 ( v1 INT REFERENCES v1 MATCH SIMPLE ) ;",
            expected_kind: Some("create_table"),
        },
        SnowflakeVerdictTestCase {
            description: "a complete referential action stays a table (recorded OK)",
            sql: "CREATE TABLE v1 ( v1 INT , FOREIGN KEY ( v1 ) REFERENCES v1 ON DELETE NO ACTION ) ;",
            expected_kind: Some("create_table"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_table_templates_and_conversions_when_parsing_then_recorded_verdicts_hold() {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "a template from a session variable (recorded OK)",
            sql: "CREATE TABLE v1 USING TEMPLATE $v1 ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a template from a string after $ (recorded errno 1003)",
            sql: "CREATE TABLE v1 USING TEMPLATE $'v1' ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a target lag and warehouse before AS (recorded OK)",
            sql: "CREATE TABLE v1 CLUSTER BY ( 1 ) TARGET_LAG = '1 minute' WAREHOUSE = v1 AS SELECT 1 ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a conversion to a managed Iceberg table (recorded OK)",
            sql: "ALTER ICEBERG TABLE v1 CONVERT TO MANAGED BASE_LOCATION = m1 ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a conversion property with no value (recorded errno 1003)",
            sql: "ALTER ICEBERG TABLE v1 CONVERT TO MANAGED BASE_LOCATION = ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a conversion of a plain table (recorded errno 1003)",
            sql: "ALTER TABLE v1 CONVERT TO MANAGED ;",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_external_tables_procedures_and_unloads_when_parsing_then_recorded_verdicts_hold()
{
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "an external column with no type or expression (recorded errno 2003, after parsing)",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 ) LOCATION = @s1 FILE_FORMAT = ( FORMAT_NAME = 'm' ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a bare external REFERENCES constraint (recorded errno 2003, after parsing)",
            sql: "CREATE EXTERNAL TABLE v1 ( REFERENCES v1 ( \"v1 Q\" ) ) LOCATION = @s1 FILE_FORMAT = ( FORMAT_NAME = 'm' ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a bare external REFERENCES with an empty column list (recorded errno 1003)",
            sql: "CREATE EXTERNAL TABLE v1 ( REFERENCES v1 ( ) ) LOCATION = @s1 FILE_FORMAT = ( FORMAT_NAME = 'm' ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "an external stage quoted with a blank (recorded errno 1003)",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 INT AS 1 ) LOCATION = @\"v1 Q\".s1 FILE_FORMAT = ( FORMAT_NAME = 'm' ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "an external stage named SELECT (recorded OK)",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 INT AS 1 ) LOCATION = @SELECT.s1 FILE_FORMAT = ( FORMAT_NAME = 'm' ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "VALIDATE on a constraint without ENABLE (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT REFERENCES v1 VALIDATE ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "NOVALIDATE on an out-of-line key without ENABLE (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT , PRIMARY KEY ( v1 ) NOVALIDATE ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "volatility in a Java procedure (recorded errno 1003)",
            sql: "CREATE PROCEDURE v1 ( ) RETURNS INT LANGUAGE JAVA RUNTIME_VERSION = 'm' PACKAGES = ( 'com.snowflake:snowpark:1.14.0' ) HANDLER = 'm' VOLATILE ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "null handling in a secure Python procedure (recorded errno 1003)",
            sql: "DEFINE TEMP SECURE PROCEDURE d1.s1.v1 ( v1 INT DEFAULT 1 , v1 INT DEFAULT 1 ) COPY GRANTS RETURNS INT NOT NULL LANGUAGE PYTHON RUNTIME_VERSION = '3.10' ARTIFACT_REPOSITORY = v1 PACKAGES = ( 'm' , 'm' ) IMPORTS = ( 'm' , 'm' ) HANDLER = 'm' EXTERNAL_ACCESS_INTEGRATIONS = ( v1 , v1 ) SECRETS = ( 'm' = d1.s1.v1 , 'm' = d1.s1.v1 ) CALLED ON NULL INPUT VOLATILE COMMENT = 'm' COPY = ( GRANTS ) EXECUTE AS OWNER AS 'm' ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "an unload PARTITION BY after another option (recorded errno 1003)",
            sql: "COPY INTO 's3://b1/p1/' FROM v1 . v1 STORAGE_INTEGRATION = i1 ENCRYPTION = ( TYPE = 'AWS_SSE_KMS' KMS_KEY_ID = 'm' ) PARTITION BY 1 FILE_FORMAT = ( FORMAT_NAME = 'f1' ) OVERWRITE = TRUE SINGLE = TRUE MAX_FILE_SIZE = 1 INCLUDE_QUERY_ID = TRUE DETAILED_OUTPUT = TRUE VALIDATION_MODE = RETURN_ROWS HEADER = TRUE ;",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_sample_clause_when_parsing_then_recorded_verdicts_hold() {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "a sample size that is a string (recorded errno 1003)",
            sql: "SELECT 1 FROM t1 SAMPLE ( 'x' ROWS ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a negative sample size (recorded errno 1003)",
            sql: "SELECT * FROM t1 SAMPLE ( -1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a negative sample seed (recorded errno 1003)",
            sql: "SELECT * FROM t1 SAMPLE SYSTEM ( 10 ) SEED ( -1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "keeps an unsigned sample seed",
            sql: "SELECT * FROM t1 SAMPLE SYSTEM ( 10 ) SEED ( 1 ) ;",
            expected_kind: Some("select"),
        },
        SnowflakeVerdictTestCase {
            description:
                "keeps a session variable as the sample size (recorded errno 2211, after parsing)",
            sql: "SELECT user_id, value FROM table_name SAMPLE BERNOULLI ($s) SEED (0)",
            expected_kind: Some("select"),
        },
        SnowflakeVerdictTestCase {
            description: "a dollar sign without a variable name as the sample size (recorded errno 1003)",
            sql: "SELECT * FROM t1 SAMPLE ( $ ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a space between the dollar sign and the variable name in the sample size (recorded errno 1003)",
            sql: "SELECT user_id, value FROM table_name SAMPLE BERNOULLI ($ s)",
            expected_kind: None,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_external_table_when_parsing_then_its_columns_and_properties_are_structured() {
    let test_cases = [
        ProjectionTestCase {
            description: "the statement is an external table",
            sql: "CREATE OR REPLACE EXTERNAL TABLE v1 ( v1 INT AS ( VALUE : c1 :: INT ) UNIQUE ) PARTITION BY ( v1 ) LOCATION = @s1/p1 FILE_FORMAT = ( TYPE = PARQUET ) TAG ( t1 = 'm' ) ;",
            pointer: "/0/create_object/kind",
            expected_value: json!("EXTERNAL TABLE"),
        },
        ProjectionTestCase {
            description: "OR REPLACE is kept",
            sql: "CREATE OR REPLACE EXTERNAL TABLE v1 ( v1 INT AS ( VALUE : c1 :: INT ) UNIQUE ) PARTITION BY ( v1 ) LOCATION = @s1/p1 FILE_FORMAT = ( TYPE = PARQUET ) TAG ( t1 = 'm' ) ;",
            pointer: "/0/create_object/or_replace",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the column keeps its name",
            sql: "CREATE OR REPLACE EXTERNAL TABLE v1 ( v1 INT AS ( VALUE : c1 :: INT ) UNIQUE ) PARTITION BY ( v1 ) LOCATION = @s1/p1 FILE_FORMAT = ( TYPE = PARQUET ) TAG ( t1 = 'm' ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/0/column_def/name/name",
            expected_value: json!("v1"),
        },
        ProjectionTestCase {
            description: "the column keeps its UNIQUE constraint",
            sql: "CREATE OR REPLACE EXTERNAL TABLE v1 ( v1 INT AS ( VALUE : c1 :: INT ) UNIQUE ) PARTITION BY ( v1 ) LOCATION = @s1/p1 FILE_FORMAT = ( TYPE = PARQUET ) TAG ( t1 = 'm' ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/0/column_def/unique",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the column keeps its expression as a computed column",
            sql: "CREATE OR REPLACE EXTERNAL TABLE v1 ( v1 INT AS ( VALUE : c1 :: INT ) UNIQUE ) PARTITION BY ( v1 ) LOCATION = @s1/p1 FILE_FORMAT = ( TYPE = PARQUET ) TAG ( t1 = 'm' ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/0/column_def/constraints/0/ComputedColumn/persisted",
            expected_value: json!(false),
        },
        ProjectionTestCase {
            description: "PARTITION BY is the first property",
            sql: "CREATE OR REPLACE EXTERNAL TABLE v1 ( v1 INT AS ( VALUE : c1 :: INT ) UNIQUE ) PARTITION BY ( v1 ) LOCATION = @s1/p1 FILE_FORMAT = ( TYPE = PARQUET ) TAG ( t1 = 'm' ) ;",
            pointer: "/0/create_object/properties/0/kind",
            expected_value: json!("PARTITION BY"),
        },
        ProjectionTestCase {
            description: "LOCATION is the second property",
            sql: "CREATE OR REPLACE EXTERNAL TABLE v1 ( v1 INT AS ( VALUE : c1 :: INT ) UNIQUE ) PARTITION BY ( v1 ) LOCATION = @s1/p1 FILE_FORMAT = ( TYPE = PARQUET ) TAG ( t1 = 'm' ) ;",
            pointer: "/0/create_object/properties/1/kind",
            expected_value: json!("LOCATION"),
        },
        ProjectionTestCase {
            description: "FILE_FORMAT is the third property",
            sql: "CREATE OR REPLACE EXTERNAL TABLE v1 ( v1 INT AS ( VALUE : c1 :: INT ) UNIQUE ) PARTITION BY ( v1 ) LOCATION = @s1/p1 FILE_FORMAT = ( TYPE = PARQUET ) TAG ( t1 = 'm' ) ;",
            pointer: "/0/create_object/properties/2/kind",
            expected_value: json!("FILE_FORMAT"),
        },
        ProjectionTestCase {
            description: "TAG is the fourth property",
            sql: "CREATE OR REPLACE EXTERNAL TABLE v1 ( v1 INT AS ( VALUE : c1 :: INT ) UNIQUE ) PARTITION BY ( v1 ) LOCATION = @s1/p1 FILE_FORMAT = ( TYPE = PARQUET ) TAG ( t1 = 'm' ) ;",
            pointer: "/0/create_object/properties/3/kind",
            expected_value: json!("TAG"),
        },
        ProjectionTestCase {
            description: "there are only four properties",
            sql: "CREATE OR REPLACE EXTERNAL TABLE v1 ( v1 INT AS ( VALUE : c1 :: INT ) UNIQUE ) PARTITION BY ( v1 ) LOCATION = @s1/p1 FILE_FORMAT = ( TYPE = PARQUET ) TAG ( t1 = 'm' ) ;",
            pointer: "/0/create_object/properties/4",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "LOCATION keeps its stage name",
            sql: "CREATE OR REPLACE EXTERNAL TABLE v1 ( v1 INT AS ( VALUE : c1 :: INT ) UNIQUE ) PARTITION BY ( v1 ) LOCATION = @s1/p1 FILE_FORMAT = ( TYPE = PARQUET ) TAG ( t1 = 'm' ) ;",
            pointer: "/0/create_object/properties/1/value/stage_reference/name",
            expected_value: json!("@s1"),
        },
        ProjectionTestCase {
            description: "LOCATION keeps its stage path",
            sql: "CREATE OR REPLACE EXTERNAL TABLE v1 ( v1 INT AS ( VALUE : c1 :: INT ) UNIQUE ) PARTITION BY ( v1 ) LOCATION = @s1/p1 FILE_FORMAT = ( TYPE = PARQUET ) TAG ( t1 = 'm' ) ;",
            pointer: "/0/create_object/properties/1/value/stage_reference/path",
            expected_value: json!("/p1"),
        },
        ProjectionTestCase {
            description: "a namespaced LOCATION keeps its namespace part",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 INT AS 1 ) LOCATION = @v1.s1 FILE_FORMAT = ( FORMAT_NAME = 'm' ) ;",
            pointer: "/0/create_object/properties/0/value/stage_reference/stage_name/parts/0/name",
            expected_value: json!("v1"),
        },
        ProjectionTestCase {
            description: "a namespaced LOCATION keeps its stage part",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 INT AS 1 ) LOCATION = @v1.s1 FILE_FORMAT = ( FORMAT_NAME = 'm' ) ;",
            pointer: "/0/create_object/properties/0/value/stage_reference/stage_name/parts/1/name",
            expected_value: json!("s1"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statements(test_case.sql, Dialect::Snowflake, CallMode::Faithful)
                .pointer(test_case.pointer)
                .cloned()
                .unwrap_or_default(),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_table_with_policies_when_parsing_then_its_columns_and_properties_are_structured(
) {
    let test_cases = [
        ProjectionTestCase {
            description: "the statement is a table",
            sql: "CREATE TRANSIENT TABLE v1 ( v1 INT NOT NULL MASKING POLICY p1 USING ( v1 , v2 ) , v2 INT , CONSTRAINT k1 PRIMARY KEY ( v1 ) RELY ) ROW ACCESS POLICY p2 ON ( v1 ) ;",
            pointer: "/0/create_object/kind",
            expected_value: json!("TABLE"),
        },
        ProjectionTestCase {
            description: "TRANSIENT is its modifier",
            sql: "CREATE TRANSIENT TABLE v1 ( v1 INT NOT NULL MASKING POLICY p1 USING ( v1 , v2 ) , v2 INT , CONSTRAINT k1 PRIMARY KEY ( v1 ) RELY ) ROW ACCESS POLICY p2 ON ( v1 ) ;",
            pointer: "/0/create_object/modifier",
            expected_value: json!("TRANSIENT"),
        },
        ProjectionTestCase {
            description: "the second column keeps its name",
            sql: "CREATE TRANSIENT TABLE v1 ( v1 INT NOT NULL MASKING POLICY p1 USING ( v1 , v2 ) , v2 INT , CONSTRAINT k1 PRIMARY KEY ( v1 ) RELY ) ROW ACCESS POLICY p2 ON ( v1 ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/1/column_def/name/name",
            expected_value: json!("v2"),
        },
        ProjectionTestCase {
            description: "the constraint is not a column",
            sql: "CREATE TRANSIENT TABLE v1 ( v1 INT NOT NULL MASKING POLICY p1 USING ( v1 , v2 ) , v2 INT , CONSTRAINT k1 PRIMARY KEY ( v1 ) RELY ) ROW ACCESS POLICY p2 ON ( v1 ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/2",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "the first column is NOT NULL",
            sql: "CREATE TRANSIENT TABLE v1 ( v1 INT NOT NULL MASKING POLICY p1 USING ( v1 , v2 ) , v2 INT , CONSTRAINT k1 PRIMARY KEY ( v1 ) RELY ) ROW ACCESS POLICY p2 ON ( v1 ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/0/column_def/nullable",
            expected_value: json!(false),
        },
        ProjectionTestCase {
            description: "the first column keeps its masking policy",
            sql: "CREATE TRANSIENT TABLE v1 ( v1 INT NOT NULL MASKING POLICY p1 USING ( v1 , v2 ) , v2 INT , CONSTRAINT k1 PRIMARY KEY ( v1 ) RELY ) ROW ACCESS POLICY p2 ON ( v1 ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/0/column_def/options/0/masking_policy_column_constraint/this/table/name/name",
            expected_value: json!("p1"),
        },
        ProjectionTestCase {
            description: "the primary key is a typed constraint, not a property",
            sql: "CREATE TRANSIENT TABLE v1 ( v1 INT NOT NULL MASKING POLICY p1 USING ( v1 , v2 ) , v2 INT , CONSTRAINT k1 PRIMARY KEY ( v1 ) RELY ) ROW ACCESS POLICY p2 ON ( v1 ) ;",
            pointer: "/0/create_object/constraints/0/PrimaryKey/modifiers/rely",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the row access policy is the first property",
            sql: "CREATE TRANSIENT TABLE v1 ( v1 INT NOT NULL MASKING POLICY p1 USING ( v1 , v2 ) , v2 INT , CONSTRAINT k1 PRIMARY KEY ( v1 ) RELY ) ROW ACCESS POLICY p2 ON ( v1 ) ;",
            pointer: "/0/create_object/properties/0/kind",
            expected_value: json!("ROW ACCESS POLICY"),
        },
        ProjectionTestCase {
            description: "there is only one property",
            sql: "CREATE TRANSIENT TABLE v1 ( v1 INT NOT NULL MASKING POLICY p1 USING ( v1 , v2 ) , v2 INT , CONSTRAINT k1 PRIMARY KEY ( v1 ) RELY ) ROW ACCESS POLICY p2 ON ( v1 ) ;",
            pointer: "/0/create_object/properties/1",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "the primary key keeps its name",
            sql: "CREATE TRANSIENT TABLE v1 ( v1 INT NOT NULL MASKING POLICY p1 USING ( v1 , v2 ) , v2 INT , CONSTRAINT k1 PRIMARY KEY ( v1 ) RELY ) ROW ACCESS POLICY p2 ON ( v1 ) ;",
            pointer: "/0/create_object/constraints/0/PrimaryKey/name/name",
            expected_value: json!("k1"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statements(test_case.sql, Dialect::Snowflake, CallMode::Faithful)
                .pointer(test_case.pointer)
                .cloned()
                .unwrap_or_default(),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_dynamic_iceberg_table_when_parsing_then_its_query_and_properties_are_structured(
) {
    let test_cases = [
        ProjectionTestCase {
            description: "the statement is a dynamic iceberg table",
            sql: "CREATE DYNAMIC ICEBERG TABLE v1 ( v1 INT COMMENT 'm' ) TARGET_LAG = '1 minute' WAREHOUSE = w1 EXECUTE AS USER u1 AS SELECT 1 AS v1 ;",
            pointer: "/0/create_object/kind",
            expected_value: json!("DYNAMIC ICEBERG TABLE"),
        },
        ProjectionTestCase {
            description: "its source is a query",
            sql: "CREATE DYNAMIC ICEBERG TABLE v1 ( v1 INT COMMENT 'm' ) TARGET_LAG = '1 minute' WAREHOUSE = w1 EXECUTE AS USER u1 AS SELECT 1 AS v1 ;",
            pointer: "/0/create_object/source",
            expected_value: json!("AS"),
        },
        ProjectionTestCase {
            description: "the column keeps its comment",
            sql: "CREATE DYNAMIC ICEBERG TABLE v1 ( v1 INT COMMENT 'm' ) TARGET_LAG = '1 minute' WAREHOUSE = w1 EXECUTE AS USER u1 AS SELECT 1 AS v1 ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/0/column_def/comment",
            expected_value: json!("m"),
        },
        ProjectionTestCase {
            description: "the query keeps its select list",
            sql: "CREATE DYNAMIC ICEBERG TABLE v1 ( v1 INT COMMENT 'm' ) TARGET_LAG = '1 minute' WAREHOUSE = w1 EXECUTE AS USER u1 AS SELECT 1 AS v1 ;",
            pointer: "/0/create_object/operands/1/select/expressions/0/alias/alias/name",
            expected_value: json!("v1"),
        },
        ProjectionTestCase {
            description: "TARGET_LAG is the first property",
            sql: "CREATE DYNAMIC ICEBERG TABLE v1 ( v1 INT COMMENT 'm' ) TARGET_LAG = '1 minute' WAREHOUSE = w1 EXECUTE AS USER u1 AS SELECT 1 AS v1 ;",
            pointer: "/0/create_object/properties/0/kind",
            expected_value: json!("TARGET_LAG"),
        },
        ProjectionTestCase {
            description: "WAREHOUSE is the second property",
            sql: "CREATE DYNAMIC ICEBERG TABLE v1 ( v1 INT COMMENT 'm' ) TARGET_LAG = '1 minute' WAREHOUSE = w1 EXECUTE AS USER u1 AS SELECT 1 AS v1 ;",
            pointer: "/0/create_object/properties/1/kind",
            expected_value: json!("WAREHOUSE"),
        },
        ProjectionTestCase {
            description: "EXECUTE AS USER is the third property",
            sql: "CREATE DYNAMIC ICEBERG TABLE v1 ( v1 INT COMMENT 'm' ) TARGET_LAG = '1 minute' WAREHOUSE = w1 EXECUTE AS USER u1 AS SELECT 1 AS v1 ;",
            pointer: "/0/create_object/properties/2/kind",
            expected_value: json!("EXECUTE AS USER"),
        },
        ProjectionTestCase {
            description: "there are only three properties",
            sql: "CREATE DYNAMIC ICEBERG TABLE v1 ( v1 INT COMMENT 'm' ) TARGET_LAG = '1 minute' WAREHOUSE = w1 EXECUTE AS USER u1 AS SELECT 1 AS v1 ;",
            pointer: "/0/create_object/properties/3",
            expected_value: json!(null),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statements(test_case.sql, Dialect::Snowflake, CallMode::Faithful)
                .pointer(test_case.pointer)
                .cloned()
                .unwrap_or_default(),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_event_routing_and_feature_tables_when_parsing_then_their_grammar_is_checked() {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "an event table with table properties (recorded OK)",
            sql: "CREATE EVENT TABLE v1 CLUSTER BY ( 1 , 1 ) WITH COMMENT = 'm' TAG ( v1 = 'm' ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "an event table with a column list (recorded errno 1003)",
            sql: "CREATE EVENT TABLE v1 ( v1 = 'm' ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a routing rule missing a field name (recorded errno 1003)",
            sql: "CREATE EVENT ROUTING TABLE v1 WITH RULES v1 = ( REGION_GROUP = g1 , = ( 'm' ) , DESTINATION_ACCOUNT = v1 . v1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "an online feature table (recorded OK)",
            sql: "CREATE ONLINE FEATURE TABLE v1 PRIMARY KEY ( v1 ) TARGET_LAG = '1 minute' WAREHOUSE = 'v1' TAG ( v1 = m1 ) FROM t2 ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "an online feature table without TARGET_LAG (recorded errno 2029, after parsing)",
            sql: "CREATE ONLINE FEATURE TABLE v1 PRIMARY KEY ( v1 ) WAREHOUSE = v1 FROM t2 ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "an online feature table with IF NOT EXISTS (recorded errno 2003, after parsing)",
            sql: "CREATE ONLINE FEATURE TABLE IF NOT EXISTS v1 PRIMARY KEY ( v1 ) TARGET_LAG = '1 minute' WAREHOUSE = v1 FROM t2 ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "an online feature table with a reserved warehouse name (recorded errno 1003)",
            sql: "CREATE ONLINE FEATURE TABLE v1 PRIMARY KEY ( v1 ) TARGET_LAG = '1 minute' WAREHOUSE = SELECT FROM t2 ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a partial online feature kind (recorded errno 1003)",
            sql: "CREATE FEATURE TABLE v1 PRIMARY KEY ( v1 ) TARGET_LAG = '1 minute' WAREHOUSE = v1 FROM t2 ;",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_iceberg_and_dynamic_tables_when_parsing_then_their_grammar_is_checked() {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "a catalog-linked iceberg table with no columns (recorded OK)",
            sql: "CREATE OR REPLACE ICEBERG TABLE IF NOT EXISTS v1 EXTERNAL_VOLUME = 'm' CATALOG = 'm' CATALOG_TABLE_NAME = 'm' ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a catalog table name with no value (recorded errno 1003)",
            sql: "CREATE ICEBERG TABLE v1 CATALOG_TABLE_NAME = ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a partition transform with no arguments over columns (recorded OK)",
            sql: "CREATE ICEBERG TABLE v1 ( v1 INT ) PARTITION BY ( YEAR ( ) ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "partitioning with no columns (recorded errno 1003)",
            sql: "CREATE ICEBERG TABLE v1 PARTITION BY ( v1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a transient iceberg table (recorded OK)",
            sql: "CREATE TRANSIENT ICEBERG TABLE v1 ( v1 INT ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a dynamic table started at an offset (recorded OK)",
            sql: "CREATE DYNAMIC TABLE v1 ( v1 INT ) TARGET_LAG = '1 minute' WAREHOUSE = v1 START AT ( OFFSET => - 60 ) AS SELECT 1 ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a dynamic table with no query (recorded errno 1003)",
            sql: "CREATE DYNAMIC TABLE v1 ( v1 INT ) TARGET_LAG = '1 minute' WAREHOUSE = v1 ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a DCM definition of a temporary table (recorded OK)",
            sql: "DEFINE LOCAL TEMP TABLE d1.s1.v1 ( v1 INT CONSTRAINT v1 UNIQUE RELY NOT NULL COLLATE 'm' DEFAULT 1 COMMENT 'm' ) CLUSTER BY ( 1 , 1 ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a DCM definition with an untyped column (recorded errno 1003)",
            sql: "DEFINE TABLE d1.s1.v1 ( v1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a DCM definition of a dynamic table (recorded OK)",
            sql: "DEFINE DYNAMIC TABLE d1.s1.v1 ( v1 INT ) TARGET_LAG = '1 minute' WAREHOUSE = v1 CLUSTER BY ( 1 ) AS SELECT 1 ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a DCM definition of a database with a property (recorded OK)",
            sql: "DEFINE DATABASE v1 ICEBERG_MERGE_ON_READ_BEHAVIOR = 'AUTO' ;",
            expected_kind: Some("create_database"),
        },
        SnowflakeVerdictTestCase {
            description: "a DCM definition of a schema with a bare-word comment (recorded OK)",
            sql: "DEFINE SCHEMA d1.v1 COMMENT = m1 ;",
            expected_kind: Some("create_schema"),
        },
        SnowflakeVerdictTestCase {
            description: "a DCM definition of a database still checks its properties",
            sql: "DEFINE DATABASE v1 COMMENT = ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a DCM definition names a database in an account (recorded semantic error)",
            sql: "DEFINE DATABASE d1.v1 ;",
            expected_kind: Some("create_database"),
        },
        SnowflakeVerdictTestCase {
            description: "OR ALTER on an iceberg table (recorded errno 1003)",
            sql: "CREATE OR ALTER ICEBERG TABLE v1 ( v1 INT ) TARGET_LAG = '1 minute' WAREHOUSE = v1 AS SELECT 1 ;",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_iceberg_partition_evolution_when_parsing_then_recorded_verdicts_hold() {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "adding a partition transform (recorded OK)",
            sql: "ALTER ICEBERG TABLE v1 ADD PARTITION BY ( BUCKET ( 1 , v1 ) ) ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "dropping a transform with no arguments (recorded OK)",
            sql: "ALTER ICEBERG TABLE v1 DROP PARTITION BY ( HOUR ( ) ) ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a transform missing its second argument (recorded errno 1003)",
            sql: "ALTER ICEBERG TABLE v1 ADD PARTITION BY ( TRUNCATE ( 10 , ) ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "partition evolution on a plain table (recorded errno 1003)",
            sql: "ALTER TABLE v1 ADD PARTITION BY ( v1 ) ;",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_hybrid_table_indexes_when_parsing_then_recorded_verdicts_hold() {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "an index with included columns (recorded OK)",
            sql: "CREATE HYBRID TABLE v1 ( v1 INT , INDEX v1 ( v1 ) INCLUDE ( v1 , v1 ) ) ;",
            expected_kind: Some("create_table"),
        },
        SnowflakeVerdictTestCase {
            description: "an index needs a name (recorded errno 1003)",
            sql: "CREATE HYBRID TABLE v1 ( v1 INT , INDEX ( v1 ) ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "INCLUDE needs a column (recorded errno 1003)",
            sql: "CREATE HYBRID TABLE v1 ( v1 INT , INDEX v1 ( v1 ) INCLUDE ( ) ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a comment given as a name (recorded OK)",
            sql: "CREATE HYBRID TABLE v1 ( v1 INT ) COMMENT = m1 ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a comment with no value (recorded errno 1003)",
            sql: "CREATE HYBRID TABLE v1 ( v1 INT ) COMMENT = ;",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_dynamic_table_secondary_roles_when_parsing_then_the_list_is_read() {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "two secondary roles before another property (recorded OK)",
            sql: "CREATE DYNAMIC TABLE v1 ( v1 INT ) TARGET_LAG = '1 minute' WAREHOUSE = v1 EXECUTE AS USER v1 USE SECONDARY ROLES v1 , v1 ROW_TIMESTAMP = TRUE AS SELECT 1 ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "ALL secondary roles (recorded OK)",
            sql: "CREATE DYNAMIC TABLE v1 ( v1 INT ) TARGET_LAG = '1 minute' WAREHOUSE = v1 EXECUTE AS USER v1 USE SECONDARY ROLES ALL ROW_TIMESTAMP = TRUE AS SELECT 1 ;",
            expected_kind: Some("create_object"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_event_routing_rule_when_parsing_then_the_probed_verdicts_hold() {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "a rule with a string region group (recorded semantic error)",
            sql: "CREATE EVENT ROUTING TABLE v1 WITH RULES v1 = ( REGION_GROUP = 'g1' , REGIONS = ( 'm' ) , DESTINATION_ACCOUNT = v1 . v1 ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a rule's region group is a string, not a name (recorded errno 1003)",
            sql: "CREATE EVENT ROUTING TABLE v1 WITH RULES v1 = ( REGION_GROUP = g1 , REGIONS = ( 'm' ) , DESTINATION_ACCOUNT = v1 . v1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a parenthesized rule needs its commas (recorded errno 1003)",
            sql: "CREATE EVENT ROUTING TABLE v1 WITH RULES v1 = ( REGION_GROUP = 'g1' REGIONS = ( 'm' ) DESTINATION_ACCOUNT = v1 . v1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "an event routing table needs its rules (recorded errno 1003)",
            sql: "CREATE EVENT ROUTING TABLE v1 ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "keeps SET RULE with a string region group and no commas (recorded semantic error)",
            sql: "ALTER EVENT ROUTING TABLE v1 SET RULE v1 REGION_GROUP = 'g1' REGIONS = ( 'm' ) DESTINATION_ACCOUNT = v1 . v1 ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "SET RULE takes no assigned body (recorded errno 921)",
            sql: "ALTER EVENT ROUTING TABLE v1 SET RULE v1 = ( REGION_GROUP = 'g1' , REGIONS = ( 'm' ) , DESTINATION_ACCOUNT = v1 . v1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "SET RULES needs a string region group (recorded errno 1003)",
            sql: "ALTER EVENT ROUTING TABLE v1 SET RULES v1 = ( REGION_GROUP = g1 , REGIONS = ( 'm' , 'm' ) , DESTINATION_ACCOUNT = v1 . v1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a rule's regions are strings (recorded semantic error)",
            sql: "ALTER EVENT ROUTING TABLE v1 SET RULE v1 REGION_GROUP = 'g1' REGIONS = ( 'm' , 'm' ) DESTINATION_ACCOUNT = v1 . v1 ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a region is no name (recorded errno 1003)",
            sql: "ALTER EVENT ROUTING TABLE v1 SET RULE v1 REGION_GROUP = 'g1' REGIONS = ( 'm' , m1 ) DESTINATION_ACCOUNT = v1 . v1 ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "the region list ends without a comma (recorded errno 1003)",
            sql: "CREATE EVENT ROUTING TABLE v1 WITH RULES v1 = ( REGION_GROUP = 'g1' , REGIONS = ( 'm' , ) , DESTINATION_ACCOUNT = v1 . v1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "the region list is not empty (recorded errno 1003)",
            sql: "CREATE EVENT ROUTING TABLE v1 WITH RULES v1 = ( REGION_GROUP = 'g1' , REGIONS = ( ) , DESTINATION_ACCOUNT = v1 . v1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a second rule's regions are strings too (recorded errno 1003)",
            sql: "CREATE EVENT ROUTING TABLE v1 WITH RULES v1 = ( REGION_GROUP = 'g1' , REGIONS = ( 'm' ) , DESTINATION_ACCOUNT = v1 . v1 ) v1 = ( REGION_GROUP = 'g1' , REGIONS = ( m1 ) , DESTINATION_ACCOUNT = v1 . v1 ) ;",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_parameterised_type_when_parsing_then_the_tree_keeps_its_written_name_and_parameters(
) {
    let test_cases = [
        StatementTestCase {
            description: "NUMBER ( 9 , 2 ) keeps its name",
            sql: "CREATE TABLE v1 ( v1 NUMBER ( 9 , 2 ) ) ;",
            pointer: "/0/create_table/columns/0/data_type/name",
            expected_value: json!("NUMBER"),
        },
        StatementTestCase {
            description: "NUMBER ( 9 , 2 ) keeps its scale as a number",
            sql: "CREATE TABLE v1 ( v1 NUMBER ( 9 , 2 ) ) ;",
            pointer: "/0/create_table/columns/0/data_type/scale",
            expected_value: json!(2),
        },
        StatementTestCase {
            description: "NCHAR VARYING stays apart from CHAR VARYING",
            sql: "CREATE TABLE v1 ( v1 NCHAR VARYING ( 5 ) ) ;",
            pointer: "/0/create_table/columns/0/data_type/name",
            expected_value: json!("NCHAR VARYING"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_quoted_or_qualified_name_when_parsing_then_the_tree_keeps_its_parts() {
    let test_cases = [
        StatementTestCase {
            description: "SET keeps a quoted variable name quoted",
            sql: "SET \"v1 Q\" = 1 ;",
            pointer: "/0/set_statement/items/0/name/identifier/quoted",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "a service role keeps the service apart from the role",
            sql: "GRANT SERVICE ROLE s1!\"v1 Q\" TO ROLE r1 ;",
            pointer: "/0/grant/service/name/name",
            expected_value: json!("s1"),
        },
        StatementTestCase {
            description: "USE SECONDARY ROLES ALL is its own kind",
            sql: "USE SECONDARY ROLES ALL ;",
            pointer: "/0/use/kind",
            expected_value: json!("SecondaryRolesAll"),
        },
        StatementTestCase {
            description: "a single-quoted table in FROM is a string, not a quoted name",
            sql: "SELECT 1 FROM 'v1' ;",
            pointer: "/0/select/from/expressions/0/literal/value",
            expected_value: json!("v1"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_optional_keyword_or_clause_when_parsing_then_the_tree_records_it() {
    let test_cases = [
        StatementTestCase {
            description: "ADD COLUMN records the COLUMN keyword",
            sql: "ALTER TABLE v1 ADD COLUMN v1 INT ;",
            pointer: "/0/alter_table/actions/0/AddColumn/column_keyword",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "a MERGE action records ALL BY NAME",
            sql: "MERGE INTO t1 USING t2 ON 1 = 1 WHEN MATCHED THEN UPDATE ALL BY NAME ;",
            pointer: "/0/merge/whens/whens/expressions/0/when/then/merge_action/all_by_name",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "EXECUTE AS keeps its choice apart from the action",
            sql: "ALTER PROCEDURE v1 ( ) EXECUTE AS CALLER ;",
            pointer: "/0/alter_object/operands/0/var/this",
            expected_value: json!("CALLER"),
        },
        StatementTestCase {
            description: "PUT keeps a table stage's table as a name part",
            sql: "PUT file:///tmp/d1/f1.csv @v1.%v1/p1 SOURCE_COMPRESSION = GZIP ;",
            pointer: "/0/put/target/stage_reference/stage_name/table_stage",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "PUT keeps SOURCE_COMPRESSION's value as a keyword",
            sql: "PUT file:///tmp/d1/f1.csv @v1.%v1/p1 SOURCE_COMPRESSION = GZIP ;",
            pointer: "/0/put/params/0/value/var/this",
            expected_value: json!("GZIP"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_column_option_when_parsing_then_the_column_keeps_it_as_written() {
    let test_cases = [
        StatementTestCase {
            description: "WITH MASKING POLICY records WITH",
            sql: "CREATE TABLE v1 ( v1 INT WITH MASKING POLICY p1 , v2 INT MASKING POLICY p1 ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/0/column_def/options/0/masking_policy_column_constraint/with",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "MASKING POLICY without WITH records no WITH",
            sql: "CREATE TABLE v1 ( v1 INT WITH MASKING POLICY p1 , v2 INT MASKING POLICY p1 ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/1/column_def/options/0/masking_policy_column_constraint/with",
            expected_value: json!(null),
        },
        StatementTestCase {
            description: "COLLATE is a column option, not part of the type",
            sql: "CREATE TABLE v1 ( v1 INT COLLATE 'm' ) ;",
            pointer: "/0/create_table/columns/0/constraints/0/CollateString",
            expected_value: json!("m"),
        },
        StatementTestCase {
            description: "a CTAS column written without a type has none",
            sql: "CREATE TABLE v1 ( v1 , v2 ) AS SELECT 1 , 2 ;",
            pointer: "/0/create_table/columns/0/data_type",
            expected_value: json!(null),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_function_returning_a_table_when_parsing_then_its_columns_keep_their_quoting() {
    let test_cases = [
        StatementTestCase {
            description: "a RETURNS TABLE column keeps its quoted name",
            sql: "CREATE FUNCTION v1 ( ) RETURNS TABLE ( \"v1 Q\" INT ) AS 'SELECT 1' ;",
            pointer: "/0/create_function/returns_table_columns/0/name/quoted",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "a RETURNS TABLE column keeps its type",
            sql: "CREATE FUNCTION v1 ( ) RETURNS TABLE ( \"v1 Q\" INT ) AS 'SELECT 1' ;",
            pointer: "/0/create_function/returns_table_columns/0/data_type/data_type",
            expected_value: json!("int"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_stage_file_command_when_parsing_then_it_is_a_tree_not_a_command() {
    let test_cases = [
        StatementTestCase {
            description: "GET keeps a quoted stage name part quoted",
            sql: "GET '@\"s1 Q\"/p1' file:///tmp/d1/ PARALLEL = 1 ;",
            pointer: "/0/stage_command/stage/stage_reference/stage_name/parts/0/quoted",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "GET keeps its local directory",
            sql: "GET '@\"s1 Q\"/p1' file:///tmp/d1/ PARALLEL = 1 ;",
            pointer: "/0/stage_command/target",
            expected_value: json!("file:///tmp/d1/"),
        },
        StatementTestCase {
            description: "LIST keeps a left-out namespace as a null part",
            sql: "LIST @.%v1 PATTERN = 'm' ;",
            pointer: "/0/stage_command/stage/stage_reference/stage_name/parts/0",
            expected_value: json!(null),
        },
        StatementTestCase {
            description: "REMOVE marks the user stage",
            sql: "REMOVE @~/p1 ;",
            pointer: "/0/stage_command/stage/stage_reference/stage_name/user_stage",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "COPY FILES INTO records FILES",
            sql: "COPY FILES INTO @s1 FROM @v1.s1/p1/ ;",
            pointer: "/0/copy/copy_files",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "COPY INTO keeps a file format type as a keyword",
            sql: "COPY INTO v1 FROM @s1 FILE_FORMAT = ( TYPE = CSV ) ;",
            pointer: "/0/copy/params/0/values/0/eq/right/var/this",
            expected_value: json!("CSV"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_statements_with_recorded_verdicts_when_parsing_then_the_verdicts_hold() {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "an application package unsets a comma list (recorded errno 2003)",
            sql: "ALTER APPLICATION PACKAGE v1 UNSET DATA_RETENTION_TIME_IN_DAYS , MAX_DATA_EXTENSION_TIME_IN_DAYS ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "IF EXISTS before an application package's UNSET (recorded errno 1003)",
            sql: "ALTER APPLICATION PACKAGE IF EXISTS v1 UNSET DATA_RETENTION_TIME_IN_DAYS ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "ALTER VOLUME sets a property (recorded errno 2043)",
            sql: "ALTER VOLUME v1 SET COMMENT = 'm' ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "ALTER VOLUME has no storage location actions (recorded errno 1003)",
            sql: "ALTER VOLUME v1 REMOVE STORAGE_LOCATION 'm' ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "ALTER SCHEMA may omit its name before UNSET (recorded OK)",
            sql: "ALTER SCHEMA UNSET DATA_RETENTION_TIME_IN_DAYS ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a type parameter is never a reserved keyword (recorded errno 1003)",
            sql: "ALTER TABLE v1 ADD REFERENCES v1 ( SELECT ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "COMMENT ON names an object kind (recorded errno 1003)",
            sql: "COMMENT ON INT v1 IS 'm' ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "Snowflake has no KEY table constraint (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT , KEY ( v1 ) ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "ALTER TABLE ADD has no KEY constraint (recorded errno 1003)",
            sql: "ALTER TABLE v1 ADD KEY ( v1 ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "an integration SET takes comma-separated properties (recorded errno 2003)",
            sql: "ALTER NOTIFICATION INTEGRATION v1 SET ENABLED = TRUE , COMMENT = 'm' ;",
            expected_kind: Some("alter_object"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_clause_accepted_on_its_receipt_when_parsing_then_the_tree_keeps_it() {
    let test_cases = [
        StatementTestCase {
            description: "DROP TABLE records NOPURGE",
            sql: "DROP TABLE v1 NOPURGE ;",
            pointer: "/0/drop_table/no_purge",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "a DEFINE condition keeps FINAL by its position",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( a b ) DEFINE a AS TRUE , b AS FINAL COUNT ( * ) > 1 ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/define_semantics",
            expected_value: json!([[1, "Final"]]),
        },
        StatementTestCase {
            description: "a row pattern starts with its ^ anchor",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( ^ a b*? ( {- a -} b )+ | PERMUTE ( a , b ){1,2} $ ) DEFINE a AS TRUE , b AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Alternation/0/Sequence/0",
            expected_value: json!("Start"),
        },
        StatementTestCase {
            description: "a row pattern ends with its $ anchor",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( ^ a b*? ( {- a -} b )+ | PERMUTE ( a , b ){1,2} $ ) DEFINE a AS TRUE , b AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Alternation/1/Sequence/1",
            expected_value: json!("End"),
        },
        StatementTestCase {
            description: "*? is a reluctant star",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( ^ a b*? ( {- a -} b )+ | PERMUTE ( a , b ){1,2} $ ) DEFINE a AS TRUE , b AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Alternation/0/Sequence/2/Quantified/reluctant",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "*? quantifies its variable with a star",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( ^ a b*? ( {- a -} b )+ | PERMUTE ( a , b ){1,2} $ ) DEFINE a AS TRUE , b AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Alternation/0/Sequence/2/Quantified/quantifier",
            expected_value: json!("ZeroOrMore"),
        },
        StatementTestCase {
            description: "a group's + is a greedy plus",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( ^ a b*? ( {- a -} b )+ | PERMUTE ( a , b ){1,2} $ ) DEFINE a AS TRUE , b AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Alternation/0/Sequence/3/Quantified/reluctant",
            expected_value: json!(false),
        },
        StatementTestCase {
            description: "an exclusion inside a group keeps its variable",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( ^ a b*? ( {- a -} b )+ | PERMUTE ( a , b ){1,2} $ ) DEFINE a AS TRUE , b AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Alternation/0/Sequence/3/Quantified/this/Group/Sequence/0/Exclusion/Symbol/name",
            expected_value: json!("a"),
        },
        StatementTestCase {
            description: "PERMUTE keeps its second member",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( ^ a b*? ( {- a -} b )+ | PERMUTE ( a , b ){1,2} $ ) DEFINE a AS TRUE , b AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Alternation/1/Sequence/0/Quantified/this/Permute/1/Symbol/name",
            expected_value: json!("b"),
        },
        StatementTestCase {
            description: "{1,2} keeps both bounds",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( ^ a b*? ( {- a -} b )+ | PERMUTE ( a , b ){1,2} $ ) DEFINE a AS TRUE , b AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Alternation/1/Sequence/0/Quantified/quantifier",
            expected_value: json!({"Between": {"min": 1, "max": 2}}),
        },
        StatementTestCase {
            description: "{2} is an exact count",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( a{2} ) DEFINE a AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Quantified/quantifier",
            expected_value: json!({"Exactly": 2}),
        },
        StatementTestCase {
            description: "{,2} has no lower bound",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( a{,2} ) DEFINE a AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Quantified/quantifier",
            expected_value: json!({"Between": {"min": null, "max": 2}}),
        },
        StatementTestCase {
            description: "{2,} has no upper bound",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( a{2,} ) DEFINE a AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Quantified/quantifier",
            expected_value: json!({"Between": {"min": 2, "max": null}}),
        },
        StatementTestCase {
            description: "a lone ? is greedy",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( a? ) DEFINE a AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Quantified/reluctant",
            expected_value: json!(false),
        },
        StatementTestCase {
            description: "a quoted pattern variable keeps its quoting",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( \"a Q\" ) DEFINE \"a Q\" AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Symbol/quoted",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "one variable is no sequence",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( a ) DEFINE a AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Symbol/name",
            expected_value: json!("a"),
        },
        StatementTestCase {
            description: "alternatives keep their order",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 PATTERN ( a | b ) DEFINE a AS TRUE , b AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/row_pattern/Alternation/1/Symbol/name",
            expected_value: json!("b"),
        },
        StatementTestCase {
            description: "SKIP TO keeps a quoted pattern variable's quoting",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 MEASURES COUNT ( * ) AS \"m Q\" , COUNT ( * ) m2 AFTER MATCH SKIP TO \"a Q\" PATTERN ( \"a Q\" ) DEFINE \"a Q\" AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/after/To/quoted",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "SKIP TO LAST keeps a quoted pattern variable's quoting",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 AFTER MATCH SKIP TO LAST \"SELECT\" PATTERN ( \"SELECT\" ) DEFINE \"SELECT\" AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/after/ToLast/quoted",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "a DEFINE name keeps its quoting",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 MEASURES COUNT ( * ) AS \"m Q\" , COUNT ( * ) m2 AFTER MATCH SKIP TO \"a Q\" PATTERN ( \"a Q\" ) DEFINE \"a Q\" AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/define/0/0/quoted",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "a measure alias after AS keeps its quoting",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 MEASURES COUNT ( * ) AS \"m Q\" , COUNT ( * ) m2 AFTER MATCH SKIP TO \"a Q\" PATTERN ( \"a Q\" ) DEFINE \"a Q\" AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/measures/0/this/alias/alias/quoted",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "a measure alias records its written AS",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 MEASURES COUNT ( * ) AS \"m Q\" , COUNT ( * ) m2 AFTER MATCH SKIP TO \"a Q\" PATTERN ( \"a Q\" ) DEFINE \"a Q\" AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/measures/0/this/alias/alias_explicit_as",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "a measure alias without AS records none",
            sql: "SELECT * FROM t1 MATCH_RECOGNIZE ( ORDER BY c1 MEASURES COUNT ( * ) AS \"m Q\" , COUNT ( * ) m2 AFTER MATCH SKIP TO \"a Q\" PATTERN ( \"a Q\" ) DEFINE \"a Q\" AS TRUE ) ;",
            pointer: "/0/select/from/expressions/0/match_recognize/measures/1/this/alias/alias_explicit_as",
            expected_value: json!(false),
        },
        StatementTestCase {
            description: "SHOW PARAMETERS IN USER keeps USER as the scope kind",
            sql: "SHOW PARAMETERS IN USER \"v1 Q\" ;",
            pointer: "/0/show/scope_kind",
            expected_value: json!("USER"),
        },
        StatementTestCase {
            description: "SHOW PARAMETERS IN USER keeps the quoted user name",
            sql: "SHOW PARAMETERS IN USER \"v1 Q\" ;",
            pointer: "/0/show/scope/table/name/quoted",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "ALTER SHARE keeps the singular ACCOUNT as written",
            sql: "ALTER SHARE v1 REMOVE ACCOUNT = o1.a1 ;",
            pointer: "/0/alter_object/action",
            expected_value: json!("REMOVE ACCOUNT"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_class_method_calls_and_located_tables_when_parsing_then_recorded_verdicts_hold()
{
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "a class method called without an instance as a projection (recorded errno 2139)",
            sql: "SELECT !DESCRIBE ( ) ;",
            expected_kind: Some("select"),
        },
        SnowflakeVerdictTestCase {
            description: "a class method with arguments as a projection (recorded errno 904)",
            sql: "SELECT !SPCS_WAIT_FOR ( v1 , v1 ) ;",
            expected_kind: Some("select"),
        },
        SnowflakeVerdictTestCase {
            description: "CALL takes no class method without an instance (recorded errno 1003)",
            sql: "CALL !GET_CONFIG ( ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "TABLE ( ) takes no class method without an instance (recorded errno 1003)",
            sql: "SELECT * FROM TABLE ( !SPCS_GET_EVENTS ( ) ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a table with stage properties parses before Snowflake refuses it (recorded unsupported)",
            sql: "CREATE TABLE v1 ( v1 INT AS 1 ) LOCATION = @s1 FILE_FORMAT = ( FORMAT_NAME = 'm' ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a computed column with an unbalanced parenthesis (recorded errno 1003)",
            sql: "CREATE TABLE v1 ( v1 INT AS 1 ) ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "an index INCLUDE list may hold a string (recorded errno 2003)",
            sql: "CREATE INDEX v1 ON v1 ( v1 ) INCLUDE ( 'v1' ) ;",
            expected_kind: Some("create_index"),
        },
        SnowflakeVerdictTestCase {
            description: "an inline hybrid table index INCLUDE holds names only (recorded errno 1003)",
            sql: "CREATE HYBRID TABLE v1 ( v1 INT , INDEX v1 ( v1 ) INCLUDE ( v1 , 'v1' ) ) ;",
            expected_kind: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            snowflake_kind(test_case.sql),
            test_case.expected_kind.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_class_method_or_index_string_when_parsing_then_the_tree_keeps_it() {
    let test_cases = [
        StatementTestCase {
            description: "a class method without an instance is its own node",
            sql: "SELECT !SPCS_CANCEL_JOB ( 'm' ) ;",
            pointer: "/0/select/expressions/0/class_method_call/expression/function/name",
            expected_value: json!("SPCS_CANCEL_JOB"),
        },
        StatementTestCase {
            description: "a class method keeps its arguments",
            sql: "SELECT !SPCS_WAIT_FOR ( 'm' , 1 ) ;",
            pointer: "/0/select/expressions/0/class_method_call/expression/function/args/1/literal/value",
            expected_value: json!("1"),
        },
        StatementTestCase {
            description: "an aliased class method keeps the call under the alias",
            sql: "SELECT !LIST ( ) AS l1 ;",
            pointer: "/0/select/expressions/0/alias/this/class_method_call/expression/function/name",
            expected_value: json!("LIST"),
        },
        StatementTestCase {
            description: "a table with stage properties keeps LOCATION",
            sql: "CREATE TABLE v1 ( v1 INT AS 1 ) LOCATION = @s1 FILE_FORMAT = ( FORMAT_NAME = 'm' ) ;",
            pointer: "/0/create_object/properties/0/kind",
            expected_value: json!("LOCATION"),
        },
        StatementTestCase {
            description: "an index INCLUDE string keeps its text and position",
            sql: "CREATE INDEX v1 ON v1 ( v1 ) INCLUDE ( v1 , 'v2' ) ;",
            pointer: "/0/create_index/include_strings",
            expected_value: json!([[1, "v2"]]),
        },
        StatementTestCase {
            description: "an index key written as a string keeps its text without the quote marks",
            sql: "CREATE INDEX v1 ON v1 ( v1 , 'v2' ) ;",
            pointer: "/0/create_index/columns/1/column/name",
            expected_value: json!("v2"),
        },
        StatementTestCase {
            description: "an index key written as a string is marked as a string",
            sql: "CREATE INDEX v1 ON v1 ( v1 , 'v2' ) ;",
            pointer: "/0/create_index/columns/1/string",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "an index key written as a name is not marked as a string",
            sql: "CREATE INDEX v1 ON v1 ( v1 , 'v2' ) ;",
            pointer: "/0/create_index/columns/0/string",
            expected_value: json!(null),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_dcm_database_in_an_account_when_parsing_then_the_tree_keeps_the_account() {
    let test_cases = [
        ProjectionTestCase {
            description: "the account qualifies the database",
            sql: "DEFINE DATABASE a1.d1",
            pointer: "/0/create_database/account/name",
            expected_value: json!("a1"),
        },
        ProjectionTestCase {
            description: "the database keeps its own name",
            sql: "DEFINE DATABASE a1.d1",
            pointer: "/0/create_database/name/name",
            expected_value: json!("d1"),
        },
        ProjectionTestCase {
            description: "a database named alone has no account",
            sql: "DEFINE DATABASE d1",
            pointer: "/0/create_database/account",
            expected_value: json!(null),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statements(test_case.sql, Dialect::Snowflake, CallMode::Faithful)
                .pointer(test_case.pointer)
                .cloned()
                .unwrap_or_default(),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_out_of_line_foreign_key_with_not_enforced_when_parsing_then_not_is_kept() {
    let test_cases = [
        ProjectionTestCase {
            description: "NOT ENFORCED after a foreign key's reference is not enforced",
            sql: "CREATE TABLE v1 ( v1 INT , FOREIGN KEY ( v1 ) REFERENCES v1 NOT ENFORCED ) ;",
            pointer: "/0/create_table/constraints/0/ForeignKey/modifiers/enforced",
            expected_value: json!(false),
        },
        ProjectionTestCase {
            description: "ENFORCED after a foreign key's reference is enforced",
            sql: "CREATE TABLE v1 ( v1 INT , FOREIGN KEY ( v1 ) REFERENCES v1 ENFORCED ) ;",
            pointer: "/0/create_table/constraints/0/ForeignKey/modifiers/enforced",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "NOT DEFERRABLE after a foreign key's reference is still not deferrable",
            sql: "CREATE TABLE v1 ( v1 INT , FOREIGN KEY ( v1 ) REFERENCES v1 NOT DEFERRABLE ) ;",
            pointer: "/0/create_table/constraints/0/ForeignKey/references/deferrable",
            expected_value: json!(false),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_inline_constraint_modifiers_when_parsing_then_they_are_typed_on_the_constraint() {
    let test_cases = [
        ProjectionTestCase {
            description: "DEFERRABLE after an inline UNIQUE is kept, not skipped",
            sql: "CREATE TABLE v1 ( v1 INT UNIQUE DEFERRABLE ) ;",
            pointer: "/0/create_table/columns/0/constraint_modifiers/0/1/deferrable",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "ENABLE NOVALIDATE after an inline PRIMARY KEY is not validated",
            sql: "CREATE TABLE v1 ( v1 INT PRIMARY KEY NOT DEFERRABLE ENABLE NOVALIDATE ) ;",
            pointer: "/0/create_table/columns/0/constraint_modifiers/0/1/validated",
            expected_value: json!(false),
        },
        ProjectionTestCase {
            description: "a COMMENT after an inline constraint's RELY stays the column's comment",
            sql: "CREATE TABLE v1 ( v1 INT UNIQUE RELY COMMENT 'm' ) ;",
            pointer: "/0/create_table/columns/0/constraints/0/Comment",
            expected_value: json!("m"),
        },
        ProjectionTestCase {
            description: "ENABLE VALIDATE after an added CHECK is typed, not one raw word pair",
            sql: "ALTER TABLE v1 ADD CHECK ( 1 ) ENABLE VALIDATE ;",
            pointer: "/0/alter_table/actions/0/AddConstraint/Check/modifiers/validated",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "DISABLE after an added UNIQUE is not enabled",
            sql: "ALTER TABLE v1 ADD UNIQUE ( v1 ) DISABLE ;",
            pointer: "/0/alter_table/actions/0/AddConstraint/Unique/modifiers/enabled",
            expected_value: json!(false),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_define_table_with_out_of_line_constraints_when_parsing_then_they_are_typed() {
    let test_cases = [
        ProjectionTestCase {
            description: "RELY after a DEFINE's named UNIQUE is a typed modifier, not a word",
            sql: "DEFINE TABLE v1 ( v1 INT , CONSTRAINT v1 UNIQUE ( v1 , v1 ) RELY COMMENT 'm' ) ;",
            pointer: "/0/create_object/constraints/0/Unique/modifiers/rely",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the COMMENT after a DEFINE's UNIQUE is the constraint's comment",
            sql: "DEFINE TABLE v1 ( v1 INT , CONSTRAINT v1 UNIQUE ( v1 , v1 ) RELY COMMENT 'm' ) ;",
            pointer: "/0/create_object/constraints/0/Unique/modifiers/comment",
            expected_value: json!("m"),
        },
        ProjectionTestCase {
            description:
                "NOT ENFORCED after a DEFINE's reference without FOREIGN KEY is not enforced",
            sql: "DEFINE TABLE v1 ( v1 INT , ( v1 ) REFERENCES v1 NOT ENFORCED ) ;",
            pointer: "/0/create_object/constraints/0/ForeignKey/modifiers/enforced",
            expected_value: json!(false),
        },
        ProjectionTestCase {
            description:
                "a DEFINE's reference without FOREIGN KEY keeps that the keywords were omitted",
            sql: "DEFINE TABLE v1 ( v1 INT , ( v1 ) REFERENCES v1 NOT ENFORCED ) ;",
            pointer:
                "/0/create_object/constraints/0/ForeignKey/references/has_foreign_key_keywords",
            expected_value: json!(false),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_identity_column_when_parsing_then_its_spelling_is_kept() {
    let test_cases = [
        ProjectionTestCase {
            description: "IDENTITY in a CREATE TABLE is told apart from AUTOINCREMENT",
            sql: "CREATE TABLE v1 ( v1 INT IDENTITY ) ;",
            pointer: "/0/create_table/columns/0/identity_spelling",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "AUTOINCREMENT in a CREATE TABLE records no IDENTITY spelling",
            sql: "CREATE TABLE v1 ( v1 INT AUTOINCREMENT ) ;",
            pointer: "/0/create_table/columns/0/identity_spelling",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "IDENTITY in a DEFINE TABLE is told apart from AUTOINCREMENT",
            sql: "DEFINE TABLE v1 ( v1 INT IDENTITY ( 1 , 1 ) ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/0/column_def/identity_spelling",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "START and INCREMENT written as words are told apart from the parenthesized pair",
            sql: "CREATE TABLE v1 ( v1 INT IDENTITY START 1 INCREMENT 1 ) ;",
            pointer: "/0/create_table/columns/0/identity_start_keyword",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the parenthesized start and step record no START keyword",
            sql: "CREATE TABLE v1 ( v1 INT AUTOINCREMENT ( 1 , 1 ) ) ;",
            pointer: "/0/create_table/columns/0/identity_start_keyword",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "an added column's START and INCREMENT words are kept",
            sql: "ALTER TABLE v1 ADD COLUMN v1 INT IDENTITY START 1 INCREMENT 1 ;",
            pointer: "/0/alter_table/actions/0/AddColumn/column/identity_start_keyword",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "GENERATED ALWAYS AS in a CREATE TABLE is told apart from a bare AS",
            sql: "CREATE TABLE v1 ( v1 INT GENERATED ALWAYS AS ( 1 ) ) ;",
            pointer: "/0/create_table/columns/0/constraints/0/ComputedColumn/generated_always",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "an added column's GENERATED ALWAYS AS is kept",
            sql: "ALTER TABLE v1 ADD COLUMN v1 INT GENERATED ALWAYS AS ( 1 ) ;",
            pointer: "/0/alter_table/actions/0/AddColumn/column/constraints/0/ComputedColumn/generated_always",
            expected_value: json!(true),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_external_table_column_with_not_null_when_parsing_then_it_is_a_constraint() {
    let test_cases = [
        ProjectionTestCase {
            description: "NOT NULL after a column's expression is the column's constraint",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 INT AS 1 NOT NULL UNIQUE ) LOCATION = @s1 FILE_FORMAT = ( TYPE = CSV ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/0/column_def/nullable",
            expected_value: json!(false),
        },
        ProjectionTestCase {
            description: "the expression before NOT NULL is not turned into a null test",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 INT AS 1 NOT NULL UNIQUE ) LOCATION = @s1 FILE_FORMAT = ( TYPE = CSV ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/0/column_def/constraints/0/ComputedColumn/expression/literal/value",
            expected_value: json!("1"),
        },
        ProjectionTestCase {
            description: "IS NOT NULL stays part of the expression",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 BOOLEAN AS v2 IS NOT NULL ) LOCATION = @s1 FILE_FORMAT = ( TYPE = CSV ) ;",
            pointer: "/0/create_object/operands/0/tuple/expressions/0/column_def/nullable",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a quoted stage name in LOCATION keeps its quotes",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 INT AS 1 ) LOCATION = @\"SELECT\" FILE_FORMAT = ( TYPE = CSV ) ;",
            pointer: "/0/create_object/properties/0/value/stage_reference/name",
            expected_value: json!("@\"SELECT\""),
        },
        ProjectionTestCase {
            description: "a quoted stage name in LOCATION is a quoted part",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 INT AS 1 ) LOCATION = @\"SELECT\" FILE_FORMAT = ( TYPE = CSV ) ;",
            pointer: "/0/create_object/properties/0/value/stage_reference/stage_name/parts/0/quoted",
            expected_value: json!(true),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_online_feature_table_key_when_parsing_then_it_is_a_labelled_column_list() {
    let test_cases = [
        ProjectionTestCase {
            description: "the key is labelled PRIMARY KEY",
            sql: "CREATE ONLINE FEATURE TABLE v1 PRIMARY KEY ( v1 ) TARGET_LAG = '1 minute' WAREHOUSE = v1 FROM t2 ;",
            pointer: "/0/create_object/operands/0/property_e_q/left/identifier/name",
            expected_value: json!("PRIMARY KEY"),
        },
        ProjectionTestCase {
            description: "a key column is a column name with its quoting",
            sql: "CREATE ONLINE FEATURE TABLE v1 PRIMARY KEY ( v1 , \"SELECT\" ) TARGET_LAG = '1 minute' WAREHOUSE = v1 FROM t2 ;",
            pointer: "/0/create_object/operands/0/property_e_q/right/tuple/expressions/1/identifier/quoted",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the source stays the second operand",
            sql: "CREATE ONLINE FEATURE TABLE v1 PRIMARY KEY ( v1 ) TARGET_LAG = '1 minute' WAREHOUSE = v1 FROM t2 ;",
            pointer: "/0/create_object/operands/1/table/name/name",
            expected_value: json!("t2"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_create_or_alter_table_when_parsing_then_or_alter_is_kept() {
    let test_cases = [
        StatementTestCase {
            description: "a plain CREATE OR ALTER TABLE keeps OR ALTER",
            sql: "CREATE OR ALTER TABLE v1 ( v1 INT ) ;",
            pointer: "/0/create_object/or_alter",
            expected_value: json!(true),
        },
        StatementTestCase {
            description: "a CREATE TABLE without OR ALTER does not gain it",
            sql: "CREATE OR REPLACE TABLE v1 ( v1 INT ) ;",
            pointer: "/0/create_table/name/name/name",
            expected_value: json!("v1"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statement_at(test_case.sql, test_case.pointer),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

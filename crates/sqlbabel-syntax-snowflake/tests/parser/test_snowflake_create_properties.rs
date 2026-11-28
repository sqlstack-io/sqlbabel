use serde_json::json;

use sqlbabel_syntax::{CallMode, Dialect};

use crate::helpers::{accepted, snowflake_kind, statements};
use crate::test_types::{AcceptanceTestCase, ProjectionTestCase, SnowflakeVerdictTestCase};

#[test]
fn given_a_snowflake_property_or_policy_create_when_parsing_then_only_what_snowflake_parses_is_accepted(
) {
    let test_cases = [
        AcceptanceTestCase {
            description: "a user is created by name (recorded success)",
            sql: "CREATE USER v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a user name is no reserved word (recorded errno 1003)",
            sql: "CREATE USER SELECT ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "only a compute pool names an application",
            sql: "CREATE USER u1 FOR APPLICATION a1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a compute pool names its application right after its name",
            sql: "CREATE COMPUTE POOL p1 MIN_NODES = 1 MAX_NODES = 1 INSTANCE_FAMILY = v1 FOR APPLICATION a1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a model may be called monitor",
            sql: "CREATE MODEL monitor FROM MODEL m2 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a model called monitor takes a version",
            sql: "CREATE OR REPLACE MODEL monitor WITH VERSION v1 FROM MODEL m2 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a model may sit in a schema called monitor",
            sql: "CREATE OR REPLACE MODEL monitor.m1 WITH VERSION v1 FROM MODEL monitor.m2 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a model monitor still needs its name",
            sql: "CREATE MODEL MONITOR WITH MODEL = v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "WITH needs a property (recorded errno 1003)",
            sql: "CREATE RESOURCE MONITOR v1 WITH ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a DCM warehouse definition takes its properties (recorded success)",
            sql: "DEFINE WAREHOUSE v1 GENERATION = '1' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a property value is a value, not a list of pairs (recorded errno 1003)",
            sql: "CREATE ARTIFACT REPOSITORY v1 TYPE = APPLICATION ( v1 = 'm' ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a compute pool's tag list ends the statement (recorded errno 1003)",
            sql: "CREATE COMPUTE POOL IF NOT EXISTS v1 FOR APPLICATION v1 MIN_NODES = 1 MAX_NODES = 1 INSTANCE_FAMILY = v1 AUTO_RESUME = TRUE INITIALLY_SUSPENDED = TRUE AUTO_SUSPEND_SECS = 1 WITH TAG ( v1 = 'm' , v1 = 'm' ) COMMENT = 'm' PLACEMENT_GROUP = 'm' BACKUP_INSTANCE_FAMILIES = ( 'm' , 'm' ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "an alert takes properties after its tag list (recorded errno 1004, after parsing)",
            sql: "CREATE OR REPLACE ALERT IF NOT EXISTS v1 FROM TEMPLATE v1 WITH TAG ( v1 = 'm' , v1 = 'm' ) WAREHOUSE = v1 SCHEDULE = '1 MINUTE' COMMENT = 'm' RUNBOOK = 'm' SUSPEND_ALERT_AFTER_NUM_FAILURES = 1 TEMPLATE_PARAMS = 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "MODEL alone is a kind, not part of MODEL MONITOR (recorded errno 1021, after parsing)",
            sql: "CREATE MODEL v1 WITH VERSION v1 FROM @s1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "VOLUME alone is a kind, not part of EXTERNAL VOLUME (recorded errno 1422, after parsing)",
            sql: "CREATE VOLUME v1 STORAGE_LOCATIONS = ( ( NAME = 'm' STORAGE_PROVIDER = 'S3' STORAGE_AWS_ROLE_ARN = 'm' STORAGE_BASE_URL = 's3://b1/p1/' ) ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a backup policy takes WITH RETENTION LOCK (recorded success)",
            sql: "CREATE OR ALTER BACKUP POLICY v1 WITH RETENTION LOCK EXPIRE_AFTER_DAYS = 1 COMMENT = 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "RETENTION alone is refused (recorded errno 1003)",
            sql: "CREATE BACKUP POLICY v1 WITH RETENTION ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "OR ALTER creates a database role (recorded success)",
            sql: "CREATE OR ALTER DATABASE ROLE v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "OR ALTER DATABASE ROLE ; still names a database (recorded success)",
            sql: "CREATE OR ALTER DATABASE ROLE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a partial integration kind is refused (recorded errno 1003)",
            sql: "CREATE API i1 API_PROVIDER = aws_api_gateway API_AWS_ROLE_ARN = 'm' API_ALLOWED_PREFIXES = ( 'https://example.com/' ) ENABLED = TRUE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a list takes no trailing comma (recorded errno 1003)",
            sql: "CREATE CATALOG INTEGRATION v1 CATALOG_SOURCE = ICEBERG_REST TABLE_FORMAT = ICEBERG REST_CONFIG = ( CATALOG_URI = 'm' ) REST_AUTHENTICATION = ( TYPE = OAUTH OAUTH_CLIENT_ID = 'm' OAUTH_CLIENT_SECRET = 'm' OAUTH_ALLOWED_SCOPES = ( 'm' , ) ) ENABLED = TRUE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "string keys pair inside a list (recorded success)",
            sql: "CREATE NOTIFICATION INTEGRATION v1 TYPE = WEBHOOK ENABLED = TRUE WEBHOOK_URL = 'm' WEBHOOK_HEADERS = ( 'm' = 'm' ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a packages policy names its language (recorded success)",
            sql: "CREATE PACKAGES POLICY \"v1 Q\" LANGUAGE PYTHON ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a masking policy argument may be a bare type (recorded success)",
            sql: "CREATE MASKING POLICY v1 AS ( VARCHAR ) RETURNS VARCHAR -> v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a policy body is required (recorded errno 1003)",
            sql: "CREATE MASKING POLICY v1 AS ( v1 VARCHAR ) RETURNS VARCHAR -> ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a kind's first word left out is refused (recorded errno 1003)",
            sql: "CREATE SERVER v1 FROM SPECIFICATION $$m: 1 $$ ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "IF before the kind is refused (recorded errno 1003)",
            sql: "CREATE IF EXISTS DATASET v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "an agent's FROM needs SPECIFICATION (recorded errno 1003)",
            sql: "CREATE AGENT v1 FROM $$m: 1 $$ ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a bare listing takes no FROM location (recorded errno 1003)",
            sql: "CREATE LISTING v1 FROM 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a quoted stage name is no stage path (recorded errno 1003)",
            sql: "CREATE MODEL v1 FROM @'v1' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a sequence start outside 64 bits parses (recorded semantic error)",
            sql: "CREATE SEQUENCE v1 START 9223372036854775808 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a sequence comment may be a name (recorded success)",
            sql: "CREATE SEQUENCE v1 COMMENT = m1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a connection replica comment may be a name (recorded unsupported feature)",
            sql: "CREATE CONNECTION v1 AS REPLICA OF o1 . a1 . c1 COMMENT = m1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a linked catalog allows ALL write operations (recorded semantic error)",
            sql: "CREATE DATABASE v1 LINKED_CATALOG = ( CATALOG = 'm' ALLOWED_WRITE_OPERATIONS = ALL ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "channels are shown in a pipe (recorded semantic error)",
            sql: "SHOW CHANNELS IN PIPE v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a cortex search STARTS WITH needs a string (recorded errno 1003)",
            sql: "SHOW CORTEX SEARCH SERVICES STARTS WITH m1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "an external table takes WITH before LOCATION (recorded semantic error)",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 INT AS 1 ) WITH LOCATION = @s1 FILE_FORMAT = ( FORMAT_NAME = 'm' ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "an external table column constraint takes RELY (recorded semantic error)",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 INT AS 1 UNIQUE RELY ) LOCATION = @s1 FILE_FORMAT = ( FORMAT_NAME = 'm' ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "DEFINE takes an aggregate function (recorded semantic error)",
            sql: "DEFINE SECURE AGGREGATE FUNCTION d1.s1.v1 ( v1 INT ) RETURNS INT LANGUAGE PYTHON RUNTIME_VERSION = '3.10' HANDLER = 'm' AS 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "CREATE OR ALTER SECRET takes no tags (recorded errno 1003)",
            sql: "CREATE OR ALTER SECRET v1 TYPE = GENERIC_STRING SECRET_STRING = 'm' WITH TAG ( v1 = 'm' ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "CREATE OR ALTER SECRET takes no tags without WITH either (recorded errno 1003)",
            sql: "CREATE OR ALTER SECRET v1 TYPE = SYMMETRIC_KEY ALGORITHM = GENERIC TAG ( v1 = 'm' ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "DEFINE SECRET takes no tags (recorded errno 1003)",
            sql: "DEFINE SECRET d1.s1.v1 TYPE = GENERIC_STRING SECRET_STRING = 'm' WITH TAG ( v1 = 'm' ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "CREATE OR ALTER SECRET without tags (recorded parse)",
            sql: "CREATE OR ALTER SECRET v1 TYPE = GENERIC_STRING SECRET_STRING = 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "CREATE SECRET keeps its tags",
            sql: "CREATE SECRET v1 TYPE = GENERIC_STRING SECRET_STRING = 'm' WITH TAG ( v1 = 'm' ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "an account is dropped with a grace period (recorded errno 2003)",
            sql: "DROP ACCOUNT v1 GRACE_PERIOD_IN_DAYS = 3 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "an account is dropped by a quoted name (recorded errno 2003)",
            sql: "DROP ACCOUNT \"v1 Q\" GRACE_PERIOD_IN_DAYS = 1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "an account is dropped without a grace period (recorded errno 2003)",
            sql: "DROP ACCOUNT v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a grace period is a number (recorded errno 1003)",
            sql: "DROP ACCOUNT v1 GRACE_PERIOD_IN_DAYS = 'x' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a grace period needs a value (recorded errno 1003)",
            sql: "DROP ACCOUNT v1 GRACE_PERIOD_IN_DAYS = ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a dropped account needs a name (recorded errno 1003)",
            sql: "DROP ACCOUNT GRACE_PERIOD_IN_DAYS = 1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a managed account is dropped (recorded errno 2003)",
            sql: "DROP MANAGED ACCOUNT v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a managed account name is no reserved word (recorded errno 1003)",
            sql: "DROP MANAGED ACCOUNT SELECT ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a managed account name is no string (recorded errno 1003)",
            sql: "DROP MANAGED ACCOUNT 'v1' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            accepted(test_case.sql, test_case.dialect),
            test_case.expected_accepted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_snowflake_property_or_policy_create_when_parsing_then_the_tree_keeps_its_parts() {
    let test_cases = [
        ProjectionTestCase {
            description: "a property-list kind keeps its kind",
            sql: "CREATE OR REPLACE SECURITY INTEGRATION i1 TYPE = SAML2 ENABLED = TRUE",
            pointer: "/0/create_object/kind",
            expected_value: json!("SECURITY INTEGRATION"),
        },
        ProjectionTestCase {
            description: "a storage integration's location list is one property value",
            sql: "CREATE STORAGE INTEGRATION s1 TYPE = EXTERNAL_STAGE STORAGE_PROVIDER = 'S3' ENABLED = TRUE STORAGE_ALLOWED_LOCATIONS = ( 's3://b1/p1/' , 's3://b2/p2/' )",
            pointer: "/0/create_object/properties/3/kind",
            expected_value: json!("STORAGE_ALLOWED_LOCATIONS"),
        },
        ProjectionTestCase {
            description: "a parenthesized list holds its values side by side, not a list inside a list",
            sql: "CREATE CONTACT v1 USERS = ( 'u1' , 'u2' )",
            pointer: "/0/create_object/properties/0/value/tuple/expressions/1/literal/value",
            expected_value: json!("u2"),
        },
        ProjectionTestCase {
            description: "a property keeps its name",
            sql: "CREATE USER u1 DEFAULT_ROLE = r1",
            pointer: "/0/create_object/properties/0/kind",
            expected_value: json!("DEFAULT_ROLE"),
        },
        ProjectionTestCase {
            description: "a multi-word value stays one keyword phrase, not a name (recorded success)",
            sql: "CREATE FAILOVER GROUP g1 OBJECT_TYPES = INTEGRATIONS ALLOWED_INTEGRATION_TYPES = security INTEGRATIONS ALLOWED_ACCOUNTS = o1.a1",
            pointer: "/0/create_object/properties/1/value/var/this",
            expected_value: json!("SECURITY INTEGRATIONS"),
        },
        ProjectionTestCase {
            description: "an integration without AS or CLONE writes no source",
            sql: "CREATE API INTEGRATION v1 API_PROVIDER = git_https_api API_ALLOWED_PREFIXES = ( 'https://x' ) ENABLED = TRUE",
            pointer: "/0/create_object/source",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a policy without AS or CLONE writes no source",
            sql: "CREATE AUTHENTICATION POLICY v1 COMMENT = 'm'",
            pointer: "/0/create_object/source",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a create from a share keeps its source keyword",
            sql: "CREATE DATABASE d1 FROM SHARE a1.s1",
            pointer: "/0/create_object/source",
            expected_value: json!("SHARE"),
        },
        ProjectionTestCase {
            description: "an organization named ACCOUNT is an organization, not an account",
            sql: "CREATE ORGANIZATION ACCOUNT ADMIN_NAME = 'm' EMAIL = 'm'",
            pointer: "/0/create_object/kind",
            expected_value: json!("ORGANIZATION"),
        },
        ProjectionTestCase {
            description: "an organization named ACCOUNT keeps the word as its name",
            sql: "CREATE ORGANIZATION ACCOUNT ADMIN_NAME = 'm' EMAIL = 'm'",
            pointer: "/0/create_object/name/name/name",
            expected_value: json!("ACCOUNT"),
        },
        ProjectionTestCase {
            description: "an organization account keeps its own kind",
            sql: "CREATE ORGANIZATION ACCOUNT v1 ADMIN_NAME = 'm' EMAIL = 'm'",
            pointer: "/0/create_object/kind",
            expected_value: json!("ORGANIZATION ACCOUNT"),
        },
        ProjectionTestCase {
            description: "an object type is the keyword it names, not a table",
            sql: "CREATE FAILOVER GROUP g1 OBJECT_TYPES = INTEGRATIONS ALLOWED_INTEGRATION_TYPES = SECURITY INTEGRATIONS ALLOWED_ACCOUNTS = o1.a1",
            pointer: "/0/create_object/properties/0/value/var/this",
            expected_value: json!("INTEGRATIONS"),
        },
        ProjectionTestCase {
            description: "each object type in a list is a keyword",
            sql: "CREATE REPLICATION GROUP v1 OBJECT_TYPES = DATABASES , shares ALLOWED_ACCOUNTS = v1 . v1 ;",
            pointer: "/0/create_object/properties/0/value/tuple/expressions/1/var/this",
            expected_value: json!("SHARES"),
        },
        ProjectionTestCase {
            description: "an altered group's object types are keywords",
            sql: "ALTER FAILOVER GROUP IF EXISTS v1 SET OBJECT_TYPES = DATABASES , SHARES ALLOWED_DATABASES = v1 , v1 ;",
            pointer: "/0/alter_object/properties/0/value/tuple/expressions/0/var/this",
            expected_value: json!("DATABASES"),
        },
        ProjectionTestCase {
            description: "a one-word value of a property of names stays a name",
            sql: "ALTER FAILOVER GROUP IF EXISTS v1 SET OBJECT_TYPES = DATABASES , SHARES ALLOWED_DATABASES = v1 , v1 ;",
            pointer: "/0/alter_object/properties/1/value/tuple/expressions/0/table/name/name",
            expected_value: json!("v1"),
        },
        ProjectionTestCase {
            description: "an altered group's multi-word value is a keyword phrase too",
            sql: "ALTER FAILOVER GROUP g1 SET ALLOWED_INTEGRATION_TYPES = SECURITY INTEGRATIONS , API INTEGRATIONS",
            pointer: "/0/alter_object/properties/0/value/tuple/expressions/1/var/this",
            expected_value: json!("API INTEGRATIONS"),
        },
        ProjectionTestCase {
            description: "a warehouse keeps OR ALTER",
            sql: "CREATE OR ALTER WAREHOUSE v1 WAREHOUSE_SIZE = MEDIUM",
            pointer: "/0/create_object/or_alter",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "a compute pool's application is a property",
            sql: "CREATE COMPUTE POOL v1 FOR APPLICATION \"v1 Q\" MIN_NODES = 1 MAX_NODES = 1 INSTANCE_FAMILY = v1",
            pointer: "/0/create_object/properties/0/value/identifier/name",
            expected_value: json!("v1 Q"),
        },
        ProjectionTestCase {
            description: "an external volume's locations are pairs inside a list",
            sql: "CREATE EXTERNAL VOLUME v1 STORAGE_LOCATIONS = ( ( NAME = 'm' STORAGE_PROVIDER = 'S3' ) )",
            pointer: "/0/create_object/properties/0/value/tuple/expressions/0/tuple/expressions/1/property_e_q/left/identifier/name",
            expected_value: json!("STORAGE_PROVIDER"),
        },
        ProjectionTestCase {
            description: "RSS is the restricted session scope kind",
            sql: "CREATE RSS v1 AS $$v1 $$",
            pointer: "/0/create_object/kind",
            expected_value: json!("RSS"),
        },
        ProjectionTestCase {
            description: "a body policy keeps its body",
            sql: "CREATE ROW ACCESS POLICY p1 AS ( c1 INT ) RETURNS BOOLEAN -> c1 > 0",
            pointer: "/0/create_object/body/gt/right/literal/value",
            expected_value: json!("0"),
        },
        ProjectionTestCase {
            description: "a body policy's signature keeps a parameter's name",
            sql: "CREATE MASKING POLICY p1 AS ( c1 VARCHAR , VARCHAR ) RETURNS VARCHAR -> c1",
            pointer: "/0/create_object/signature/0/name/name",
            expected_value: json!("c1"),
        },
        ProjectionTestCase {
            description: "a body policy's signature keeps a parameter written without a name",
            sql: "CREATE MASKING POLICY p1 AS ( c1 VARCHAR , VARCHAR ) RETURNS VARCHAR -> c1",
            pointer: "/0/create_object/signature/1/name",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a body policy keeps its return type",
            sql: "CREATE OR ALTER MASKING POLICY p1 AS ( c1 VARCHAR ) RETURNS VARCHAR -> c1",
            pointer: "/0/create_object/returns/data_type",
            expected_value: json!("var_char"),
        },
        ProjectionTestCase {
            description: "a streamlit keeps FROM before its location",
            sql: "CREATE STREAMLIT v1 FROM '@d1.s1.st1'",
            pointer: "/0/create_object/source",
            expected_value: json!("FROM"),
        },
        ProjectionTestCase {
            description: "DEFINE is recorded as DEFINE",
            sql: "DEFINE NETWORK POLICY v1",
            pointer: "/0/create_object/define",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "DEFINE is not CREATE OR ALTER",
            sql: "DEFINE NETWORK POLICY v1",
            pointer: "/0/create_object/or_alter",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "CREATE OR ALTER is not DEFINE",
            sql: "CREATE OR ALTER NETWORK POLICY v1",
            pointer: "/0/create_object/define",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "DEFINE TAG is recorded as DEFINE",
            sql: "DEFINE TAG d1.s1.v1",
            pointer: "/0/create_object/define",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "a stage's WITH TAG records the WITH",
            sql: "CREATE STAGE v1 WITH TAG ( v1 = 'm' )",
            pointer: "/0/create_object/properties/0/with",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "a stage's TAG without WITH records no WITH",
            sql: "CREATE STAGE v1 TAG ( v1 = 'm' )",
            pointer: "/0/create_object/properties/0/with",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a role's WITH TAG records the WITH",
            sql: "CREATE ROLE v1 WITH TAG ( v1 = 'm' )",
            pointer: "/0/create_object/properties/0/with",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "TEMP stays TEMP",
            sql: "CREATE TEMP FILE FORMAT v1",
            pointer: "/0/create_object/modifier",
            expected_value: json!("TEMP"),
        },
        ProjectionTestCase {
            description: "TEMPORARY stays TEMPORARY",
            sql: "CREATE LOCAL TEMPORARY STAGE v1",
            pointer: "/0/create_object/modifier",
            expected_value: json!("LOCAL TEMPORARY"),
        },
        ProjectionTestCase {
            description: "an agent is a create-object tree with its source",
            sql: "CREATE AGENT v1 COPY GRANTS FROM SPECIFICATION $$m: 1 $$",
            pointer: "/0/create_object/source",
            expected_value: json!("FROM SPECIFICATION"),
        },
        ProjectionTestCase {
            description: "an agent keeps its modifier",
            sql: "CREATE SECURE AGENT v1",
            pointer: "/0/create_object/modifier",
            expected_value: json!("SECURE"),
        },
        ProjectionTestCase {
            description: "a pipe's COPY body is a statement",
            sql: "CREATE PIPE v1 AS COPY INTO t1 FROM @st1",
            pointer: "/0/create_object/body/copy/this/table/name/name",
            expected_value: json!("t1"),
        },
        ProjectionTestCase {
            description: "a scoped temporary table without PROCEDURE keeps TEMP",
            sql: "CREATE SCOPED TEMP TABLE v1 ( v1 INT )",
            pointer: "/0/create_object/modifier",
            expected_value: json!("SCOPED TEMP"),
        },
        ProjectionTestCase {
            description: "a read-only temporary clone keeps its temporary words as its modifier",
            sql: "CREATE OR REPLACE LOCAL TEMP READ ONLY TABLE v1 CLONE v2 COPY GRANTS",
            pointer: "/0/create_object/modifier",
            expected_value: json!("LOCAL TEMP"),
        },
        ProjectionTestCase {
            description: "a read-only temporary clone keeps READ ONLY as a property",
            sql: "CREATE OR REPLACE LOCAL TEMP READ ONLY TABLE v1 CLONE v2 COPY GRANTS",
            pointer: "/0/create_object/properties/0/kind",
            expected_value: json!("READ ONLY"),
        },
        ProjectionTestCase {
            description: "a volatile table clone keeps VOLATILE (recorded success)",
            sql: "CREATE VOLATILE TABLE v1 CLONE v1 ;",
            pointer: "/0/create_table/temporary_spelling",
            expected_value: json!("VOLATILE"),
        },
        ProjectionTestCase {
            description: "a global temporary table keeps GLOBAL TEMPORARY",
            sql: "CREATE GLOBAL TEMPORARY TABLE t1 ( c1 INT ) ;",
            pointer: "/0/create_table/temporary_spelling",
            expected_value: json!("GLOBAL TEMPORARY"),
        },
        ProjectionTestCase {
            description: "a TEMP table keeps TEMP",
            sql: "CREATE TEMP TABLE v1 CLONE v1 ;",
            pointer: "/0/create_table/temporary_spelling",
            expected_value: json!("TEMP"),
        },
        ProjectionTestCase {
            description: "a TEMPORARY table needs no spelling",
            sql: "CREATE TEMPORARY TABLE t1 ( c1 INT ) ;",
            pointer: "/0/create_table/temporary_spelling",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a function's COPY = ( GRANTS ) keeps GRANTS as a keyword",
            sql: "CREATE FUNCTION v1 ( ) RETURNS INT LANGUAGE SCALA RUNTIME_VERSION = '2.12' COPY = ( GRANTS ) HANDLER = 'm' AS 'm' ;",
            pointer: "/0/create_function/snowflake_properties/0/value/tuple/expressions/0/var/this",
            expected_value: json!("GRANTS"),
        },
        ProjectionTestCase {
            description: "a storage location's option key is a key, not a table",
            sql: "ALTER EXTERNAL VOLUME v1 ADD STORAGE_LOCATION = ( NAME = 'm' STORAGE_PROVIDER = 'S3' ENCRYPTION = ( TYPE = 'AWS_SSE_S3' ) ) ;",
            pointer: "/0/alter_object/operands/0/tuple/expressions/0/property_e_q/left/identifier/name",
            expected_value: json!("NAME"),
        },
        ProjectionTestCase {
            description: "an altered column keeps a written COLUMN",
            sql: "ALTER TABLE v1 ALTER COLUMN v1 SET NOT NULL ;",
            pointer: "/0/alter_table/actions/0/AlterColumn/column_keyword",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "an altered column without COLUMN records none",
            sql: "ALTER TABLE v1 ALTER v1 NOT NULL ;",
            pointer: "/0/alter_table/actions/0/AlterColumn/column_keyword",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "SET NOT NULL keeps its SET",
            sql: "ALTER TABLE v1 ALTER COLUMN v1 SET NOT NULL ;",
            pointer: "/0/alter_table/actions/0/AlterColumn/action_words",
            expected_value: json!("SET"),
        },
        ProjectionTestCase {
            description: "NOT NULL without SET records no words",
            sql: "ALTER TABLE v1 ALTER v1 NOT NULL ;",
            pointer: "/0/alter_table/actions/0/AlterColumn/action_words",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "SET DATA TYPE keeps all three words",
            sql: "ALTER TABLE v1 ALTER COLUMN v1 SET DATA TYPE INT ;",
            pointer: "/0/alter_table/actions/0/AlterColumn/action_words",
            expected_value: json!("SET DATA TYPE"),
        },
        ProjectionTestCase {
            description: "TYPE alone keeps TYPE",
            sql: "ALTER TABLE v1 ALTER COLUMN v1 TYPE INT ;",
            pointer: "/0/alter_table/actions/0/AlterColumn/action_words",
            expected_value: json!("TYPE"),
        },
        ProjectionTestCase {
            description: "a bare data type records no words",
            sql: "ALTER TABLE v1 ALTER COLUMN v1 INT ;",
            pointer: "/0/alter_table/actions/0/AlterColumn/action_words",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a TEMP function keeps TEMP",
            sql: "CREATE TEMP FUNCTION v1 ( ) RETURNS INT AS '1' ;",
            pointer: "/0/create_function/temporary_spelling",
            expected_value: json!("TEMP"),
        },
        ProjectionTestCase {
            description: "a TEMP SECURE AGGREGATE function keeps TEMP past SECURE and AGGREGATE",
            sql: "CREATE OR REPLACE TEMP SECURE AGGREGATE FUNCTION v1 ( v1 INT ) RETURNS INT LANGUAGE PYTHON RUNTIME_VERSION = '3.10' HANDLER = 'm' AS 'm'",
            pointer: "/0/create_function/temporary_spelling",
            expected_value: json!("TEMP"),
        },
        ProjectionTestCase {
            description: "a TEMPORARY function needs no spelling",
            sql: "CREATE TEMPORARY SECURE FUNCTION v1 ( ) RETURNS INT AS '1' ;",
            pointer: "/0/create_function/temporary_spelling",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a function that is not temporary has no spelling",
            sql: "CREATE SECURE FUNCTION v1 ( ) RETURNS INT AS '1' ;",
            pointer: "/0/create_function/temporary_spelling",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a TEMP procedure keeps TEMP",
            sql: "CREATE OR REPLACE TEMP PROCEDURE v1 ( ) RETURNS INT LANGUAGE SQL AS 'm' ;",
            pointer: "/0/create_procedure/temporary_spelling",
            expected_value: json!("TEMP"),
        },
        ProjectionTestCase {
            description: "a TEMPORARY procedure needs no spelling",
            sql: "CREATE TEMPORARY PROCEDURE v1 ( ) RETURNS INT LANGUAGE SQL AS 'm' ;",
            pointer: "/0/create_procedure/temporary_spelling",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a procedure that is not temporary has no spelling",
            sql: "CREATE PROCEDURE v1 ( ) RETURNS INT LANGUAGE SQL AS 'm' ;",
            pointer: "/0/create_procedure/temporary_spelling",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a documented OVERLAP_POLICY value is a keyword",
            sql: "ALTER TASK v1 SET OVERLAP_POLICY = NO_OVERLAP ;",
            pointer: "/0/alter_object/properties/0/value/var/this",
            expected_value: json!("NO_OVERLAP"),
        },
        ProjectionTestCase {
            description: "an undocumented OVERLAP_POLICY word stays a name",
            sql: "ALTER TASK v1 SET OVERLAP_POLICY = m1 ;",
            pointer: "/0/alter_object/properties/0/value/table/name/name",
            expected_value: json!("m1"),
        },
        ProjectionTestCase {
            description: "a task's OVERLAP_POLICY value is a keyword",
            sql: "CREATE TASK v1 OVERLAP_POLICY = ALLOW_ALL_OVERLAP AS SELECT 1 ;",
            pointer: "/0/create_task/task_properties/0/value/var/this",
            expected_value: json!("ALLOW_ALL_OVERLAP"),
        },
        ProjectionTestCase {
            description: "a stage's file format option value is a keyword",
            sql: "ALTER STAGE v1 SET FILE_FORMAT = ( TYPE = CSV RECORD_DELIMITER = NONE ) ;",
            pointer: "/0/alter_object/properties/0/value/tuple/expressions/1/property_e_q/right/var/this",
            expected_value: json!("NONE"),
        },
        ProjectionTestCase {
            description: "a stage's FORMAT_NAME stays a name",
            sql: "ALTER STAGE v1 SET FILE_FORMAT = ( FORMAT_NAME = f1 ) ;",
            pointer: "/0/alter_object/properties/0/value/tuple/expressions/0/property_e_q/right/table/name/name",
            expected_value: json!("f1"),
        },
        ProjectionTestCase {
            description: "a created stage's file format TYPE is a keyword",
            sql: "CREATE STAGE v1 FILE_FORMAT = ( TYPE = JSON ) ;",
            pointer: "/0/create_object/properties/0/value/tuple/expressions/0/eq/right/var/this",
            expected_value: json!("JSON"),
        },
        ProjectionTestCase {
            description: "a file format's TYPE is a keyword",
            sql: "CREATE FILE FORMAT v1 TYPE = CSV ;",
            pointer: "/0/create_object/properties/0/value/var/this",
            expected_value: json!("CSV"),
        },
        ProjectionTestCase {
            description: "a dynamic table's TARGET_LAG = DOWNSTREAM is a keyword",
            sql: "ALTER DYNAMIC TABLE v1 SET TARGET_LAG = DOWNSTREAM ;",
            pointer: "/0/alter_object/properties/0/value/var/this",
            expected_value: json!("DOWNSTREAM"),
        },
        ProjectionTestCase {
            description: "a cortex search service's REFRESH_MODE is a keyword",
            sql: "CREATE CORTEX SEARCH SERVICE v1 ON v1 WAREHOUSE = v1 TARGET_LAG = '1 hour' REFRESH_MODE = FULL AS SELECT 1 ;",
            pointer: "/0/create_object/properties/3/value/var/this",
            expected_value: json!("FULL"),
        },
        ProjectionTestCase {
            description: "a class instance keeps its class's omitted schema as null",
            sql: "CREATE SNOWFLAKE . . BUDGET v1 ( )",
            pointer: "/0/create_object/class/schema_omitted",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "a class instance keeps its class's name",
            sql: "CREATE SNOWFLAKE . ML . FORECAST v1 ( 'm' )",
            pointer: "/0/create_object/class/name/name",
            expected_value: json!("FORECAST"),
        },
        ProjectionTestCase {
            description: "an ALTER of a class instance keeps its class",
            sql: "ALTER SNOWFLAKE . . CLASSIFICATION v1 SET TAG v1 = 'm'",
            pointer: "/0/alter_object/class/schema_omitted",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "an aggregate function records AGGREGATE",
            sql: "CREATE SECURE AGGREGATE FUNCTION v1 ( v1 INT ) RETURNS INT LANGUAGE PYTHON RUNTIME_VERSION = '3.10' HANDLER = 'm' AS 'm'",
            pointer: "/0/create_function/aggregate",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "a sequence comment written as a name keeps the name",
            sql: "CREATE SEQUENCE v1 COMMENT = m1",
            pointer: "/0/create_sequence/comment_name/name",
            expected_value: json!("m1"),
        },
        ProjectionTestCase {
            description: "a sequence start outside 64 bits keeps its text",
            sql: "CREATE SEQUENCE v1 START -9223372036854775809",
            pointer: "/0/create_sequence/start_text",
            expected_value: json!("-9223372036854775809"),
        },
        ProjectionTestCase {
            description: "an external table property after WITH records the WITH",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 INT AS 1 ) WITH LOCATION = @s1 FILE_FORMAT = ( FORMAT_NAME = 'm' )",
            pointer: "/0/create_object/properties/0/with",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "an external table column keeps RELY after its constraint",
            sql: "CREATE EXTERNAL TABLE v1 ( v1 INT AS 1 UNIQUE RELY ) LOCATION = @s1 FILE_FORMAT = ( FORMAT_NAME = 'm' )",
            pointer: "/0/create_object/operands/0/tuple/expressions/0/column_def/constraint_modifiers/0/1/rely",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "channels shown in a pipe name the pipe container",
            sql: "SHOW CHANNELS IN PIPE v1",
            pointer: "/0/show/scope_kind",
            expected_value: json!("PIPE"),
        },
        ProjectionTestCase {
            description: "a model named monitor copied from a model keeps its FROM MODEL source",
            sql: "CREATE MODEL monitor FROM MODEL m2",
            pointer: "/0/create_object/source",
            expected_value: json!("FROM MODEL"),
        },
        ProjectionTestCase {
            description: "an experiment keeps FROM in its specification source (recorded runtime error)",
            sql: "CREATE EXPERIMENT v1 FROM SPECIFICATION $$m1 $$ ;",
            pointer: "/0/create_object/source",
            expected_value: json!("FROM SPECIFICATION"),
        },
        ProjectionTestCase {
            description: "a dropped account keeps its grace period",
            sql: "DROP ACCOUNT v1 GRACE_PERIOD_IN_DAYS = 3",
            pointer: "/0/drop_object/properties/0/value/literal/value",
            expected_value: json!("3"),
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
fn given_a_snowflake_create_without_a_complete_kind_when_parsing_then_it_is_refused() {
    let test_cases = [
        AcceptanceTestCase {
            description: "an account needs its kind (recorded syntax error)",
            sql: "CREATE v1 ADMIN_NAME = 'm' ADMIN_PASSWORD = 'm' EMAIL = 'm' EDITION = STANDARD ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "an application needs its source (recorded syntax error)",
            sql: "CREATE APPLICATION v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "CREATE OR ALTER of an application needs its source (recorded syntax error)",
            sql: "CREATE OR ALTER APPLICATION v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a lone name is no statement (recorded syntax error)",
            sql: "CREATE v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a profile is an organization profile (recorded syntax error)",
            sql: "CREATE PROFILE v1 AS 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a profile from a stage is an organization profile (recorded syntax error)",
            sql: "CREATE PROFILE v1 FROM @d1.s1.st1/p1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a bare profile is an organization profile (recorded syntax error)",
            sql: "CREATE PROFILE v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "PACKAGES needs POLICY (recorded syntax error)",
            sql: "CREATE PACKAGES v1 LANGUAGE PYTHON ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "POLICY needs its kind (recorded syntax error)",
            sql: "CREATE POLICY v1 LANGUAGE PYTHON ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "CREATE OR ALTER of a lone name (recorded syntax error)",
            sql: "CREATE OR ALTER v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "CREATE OR ALTER of a secret needs its kind (recorded syntax error)",
            sql: "CREATE OR ALTER v1 TYPE = CLOUD_PROVIDER_TOKEN API_AUTHENTICATION = 'm' ENABLED = TRUE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a cloud provider token secret needs its kind (recorded syntax error)",
            sql: "CREATE v1 TYPE = CLOUD_PROVIDER_TOKEN API_AUTHENTICATION = 'm' ENABLED = TRUE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a generic string secret needs its kind (recorded syntax error)",
            sql: "CREATE v1 TYPE = GENERIC_STRING SECRET_STRING = 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "an OAuth secret needs its kind (recorded syntax error)",
            sql: "CREATE v1 TYPE = OAUTH2 API_AUTHENTICATION = v1 OAUTH_SCOPES = ( 'm' ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "an OAuth refresh token secret needs its kind (recorded syntax error)",
            sql: "CREATE v1 TYPE = OAUTH2 OAUTH_REFRESH_TOKEN = 'm' OAUTH_REFRESH_TOKEN_EXPIRY_TIME = 'm' API_AUTHENTICATION = v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a password secret needs its kind (recorded syntax error)",
            sql: "CREATE v1 TYPE = PASSWORD USERNAME = 'm' PASSWORD = 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a symmetric key secret needs its kind (recorded syntax error)",
            sql: "CREATE v1 TYPE = SYMMETRIC_KEY ALGORITHM = GENERIC ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a workload identity secret needs its kind (recorded syntax error)",
            sql: "CREATE v1 TYPE = WORKLOAD_IDENTITY_FEDERATION ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "an application from a package is kept",
            sql: "CREATE APPLICATION v1 FROM APPLICATION PACKAGE p1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "an organization profile is kept",
            sql: "CREATE ORGANIZATION PROFILE v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "an organization named v1 takes properties (recorded semantic error)",
            sql: "CREATE ORGANIZATION v1 ADMIN_NAME = 'm' ADMIN_PASSWORD = 'm' EMAIL = 'm' EDITION = ENTERPRISE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "an organization named ACCOUNT takes properties (recorded semantic error)",
            sql: "CREATE ORGANIZATION ACCOUNT ADMIN_NAME = 'm' ADMIN_PASSWORD = 'm' EMAIL = 'm' EDITION = ENTERPRISE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "an organization named ACCOUNT reads v1 as a property (recorded semantic error)",
            sql: "CREATE ORGANIZATION ACCOUNT v1 = 'm' ADMIN_PASSWORD = 'm' EMAIL = 'm' EDITION = ENTERPRISE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "an organization named v1 alone (recorded semantic error)",
            sql: "CREATE ORGANIZATION v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "an organization named PROFILE alone (recorded semantic error)",
            sql: "CREATE ORGANIZATION PROFILE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "an organization named USER alone (recorded semantic error)",
            sql: "CREATE ORGANIZATION USER ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a reserved word is no organization profile name (recorded syntax error)",
            sql: "CREATE ORGANIZATION PROFILE SELECT ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a reserved word is no organization account name (recorded syntax error)",
            sql: "CREATE ORGANIZATION ACCOUNT SELECT ADMIN_NAME = 'm' ADMIN_PASSWORD = 'm' EMAIL = 'm' EDITION = ENTERPRISE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a nameless organization profile has no AS (recorded syntax error)",
            sql: "CREATE ORGANIZATION PROFILE AS 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "an organization named v1 takes no AS (recorded syntax error)",
            sql: "CREATE ORGANIZATION v1 AS 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a packages policy is kept",
            sql: "CREATE PACKAGES POLICY v1 LANGUAGE PYTHON ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a secret with its kind is kept",
            sql: "CREATE SECRET v1 TYPE = PASSWORD USERNAME = 'm' PASSWORD = 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            accepted(test_case.sql, test_case.dialect),
            test_case.expected_accepted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_snowflake_class_instance_commands_when_parsing_then_their_grammar_is_checked() {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "a forecast with named arguments, tags and a comment (recorded OK)",
            sql: "CREATE OR REPLACE SNOWFLAKE . ML . FORECAST IF NOT EXISTS v1 ( INPUT_DATA => SYSTEM$REFERENCE ( 'VIEW' , 'v1' ) , TIMESTAMP_COLNAME => 'm' , TARGET_COLNAME => 'm' ) WITH TAG ( v1 = 'm' , v1 = 'm' ) COMMENT = 'm' ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a forecast with positional arguments (recorded OK)",
            sql: "CREATE SNOWFLAKE . ML . FORECAST v1 ( 'm' , 'm' , 'm' , 'm' ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a budget in the default schema with no arguments and a bare comment (recorded OK)",
            sql: "CREATE SNOWFLAKE . . BUDGET v1 ( ) WITH COMMENT = m1 ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a class that is not a class (recorded errno 1003)",
            sql: "CREATE SNOWFLAKE . ML . v1 ( 'm' ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a class with no SNOWFLAKE database (recorded errno 1003)",
            sql: "CREATE . ML . FORECAST v1 ( 'm' ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a named argument with no value (recorded errno 1003)",
            sql: "CREATE SNOWFLAKE . ML . CLASSIFICATION v1 ( INPUT_DATA => , TARGET_COLNAME => 'm' ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "an empty positional argument (recorded errno 1003)",
            sql: "CREATE SNOWFLAKE . ML . FORECAST v1 ( 'm' , 'm' , 'm' , ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "IF EXISTS on CREATE (recorded errno 1003)",
            sql: "CREATE SNOWFLAKE . CORE . BUDGET IF EXISTS v1 ( ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a tag list without TAG (recorded errno 1003)",
            sql: "CREATE SNOWFLAKE . CORE . BUDGET v1 ( ) ( v1 = 'm' ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a property set without TAG (recorded OK)",
            sql: "ALTER SNOWFLAKE . CORE . BUDGET IF EXISTS v1 SET v1 = 'm' ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "UNSET TAG with no tag names unsets a property named TAG (recorded OK)",
            sql: "ALTER SNOWFLAKE . ML . CLASSIFICATION v1 UNSET TAG ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a rename to a quoted reserved word (recorded OK)",
            sql: "ALTER SNOWFLAKE . CORE . BUDGET v1 RENAME TO \"SELECT\" ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "an ALTER missing the instance's name (recorded errno 1003)",
            sql: "ALTER SNOWFLAKE . CORE . BUDGET SET COMMENT = 'm' ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "SET with no property (recorded errno 1003)",
            sql: "ALTER SNOWFLAKE . CORE . BUDGET v1 SET = 'm' ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a drop in the default schema (recorded OK)",
            sql: "DROP SNOWFLAKE . . BUDGET IF EXISTS v1 ;",
            expected_kind: Some("drop_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a drop missing the instance's name (recorded errno 1003)",
            sql: "DROP SNOWFLAKE . ML . FORECAST ;",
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
fn given_a_snowflake_create_or_alter_kept_as_text_when_parsing_then_its_head_and_option_lists_are_checked(
) {
    let test_cases = [
        SnowflakeVerdictTestCase {
            description: "a warehouse named IF before its action (recorded OK)",
            sql: "ALTER WAREHOUSE IF SUSPEND ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "RESUME IF SUSPENDED after IF EXISTS (recorded OK)",
            sql: "ALTER WAREHOUSE IF EXISTS v1 RESUME IF SUSPENDED ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "the current warehouse with no name (recorded OK)",
            sql: "ALTER WAREHOUSE ABORT ALL QUERIES ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "START, a reserved keyword, as the action (recorded OK)",
            sql: "ALTER OPENFLOW CONNECTOR v1 START ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a reserved keyword written against a stage path (recorded OK)",
            sql: "CREATE MODEL v1 FROM @%SELECT ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a property before the body (recorded OK)",
            sql: "CREATE PIPE v1 INTEGRATION = m1 AS COPY INTO t1 FROM @s1 ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "an unreserved operand word as the whole name",
            sql: "CREATE TAG version ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "an unreserved operand word as the last part of a name",
            sql: "CREATE DATASET s1.policy ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "an unreserved operand word as a value",
            sql: "ALTER WAREHOUSE v1 SET RESOURCE_MONITOR = token ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "an unreserved operand word as a new name",
            sql: "ALTER ROLE v1 RENAME TO template ;",
            expected_kind: Some("alter_object"),
        },
        SnowflakeVerdictTestCase {
            description: "an alert condition comparing with a quantified subquery",
            sql: "CREATE ALERT v1 WAREHOUSE = v1 SCHEDULE = '1 minute' IF ( EXISTS ( SELECT 1 FROM t1 WHERE c1 = ANY ( SELECT c1 FROM t2 ) ) ) THEN CALL p1 ( ) ;",
            expected_kind: Some("create_object"),
        },
        SnowflakeVerdictTestCase {
            description: "a property with no value (recorded errno 1003)",
            sql: "CREATE WAREHOUSE v1 COMMENT = ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a property with no value on CREATE TAG (recorded errno 1003)",
            sql: "CREATE TAG v1 COMMENT = ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "an unclosed tag list (recorded errno 1003)",
            sql: "CREATE COMPUTE POOL v1 MIN_NODES = 1 MAX_NODES = 1 INSTANCE_FAMILY = v1 TAG ( v1 = 'm' ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a string as a tag name (recorded errno 1003)",
            sql: "CREATE ALERT v1 FROM TEMPLATE v1 TAG ( 'v1' = 'm' ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "IF without EXISTS before a name (recorded errno 1003)",
            sql: "ALTER OPENFLOW RUNTIME IF v1 RESUME ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "IF EXISTS on CREATE (recorded errno 1003)",
            sql: "CREATE COMPUTE POOL IF EXISTS v1 MIN_NODES = 1 MAX_NODES = 1 INSTANCE_FAMILY = v1 ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "an action word taken as the name, with no action after it (recorded errno 1003)",
            sql: "ALTER POSTGRES INSTANCE SUSPEND ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a word that is not an action after the name (recorded errno 1003)",
            sql: "ALTER WAREHOUSE v1 TAG v1 ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "RENAME without TO (recorded errno 1003)",
            sql: "ALTER WAREHOUSE v1 RENAME v1 ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "AS with no body (recorded errno 1003)",
            sql: "CREATE OR ALTER PIPE v1 AS ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a body where a value belongs (recorded errno 1003)",
            sql: "CREATE ALERT v1 COMMENT = IF ( EXISTS ( SELECT 1 ) ) THEN SELECT 1 ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a reserved keyword as a value (recorded errno 1003)",
            sql: "CREATE OR ALTER WAREHOUSE v1 RESOURCE_MONITOR = SELECT ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a reserved keyword as a list item (recorded errno 1003)",
            sql: "ALTER WAREHOUSE v1 ADD TABLES ( SELECT ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a reserved keyword as the last name (recorded errno 1003)",
            sql: "CREATE SNAPSHOT SET v1 FOR SCHEMA SELECT ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a reserved keyword as a property name (recorded errno 1003)",
            sql: "ALTER OPENFLOW DATA PLANE INTEGRATION v1 SET = 'd1.s1.t1' ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a value assigned a value (recorded errno 1003)",
            sql: "CREATE EXTERNAL VOLUME v1 STORAGE_LOCATIONS = ( ( NAME = 'm' = 'GCS' STORAGE_BASE_URL = 'gcs://b1/p1/' ) ) ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a kind missing its second word (recorded errno 1003)",
            sql: "ALTER OPENFLOW v1 SUSPEND ;",
            expected_kind: None,
        },
        SnowflakeVerdictTestCase {
            description: "a kind word with no operand at the end (recorded errno 1003)",
            sql: "CREATE BACKUP SET v1 FOR TABLE ;",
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

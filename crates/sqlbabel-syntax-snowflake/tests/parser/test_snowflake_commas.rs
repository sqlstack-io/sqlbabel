use serde_json::json;

use sqlbabel_syntax::Dialect;

use sqlbabel_syntax::CallMode;

use crate::helpers::{accepted, statement_at, statements};
use crate::test_types::{AcceptanceTestCase, ProjectionTestCase};

#[test]
fn given_statement_end_and_clause_commas_when_parsing_then_acceptance_matches_snowflake() {
    let test_cases = [
        AcceptanceTestCase {
            description: "Snowflake refuses a comma ending a derived table's column list (recorded errno 1003)",
            sql: "SELECT 1 / IFF ( ( SELECT HASH_AGG ( * ) FROM ( VALUES ( 1 , 2 ) , ( 4 , 8 ) ) AS v ( a , b ) ) = HASH_AGG ( * ) , 1 , 0 ) FROM ( VALUES ( 1 , 2 ) , ( 4 , 8 ) ) AS v ( a , b , ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses a comma after a derived table's only column alias (recorded errno 1003)",
            sql: "SELECT 1 / IFF ( ( SELECT HASH_AGG ( * ) FROM ( VALUES ( 1 ) , ( 2 ) , ( 4 ) ) AS v ( a ) ) = HASH_AGG ( * ) , 1 , 0 ) FROM ( VALUES ( 1 ) , ( 2 ) , ( 4 ) ) AS v ( a , ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses a comma ending a table's column aliases (recorded errno 1003)",
            sql: "SELECT 1 FROM t1 AS v1 ( v1 , ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake parses a table's column aliases without the comma (recorded errno 2003, t1 does not exist)",
            sql: "SELECT 1 FROM t1 AS v1 ( v1 ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "DuckDB reads a comma ending a table's column aliases, so only Snowflake refuses it",
            sql: "SELECT 1 FROM t1 AS v1 ( v1 , ) ;",
            dialect: Dialect::DuckDB,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "CREATE MAINTENANCE POLICY v1 SCHEDULE = m1 , ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "ALTER ORGANIZATION SET RESOURCE_MONITOR = v1 , ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "CREATE OR REPLACE TEMPORARY TABLE t1 ( c1 IPADDRESS ) , ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "CREATE NETWORK RULE v1 TYPE = IPV4 VALUE_LIST = ( ) , ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "CREATE TASK v1 CONFIG = m1 , AS SELECT 1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "ALTER INGRESS POLICY v1 SET COMMENT = 'm' , AS $$$$ ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "MERGE INTO v1 USING t2 ON v1.c1 = t2.c1 WHEN MATCHED THEN UPDATE SET , v1 = 1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "ALTER STREAMLIT IF EXISTS v1 SET ROOT_LOCATION = 'm' , MAIN_FILE = 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "CREATE OR ALTER BACKUP POLICY v1 WITH RETENTION LOCK , EXPIRE_AFTER_DAYS = 0 COMMENT = 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "CREATE PACKAGES POLICY v1 LANGUAGE PYTHON , COMMENT = m1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "the control without the comma parses, as Snowflake accepted it",
            sql: "CREATE PACKAGES POLICY v1 LANGUAGE PYTHON COMMENT = m1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "SELECT 1 FROM t1 PIVOT ( SUM ( v1 ) FOR c1 IN ( , 1 ) ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "SELECT 1 FROM t1 UNPIVOT ( c1 FOR v1 IN ( , v1 ) ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "Snowflake refuses it (recorded errno 1003)",
            sql: "SELECT 1 FROM t1 GROUP BY 1 ROLLUP ( 1 ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "the control without the comma parses",
            sql: "SELECT 1 FROM t1 PIVOT ( SUM ( v1 ) FOR c1 IN ( 1 ) ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "the control without the comma parses",
            sql: "SELECT 1 FROM t1 UNPIVOT ( c1 FOR v1 IN ( v1 ) ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "the control without the comma parses",
            sql: "SELECT 1 FROM t1 GROUP BY 1 , ROLLUP ( 1 ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "the control without the comma parses",
            sql: "SELECT 1 FROM t1 GROUP BY ROLLUP ( 1 ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "the control without the comma parses",
            sql: "CREATE MAINTENANCE POLICY v1 SCHEDULE = m1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "the control without the comma parses",
            sql: "CREATE TASK v1 CONFIG = m1 AS SELECT 1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "the control without the comma parses",
            sql: "MERGE INTO v1 USING t2 ON v1.c1 = t2.c1 WHEN MATCHED THEN UPDATE SET v1 = 1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "the control without the comma parses",
            sql: "ALTER STREAMLIT IF EXISTS v1 SET ROOT_LOCATION = 'm' MAIN_FILE = 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "the control without the comma parses",
            sql: "CREATE OR ALTER BACKUP POLICY v1 WITH RETENTION LOCK EXPIRE_AFTER_DAYS = 0 COMMENT = 'm' ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "Snowflake reads a comma after the last FROM item",
            sql: "SELECT a FROM ( VALUES ( 1 ) , ( 2 ) , ( 4 ) ) AS v ( a ) , ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "Snowflake reads a comma after the last FROM item",
            sql: "SELECT a FROM ( VALUES ( 1 ) , ( 2 ) , ( 4 ) ) AS v ( a ) , WHERE a > 1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a comma after the last select-list item, which the SELECT page allows",
            sql: "SELECT 1 , ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a comma after a joined FROM item ends the list (recorded success)",
            sql: "SELECT a FROM ( VALUES ( 1 ) ) AS v ( a ) JOIN ( VALUES ( 1 ) ) AS w ( b ) ON a = b , ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a comma after a joined item ends a subquery FROM list",
            sql: "SELECT * FROM ( SELECT 1 FROM t1 JOIN t2 USING ( a ) , ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "Snowflake reads a comma after MAIN_FILE, though not after ROOT_LOCATION",
            sql: "ALTER STREAMLIT IF EXISTS v1 SET MAIN_FILE = 'm' , QUERY_WAREHOUSE = v1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            accepted(test_case.sql, test_case.dialect),
            test_case.expected_accepted,
            "{}: {}",
            test_case.description,
            test_case.sql
        );
    }
}

#[test]
fn given_a_comma_after_the_last_select_or_from_item_when_parsing_then_snowflake_accepts_it() {
    let test_cases = [
        AcceptanceTestCase {
            description: "Snowflake reads a comma after the last FROM item",
            sql: "SELECT a FROM ( VALUES ( 1 ) , ( 2 ) , ( 4 ) ) AS v ( a ) , ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "Snowflake reads a comma after the last FROM item",
            sql: "SELECT a FROM ( VALUES ( 1 ) , ( 2 ) , ( 4 ) ) AS v ( a ) , WHERE a > 1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a comma after the last select-list item, which the SELECT page allows",
            sql: "SELECT 1 , ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a comma after a joined FROM item ends the list",
            sql: "SELECT a FROM ( VALUES ( 1 ) ) AS v ( a ) JOIN ( VALUES ( 1 ) ) AS w ( b ) ON a = b , ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a comma after a joined item ends a subquery FROM list",
            sql: "SELECT * FROM ( SELECT 1 FROM t1 JOIN t2 USING ( a ) , ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "a keyword the comma's next item may be is still read as a joined table",
            sql: "SELECT * FROM t1 JOIN t2 ON TRUE , cluster ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            accepted(test_case.sql, test_case.dialect),
            test_case.expected_accepted,
            "{}: {}",
            test_case.description,
            test_case.sql
        );
    }
}

#[test]
fn given_a_comma_ending_an_unrecorded_list_when_parsing_then_snowflake_still_refuses_it() {
    let test_cases = [
        AcceptanceTestCase {
            description: "a parenthesized FROM source",
            sql: "SELECT * FROM ( t1 , ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a parenthesized FROM source with a join",
            sql: "SELECT * FROM ( t1 JOIN t2 ON TRUE , ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a parenthesized query followed by a join",
            sql: "SELECT * FROM ( ( SELECT 1 ) JOIN t2 ON TRUE , ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "an aliased DELETE target",
            sql: "DELETE FROM t1 x , WHERE TRUE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a joined DELETE USING item",
            sql: "DELETE FROM t1 USING t2 JOIN t3 ON TRUE , WHERE TRUE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a comma after a deferred join condition that does not end the list",
            sql: "SELECT 1 FROM t1 JOIN t2 JOIN t3 ON TRUE ON TRUE , LIMIT 1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            accepted(test_case.sql, test_case.dialect),
            test_case.expected_accepted,
            "{}: {}",
            test_case.description,
            test_case.sql
        );
    }
}

#[test]
fn given_a_comma_snowflake_keeps_when_parsing_postgresql_then_the_tree_is_unchanged() {
    let test_cases = [
        ProjectionTestCase {
            description: "a comma after the last FROM item",
            sql: "SELECT * FROM t1 , WHERE TRUE ;",
            pointer: "/0/select/from/trailing_comma",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a comma between two sequence options",
            sql: "CREATE SEQUENCE s1 START 1 , INCREMENT 1 ;",
            pointer: "/0/create_sequence/property_order/1",
            expected_value: json!("Increment"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            statements(test_case.sql, Dialect::PostgreSQL, CallMode::Faithful)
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
fn given_a_comma_between_properties_snowflake_accepts_when_parsing_then_the_tree_keeps_it() {
    let test_cases = [
        ProjectionTestCase {
            description: "a comma between two SET properties stays in the tree",
            sql: "ALTER MAINTENANCE POLICY IF EXISTS v1 SET SCHEDULE = '60 MINUTE' , COMMENT = 'm' ;",
            pointer: "/0/alter_object/properties/0/comma",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the control without the comma has none",
            sql: "ALTER MAINTENANCE POLICY IF EXISTS v1 SET SCHEDULE = '60 MINUTE' COMMENT = 'm' ;",
            pointer: "/0/alter_object/properties/0/comma",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a comma between two CREATE properties stays in the tree",
            sql: "CREATE SECRET v1 TYPE = GENERIC_STRING , SECRET_STRING = m1 ;",
            pointer: "/0/create_object/properties/0/comma",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "a comma between two sequence options stays in the written order",
            sql: "CREATE OR ALTER SEQUENCE v1 WITH START WITH = 1 , INCREMENT BY = 1 ORDER COMMENT = 'm' ;",
            pointer: "/0/create_sequence/property_order/1",
            expected_value: json!("Comma"),
        },
        ProjectionTestCase {
            description: "the control without the comma has the next option there",
            sql: "CREATE OR ALTER SEQUENCE v1 WITH START WITH = 1 INCREMENT BY = 1 ORDER COMMENT = 'm' ;",
            pointer: "/0/create_sequence/property_order/1",
            expected_value: json!("Increment"),
        },
        ProjectionTestCase {
            description: "a comma between SEMANTIC_VIEW clauses stays in the tree",
            sql: "SELECT * FROM SEMANTIC_VIEW ( sv1 METRICS m1 , FACTS f1 ) ;",
            pointer: "/0/select/from/expressions/0/semantic_view/trailing_commas",
            expected_value: json!(["METRICS"]),
        },
        ProjectionTestCase {
            description: "the control without the comma records none",
            sql: "SELECT * FROM SEMANTIC_VIEW ( sv1 METRICS m1 FACTS f1 ) ;",
            pointer: "/0/select/from/expressions/0/semantic_view/trailing_commas",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a comma between a stage property and WITH TAG stays in the tree",
            sql: "CREATE STAGE v1 COMMENT = 'm' , WITH TAG ( t1 = 'v' ) ;",
            pointer: "/0/create_object/properties/0/comma",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "a comma between two pairs in a property value list is kept on the pair it follows",
            sql: "CREATE EXTERNAL VOLUME v1 STORAGE_LOCATIONS = ( ( NAME = 'a' , STORAGE_PROVIDER = 'S3' ) ) ;",
            pointer: "/0/create_object/properties/0/value/tuple/expressions/0/tuple/expressions/0/property_e_q/comma",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the comma is not an entry of its own: the next pair follows the first",
            sql: "CREATE EXTERNAL VOLUME v1 STORAGE_LOCATIONS = ( ( NAME = 'a' , STORAGE_PROVIDER = 'S3' ) ) ;",
            pointer: "/0/create_object/properties/0/value/tuple/expressions/0/tuple/expressions/1/property_e_q/left/identifier/name",
            expected_value: json!("STORAGE_PROVIDER"),
        },
        ProjectionTestCase {
            description: "the control without the comma records none",
            sql: "CREATE EXTERNAL VOLUME v1 STORAGE_LOCATIONS = ( ( NAME = 'a' STORAGE_PROVIDER = 'S3' ) ) ;",
            pointer: "/0/create_object/properties/0/value/tuple/expressions/0/tuple/expressions/0/property_e_q/comma",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "the second of two comma-separated CLIENT_POLICY entries is the second entry",
            sql: "DEFINE AUTHENTICATION POLICY d1.s1.v1 CLIENT_POLICY = ( GO_DRIVER = ( MINIMUM_VERSION = '1' ) , GO_DRIVER = ( MINIMUM_VERSION = '2' ) ) ;",
            pointer: "/0/create_object/properties/0/value/tuple/expressions/1/property_e_q/right/tuple/expressions/0/property_e_q/right/literal/value",
            expected_value: json!("2"),
        },
        ProjectionTestCase {
            description: "two comma-separated CLIENT_POLICY entries are two entries, with no third",
            sql: "DEFINE AUTHENTICATION POLICY d1.s1.v1 CLIENT_POLICY = ( GO_DRIVER = ( MINIMUM_VERSION = '1' ) , GO_DRIVER = ( MINIMUM_VERSION = '2' ) ) ;",
            pointer: "/0/create_object/properties/0/value/tuple/expressions/2",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a comma after some pairs and not others is kept on each pair it follows",
            sql: "CREATE EXTERNAL VOLUME v1 STORAGE_LOCATIONS = ( ( NAME = 'a' , STORAGE_PROVIDER = 'S3' STORAGE_BASE_URL = 'b' ) ) ;",
            pointer: "/0/create_object/properties/0/value/tuple/expressions/0/tuple/expressions/1/property_e_q/comma",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "the comma is kept on the property it follows, not the next one",
            sql: "CREATE SECRET v1 TYPE = GENERIC_STRING , SECRET_STRING = m1 ;",
            pointer: "/0/create_object/properties/1/comma",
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
fn given_a_comma_no_receipt_covers_when_parsing_then_the_tree_keeps_it() {
    let test_cases = [
        ProjectionTestCase {
            description: "a comma after the last MERGE SET assignment stays in the tree",
            sql: "MERGE INTO t1 USING t2 ON t1.c1 = t2.c1 WHEN MATCHED THEN UPDATE SET c1 = 1 , WHEN NOT MATCHED THEN INSERT VALUES ( 1 ) ;",
            pointer: "/0/merge/whens/whens/expressions/0/when/then/merge_action/set_trailing_comma",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the control without the comma has none",
            sql: "MERGE INTO t1 USING t2 ON t1.c1 = t2.c1 WHEN MATCHED THEN UPDATE SET c1 = 1 WHEN NOT MATCHED THEN INSERT VALUES ( 1 ) ;",
            pointer: "/0/merge/whens/whens/expressions/0/when/then/merge_action/set_trailing_comma",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a comma after the last PIVOT IN value stays in the tree",
            sql: "SELECT 1 FROM t1 PIVOT ( SUM ( c1 ) FOR c2 IN ( 1 , ) ) ;",
            pointer: "/0/select/from/expressions/0/pivot/fields/0/in/trailing_comma",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the control without the comma has none",
            sql: "SELECT 1 FROM t1 PIVOT ( SUM ( c1 ) FOR c2 IN ( 1 ) ) ;",
            pointer: "/0/select/from/expressions/0/pivot/fields/0/in/trailing_comma",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "the trailing comma leaves the values as written",
            sql: "SELECT 1 FROM t1 PIVOT ( SUM ( c1 ) FOR c2 IN ( 1 , 2 , ) ) ;",
            pointer: "/0/select/from/expressions/0/pivot/fields/0/in/expressions/1/literal/value",
            expected_value: json!("2"),
        },
        ProjectionTestCase {
            description: "a comma after PIVOT ANY ORDER BY stays in the tree",
            sql: "SELECT 1 FROM t1 PIVOT ( SUM ( v1 ) AS v1 FOR c1 IN ( ANY ORDER BY 1 , ) DEFAULT ON NULL ( 1 ) ) ;",
            pointer: "/0/select/from/expressions/0/pivot/fields/0/in/expressions/0/pivot_any/trailing_comma",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the control without the comma has none",
            sql: "SELECT 1 FROM t1 PIVOT ( SUM ( v1 ) AS v1 FOR c1 IN ( ANY ORDER BY 1 ) DEFAULT ON NULL ( 1 ) ) ;",
            pointer: "/0/select/from/expressions/0/pivot/fields/0/in/expressions/0/pivot_any/trailing_comma",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a comma after the last FROM item stays in the tree",
            sql: "SELECT 1 FROM t1 , ;",
            pointer: "/0/select/from/trailing_comma",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the control without the comma has none",
            sql: "SELECT 1 FROM t1 ;",
            pointer: "/0/select/from/trailing_comma",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a comma after a joined FROM item stays in the tree",
            sql: "SELECT 1 FROM t1 JOIN t2 ON t1.c1 = t2.c1 , WHERE TRUE ;",
            pointer: "/0/select/from/trailing_comma",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "a comma after a deferred join condition that ends the list stays in the tree",
            sql: "SELECT 1 FROM t1 JOIN t2 JOIN t3 ON TRUE ON TRUE , WHERE TRUE ;",
            pointer: "/0/select/from/trailing_comma",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "a comma between two FROM items is no trailing comma",
            sql: "SELECT 1 FROM t1 , t2 ;",
            pointer: "/0/select/from/trailing_comma",
            expected_value: json!(null),
        },
        ProjectionTestCase {
            description: "a comma after the last FROM item of a subquery stays in its tree",
            sql: "SELECT * FROM ( SELECT 1 FROM t1 , ) ;",
            pointer: "/0/select/from/expressions/0/subquery/this/select/from/trailing_comma",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "a comma after the last UPDATE FROM item stays in the tree",
            sql: "UPDATE t1 SET c1 = 1 FROM t2 , WHERE TRUE ;",
            pointer: "/0/update/from_clause/trailing_comma",
            expected_value: json!(true),
        },
        ProjectionTestCase {
            description: "the control without the comma has none",
            sql: "UPDATE t1 SET c1 = 1 FROM t2 WHERE TRUE ;",
            pointer: "/0/update/from_clause/trailing_comma",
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
fn given_a_merge_list_comma_with_no_item_next_to_it_when_parsing_then_snowflake_refuses_it() {
    let test_cases = [
        AcceptanceTestCase {
            description: "an empty slot inside a MERGE SET list",
            sql: "MERGE INTO t1 USING t2 ON t1.c1 = t2.c1 WHEN MATCHED THEN UPDATE SET c1 = 1 , , c2 = 1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "an empty slot inside a MERGE SET list that also ends in a comma",
            sql: "MERGE INTO t1 USING t2 ON t1.c1 = t2.c1 WHEN MATCHED THEN UPDATE SET c1 = 1 , , c2 = 1 , WHERE TRUE ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a leading comma in a MERGE SET list (recorded errno 1003)",
            sql: "MERGE INTO t1 USING t2 ON t1.c1 = t2.c1 WHEN MATCHED THEN UPDATE SET , c1 = 1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "an empty slot inside a MERGE VALUES list",
            sql: "MERGE INTO t1 USING t2 ON t1.c1 = t2.c1 WHEN NOT MATCHED THEN INSERT VALUES ( 1 , , 2 ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a leading comma in a MERGE VALUES list",
            sql: "MERGE INTO t1 USING t2 ON t1.c1 = t2.c1 WHEN NOT MATCHED THEN INSERT VALUES ( , 1 ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a trailing comma in a MERGE VALUES list (recorded errno 1003)",
            sql: "MERGE INTO t1 USING t2 ON t1.c1 = t2.c1 WHEN NOT MATCHED THEN INSERT VALUES ( 1 , ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "a trailing comma in a MERGE INSERT column list (recorded errno 1003)",
            sql: "MERGE INTO t1 USING t2 ON t1.c1 = t2.c1 WHEN NOT MATCHED THEN INSERT ( c1 , ) VALUES ( 1 ) ;",
            dialect: Dialect::Snowflake,
            expected_accepted: false,
        },
        AcceptanceTestCase {
            description: "the SET control with every slot filled parses",
            sql: "MERGE INTO t1 USING t2 ON t1.c1 = t2.c1 WHEN MATCHED THEN UPDATE SET c1 = 1 , c2 = 1 ;",
            dialect: Dialect::Snowflake,
            expected_accepted: true,
        },
        AcceptanceTestCase {
            description: "the VALUES control with every slot filled parses",
            sql: "MERGE INTO t1 USING t2 ON t1.c1 = t2.c1 WHEN NOT MATCHED THEN INSERT ( c1 , c2 ) VALUES ( 1 , 2 ) ;",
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

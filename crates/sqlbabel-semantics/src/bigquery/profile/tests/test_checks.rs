use crate::bigquery::profile::tests::helpers::bigquery_findings;
use crate::bigquery::profile::tests::helpers::typed_bigquery_shop_schema;
use crate::bigquery::profile::tests::test_types::DeclaredTypesTestCase;
use crate::lineage::tests::helpers::{owned_findings, shadowing_readings};
use crate::lineage::tests::test_types::{
    QueryFindingsTestCase, ShadowingReadings, ShadowingTestCase, TypedShopSchema,
};

#[test]
fn given_a_bigquery_query_when_checking_it_then_findings_follow_googlesql() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "a dotted aggregate and a predicate aggregate in HAVING",
            sql: "SELECT id, HLL_COUNT.INIT(quantity) AS sketch FROM orders GROUP BY id HAVING COUNTIF(rush) > 0",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a Databricks-only aggregate cannot hide an ungrouped column",
            sql: "SELECT collect_list(quantity) FROM orders GROUP BY id",
            expected_findings: &[(
                "E230",
                "Column must be grouped or used in an aggregate function",
                20,
            )],
        },
        QueryFindingsTestCase {
            description: "an inline window ordered by another output's alias",
            sql: "SELECT quantity AS q, sum(quantity) OVER (ORDER BY q) AS x FROM orders",
            expected_findings: &[("E201", "Unknown column 'q' in table 'orders'", 51)],
        },
        QueryFindingsTestCase {
            description: "a TIMESTAMP_TRUNC date part is not a column (analyzer: accepted)",
            sql: "SELECT TIMESTAMP_TRUNC(ordered_at, DAY) AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a DATE_DIFF WEEK(<weekday>) part is not a column (analyzer: accepted)",
            sql: "SELECT DATE_DIFF(ordered_on, ordered_on, WEEK(SUNDAY)) AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "grouping matches a column whatever its case (analyzer: accepted)",
            sql: "SELECT Status, COUNT(*) AS n FROM orders GROUP BY status",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "grouping matches an expression whatever its case (analyzer: accepted)",
            sql: "SELECT LOWER(Status) AS s FROM orders AS o GROUP BY lower(O.status)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a catalog column in its own case matches a lower-case read (analyzer: accepted)",
            sql: "SELECT fullname FROM customers",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a string literal compared with a DATE converts (analyzer: accepted)",
            sql: "SELECT id FROM orders WHERE ordered_on = '2020-01-01'",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a field of an unaliased UNNEST of STRUCTs is a column (analyzer: accepted)",
            sql: "SELECT id FROM UNNEST([STRUCT(1 AS id), STRUCT(2 AS other)])",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a name that is not a field of the first STRUCT (analyzer: rejected)",
            sql: "SELECT missing_column FROM UNNEST([STRUCT(1 AS id)])",
            expected_findings: &[(
                "E201",
                "Unknown column 'missing_column' (not found in any referenced table)",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "an aliased UNNEST may name its whole element (analyzer: accepted)",
            sql: "SELECT u FROM UNNEST([STRUCT(1 AS id)]) AS u",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a column neither grouped nor aggregated (analyzer: rejected)",
            sql: "SELECT status FROM orders GROUP BY id",
            expected_findings: &[(
                "E230",
                "Column must be grouped or used in an aggregate function",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "ROW_NUMBER without OVER (analyzer: rejected)",
            sql: "SELECT ROW_NUMBER() AS r FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 7)],
        },
        QueryFindingsTestCase {
            description: "CUME_DIST without OVER (analyzer: rejected)",
            sql: "SELECT quantity, CUME_DIST() FROM orders",
            expected_findings: &[("E232", "Window function requires an OVER clause", 17)],
        },
        QueryFindingsTestCase {
            description: "two CTEs under one name (analyzer: rejected)",
            sql: "WITH c AS (SELECT 1 AS a), c AS (SELECT 2 AS a) SELECT a FROM c",
            expected_findings: &[("E233", "Duplicate CTE name 'c'", 55)],
        },
        QueryFindingsTestCase {
            description: "FLOAT64 times STRING (analyzer: rejected)",
            sql: "SELECT ratio * status AS v FROM orders",
            expected_findings: &[(
                "E212",
                "Arithmetic operation expects numeric-compatible operands, found numeric and string",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "ABS of a STRING (analyzer: rejected)",
            sql: "SELECT ABS(status) AS v FROM orders",
            expected_findings: &[(
                "E213",
                "Function 'abs' argument 1 expects Numeric, found string",
                11,
            )],
        },
        QueryFindingsTestCase {
            description: "an INT64 WHERE condition (analyzer: rejected)",
            sql: "SELECT id FROM orders WHERE quantity",
            expected_findings: &[(
                "E211",
                "WHERE expects a boolean predicate, found integer",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "STRING compared with an INT64 column (analyzer: rejected)",
            sql: "SELECT id FROM orders WHERE status = quantity",
            expected_findings: &[(
                "E217",
                "Incompatible comparison between string and integer",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "STRING compared with an integer literal (analyzer: rejected)",
            sql: "SELECT id FROM orders WHERE status = 1",
            expected_findings: &[(
                "E217",
                "Incompatible comparison between string and integer",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "DATE compared with TIMESTAMP (analyzer: rejected)",
            sql: "SELECT id FROM orders WHERE ordered_on = ordered_at",
            expected_findings: &[(
                "E217",
                "Incompatible comparison between date and timestamp",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "DATE compared with DATETIME (analyzer: accepted)",
            sql: "SELECT id FROM orders WHERE ordered_on = CAST(ordered_at AS DATETIME)",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "DATE compared with a STRING expression (analyzer: rejected)",
            sql: "SELECT id FROM orders WHERE ordered_on = 'x' || status",
            expected_findings: &[(
                "E217",
                "Incompatible comparison between date and string",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "IF branches of INT64 and STRING (analyzer: rejected)",
            sql: "SELECT IF(rush, id, status) AS v FROM orders",
            expected_findings: &[("E213", "Cannot unify integer and string", 10)],
        },
        QueryFindingsTestCase {
            description: "INT64 plus a string literal (analyzer: rejected)",
            sql: "SELECT id + '1' AS v FROM orders",
            expected_findings: &[(
                "E212",
                "Arithmetic operation expects numeric-compatible operands, found integer and string",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "a DATE minus a date-shaped string literal (analyzer: accepted)",
            sql: "SELECT ordered_on - '2020-01-01' AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "INT64 LIKE an ARRAY literal (analyzer: rejected)",
            sql: "SELECT id FROM orders WHERE id LIKE [1, 2]",
            expected_findings: &[(
                "E217",
                "LIKE/ILIKE expects string operands, found integer and array",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "EXTRACT's DATE part compared with a DATE (analyzer: accepted)",
            sql: "SELECT id FROM orders WHERE EXTRACT(DATE FROM ordered_at) = DATE '2020-01-01'",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "EXTRACT from an INT64 (analyzer: rejected)",
            sql: "SELECT EXTRACT(YEAR FROM id) AS v FROM orders",
            expected_findings: &[(
                "E213",
                "Function 'extract' argument 2 expects a temporal argument, found integer",
                25,
            )],
        },
        QueryFindingsTestCase {
            description: "NUMERIC times an INTERVAL (analyzer: rejected)",
            sql: "SELECT price * INTERVAL 1 DAY AS v FROM orders",
            expected_findings: &[(
                "E212",
                "Arithmetic operation expects numeric-compatible operands, found numeric and interval",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "INT64 times an INTERVAL (analyzer: accepted)",
            sql: "SELECT quantity * INTERVAL 1 DAY AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "DATE_ADD on a TIME (analyzer: rejected)",
            sql: "SELECT DATE_ADD(TIME '10:00:00', INTERVAL 1 DAY) AS v FROM orders",
            expected_findings: &[(
                "E213",
                "Function 'date_add' argument 1 expects a date argument, found time",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "DATE_ADD on a DATE (analyzer: accepted)",
            sql: "SELECT DATE_ADD(ordered_on, INTERVAL 1 DAY) AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "STRING IN integer literals (analyzer: rejected)",
            sql: "SELECT id FROM orders WHERE status IN (1, 2)",
            expected_findings: &[(
                "E217",
                "IN item type integer is incompatible with string",
                28,
            )],
        },
        QueryFindingsTestCase {
            description: "a DATE minus a TIMESTAMP (analyzer: rejected)",
            sql: "SELECT ordered_on - ordered_at AS v FROM orders",
            expected_findings: &[(
                "E212",
                "Arithmetic operation expects numeric-compatible operands, found date and timestamp",
                7,
            )],
        },
        QueryFindingsTestCase {
            description: "DATE_ADD on a JSON value is one error (analyzer: rejected)",
            sql: "SELECT DATE_ADD(JSON '1', INTERVAL 1 DAY) AS v FROM orders",
            expected_findings: &[(
                "E213",
                "Function 'date_add' argument 1 expects a date argument, found json",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "a DATETIME minus a TIMESTAMP names both types (analyzer: rejected)",
            sql: "SELECT DATETIME '2020-01-01 00:00:00' - ordered_at AS v FROM orders",
            expected_findings: &[(
                "E212",
                "Arithmetic operation expects numeric-compatible operands, found datetime and timestamp",
                40,
            )],
        },
        QueryFindingsTestCase {
            description: "TRIM of BYTES with no characters argument (analyzer: rejected)",
            sql: "SELECT TRIM(b'x') AS v FROM orders",
            expected_findings: &[(
                "E213",
                "Function 'trim' of binary needs the bytes to remove",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "SAFE.DATE_ADD checks its arguments as DATE_ADD does (analyzer: rejected)",
            sql: "SELECT SAFE.DATE_ADD(JSON '1', INTERVAL 1 DAY) AS v FROM orders",
            expected_findings: &[(
                "E213",
                "Function 'date_add' argument 1 expects a date argument, found json",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "IF over JSON and INT64 has no common type (analyzer: rejected)",
            sql: "SELECT IF(rush, JSON '1', 1) AS v FROM orders",
            expected_findings: &[("E213", "Cannot unify json and integer", 10)],
        },
        QueryFindingsTestCase {
            description: "an IF condition of JSON is not BOOL (analyzer: rejected)",
            sql: "SELECT IF(JSON 'true', 1, 2) AS v FROM orders",
            expected_findings: &[(
                "E213",
                "Function 'if' argument 1 expects Boolean, found json",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "IF over JSON and NULL is JSON (analyzer: accepted)",
            sql: "SELECT IF(rush, JSON '1', NULL) AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "DATE_SUB on a STRUCT literal (analyzer: rejected)",
            sql: "SELECT DATE_SUB(STRUCT(1 AS a), INTERVAL 1 DAY) AS v FROM orders",
            expected_findings: &[(
                "E213",
                "Function 'date_sub' argument 1 expects a date argument, found struct",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "TRIM of JSON is one error (analyzer: rejected)",
            sql: "SELECT TRIM(JSON '\"x\"') AS v FROM orders",
            expected_findings: &[(
                "E213",
                "Function 'trim' argument 1 expects a string or bytes argument, found json",
                0,
            )],
        },
        QueryFindingsTestCase {
            description: "an INTERVAL count of STRING (analyzer: rejected)",
            sql: "SELECT DATE_ADD(ordered_on, INTERVAL status DAY) AS v FROM orders",
            expected_findings: &[(
                "E213",
                "Interval count expects an integer, found string",
                37,
            )],
        },
        QueryFindingsTestCase {
            description: "an INTERVAL count of a string literal (analyzer: accepted)",
            sql: "SELECT DATE_ADD(ordered_on, INTERVAL '1' DAY) AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a statement that starts with a pipe operator (analyzer: rejected)",
            sql: "|> UNION ALL (SELECT 1)",
            expected_findings: &[("E289", "Statement not supported: SubpipelineStatement", 0)],
        },
        QueryFindingsTestCase {
            description: "a WITH expression's variables read its bindings (analyzer: accepted)",
            sql: "SELECT WITH(a AS quantity, b AS a + 1, b * 2) AS v FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a WITH expression's variable is unknown after it (analyzer: rejected)",
            sql: "SELECT WITH(a AS quantity, a) + a AS v FROM orders",
            expected_findings: &[("E201", "Unknown column 'a' in table 'orders'", 32)],
        },
        QueryFindingsTestCase {
            description: "a graph subquery's pattern variables are its graph's, not the query's columns",
            sql: "SELECT EXISTS { GRAPH g1 MATCH (n) RETURN n } AS e FROM orders",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an unknown column beside a graph subquery is still reported",
            sql: "SELECT EXISTS { GRAPH g1 MATCH (n) RETURN n } AS e, nope FROM orders",
            expected_findings: &[("E201", "Unknown column 'nope' in table 'orders'", 52)],
        },
        QueryFindingsTestCase {
            description: "an aggregate inside a graph subquery does not aggregate the query",
            sql: "SELECT status, VALUE { GRAPH g1 MATCH (n) RETURN COUNT(n) AS c } AS v FROM orders",
            expected_findings: &[],
        },
    ];
    let schema = typed_bigquery_shop_schema();
    for test_case in test_cases {
        assert_eq!(
            bigquery_findings(test_case.sql, &schema),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_one_string_spelled_two_ways_when_grouping_then_the_expressions_match() {
    let test_cases = [
        QueryFindingsTestCase {
            description: "adjacent strings in the select, one string in GROUP BY",
            sql: "SELECT COALESCE(status, 'a' 'b') AS x FROM orders GROUP BY COALESCE(status, 'ab')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "one string in the select, adjacent strings in GROUP BY",
            sql: "SELECT COALESCE(status, 'ab') AS x FROM orders GROUP BY COALESCE(status, 'a' 'b')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "adjacent strings in a concatenation",
            sql: "SELECT status || 'a' 'b' AS x FROM orders GROUP BY status || 'ab'",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a raw string in the select, a plain one in GROUP BY",
            sql: "SELECT COALESCE(status, r'ab') AS x FROM orders GROUP BY COALESCE(status, 'ab')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a plain string in the select, a raw one in GROUP BY",
            sql: "SELECT COALESCE(status, 'ab') AS x FROM orders GROUP BY COALESCE(status, r'ab')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "raw bytes in the select, plain ones in GROUP BY",
            sql: "SELECT COALESCE(CAST(status AS BYTES), rb'ab') AS x FROM orders GROUP BY COALESCE(CAST(status AS BYTES), b'ab')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "adjacent bytes in the select, one piece in GROUP BY",
            sql: "SELECT COALESCE(CAST(status AS BYTES), b'a' b'b') AS x FROM orders GROUP BY COALESCE(CAST(status AS BYTES), b'ab')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a raw DATE in the select, a plain one in GROUP BY",
            sql: "SELECT COALESCE(CAST(status AS DATE), DATE r'2020-01-01') AS x FROM orders GROUP BY COALESCE(CAST(status AS DATE), DATE '2020-01-01')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "an adjacent DATETIME in the select, a plain one in GROUP BY",
            sql: "SELECT COALESCE(CAST(status AS DATETIME), DATETIME '2020-01-01' ' 00:00:00') AS x FROM orders GROUP BY COALESCE(CAST(status AS DATETIME), DATETIME '2020-01-01 00:00:00')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a raw TIMESTAMP in the select, a plain one in GROUP BY",
            sql: "SELECT COALESCE(CAST(status AS TIMESTAMP), TIMESTAMP r'2020-01-01 00:00:00') AS x FROM orders GROUP BY COALESCE(CAST(status AS TIMESTAMP), TIMESTAMP '2020-01-01 00:00:00')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a raw NUMERIC in the select, a plain one in GROUP BY",
            sql: "SELECT COALESCE(CAST(status AS NUMERIC), NUMERIC r'1') AS x FROM orders GROUP BY COALESCE(CAST(status AS NUMERIC), NUMERIC '1')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "a raw bytes character in the select, its UTF-8 bytes escaped in GROUP BY",
            sql: "SELECT COALESCE(CAST(status AS BYTES), rb'\u{ff}') AS x FROM orders GROUP BY COALESCE(CAST(status AS BYTES), b'\\xc3\\xbf')",
            expected_findings: &[],
        },
        QueryFindingsTestCase {
            description: "raw bytes of another value are still a different expression",
            sql: "SELECT COALESCE(CAST(status AS BYTES), rb'ac') AS x FROM orders GROUP BY COALESCE(CAST(status AS BYTES), b'ab')",
            expected_findings: &[(
                "E230",
                "Column must be grouped or used in an aggregate function",
                21,
            )],
        },
        QueryFindingsTestCase {
            description: "adjacent strings of another value are still a different expression",
            sql: "SELECT COALESCE(status, 'a' 'c') AS x FROM orders GROUP BY COALESCE(status, 'ab')",
            expected_findings: &[(
                "E230",
                "Column must be grouped or used in an aggregate function",
                16,
            )],
        },
    ];
    let schema = typed_bigquery_shop_schema();
    for test_case in test_cases {
        assert_eq!(
            bigquery_findings(test_case.sql, &schema),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_cast_to_a_range_when_checking_then_only_ranges_of_dates_and_times_or_declared_ones_are_known()
 {
    let test_cases = [
        DeclaredTypesTestCase {
            description: "a range of DATE is a GoogleSQL type",
            sql: "SELECT CAST(NULL AS RANGE<DATE>) AS r",
            declared_types: &[],
            expected_findings: &[],
        },
        DeclaredTypesTestCase {
            description: "a range of DATETIME inside an array is a GoogleSQL type",
            sql: "SELECT CAST(NULL AS ARRAY<RANGE<DATETIME>>) AS r",
            declared_types: &[],
            expected_findings: &[],
        },
        DeclaredTypesTestCase {
            description: "a range of INT64 is no GoogleSQL type",
            sql: "SELECT CAST(NULL AS RANGE<INT64>) AS r",
            declared_types: &[],
            expected_findings: &[("W213", "Unknown cast target type 'RANGE<INT64>'", 0)],
        },
        DeclaredTypesTestCase {
            description: "a range of INT64 in a STRUCT field is found inside it",
            sql: "SELECT SAFE_CAST(NULL AS STRUCT<a DATE, r RANGE<INT64>>) AS s",
            declared_types: &[],
            expected_findings: &[("W213", "Unknown cast target type 'RANGE<INT64>'", 0)],
        },
        DeclaredTypesTestCase {
            description: "the project is asked about the range by its GoogleSQL name",
            sql: "SELECT CAST(NULL AS RANGE<INT64>) AS r",
            declared_types: &["RANGE<INT64>"],
            expected_findings: &[],
        },
    ];
    for test_case in test_cases {
        let schema = TypedShopSchema {
            types: test_case
                .declared_types
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            ..typed_bigquery_shop_schema()
        };
        assert_eq!(
            bigquery_findings(test_case.sql, &schema),
            owned_findings(test_case.expected_findings),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_bigquery_output_named_like_its_input_when_checking_grouping_then_the_name_reads_as_the_engine_reads_it()
 {
    let schema = typed_bigquery_shop_schema();
    let test_cases = [ShadowingTestCase {
        description: "SUM(quantity) AS quantity beside its input column",
        column: "quantity",
        expected_readings: ShadowingReadings {
            plain_names: None,
            order_expression: None,
            having: None,
            duplicate_order: Some("E221"),
            equal_duplicate_order: Some("E221"),
            duplicate_having: Some("E221"),
            grouped_duplicate_order: Some("E221"),
        },
    }];
    for test_case in test_cases {
        assert_eq!(
            shadowing_readings(&|sql| bigquery_findings(sql, &schema), test_case.column),
            test_case.expected_readings,
            "{}",
            test_case.description
        );
    }
}

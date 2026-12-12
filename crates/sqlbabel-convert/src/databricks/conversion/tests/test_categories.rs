//! Databricks statements refused, by the category of their refusal.

use sqlbabel_diagnostics::refusals::models::RefusalCategory;

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::tests::test_types::{
    CategoryTestCase, RefusedConstructTestCase,
};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

#[test]
fn given_arguments_outside_a_rule_when_converted_then_the_refusal_is_a_type_condition() {
    let test_cases = [
        CategoryTestCase {
            description: "an array where a string function takes text, which Databricks rejects at compile time",
            query: "SELECT upper(array(x1)) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "an array LIKE a pattern, which Databricks rejects at compile time",
            query: "SELECT array(x1) LIKE 'a%' AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "TRIM ... FROM an array, which Databricks rejects at compile time",
            query: "SELECT trim(BOTH FROM array(x1)) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "POSEXPLODE in a SELECT list named by one alias for its two columns, which Databricks rejects at compile time",
            query: "SELECT posexplode(array(x1)) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "EXPLODE of text, which Databricks rejects at compile time",
            query: "SELECT explode(s) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "STACK whose row count is a column, which Databricks rejects at compile time",
            query: "SELECT stack(x1, x1) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "CUBE called in an expression, a routine Databricks does not resolve there",
            query: "SELECT cube(x1) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "BINARY of an integer, a cast Databricks rejects under ANSI mode",
            query: "SELECT binary(x1) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "PERCENTILE by a constant fraction outside 0 to 1, which Databricks rejects at compile time",
            query: "SELECT percentile(x1, CAST(-7 AS INT)) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "PERCENTILE by a fraction cast from a fraction to an integer lacks a rule rather than being rejected",
            query: "SELECT percentile(x1, CAST(1.5 AS INT)) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "a SELECT list generator in a block with GROUP BY lacks a rule rather than being rejected",
            query: "SELECT explode(array(x1)) AS r FROM input GROUP BY x1",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "TRIM ... FROM an integer, which Databricks may cast to text, lacks a rule rather than being rejected",
            query: "SELECT trim(LEADING FROM x1) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "an integer LIKE a pattern, which Databricks may cast to text, lacks a rule rather than being rejected",
            query: "SELECT x1 LIKE 'a%' AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "TYPEOF of a struct, which Databricks spells without spaces and in its field names' case, lacks a rule",
            query: "SELECT typeof(named_struct('A', x1)) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "TYPEOF of a map, which Databricks spells without a space after the comma, lacks a rule",
            query: "SELECT typeof(map(x1, s)) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "TYPEOF of an array of structs lacks a rule",
            query: "SELECT typeof(array(named_struct('a', x1))) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "ORDER BY a position past the last output, which Databricks rejects at compile time",
            query: "SELECT x1 AS r FROM input ORDER BY 2",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "an aggregate beside a bare column without GROUP BY, which Databricks rejects at compile time",
            query: "SELECT s, count(*) AS n FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "a table no statement defines, a name Databricks cannot resolve",
            query: "SELECT * FROM no_such_relation",
            expected_category: RefusalCategory::UnresolvedName,
        },
        CategoryTestCase {
            description: "BOOLEAN of a DATE, which Databricks's cast rejects at compile time",
            query: "SELECT boolean(DATE'2016-07-30') AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "a TIMESTAMP cast to BOOLEAN, which Databricks's cast rejects at compile time",
            query: "SELECT CAST(TIMESTAMP'2016-07-30 12:34:56' AS BOOLEAN) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "TIME of an INT, which Databricks's cast rejects at compile time",
            query: "SELECT time(x1) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "an INT cast to TIME, which Databricks's cast rejects at compile time",
            query: "SELECT CAST(x1 AS TIME) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "a timestamp plus an integer, which Databricks rejects at compile time",
            query: "SELECT TIMESTAMP'2016-07-30 12:34:56' + x1 AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "OVER a window name no WINDOW clause defines, which Databricks rejects at compile time",
            query: "SELECT lag(x1) OVER w AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "OVER a window name in another case than its WINDOW definition, which no rule matches yet",
            query: "SELECT lag(x1) OVER W AS r FROM input WINDOW w AS (ORDER BY ordinal)",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "OVER a window name inside a FROM subquery of the block whose WINDOW clause defines it, which no rule reads",
            query: "SELECT * FROM (SELECT lag(x1) OVER w AS r FROM input) AS s WINDOW w AS (ORDER BY ordinal)",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "OVER a window name in ORDER BY, outside the SELECT list its WINDOW clause covers, which no rule reads",
            query: "SELECT x1 FROM input WINDOW w AS (ORDER BY ordinal) ORDER BY lag(x1) OVER w",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "UNIX_NANOS of NULL, which no recording shows Databricks rejecting, lacks a rule",
            query: "SELECT unix_nanos(NULL) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "UNIX_TIMESTAMP of the current time reads the clock, which no rule converts",
            query: "SELECT unix_timestamp() AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "ARRAY_APPEND of a STRING, a call Databricks recorded rejecting at compile time",
            query: "SELECT array_append(s, 1) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "DATE_FORMAT with a column pattern, outside its rewrite and never recorded as a rejection, lacks a rule",
            query: "SELECT date_format(DATE'2016-07-30', s) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "a set operation whose branches give different types, which no rule widens",
            query: "SELECT x1 AS r FROM input UNION ALL SELECT s FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "UNION removing duplicate DOUBLE rows, which no recording shows both engines compare alike",
            query: "SELECT CAST(x1 AS DOUBLE) AS r FROM input UNION SELECT CAST(x1 AS DOUBLE) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "COUNTER_DIFF without OVER, which Databricks rejects as a window function",
            query: "SELECT counter_diff(x1) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "UNIX_NANOS of a microsecond TIMESTAMP, which Databricks rejects at compile time",
            query: "SELECT unix_nanos(TIMESTAMP'2016-07-30 12:34:56') AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "an integer minus a date, which no rule converts",
            query: "SELECT x1 - DATE'2016-07-30' AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "a function no rule converts at all",
            query: "SELECT uuid() AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
    ];
    for test_case in test_cases {
        let category = analyze(&format!("{FIXTURE}{}", test_case.query))
            .expect_err(test_case.description)
            .category;
        assert_eq!(
            category, test_case.expected_category,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_refused_query_when_its_construct_is_keyed_then_it_names_the_construct_statements_carry()
{
    let test_cases = [
        RefusedConstructTestCase {
            description: "a cast to a MAP of DOUBLE keys is cast:MAP, the key a statement using it carries",
            query: "SELECT CAST(NULL AS MAP<DOUBLE, INT>) AS r FROM input",
            expected_key: "cast:MAP",
        },
        RefusedConstructTestCase {
            description: "a refused STRUCT cast is cast:OBJECT, as the classifier names STRUCT",
            query: "SELECT CAST(NULL AS STRUCT<a: INT, A: INT>) AS r FROM input",
            expected_key: "cast:OBJECT",
        },
        RefusedConstructTestCase {
            description: "ARRAY_SORT with a comparator is fn:ARRAY_SORT, not the lambda other functions convert",
            query: "SELECT array_sort(array(x1), (l, r) -> r - l) AS r FROM input",
            expected_key: "fn:ARRAY_SORT",
        },
        RefusedConstructTestCase {
            description: "a grouped window() the SELECT list reads as `window` is fn:WINDOW, not the column read",
            query: "SELECT window_time(window) AS r, n FROM (SELECT window, count(*) AS n FROM input \
                    GROUP BY window(CAST(s AS TIMESTAMP), '5 minutes'))",
            expected_key: "fn:WINDOW",
        },
        RefusedConstructTestCase {
            description: "a dot on a MAP reads a key's value: node:map_dot, the key the reader gives it, not the struct dot",
            query: "SELECT map('three', x1).three AS r FROM input",
            expected_key: "node:map_dot",
        },
        RefusedConstructTestCase {
            description: "a dot on a STRUCT naming no field stays node:dot",
            query: "SELECT named_struct('a', x1).b AS r FROM input",
            expected_key: "node:dot",
        },
        RefusedConstructTestCase {
            description: "CURRENT_USER written without parentheses is fn:CURRENT_USER, not the call node every function shares",
            query: "SELECT current_user AS r FROM input",
            expected_key: "fn:CURRENT_USER",
        },
        RefusedConstructTestCase {
            description: "a JSON guard DuckDB raises while binding a constant is charged to the function relying on it, not the statement",
            query: "SELECT schema_of_variant(v) AS r FROM (SELECT * FROM VALUES (1, parse_json('1e5')) AS t(o, v))",
            expected_key: "fn:SCHEMA_OF_VARIANT",
        },
        RefusedConstructTestCase {
            description: "TO_JSON of a named_struct holding a DECIMAL of scale 10 is fn:TO_JSON, the function that cannot write it",
            query: "SELECT to_json(named_struct('n', CAST(x1 AS DECIMAL(20,10)))) AS r FROM input",
            expected_key: "fn:TO_JSON",
        },
        RefusedConstructTestCase {
            description: "TO_CSV of a named_struct holding a DECIMAL of scale 10 is fn:TO_CSV, the function that cannot write it",
            query: "SELECT to_csv(named_struct('n', CAST(x1 AS DECIMAL(20,10)))) AS r FROM input",
            expected_key: "fn:TO_CSV",
        },
        RefusedConstructTestCase {
            description: "a named_struct holding a DECIMAL as a result column is node:select, which cannot write it",
            query: "SELECT named_struct('n', CAST(x1 AS DECIMAL(5,2))) AS r FROM input",
            expected_key: "node:select",
        },
    ];
    for test_case in test_cases {
        let refusal =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect_err(test_case.description);
        assert_eq!(
            refusal
                .construct
                .map(|construct| construct.key())
                .as_deref(),
            Some(test_case.expected_key),
            "{}",
            test_case.description
        );
    }
}

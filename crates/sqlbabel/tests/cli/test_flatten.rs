use crate::helpers::{converted_result_over, converted_value_over};
use crate::test_types::{FlattenOrderTestCase, ValueTestCase};

#[test]
fn given_flatten_outer_over_empty_and_missing_inputs_when_running_then_columns_are_as_recorded() {
    let sources = r#"sources:
  - name: docs
    columns:
      - name: k
        type: NUMBER(4,0)
      - name: j
        type: VARCHAR
"#;
    let setup = "SET TimeZone = 'UTC'; CREATE TABLE \"DOCS\" (\"K\" INTEGER, \"J\" VARCHAR); \
                 INSERT INTO \"DOCS\" VALUES (1, '{\"lines\": []}'), (2, '{\"lines\": {}}'), \
                 (3, '{\"lines\": null}'), (4, '{}'), (5, '{\"lines\": [7]}')";
    let test_cases = [
        ValueTestCase {
            description: "OUTER: PATH '' and THIS the input for an empty container, NULL otherwise",
            sql: "SELECT LISTAGG(d.k::VARCHAR || '=' || COALESCE(f.path, 'N') || '/' \
                  || COALESCE(TO_JSON(f.this), 'N'), ',') WITHIN GROUP (ORDER BY d.k) AS r \
                  FROM docs d, LATERAL FLATTEN(input => PARSE_JSON(d.j):lines, outer => TRUE) f",
            expected_value: "1=/[],2=/{},3=N/N,4=N/N,5=[0]/[7]",
        },
        ValueTestCase {
            description: "OUTER with MODE 'ARRAY': an empty object is a skipped kind, all NULL",
            sql: "SELECT LISTAGG(d.k::VARCHAR || '=' || COALESCE(f.path, 'N'), ',') \
                  WITHIN GROUP (ORDER BY d.k) AS r FROM docs d, \
                  LATERAL FLATTEN(input => PARSE_JSON(d.j):lines, outer => TRUE, mode => 'ARRAY') f",
            expected_value: "1=,2=N,3=N,4=N,5=[0]",
        },
        ValueTestCase {
            description: "identical expansions count once per input row, even for repeated elements",
            sql: "SELECT COUNT(DISTINCT f.seq)::VARCHAR || '/' || COUNT(f.seq)::VARCHAR AS r \
                  FROM docs, LATERAL FLATTEN(input => PARSE_JSON('[4,4]')) f",
            expected_value: "5/10",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            converted_value_over(test_case.sql, (sources, setup)),
            test_case.expected_value,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_flatten_rows_no_order_by_decides_when_running_then_they_come_as_snowflake_returns_them_or_ties_raise()
 {
    let sources = r#"sources:
  - name: docs
    columns:
      - name: k
        type: NUMBER(4,0)
      - name: j
        type: VARCHAR
  - name: items
    columns:
      - name: index
        type: NUMBER(4,0)
      - name: key
        type: VARCHAR
      - name: path
        type: NUMBER(4,0)
      - name: value
        type: VARCHAR
"#;
    let setup = "SET TimeZone = 'UTC'; CREATE TABLE \"DOCS\" (\"K\" INTEGER, \"J\" VARCHAR); \
                 INSERT INTO \"DOCS\" VALUES (1, '{\"b\": {\"sku\": \"C-30\"}, \"a\": {\"sku\": \"D-40\"}}'), \
                 (2, '[[1, [2]], {\"b\": {\"a\": 1}}]'), (3, '{\"b\": 1, \"a\": 2}'), (4, '[1, 1, 2]'); \
                 CREATE TABLE \"ITEMS\" (\"INDEX\" INTEGER, \"KEY\" VARCHAR, \"PATH\" INTEGER, \"VALUE\" VARCHAR); \
                 INSERT INTO \"ITEMS\" VALUES (1, 'k', 2, 'v')";
    let test_cases = [
        FlattenOrderTestCase {
            description: "with no ORDER BY, an object's keys come sorted, as Snowflake returns them",
            sql: "SELECT f.key FROM docs d, LATERAL FLATTEN(input => PARSE_JSON(d.j)) f WHERE d.k = 1",
            expected_value: Some("a"),
            expected_tie_raised: false,
        },
        FlattenOrderTestCase {
            description: "with no ORDER BY, RECURSIVE rows come depth first from the first element",
            sql: "SELECT f.path FROM docs d, LATERAL FLATTEN(input => PARSE_JSON(d.j), recursive => TRUE) f \
                  WHERE d.k = 2",
            expected_value: Some("[0]"),
            expected_tie_raised: false,
        },
        FlattenOrderTestCase {
            description: "an ORDER BY tied on every key keeps Snowflake's order within the tie",
            sql: "SELECT f.path FROM docs d, LATERAL FLATTEN(input => PARSE_JSON(d.j), recursive => TRUE) f \
                  WHERE d.k = 2 ORDER BY d.k",
            expected_value: Some("[0]"),
            expected_tie_raised: false,
        },
        FlattenOrderTestCase {
            description: "ROW_NUMBER over object keys, tied on their NULL INDEX, raises flatten_tie_order",
            sql: "SELECT f.value:sku::VARCHAR AS sku FROM docs d, LATERAL FLATTEN(input => PARSE_JSON(d.j)) f \
                  WHERE d.k = 1 QUALIFY ROW_NUMBER() OVER (PARTITION BY d.k ORDER BY f.index DESC) = 1",
            expected_value: None,
            expected_tie_raised: true,
        },
        FlattenOrderTestCase {
            description: "ROW_NUMBER over array elements, whose INDEX ties nowhere, keeps its value",
            sql: "SELECT f.path FROM docs d, LATERAL FLATTEN(input => PARSE_JSON(d.j)) f \
                  WHERE d.k = 2 QUALIFY ROW_NUMBER() OVER (PARTITION BY d.k ORDER BY f.index DESC) = 1",
            expected_value: Some("[1]"),
            expected_tie_raised: false,
        },
        FlattenOrderTestCase {
            description: "LAG on the one row QUALIFY keeps raises where its predecessor is one of two tied rows",
            sql: "SELECT (LAG(f.index) OVER (ORDER BY f.value::NUMBER))::VARCHAR AS prev \
                  FROM docs d, LATERAL FLATTEN(input => PARSE_JSON(d.j)) f WHERE d.k = 4 \
                  QUALIFY RANK() OVER (ORDER BY f.value::NUMBER) = 3",
            expected_value: None,
            expected_tie_raised: true,
        },
        FlattenOrderTestCase {
            description: "FIRST_VALUE on the one row QUALIFY keeps raises where the first rows tie",
            sql: "SELECT (FIRST_VALUE(f.index) OVER (ORDER BY f.value::NUMBER))::VARCHAR AS first \
                  FROM docs d, LATERAL FLATTEN(input => PARSE_JSON(d.j)) f WHERE d.k = 4 \
                  QUALIFY RANK() OVER (ORDER BY f.value::NUMBER) = 3",
            expected_value: None,
            expected_tie_raised: true,
        },
        FlattenOrderTestCase {
            description: "ROW_NUMBER on the one row QUALIFY keeps, which has no peer, keeps its value",
            sql: "SELECT (ROW_NUMBER() OVER (ORDER BY f.value::NUMBER))::VARCHAR AS n \
                  FROM docs d, LATERAL FLATTEN(input => PARSE_JSON(d.j)) f WHERE d.k = 4 \
                  QUALIFY RANK() OVER (ORDER BY f.value::NUMBER) = 3",
            expected_value: Some("3"),
            expected_tie_raised: false,
        },
        FlattenOrderTestCase {
            description: "LAG over array elements, whose INDEX ties nowhere, reads its predecessor",
            sql: "SELECT (LAG(f.index) OVER (ORDER BY f.index))::VARCHAR AS prev \
                  FROM docs d, LATERAL FLATTEN(input => PARSE_JSON(d.j)) f WHERE d.k = 2 \
                  QUALIFY ROW_NUMBER() OVER (ORDER BY f.index DESC) = 1",
            expected_value: Some("0"),
            expected_tie_raised: false,
        },
        FlattenOrderTestCase {
            description: "a window over the whole partition keeps its value over object keys tied on INDEX",
            sql: "SELECT (SUM(f.value::NUMBER) OVER (PARTITION BY d.k ORDER BY f.index \
                  ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING))::VARCHAR AS s \
                  FROM docs d, LATERAL FLATTEN(input => PARSE_JSON(d.j)) f WHERE d.k = 3 LIMIT 1",
            expected_value: Some("3"),
            expected_tie_raised: false,
        },
        FlattenOrderTestCase {
            description: "a query whose only aggregate is in its ORDER BY returns its one row",
            sql: "SELECT 'one' AS one FROM docs d, LATERAL FLATTEN(input => PARSE_JSON(d.j)) f \
                  ORDER BY COUNT(*)",
            expected_value: Some("one"),
            expected_tie_raised: false,
        },
        FlattenOrderTestCase {
            description: "a table with FLATTEN's column names is not FLATTEN's rows",
            sql: "SELECT i.key FROM items i",
            expected_value: Some("k"),
            expected_tie_raised: false,
        },
    ];
    for test_case in test_cases {
        let result = converted_result_over(test_case.sql, (sources, setup));
        assert_eq!(
            (
                result.as_deref().ok(),
                result
                    .as_ref()
                    .is_err_and(|error| error.contains("flatten_tie_order#"))
            ),
            (test_case.expected_value, test_case.expected_tie_raised),
            "{}: {result:?}",
            test_case.description
        );
    }
}

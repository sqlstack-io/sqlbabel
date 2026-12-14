use crate::helpers::converted_value_over;
use crate::test_types::ValueTestCase;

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

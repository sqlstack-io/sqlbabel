//! An effect case's probes as the BigQuery queries the recorder runs.

use crate::bigquery::profile::main::bigquery_evidence::bigquery_evidence;
use crate::bigquery::profile::tests::test_types::ProbeSqlTestCase;
use crate::cases::models::StateProbe;
use crate::dialects::types::EvidenceProfile;

#[test]
fn given_an_effect_probe_when_read_on_bigquery_then_it_orders_and_names_as_duckdb_or_is_refused() {
    let test_cases = [
        ProbeSqlTestCase {
            description: "a table of a named dataset is ordered by each column in turn, FLOAT64 with NaN last, then by the sign of each FLOAT64 zero, and refused where a column has no DuckDB order",
            probe: "table = \"s2.t\"",
            expected_sql: Some(
                "EXECUTE IMMEDIATE (SELECT IF(COUNTIF((STARTS_WITH(data_type, 'ARRAY') OR STARTS_WITH(data_type, 'STRUCT') \
                 OR STARTS_WITH(data_type, 'RANGE') OR data_type IN ('JSON', 'GEOGRAPHY', 'INTERVAL'))) > 0, \
                 ERROR(CONCAT('the probe cannot order table s2.t as DuckDB does: ', \
                 STRING_AGG(IF((STARTS_WITH(data_type, 'ARRAY') OR STARTS_WITH(data_type, 'STRUCT') \
                 OR STARTS_WITH(data_type, 'RANGE') OR data_type IN ('JSON', 'GEOGRAPHY', 'INTERVAL')), \
                 CONCAT(column_name, ' is ', data_type), NULL), ', ' ORDER BY ordinal_position))), \
                 CONCAT('SELECT * FROM s2.t ORDER BY ', \
                 STRING_AGG(IF(data_type = 'FLOAT64', FORMAT('IS_NAN(`%s`) ASC NULLS LAST, `%s` ASC NULLS LAST', \
                 column_name, column_name), FORMAT('`%s` ASC NULLS LAST', column_name)), ', ' ORDER BY ordinal_position), \
                 IFNULL(CONCAT(', ', STRING_AGG(IF(data_type = 'FLOAT64', FORMAT('IEEE_DIVIDE(1, `%s`) ASC NULLS LAST', column_name), NULL), \
                 ', ' ORDER BY ordinal_position)), ''))) \
                 FROM s2.INFORMATION_SCHEMA.COLUMNS WHERE table_name = 't')",
            ),
        },
        ProbeSqlTestCase {
            description: "the tables and views of the default dataset",
            probe: "catalogue = \"tables\"",
            expected_sql: Some(
                "SELECT IF(table_type = 'VIEW', 'view', 'table') AS kind, \
                 table_name AS name FROM INFORMATION_SCHEMA.TABLES ORDER BY kind, name",
            ),
        },
        ProbeSqlTestCase {
            description: "a relation's description and its top-level columns' descriptions",
            probe: "catalogue = \"comments\"\ntable = \"t\"",
            expected_sql: Some(
                "SELECT '' AS name, JSON_VALUE(option_value) AS comment FROM INFORMATION_SCHEMA.TABLE_OPTIONS \
                 WHERE table_name = 't' AND option_name = 'description' \
                 UNION ALL SELECT column_name, description FROM INFORMATION_SCHEMA.COLUMN_FIELD_PATHS \
                 WHERE table_name = 't' AND field_path = column_name AND description IS NOT NULL \
                 ORDER BY name, comment",
            ),
        },
        ProbeSqlTestCase {
            description: "BigQuery has no index for a probe to read",
            probe: "catalogue = \"indexes\"\ntable = \"t\"\nnames = [\"i\"]",
            expected_sql: None,
        },
    ];

    for test_case in test_cases {
        let probe: StateProbe = toml::from_str(test_case.probe).expect("the probe parses");
        assert_eq!(
            bigquery_evidence().probe_sql(&probe).ok().as_deref(),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

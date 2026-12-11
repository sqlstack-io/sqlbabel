//! The source SQL of a case recorded on BigQuery: one `WITH`, the input rows first, then the query's own CTEs.

use crate::bigquery::profile::main::bigquery_evidence::bigquery_evidence;
use crate::bigquery::profile::tests::test_types::SourceSqlTestCase;
use crate::cases::models::{CaseDefinition, Spelling};
use crate::dialects::types::EvidenceProfile;

const FIXTURE: &str = "input AS (SELECT 1 AS ordinal, CAST(2 AS INT64) AS x1)";

#[test]
fn given_a_bigquery_case_when_expanded_then_its_query_shares_the_input_fixtures_one_with() {
    let test_cases = [
        SourceSqlTestCase {
            description: "a query without WITH follows the fixture",
            query: "SELECT x1 FROM input ORDER BY ordinal",
            expected_sql: "WITH input AS (SELECT 1 AS ordinal, CAST(2 AS INT64) AS x1) \
                SELECT x1 FROM input ORDER BY ordinal",
        },
        SourceSqlTestCase {
            description: "a query's own CTEs follow the fixture in the same WITH",
            query: "WITH a AS (SELECT x1 FROM input), b AS (SELECT x1 + 1 AS n FROM a) SELECT n FROM b",
            expected_sql: "WITH input AS (SELECT 1 AS ordinal, CAST(2 AS INT64) AS x1), \
                a AS (SELECT x1 FROM input), b AS (SELECT x1 + 1 AS n FROM a) SELECT n FROM b",
        },
        SourceSqlTestCase {
            description: "WITH RECURSIVE moves to the front, before the fixture",
            query: "WITH RECURSIVE r AS (SELECT 1 AS n UNION ALL SELECT n + 1 FROM r WHERE n < 3) SELECT n FROM r",
            expected_sql: "WITH RECURSIVE input AS (SELECT 1 AS ordinal, CAST(2 AS INT64) AS x1), \
                r AS (SELECT 1 AS n UNION ALL SELECT n + 1 FROM r WHERE n < 3) SELECT n FROM r",
        },
        SourceSqlTestCase {
            description: "a lower-case with is spliced the same way",
            query: "with t as (select * from input) from t |> select x1",
            expected_sql: "WITH input AS (SELECT 1 AS ordinal, CAST(2 AS INT64) AS x1), \
                t as (select * from input) from t |> select x1",
        },
        SourceSqlTestCase {
            description: "a column named with_x is no WITH clause",
            query: "SELECT 1 AS with_x FROM input",
            expected_sql: "WITH input AS (SELECT 1 AS ordinal, CAST(2 AS INT64) AS x1) \
                SELECT 1 AS with_x FROM input",
        },
    ];

    for test_case in test_cases {
        let case: CaseDefinition = toml::from_str(&format!(
            "id = \"c\"\ndescription = \"d\"\ncolumns = [{{ name = \"x1\", type = \"INT64\" }}]\n\
             rows = [[\"2\"]]\nquery = {:?}\norder = \"ordered\"\ntags = []\n",
            test_case.query
        ))
        .expect("the case parses");
        assert!(test_case.expected_sql.contains(FIXTURE));
        assert_eq!(
            bigquery_evidence().source_sql(&case, Spelling::Source),
            Some(test_case.expected_sql.to_owned()),
            "{}",
            test_case.description
        );
    }
}

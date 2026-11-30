//! Cases written as ClickHouse runs them: the input rows as a `values()` table function, first among a query's own common table expressions.

use crate::clickhouse::profile::tests::helpers::source_sql;
use crate::clickhouse::profile::tests::test_types::SourceSqlTestCase;

#[test]
fn given_a_case_when_written_for_clickhouse_then_its_input_is_a_values_table_function() {
    let test_cases = [
        SourceSqlTestCase {
            description: "a query reads the input the WITH clause names",
            case: r#"
id = "t001"
description = "d"
columns = [{ name = "x", type = "Int32" }, { name = "y", type = "Nullable(String)" }]
rows = [["1", "'a'"], ["NULL", "NULL"]]
query = "SELECT x FROM input"
tags = []
"#,
            expected_sql: "WITH input AS (SELECT * FROM values('ordinal UInt32, x Int32, y Nullable(String)', \
                           (1, 1, 'a'), (2, NULL, NULL))) SELECT x FROM input",
        },
        SourceSqlTestCase {
            description: "an expression is selected as value in input order",
            case: r#"
id = "t001"
description = "d"
columns = [{ name = "x", type = "Int32" }]
rows = [["7"]]
expression = "x + 1"
tags = []
"#,
            expected_sql: "WITH input AS (SELECT * FROM values('ordinal UInt32, x Int32', (1, 7))) \
                           SELECT x + 1 AS value FROM input ORDER BY ordinal",
        },
        SourceSqlTestCase {
            description: "a query with its own WITH gets the input as its first common table expression",
            case: r#"
id = "t001"
description = "d"
columns = [{ name = "x", type = "Int32" }]
rows = [["7"]]
query = "with t AS (SELECT x FROM input) SELECT * FROM t"
tags = []
"#,
            expected_sql: "WITH input AS (SELECT * FROM values('ordinal UInt32, x Int32', (1, 7))), \
                           t AS (SELECT x FROM input) SELECT * FROM t",
        },
        SourceSqlTestCase {
            description: "a recursive WITH stays recursive",
            case: r#"
id = "t001"
description = "d"
columns = [{ name = "x", type = "Int32" }]
rows = [["7"]]
query = "WITH  Recursive t AS (SELECT 1 AS n) SELECT * FROM t"
tags = []
"#,
            expected_sql: "WITH RECURSIVE input AS (SELECT * FROM values('ordinal UInt32, x Int32', (1, 7))), \
                           t AS (SELECT 1 AS n) SELECT * FROM t",
        },
        SourceSqlTestCase {
            description: "a word starting with WITH opens no common table expression",
            case: r#"
id = "t001"
description = "d"
columns = [{ name = "x", type = "Int32" }]
rows = [["7"]]
query = "WITHIN"
tags = []
"#,
            expected_sql: "WITH input AS (SELECT * FROM values('ordinal UInt32, x Int32', (1, 7))) WITHIN",
        },
        SourceSqlTestCase {
            description: "a quote and a backslash in the structure are escaped with a backslash",
            case: r#"
id = "t001"
description = "d"
columns = [{ name = "e", type = "Enum8('a\\b' = 1, 'it''s' = 2)" }]
rows = [["'a\\\\b'"]]
query = "SELECT e FROM input"
tags = []
"#,
            expected_sql: "WITH input AS (SELECT * FROM values('ordinal UInt32, e Enum8(\\'a\\\\b\\' = 1, \\'it\\'\\'s\\' = 2)', \
                           (1, 'a\\\\b'))) SELECT e FROM input",
        },
        SourceSqlTestCase {
            description: "a case with no rows is its query alone",
            case: r#"
id = "t001"
description = "d"
columns = []
rows = []
query = "SELECT 1"
tags = []
"#,
            expected_sql: "SELECT 1",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            source_sql(test_case.case),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

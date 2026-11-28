use crate::duckdb::profile::tests::test_types;
use crate::format::constants::{
    DEPTH_FAILURE, JOIN_FAILURE, PARSE_FAILURE, SEPARATION_FAILURE, TYPE_DEPTH_FAILURE,
};
use crate::format::models::FormatDialect;
use crate::format::tests::helpers::{format_outcome, refusal};

#[test]
fn given_sql_whose_spacing_carries_meaning_when_formatting_then_it_is_kept_or_refused() {
    let test_cases = [
        test_types::FormatSqlTestCase {
            description: "DuckDB struct field names spelled like keywords keep their case in a column type",
            sql: "create table t (x struct(type varchar, first int, key int, date date))",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Ok(
                "CREATE TABLE t(x STRUCT(type varchar, first int, key int, date DATE))",
            ),
        },
        test_types::FormatSqlTestCase {
            description: "a DuckDB macro name keeps its case, since DuckDB stores it as written",
            sql: "create macro add_one(x) as x + 1",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Ok("CREATE macro add_one(x) AS x + 1"),
        },
        test_types::FormatSqlTestCase {
            description: "a temporary replacing DuckDB macro name keeps its case",
            sql: "create or replace temp macro add_one(x) as x + 1",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Ok("CREATE OR REPLACE TEMP macro add_one(x) AS x + 1"),
        },
        test_types::FormatSqlTestCase {
            description: "a DuckDB table macro name keeps its case",
            sql: "create macro first_rows(n) as table select * from t limit n",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Ok(
                "CREATE macro first_rows(n) AS table SELECT\n  *\nFROM t\nLIMIT n",
            ),
        },
        test_types::FormatSqlTestCase {
            description: "a sign written touching a modulo stays touching, since DuckDB reads `%-` as one operator",
            sql: "select 7%-2",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Err(SEPARATION_FAILURE),
        },
        test_types::FormatSqlTestCase {
            description: "a minus is not joined to a DuckDB `@`, which would read as the operator `-@`",
            sql: "select - @a",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Err(JOIN_FAILURE),
        },
        test_types::FormatSqlTestCase {
            description: "a plus is not joined to a DuckDB `@`",
            sql: "select + @a",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Err(JOIN_FAILURE),
        },
        test_types::FormatSqlTestCase {
            description: "a DuckDB `@` is not joined to a plus sign",
            sql: "select @ +1",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Err(JOIN_FAILURE),
        },
        test_types::FormatSqlTestCase {
            description: "a DuckDB `@` is not joined to a minus sign, which would read as the operator `@-`",
            sql: "select @ -1",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Err(JOIN_FAILURE),
        },
        test_types::FormatSqlTestCase {
            description: "a DuckDB `@` is not joined to a minus before a column",
            sql: "select @ - a",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Err(JOIN_FAILURE),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            format_outcome(test_case.sql, test_case.dialect, test_case.line_width),
            test_case
                .expected_outcome
                .map(str::to_string)
                .map_err(str::to_string),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_constructs_sqlbabel_converts_to_when_formatting_then_they_are_laid_out() {
    let test_cases = [
        test_types::FormatSqlTestCase {
            description: "integer division, modulo and division written touching are spaced as binary operators",
            sql: "select a//b, a%b, x[1]/2 from t",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Ok("SELECT\n  a // b,\n  a % b,\n  x[1] / 2\nFROM t"),
        },
        test_types::FormatSqlTestCase {
            description: "lambda parameters spelled like keywords parse, and their colon stays spaced",
            sql: "select list_transform([1, 2], lambda row, top: row + top)",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Ok("SELECT LIST_TRANSFORM([1, 2], LAMBDA row, top: row + top)"),
        },
        test_types::FormatSqlTestCase {
            description: "a parenthesised set operation starts a longer one",
            sql: "select x in (((select 1) union all (select 2)) union all (select 3)) from t",
            line_width: None,
            dialect: FormatDialect::DuckDB,
            expected_outcome: Ok(
                "SELECT\n  x IN (\n    (\n      (\n        SELECT 1\n      ) UNION ALL (\n        SELECT 2\n      )\n    ) UNION ALL (\n      SELECT 3\n    )\n  )\nFROM t",
            ),
        },
        test_types::FormatSqlTestCase {
            description: "a wide window puts each of its clauses on its own line, a narrow one stays inline",
            sql: "select sum(amount) over (partition by customer_id, region order by ordered_at rows between unbounded preceding and current row) as running, sum(x) over (order by y) as s from orders",
            line_width: Some(100),
            dialect: FormatDialect::DuckDB,
            expected_outcome: Ok(
                "SELECT\n  SUM(amount) OVER (\n    PARTITION BY customer_id, region\n    ORDER BY ordered_at\n    ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW\n  ) AS running,\n  SUM(x) OVER (ORDER BY y) AS s\nFROM orders",
            ),
        },
        test_types::FormatSqlTestCase {
            description: "nested casts that span lines each open and close on their own lines, and a long operand breaks at `+` before `*`",
            sql: "select cast(cast((total_amount * 100000000 + adjustment * 100000000) // 6 as decimal(38,0)) * 0.00000001 as decimal(18,8)) as third from t",
            line_width: Some(50),
            dialect: FormatDialect::DuckDB,
            expected_outcome: Ok(
                "SELECT\n  CAST(\n    CAST(\n      (\n        total_amount * 100000000\n        + adjustment * 100000000\n      )\n      // 6 AS decimal(38, 0)\n    )\n    * 0.00000001 AS decimal(18, 8)\n  ) AS third\nFROM t",
            ),
        },
        test_types::FormatSqlTestCase {
            description: "inside a group, a tighter operator broken under a looser one keeps the extra indent that shows it binds first",
            sql: "select (first_long_operand_name + second_long_operand_name + third_long_operand_name * fourth_long_operand_name) as v from t",
            line_width: Some(40),
            dialect: FormatDialect::DuckDB,
            expected_outcome: Ok(
                "SELECT\n  (\n    first_long_operand_name\n    + second_long_operand_name\n    + third_long_operand_name\n      * fourth_long_operand_name\n  ) AS v\nFROM t",
            ),
        },
        test_types::FormatSqlTestCase {
            description: "a single-item GROUP BY or ORDER BY and a join's condition without AND or OR stay on their header line",
            sql: "select a from t left join u on (t.id = u.id) join v on v.id = t.id and v.k = 1 group by a order by a desc",
            line_width: Some(100),
            dialect: FormatDialect::DuckDB,
            expected_outcome: Ok(
                "SELECT a\nFROM t\nLEFT JOIN u ON (t.id = u.id)\nJOIN v\n  ON v.id = t.id AND v.k = 1\nGROUP BY a\nORDER BY a DESC",
            ),
        },
        test_types::FormatSqlTestCase {
            description: "a wrapped macro keeps CREATE OR REPLACE together and a lambda body that starts with a parenthesis inline",
            sql: "create or replace macro m(a, b) as list_transform([a], lambda r: (a // b) * r + a // b)[1]",
            line_width: Some(40),
            dialect: FormatDialect::DuckDB,
            expected_outcome: Ok(
                "CREATE OR REPLACE macro m(\n  a,\n  b\n) AS list_transform(\n  [a],\n  LAMBDA r: (a // b) * r + a // b\n)[1]",
            ),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            format_outcome(test_case.sql, test_case.dialect, test_case.line_width),
            test_case
                .expected_outcome
                .map(str::to_string)
                .map_err(str::to_string),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_deeply_nested_sql_when_formatting_then_it_is_refused_or_laid_out_without_exhausting_the_stack()
 {
    let test_cases = [
        test_types::DeepSqlTestCase {
            description: "1,500 parentheses around a FROM source are refused by the parser's nesting guard",
            sql: || format!("SELECT * FROM {}t{}", "(".repeat(1_500), ")".repeat(1_500)),
            expected_refusal: Some(PARSE_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "1,500 parentheses around an expression are refused by the parser's nesting guard",
            sql: || format!("SELECT {}1{}", "(".repeat(1_500), ")".repeat(1_500)),
            expected_refusal: Some(PARSE_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "1,500 nested subqueries are refused by the parser's depth guard",
            sql: || {
                format!(
                    "{}SELECT 1{}",
                    "SELECT * FROM (".repeat(1_500),
                    ") AS q".repeat(1_500)
                )
            },
            expected_refusal: Some(PARSE_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "1,500 nested NOTs are refused by the parser's depth guard",
            sql: || format!("SELECT {}TRUE", "NOT ".repeat(1_500)),
            expected_refusal: Some(PARSE_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a chain of 5,000 added terms is refused before its tree is walked",
            sql: || format!("SELECT {}", vec!["1"; 5_000].join(" + ")),
            expected_refusal: Some(DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a chain of 513 added terms, one level past the limit, is refused",
            sql: || format!("SELECT {}", vec!["1"; 513].join(" + ")),
            expected_refusal: Some(DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a cast to a type with 300 `[]` suffixes is refused before parsing",
            sql: || format!("SELECT CAST(NULL AS INT{})", "[]".repeat(300)),
            expected_refusal: Some(TYPE_DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a cast to a type with 300 `[3]` suffixes is refused before parsing",
            sql: || format!("SELECT CAST(NULL AS INT{})", "[3]".repeat(300)),
            expected_refusal: Some(TYPE_DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a column of a type with 65 `[]` suffixes, one past the limit, is refused",
            sql: || format!("CREATE TABLE t (c INT{})", "[]".repeat(65)),
            expected_refusal: Some(TYPE_DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a column of a type with 64 `[]` suffixes, at the limit, is laid out",
            sql: || format!("CREATE TABLE t (c INT{})", "[]".repeat(64)),
            expected_refusal: None,
        },
        test_types::DeepSqlTestCase {
            description: "a DuckDB `::` cast to a type with 300 `[]` suffixes is refused before parsing",
            sql: || format!("SELECT NULL::INT{}", "[]".repeat(300)),
            expected_refusal: Some(TYPE_DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a type alternating angle brackets with suffix runs, depth 182, is refused",
            sql: || {
                format!(
                    "SELECT CAST(NULL AS ARRAY<ARRAY<INT{}{})",
                    "[]".repeat(60) + ">",
                    "[]".repeat(60) + ">" + &"[]".repeat(60)
                )
            },
            expected_refusal: Some(TYPE_DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a cast to 2 angle brackets around 63 suffixes, depth 65, is refused",
            sql: || format!("SELECT CAST(NULL AS ARRAY<ARRAY<INT{}>>)", "[]".repeat(63)),
            expected_refusal: Some(TYPE_DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a type alternating parenthesised constructors with suffix runs, depth 182, is refused",
            sql: || {
                format!(
                    "SELECT CAST(NULL AS ARRAY(ARRAY(INT{}{})",
                    "[]".repeat(60) + ")",
                    "[]".repeat(60) + ")" + &"[]".repeat(60)
                )
            },
            expected_refusal: Some(TYPE_DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a type alternating quoted parenthesised constructors with suffix runs, depth 182, is refused",
            sql: || {
                format!(
                    "SELECT CAST(NULL AS \"ARRAY\"(\"ARRAY\"(INT{}{})",
                    "[]".repeat(60) + ")",
                    "[]".repeat(60) + ")" + &"[]".repeat(60)
                )
            },
            expected_refusal: Some(TYPE_DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a column alternating quoted STRUCT<...> and ARRAY<...> with suffix runs is refused",
            sql: || {
                let run = "[]".repeat(40);
                format!("CREATE TABLE t (c \"STRUCT\"<a \"ARRAY\"<INT{run}>{run}>{run})")
            },
            expected_refusal: Some(TYPE_DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a column alternating STRUCT(...), MAP(...) and ARRAY<...> with suffix runs is refused",
            sql: || {
                let run = "[]".repeat(30);
                format!(
                    "CREATE TABLE t (c STRUCT(a MAP(INT, ARRAY<OBJECT(b INT{run}){run}>{run}){run}){run})"
                )
            },
            expected_refusal: Some(TYPE_DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a cast to 2 parenthesised constructors around 63 suffixes, depth 65, is refused",
            sql: || format!("SELECT CAST(NULL AS ARRAY(ARRAY(INT{})))", "[]".repeat(63)),
            expected_refusal: Some(TYPE_DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a cast to 2 parenthesised constructors around 62 suffixes, depth 64, is laid out",
            sql: || format!("SELECT CAST(NULL AS ARRAY(ARRAY(INT{})))", "[]".repeat(62)),
            expected_refusal: None,
        },
        test_types::DeepSqlTestCase {
            description: "a cast to 300 nested ARRAY<...> types is refused before parsing",
            sql: || {
                format!(
                    "SELECT CAST(NULL AS {}INT{})",
                    "ARRAY<".repeat(300),
                    ">".repeat(300)
                )
            },
            expected_refusal: Some(TYPE_DEPTH_FAILURE),
        },
        test_types::DeepSqlTestCase {
            description: "a chain of 512 added terms, at the limit, is laid out",
            sql: || format!("SELECT {}", vec!["1"; 512].join(" + ")),
            expected_refusal: None,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            refusal(&(test_case.sql)(), FormatDialect::DuckDB),
            test_case.expected_refusal.map(str::to_string),
            "{}",
            test_case.description
        );
    }
}

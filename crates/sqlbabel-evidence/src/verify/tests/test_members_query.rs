use crate::replay::main::members_query::members_query;
use crate::verify::tests::test_types::MembersQueryTestCase;

#[test]
fn given_a_converted_query_when_its_members_query_is_built_then_every_any_value_collects_its_group()
{
    let test_cases = [
        MembersQueryTestCase {
            description: "one any_value collects its group with list",
            sql: "SELECT g, any_value(x) AS r FROM t GROUP BY g",
            expected_lists: Ok(1),
        },
        MembersQueryTestCase {
            description: "two any_value calls and a FILTER each collect, other aggregates stay",
            sql: "SELECT any_value(x) FILTER (WHERE x IS NOT NULL) AS a, any_value(y) AS b, count(*) AS n FROM t",
            expected_lists: Ok(2),
        },
        MembersQueryTestCase {
            description: "an output wrapper's replacement applies to each listed value",
            sql: "SELECT * REPLACE (upper(r) AS r) FROM (SELECT g, any_value(x) AS r FROM t GROUP BY g) AS o",
            expected_lists: Ok(1),
        },
        MembersQueryTestCase {
            description: "an output wrapper that filters has no members query",
            sql: "SELECT * REPLACE (upper(r) AS r) FROM (SELECT g, any_value(x) AS r FROM t GROUP BY g) AS o WHERE g > 1",
            expected_lists: Err(
                "any_value is not a whole result column of the outer SELECT everywhere it is called",
            ),
        },
        MembersQueryTestCase {
            description: "an any_value inside an expression has no members query",
            sql: "SELECT any_value(x) + 1 AS r FROM t",
            expected_lists: Err(
                "any_value is not a whole result column of the outer SELECT everywhere it is called",
            ),
        },
        MembersQueryTestCase {
            description: "an any_value in a subquery has no members query",
            sql: "SELECT r FROM (SELECT any_value(x) AS r FROM t)",
            expected_lists: Err(
                "any_value is not a whole result column of the outer SELECT everywhere it is called",
            ),
        },
        MembersQueryTestCase {
            description: "a query calling no any_value has no members query",
            sql: "SELECT min(x) AS r FROM t",
            expected_lists: Err("the query calls no any_value"),
        },
    ];
    for test_case in &test_cases {
        let actual = members_query(test_case.sql).map(|sql| {
            (
                sql.matches("list(").count(),
                sql.contains("any_value"),
                (sql.contains("count_star()") || !test_case.sql.contains("count(*)"))
                    && (sql.contains("list_transform(r, (lambda r: upper(r)))")
                        || !test_case.sql.contains("REPLACE")),
            )
        });
        assert_eq!(
            actual,
            test_case
                .expected_lists
                .map(|lists| (lists, false, true))
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

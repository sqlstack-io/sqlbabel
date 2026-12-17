use crate::analysis::tests::helpers::shop_first_outcome;
use crate::analysis::tests::test_types::BuiltFirstValueTestCase;

#[test]
fn given_minhash_states_when_comparing_sets_then_only_endpoints_are_returned() {
    let query = "WITH items AS (SELECT column1 AS grp, column2 AS id FROM VALUES
        ('a',1), ('a',2), ('b',2), ('b',1))
        SELECT APPROXIMATE_SIMILARITY(s) AS similarity FROM
        (SELECT grp, MINHASH(100,id) AS s FROM items GROUP BY grp)";
    let test_cases = [
        BuiltFirstValueTestCase {
            description: "same values in different orders",
            sql: query.to_owned(),
            expected_outcome: Ok("1.0"),
        },
        BuiltFirstValueTestCase {
            description: "no common value",
            sql: query.replace("('b',2), ('b',1)", "('b',3), ('b',4)"),
            expected_outcome: Ok("0.0"),
        },
        BuiltFirstValueTestCase {
            description: "a partial intersection needs the original hashes",
            sql: query.replace("('b',1)", "('b',3)"),
            expected_outcome: Err("equal or disjoint"),
        },
        BuiltFirstValueTestCase {
            description: "state cannot be projected",
            sql: query.replace("APPROXIMATE_SIMILARITY(s)", "s"),
            expected_outcome: Err("MINHASH"),
        },
        BuiltFirstValueTestCase {
            description: "a nullable tuple cannot prove equality",
            sql: query.replace("('b',1)", "('b',NULL)"),
            expected_outcome: Err("nullable tuples need Snowflake's hash functions"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            shop_first_outcome(&test_case.sql, test_case.expected_outcome),
            test_case
                .expected_outcome
                .map(str::to_owned)
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

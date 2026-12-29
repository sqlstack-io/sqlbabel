use crate::analysis::tests::helpers::shop_first_outcome;
use crate::analysis::tests::test_types::{BuiltFirstValueTestCase, FirstValueTestCase};

#[test]
fn given_search_and_relation_readers_when_converting_then_boundaries_are_preserved() {
    let test_cases = [
        FirstValueTestCase {
            description: "an average requiring a fourth decimal place cannot silently round",
            sql: "SELECT AVG(DISTINCT column1::NUMBER(38,0)) AS v FROM VALUES (1), (2), (2), (4)",
            expected_outcome: Err("requires an exact result at scale three"),
        },
        FirstValueTestCase {
            description: "the same instant has two distinct wall clocks in offset text",
            sql: "WITH t AS (SELECT column1 AS x FROM VALUES ('2024-03-01 00:15:01.125 -03:30'), ('2024-03-01 03:45:01.125 +00:00')) SELECT COUNT(DISTINCT TO_VARCHAR(x::TIMESTAMP_TZ(9), 'YYYY-MM-DD HH24:MI:SS.FF9 TZH:TZM')) AS v FROM t",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "epoch text changes from seconds to milliseconds at the first threshold",
            sql: "SELECT TO_VARCHAR(TRY_TO_TIMESTAMP('31535999999'), 'YYYY-MM-DD HH24:MI:SS.FF9') || '/' || TO_VARCHAR(TRY_TO_TIMESTAMP('31536000000'), 'YYYY-MM-DD HH24:MI:SS.FF9') AS v",
            expected_outcome: Ok("2969-05-02 23:59:59.000000000/1971-01-01 00:00:00.000000000"),
        },
        FirstValueTestCase {
            description: "a repeated bucket start stays repeated and generates each missing start once",
            sql: "WITH t AS (SELECT column1::INT AS k FROM VALUES (-3), (0), (0), (10)) SELECT LISTAGG(k, ',') WITHIN GROUP (ORDER BY k) AS v FROM t RESAMPLE(USING k INCREMENT BY 5)",
            expected_outcome: Ok("-5,-3,0,0,5,10"),
        },
        FirstValueTestCase {
            description: "descending JSON order moves JSON null with the other values",
            sql: "SELECT TO_JSON(ARRAY_SORT(PARSE_JSON('[2,null,1]'), FALSE, FALSE)) AS v",
            expected_outcome: Ok("[null,2,1]"),
        },
        FirstValueTestCase {
            description: "a lateral cross join reads both sides of the preceding join",
            sql: "WITH t AS (SELECT column1 AS k FROM VALUES (1),(2)) SELECT SUM(x.n) AS v FROM t a JOIN t b ON b.k > a.k CROSS JOIN LATERAL (SELECT a.k + b.k AS n) x",
            expected_outcome: Ok("3"),
        },
        FirstValueTestCase {
            description: "a lateral outer join cannot drop unmatched rows",
            sql: "SELECT x.n AS v FROM orders o LEFT JOIN LATERAL (SELECT o.customer_id AS n) x ON TRUE",
            expected_outcome: Err("requires a comma or CROSS JOIN"),
        },
        FirstValueTestCase {
            description: "a duplicate key takes its last value without moving another key's value",
            sql: r#"SELECT TO_JSON(PARSE_JSON('{"b":1,"a":2,"b":3,"a":null}', 'd')) AS v"#,
            expected_outcome: Ok(r#"{"a":null,"b":3}"#),
        },
        FirstValueTestCase {
            description: "a filtered integer union ignores the right NULL but drops a NULL probe",
            sql: "WITH t AS (SELECT column1 AS x FROM VALUES (1),(2),(NULL)) SELECT COUNT(*) AS v FROM t WHERE x NOT IN (SELECT 1 UNION ALL SELECT NULL)",
            expected_outcome: Ok("1"),
        },
        FirstValueTestCase {
            description: "a literal table alias preserves numeric ordering and displayed scale",
            sql: "WITH t AS (SELECT column1::NUMBER(6,2) AS x FROM VALUES (10),(2),(NULL)) SELECT LISTAGG(a.x, '|') WITHIN GROUP (ORDER BY a.x) AS v FROM TABLE('t') a",
            expected_outcome: Ok("2.00|10.00"),
        },
        FirstValueTestCase {
            description: "a constant partition cannot produce a finite excess kurtosis",
            sql: "WITH t AS (SELECT column1::INT AS x FROM VALUES (2),(2),(2),(2)) SELECT KURTOSIS(x) OVER () AS v FROM t",
            expected_outcome: Err("Expected at most 1024 whole values"),
        },
        FirstValueTestCase {
            description: "search ignores case but not token boundaries",
            sql: "SELECT SEARCH('blueberry GREEN', 'blue green', SEARCH_MODE => 'AND') AS v",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "a partial octet mask rejects the next network",
            sql: "SELECT SEARCH_IP('192.0.2.128', '192.0.2.0/25') AS v",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "padded address tokens match both a host and its network",
            sql: "SELECT SEARCH_IP('192.000.002.146', '192.0.2.146') AND SEARCH_IP('192.000.002.146', '192.0.2.0/24') AS v",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a mixed IPv6 token must not silently miss its hexadecimal spelling",
            sql: "SELECT SEARCH_IP('2001:db8::192.0.2.1', '2001:db8::c000:201') AS v",
            expected_outcome: Err("mixed IPv6"),
        },
        FirstValueTestCase {
            description: "an OR branch cannot contain a quantified predicate",
            sql: "SELECT customer_id FROM orders WHERE customer_id = 0 OR customer_id < ANY (SELECT customer_id FROM customers)",
            expected_outcome: Err("outside OR"),
        },
        FirstValueTestCase {
            description: "parentheses and AND do not restore permission beneath OR",
            sql: "SELECT customer_id FROM orders WHERE (customer_id > 0 AND customer_id >= ALL (SELECT customer_id FROM customers)) OR customer_id = 0",
            expected_outcome: Err("outside OR"),
        },
        FirstValueTestCase {
            description: "a separate OR alongside an AND filter leaves the quantified comparison valid",
            sql: "SELECT COUNT(*) AS v FROM orders WHERE (customer_id = 1 OR customer_id = 2) AND customer_id >= ALL (SELECT customer_id FROM customers)",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "recursive values can outgrow the seed precision",
            sql: "WITH RECURSIVE seq(i) AS (SELECT 9 UNION ALL SELECT i + 1 FROM seq WHERE i < 11) SELECT MAX(i) AS v FROM seq",
            expected_outcome: Ok("11"),
        },
        FirstValueTestCase {
            description: "a natural join compares the shared customer key",
            sql: "SELECT COUNT(*) AS v FROM orders NATURAL JOIN customers",
            expected_outcome: Ok("3"),
        },
        FirstValueTestCase {
            description: "a count of rows is not a percentage",
            sql: "SELECT COUNT(*) AS v FROM orders SAMPLE (100 ROWS)",
            expected_outcome: Err("unit_after_size"),
        },
        FirstValueTestCase {
            description: "a literal identifier uses the declared column rather than its spelling",
            sql: "SELECT MAX(IDENTIFIER('customer_id')) AS v FROM IDENTIFIER('orders')",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "a spread appends all values before choosing the largest",
            sql: "SELECT GREATEST(1, ** [7, 2], 4) AS v",
            expected_outcome: Ok("7"),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            shop_first_outcome(test_case.sql, test_case.expected_outcome),
            test_case
                .expected_outcome
                .map(str::to_owned)
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_pivot_in_from_when_converting_then_each_listed_key_aggregates_its_group_rows() {
    let source = "(SELECT customer_id, IFF(amount > 3, 'big', 'small') AS k, amount FROM orders)";
    let pivoted = |aggregate: &str, keys: &str, alias: &str| {
        format!("{source} PIVOT({aggregate}(amount) FOR k IN ({keys})) AS p{alias}")
    };
    let test_cases = [
        BuiltFirstValueTestCase {
            description: "SUM of a key sums only that key's rows in the group",
            sql: format!(
                "SELECT p.big || '/' || p.small AS v FROM {} WHERE p.customer_id = 2",
                pivoted("SUM", "'big', 'small'", "(customer_id, big, small)")
            ),
            expected_outcome: Ok("7.50/2.50"),
        },
        BuiltFirstValueTestCase {
            description: "a key alias names the column without changing the comparison text",
            sql: format!(
                "SELECT p.large AS v FROM {} WHERE p.customer_id = 2",
                pivoted("MAX", "'big' AS large", "")
            ),
            expected_outcome: Ok("7.50"),
        },
        BuiltFirstValueTestCase {
            description: "a listed key without rows in the group is NULL",
            sql: format!(
                "SELECT COALESCE(TO_VARCHAR(p.small), 'null') AS v FROM {} WHERE p.customer_id = 1",
                pivoted("MAX", "'big', 'small'", "(customer_id, big, small)")
            ),
            expected_outcome: Ok("null"),
        },
        BuiltFirstValueTestCase {
            description: "a key matches exactly, so a differently cased key is NULL",
            sql: format!(
                "SELECT COALESCE(TO_VARCHAR(p.big), 'null') AS v FROM {} WHERE p.customer_id = 1",
                pivoted("SUM", "'BIG'", "(customer_id, big)")
            ),
            expected_outcome: Ok("null"),
        },
        BuiltFirstValueTestCase {
            description: "an alias column list that misses a column stays refused",
            sql: format!("SELECT * FROM {}", pivoted("SUM", "'big'", "(customer_id)")),
            expected_outcome: Err("alias column list"),
        },
        BuiltFirstValueTestCase {
            description: "an automatic key heading doubles an embedded apostrophe",
            sql: format!(
                "SELECT COALESCE(TO_VARCHAR(p.\"'it''s'\"), 'null') AS v FROM {} WHERE p.customer_id = 1",
                pivoted("SUM", "'it''s'", "")
            ),
            expected_outcome: Ok("null"),
        },
        BuiltFirstValueTestCase {
            description: "without an alias column list a key holding a backslash stays refused",
            sql: format!("SELECT * FROM {}", pivoted("SUM", r"'a\\b'", "")),
            expected_outcome: Err("backslash"),
        },
        BuiltFirstValueTestCase {
            description: "another aggregate stays refused",
            sql: format!(
                "SELECT * FROM {}",
                pivoted("AVG", "'big'", "(customer_id, big)")
            ),
            expected_outcome: Err("other than SUM or MAX"),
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

use crate::analysis::tests::helpers::shop_first_outcome;
use crate::analysis::tests::test_types::FirstValueTestCase;

const TYPED_REFUSAL: &str = "may hold a DATE or timestamp";

#[test]
fn given_typed_leaves_when_compared_then_direct_boxes_keep_their_types_and_ambiguous_text_refuses()
{
    let test_cases = [
        FirstValueTestCase {
            description: "a singleton field comparison preserves both timestamp columns down to nanoseconds",
            sql: "WITH t AS (SELECT '2024-01-01 00:00:00.000000001'::TIMESTAMP_NTZ AS a, '2024-01-01 00:00:00.000000002'::TIMESTAMP_NTZ AS b) SELECT OBJECT_CONSTRUCT('k', a):k = b AS e FROM t",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "the last nanosecond before epoch displays on the previous day",
            sql: "SELECT TO_VARCHAR(TO_VARIANT('1969-12-31 23:59:59.999999999'::TIMESTAMP_NTZ)) AS t",
            expected_outcome: Ok("1969-12-31 23:59:59.999"),
        },
        FirstValueTestCase {
            description: "reading the timestamp back preserves the last nanosecond",
            sql: "SELECT TO_VARIANT('2024-01-01 10:00:00.123456789'::TIMESTAMP_NTZ)::TIMESTAMP_NTZ \
                  = '2024-01-01 10:00:00.123456789'::TIMESTAMP_NTZ AS e",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a scalar and a box compare before millisecond formatting",
            sql: "SELECT '2024-01-01 10:00:00.123456788'::TIMESTAMP_NTZ \
                  <> TO_VARIANT('2024-01-01 10:00:00.123456789'::TIMESTAMP_NTZ) AS e",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a boxed DATE differs from boxed text",
            sql: "SELECT TO_VARIANT('2024-01-01'::DATE) = TO_VARIANT('2024-01-01') AS e",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "a nanosecond distinguishes timestamps with the same displayed milliseconds",
            sql: "SELECT TO_VARIANT('2024-01-01 10:00:00.123456789'::TIMESTAMP_NTZ) \
                  = TO_VARIANT('2024-01-01 10:00:00.123456788'::TIMESTAMP_NTZ) AS e",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "objects holding a DATE and its text differ",
            sql: "SELECT OBJECT_CONSTRUCT('k', '2024-01-01'::DATE) \
                  = OBJECT_CONSTRUCT('k', '2024-01-01') AS e",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "a boxed timestamp differs from boxed text with <>",
            sql: "SELECT TO_VARIANT('2024-01-01 10:00:00'::TIMESTAMP_NTZ) \
                  <> TO_VARIANT('2024-01-01 10:00:00.000') AS e",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a DATE nested in an array, compared with text, is refused",
            sql: "SELECT ARRAY_CONSTRUCT('2024-01-01'::DATE) = PARSE_JSON('[\"2024-01-01\"]') AS e",
            expected_outcome: Err(TYPED_REFUSAL),
        },
        FirstValueTestCase {
            description: "a DATE compared after it passed through a CTE is refused",
            sql: "WITH t AS (SELECT TO_VARIANT('2024-01-01'::DATE) AS v) \
                  SELECT v = PARSE_JSON('\"2024-01-01\"') AS e FROM t",
            expected_outcome: Err(TYPED_REFUSAL),
        },
        FirstValueTestCase {
            description: "PARTITION BY separates a DATE from its text",
            sql: "SELECT COUNT(*) OVER (PARTITION BY IFF(o = 1, TO_VARIANT('2024-01-01'), \
                  TO_VARIANT('2024-01-01'::DATE))) AS n \
                  FROM (SELECT 1 AS o UNION ALL SELECT 2 AS o) AS t",
            expected_outcome: Ok("1"),
        },
        FirstValueTestCase {
            description: "ARRAY_CONTAINS of a DATE in text elements is false",
            sql: "SELECT ARRAY_CONTAINS(TO_VARIANT('2024-01-01'::DATE), \
                  ARRAY_CONSTRUCT('2024-01-01')) AS e",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "a comparison of values proven free of typed leaves converts beside one",
            sql: "SELECT PARSE_JSON('1') = PARSE_JSON('1') AS e, \
                  TO_VARIANT('2024-01-01'::DATE) AS d",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "ARRAY_CONTAINS over a base table's flattened JSON converts beside a typed leaf",
            sql: "SELECT ARRAY_CONTAINS('a'::VARIANT, ARRAY_CONSTRUCT(f.value:k)) AS c, \
                  OBJECT_CONSTRUCT('d', '2024-01-01'::DATE) AS o \
                  FROM events, LATERAL FLATTEN(input => ARRAY_CONSTRUCT(events.payload)) f",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a CTE column built from parsed JSON compares beside a typed leaf",
            sql: "WITH t AS (SELECT PARSE_JSON('{\"k\":1}') AS v, TO_VARIANT('2024-01-01'::DATE) AS d) \
                  SELECT v = PARSE_JSON('{\"k\":1}') AS e FROM t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a lateral alias holding a typed leaf, compared by its text, is refused",
            sql: "SELECT TO_VARIANT('2024-01-01'::DATE) AS d, d = PARSE_JSON('\"2024-01-01\"') AS e",
            expected_outcome: Err(TYPED_REFUSAL),
        },
        FirstValueTestCase {
            description: "a star over a CTE keeps its columns proven free of typed leaves",
            sql: "WITH t AS (SELECT PARSE_JSON('1') AS v), u AS (SELECT * FROM t) \
                  SELECT v = PARSE_JSON('1') AS e, TO_VARIANT('2024-01-01'::DATE) AS d FROM u",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a star over a CTE holding a typed leaf keeps it unproven",
            sql: "WITH t AS (SELECT TO_VARIANT('2024-01-01'::DATE) AS v), u AS (SELECT * FROM t) \
                  SELECT v = PARSE_JSON('\"2024-01-01\"') AS e FROM u",
            expected_outcome: Err(TYPED_REFUSAL),
        },
        FirstValueTestCase {
            description: "a UNION column, not proven free, compared beside a typed leaf is refused",
            sql: "SELECT v = PARSE_JSON('1') AS e FROM (SELECT PARSE_JSON('1') AS v UNION ALL \
                  SELECT TO_VARIANT('2024-01-01'::DATE) AS v) AS t",
            expected_outcome: Err(TYPED_REFUSAL),
        },
        FirstValueTestCase {
            description: "VARIANTs without typed leaves still compare by their text",
            sql: "SELECT OBJECT_CONSTRUCT('k', '2024-01-01') = PARSE_JSON('{\"k\":\"2024-01-01\"}') AS e",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a typed leaf without a comparison by text still converts",
            sql: "SELECT TO_VARIANT('2024-01-01'::DATE) AS v",
            expected_outcome: Ok("\"2024-01-01\""),
        },
        FirstValueTestCase {
            description: "ARRAY_AGG DISTINCT of a VARIANT is refused, as DuckDB compares JSON as written",
            sql: "SELECT ARRAY_AGG(DISTINCT v) AS a FROM (SELECT OBJECT_CONSTRUCT('k', '2024-01-01'::DATE) AS v \
                  UNION ALL SELECT PARSE_JSON('{\"k\":\"2024-01-01\"}') AS v) AS t",
            expected_outcome: Err("ARRAY_AGG DISTINCT removing duplicate VARIANT values"),
        },
        FirstValueTestCase {
            description: "a distinct array size ignores object key order",
            sql: "SELECT ARRAY_SIZE(ARRAY_AGG(DISTINCT v)) AS n FROM (SELECT PARSE_JSON('{\"a\":1,\"b\":2}') AS v \
                  UNION ALL SELECT PARSE_JSON('{\"b\":2,\"a\":1}') AS v) AS t",
            expected_outcome: Ok("1"),
        },
        FirstValueTestCase {
            description: "ANY_VALUE of a VARIANT mixing a typed leaf and its text is refused",
            sql: "SELECT ANY_VALUE(v) AS a FROM (SELECT TO_VARIANT('2024-01-01'::DATE) AS v \
                  UNION ALL SELECT TO_VARIANT('2024-01-01') AS v) AS t",
            expected_outcome: Err(TYPED_REFUSAL),
        },
        FirstValueTestCase {
            description: "MAX_BY of a VARIANT holding a typed leaf is refused",
            sql: "SELECT MAX_BY(v, k) AS a FROM (SELECT 1 AS k, TO_VARIANT('2024-01-01'::DATE) AS v \
                  UNION ALL SELECT 1 AS k, TO_VARIANT('2024-01-01') AS v) AS t",
            expected_outcome: Err(TYPED_REFUSAL),
        },
        FirstValueTestCase {
            description: "an unordered ARRAY_AGG of a VARIANT holding a typed leaf is refused",
            sql: "SELECT ARRAY_AGG(v) AS a FROM (SELECT TO_VARIANT('2024-01-01'::DATE) AS v \
                  UNION ALL SELECT TO_VARIANT('2024-01-01') AS v) AS t",
            expected_outcome: Err(TYPED_REFUSAL),
        },
        FirstValueTestCase {
            description: "ANY_VALUE of a base table's VARIANT still converts",
            sql: "SELECT ANY_VALUE(payload) AS a FROM events WHERE payload:k::VARCHAR = 'a'",
            expected_outcome: Ok("{\"k\":\"a\"}"),
        },
        FirstValueTestCase {
            description: "SELECT DISTINCT over a VARIANT counts objects differing only in key order once",
            sql: "SELECT COUNT(*) AS n FROM (SELECT DISTINCT v FROM (SELECT PARSE_JSON('{\"a\":1,\"b\":2}') AS v \
                  UNION ALL SELECT PARSE_JSON('{\"b\":2,\"a\":1}') AS v) AS t) AS u",
            expected_outcome: Ok("1"),
        },
        FirstValueTestCase {
            description: "SELECT DISTINCT without a VARIANT still converts",
            sql: "SELECT COUNT(*) AS n FROM (SELECT DISTINCT note FROM customers) AS t",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "UNION of a VARIANT and NULL removes duplicates by the text Snowflake writes",
            sql: "SELECT COUNT(*) AS n FROM (SELECT PARSE_JSON('1') AS v UNION SELECT NULL AS v) AS t",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "UNION of a VARIANT holding a typed leaf and its text is refused",
            sql: "SELECT COUNT(*) AS n FROM (SELECT TO_VARIANT('2024-01-01'::DATE) AS v \
                  UNION SELECT TO_VARIANT('2024-01-01') AS v) AS t",
            expected_outcome: Err(TYPED_REFUSAL),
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
fn given_variants_whose_typed_leaves_are_one_kind_when_compared_then_they_convert_as_recorded() {
    let test_cases = [
        FirstValueTestCase {
            description: "a projected DATE leaf survives an identity VARIANT cast",
            sql: "WITH t AS (SELECT TO_VARIANT(DATE '2024-02-29')::VARIANT AS v) SELECT IS_DATE(v) AS d FROM t",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "a container holding only dates is not itself a DATE",
            sql: "SELECT IS_DATE(ARRAY_CONSTRUCT(DATE '2024-02-29')) AS d",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "a timestamp without a zone is not a local timestamp",
            sql: "WITH t AS (SELECT TO_VARIANT('2024-02-29'::TIMESTAMP_NTZ) AS v) SELECT IS_TIMESTAMP_LTZ(v) AS d FROM t",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "= of arrays of equal DATEs is true",
            sql: "SELECT ARRAY_CONSTRUCT('2024-01-01'::DATE) = ARRAY_CONSTRUCT('2024-01-01'::DATE) AS e",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "<> of arrays of timestamps a millisecond apart is true",
            sql: "SELECT ARRAY_CONSTRUCT('2024-01-01 10:00:00.001'::TIMESTAMP_NTZ) \
                  <> ARRAY_CONSTRUCT('2024-01-01 10:00:00'::TIMESTAMP_NTZ) AS e",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "IS NOT DISTINCT FROM of objects holding NTZ(3) and NTZ(9) of one value is true",
            sql: "SELECT OBJECT_CONSTRUCT('k', '2024-01-01 12:00:00.123'::TIMESTAMP_NTZ(3)) \
                  IS NOT DISTINCT FROM OBJECT_CONSTRUCT('k', '2024-01-01 12:00:00.123'::TIMESTAMP_NTZ(9)) AS e",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "IS DISTINCT FROM of arrays of different DATEs is true",
            sql: "SELECT ARRAY_CONSTRUCT('2024-01-02'::DATE) \
                  IS DISTINCT FROM ARRAY_CONSTRUCT('2024-01-03'::DATE) AS e",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "EXCEPT of arrays of timestamps keeps only the unequal row",
            sql: "SELECT COUNT(*) AS n FROM (SELECT ARRAY_CONSTRUCT('2024-01-01 10:00:00'::TIMESTAMP_NTZ) AS v \
                  UNION ALL SELECT ARRAY_CONSTRUCT('2024-01-01 11:00:00'::TIMESTAMP_NTZ) AS v \
                  EXCEPT SELECT ARRAY_CONSTRUCT('2024-01-01 10:00:00'::TIMESTAMP_NTZ) AS v) AS t",
            expected_outcome: Ok("1"),
        },
        FirstValueTestCase {
            description: "INTERSECT of objects of DATEs keeps the shared one",
            sql: "SELECT COUNT(*) AS n FROM (SELECT v FROM (SELECT OBJECT_CONSTRUCT('k', '2024-01-01'::DATE) AS v \
                  UNION ALL SELECT OBJECT_CONSTRUCT('k', '2024-01-02'::DATE) AS v) AS l \
                  INTERSECT SELECT OBJECT_CONSTRUCT('k', '2024-01-02'::DATE) AS v) AS t",
            expected_outcome: Ok("1"),
        },
        FirstValueTestCase {
            description: "UNION of VARIANTs of equal timestamps removes the duplicate",
            sql: "SELECT COUNT(*) AS n FROM (SELECT TO_VARIANT('2024-01-01 10:00:00'::TIMESTAMP_NTZ) AS v \
                  UNION SELECT TO_VARIANT('2024-01-01 10:00:00'::TIMESTAMP_NTZ(3)) AS v) AS t",
            expected_outcome: Ok("1"),
        },
        FirstValueTestCase {
            description: "SELECT DISTINCT over arrays of DATEs counts equal ones once",
            sql: "SELECT COUNT(*) AS n FROM (SELECT DISTINCT v FROM (SELECT ARRAY_CONSTRUCT('2024-01-01'::DATE) AS v \
                  UNION ALL SELECT ARRAY_CONSTRUCT('2024-01-01'::DATE) AS v \
                  UNION ALL SELECT ARRAY_CONSTRUCT('2024-01-02'::DATE) AS v) AS t) AS u",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "GROUP BY a VARIANT of timestamps groups equal ones",
            sql: "SELECT MAX(n) AS m FROM (SELECT COUNT(*) AS n FROM (SELECT TO_VARIANT('2024-01-01 10:00:00'::TIMESTAMP_NTZ) AS v \
                  UNION ALL SELECT TO_VARIANT('2024-01-01 10:00:00'::TIMESTAMP_NTZ) AS v \
                  UNION ALL SELECT TO_VARIANT('2024-01-01 10:00:01'::TIMESTAMP_NTZ) AS v) AS t GROUP BY v) AS g",
            expected_outcome: Ok("2"),
        },
        FirstValueTestCase {
            description: "an ordered ARRAY_AGG of timestamps cast to ARRAY equals the array of the same timestamps",
            sql: "SELECT (SELECT ARRAY_AGG(t) WITHIN GROUP (ORDER BY t)::ARRAY FROM (SELECT '2026-03-08 01:15:00'::TIMESTAMP_NTZ AS t \
                  UNION ALL SELECT '2026-03-08 01:45:00'::TIMESTAMP_NTZ AS t) AS s) \
                  = ARRAY_CONSTRUCT('2026-03-08 01:15:00'::TIMESTAMP_NTZ, '2026-03-08 01:45:00'::TIMESTAMP_NTZ) AS e",
            expected_outcome: Ok("true"),
        },
        FirstValueTestCase {
            description: "an ordinary numeric array still compares when no temporal key applies",
            sql: "WITH t AS (SELECT 7 AS i) SELECT i FROM (SELECT i, ARRAY_CONSTRUCT(i) AS v FROM t \
                  INTERSECT SELECT i, CASE i WHEN 7 THEN ARRAY_CONSTRUCT(i) END FROM t)",
            expected_outcome: Ok("7"),
        },
        FirstValueTestCase {
            description: "the comparison key cannot replace a visible VARIANT",
            sql: "WITH t AS (SELECT 7 AS i, '2024-01-01'::DATE AS d) SELECT v FROM (\
                  SELECT i, OBJECT_CONSTRUCT('k', d) AS v FROM t INTERSECT SELECT i, \
                  CASE i WHEN 7 THEN OBJECT_CONSTRUCT('k', d::VARCHAR) END FROM t)",
            expected_outcome: Err(TYPED_REFUSAL),
        },
        FirstValueTestCase {
            description: "EXCEPT of an array of a DATE and an array of its text is refused",
            sql: "SELECT COUNT(*) AS n FROM (SELECT ARRAY_CONSTRUCT('2024-01-01'::DATE) AS v \
                  EXCEPT SELECT ARRAY_CONSTRUCT('2024-01-01') AS v) AS t",
            expected_outcome: Err(TYPED_REFUSAL),
        },
        FirstValueTestCase {
            description: "= of a DATE and its midnight timestamp in arrays is false",
            sql: "SELECT ARRAY_CONSTRUCT('2024-01-01'::DATE) \
                  = ARRAY_CONSTRUCT('2024-01-01 00:00:00'::TIMESTAMP_NTZ) AS e",
            expected_outcome: Ok("false"),
        },
        FirstValueTestCase {
            description: "a CASE mixing DATE and timestamp arrays, grouped, is refused",
            sql: "SELECT COUNT(*) AS n FROM (SELECT o, CASE o WHEN 1 THEN ARRAY_CONSTRUCT('2024-01-01'::DATE) \
                  ELSE ARRAY_CONSTRUCT('2024-01-01 00:00:00'::TIMESTAMP_NTZ) END AS v \
                  FROM (SELECT 1 AS o UNION ALL SELECT 2 AS o) AS s) AS t GROUP BY v",
            expected_outcome: Err(TYPED_REFUSAL),
        },
        FirstValueTestCase {
            description: "an array a DATE array gained a text element through is refused",
            sql: "SELECT ARRAY_APPEND(ARRAY_CONSTRUCT('2024-01-01'::DATE), '2024-01-01') \
                  = ARRAY_APPEND(ARRAY_CONSTRUCT('2024-01-01'::DATE), '2024-01-01') AS e",
            expected_outcome: Err(TYPED_REFUSAL),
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

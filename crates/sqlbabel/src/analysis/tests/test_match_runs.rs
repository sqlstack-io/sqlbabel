use crate::analysis::tests::helpers::shop_first_outcome;
use crate::analysis::tests::test_types::BuiltFirstValueTestCase;

#[test]
fn given_a_reversal_when_skipping_then_only_the_requested_boundary_overlaps() {
    let query = "WITH items AS (SELECT column1::INT AS id, column2::INT AS qty FROM VALUES
        (1,9),(2,7),(3,4),(4,8),(5,3),(6,5),(7,6))
        SELECT lo FROM items MATCH_RECOGNIZE(ORDER BY id
        MEASURES MATCH_NUMBER() AS mn, FIRST(id) AS lo, COUNT(fall.*) AS n
        ONE ROW PER MATCH AFTER MATCH SKIP TO LAST rise PATTERN (base fall+ rise+)
        DEFINE fall AS qty < LAG(qty), rise AS qty > LAG(qty)) ORDER BY mn DESC";
    let test_cases = [
        BuiltFirstValueTestCase {
            description: "the second match starts on the last rise of the first",
            sql: query.to_owned(),
            expected_outcome: Ok("4"),
        },
        BuiltFirstValueTestCase {
            description: "skipping past the last rise leaves no second match",
            sql: query.replace("TO LAST rise", "PAST LAST ROW"),
            expected_outcome: Ok("1"),
        },
        BuiltFirstValueTestCase {
            description: "both falling rows belong to the first match",
            sql: query
                .replace("SELECT lo", "SELECT n")
                .replace("mn DESC", "mn ASC"),
            expected_outcome: Ok("2"),
        },
        BuiltFirstValueTestCase {
            description: "a different skip target cannot reuse the same boundary",
            sql: query.replace("TO LAST rise", "TO LAST fall"),
            expected_outcome: Err("one greedy row pattern"),
        },
        BuiltFirstValueTestCase {
            description: "the two directions must compare the same coordinate",
            sql: query.replace("qty > LAG(qty)", "id > LAG(id)"),
            expected_outcome: Err("one greedy row pattern"),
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

#[test]
fn given_greedy_runs_when_a_tail_is_short_then_only_complete_matches_are_numbered() {
    let query = "WITH items AS (SELECT column1::INT AS id, column2::INT AS qty FROM VALUES
        (1,0),(2,1),(3,2),(4,3),(5,4),(6,0),(7,1),(8,2))
        SELECT mn, lo, hi FROM items MATCH_RECOGNIZE(ORDER BY id
        MEASURES MATCH_NUMBER() AS mn, FIRST(id) AS lo, LAST(id) AS hi
        ONE ROW PER MATCH PATTERN (rise{2,3}) DEFINE rise AS qty > LAG(qty)) ORDER BY mn DESC";
    let test_cases = [
        BuiltFirstValueTestCase {
            description: "an optional rise consumes only one row after a drop",
            sql: query
                .replace("mn, lo, hi", "hi")
                .replace("rise{2,3}", "drop_row rise?")
                .replace("DEFINE rise", "DEFINE drop_row AS qty < LAG(qty), rise"),
            expected_outcome: Ok("7"),
        },
        BuiltFirstValueTestCase {
            description: "a prefix overlapping the repeated symbol is not a run boundary",
            sql: query
                .replace("rise{2,3}", "base rise?")
                .replace("DEFINE rise", "DEFINE base AS qty > LAG(qty), rise"),
            expected_outcome: Err("one greedy row pattern"),
        },
        BuiltFirstValueTestCase {
            description: "omitted empty matches still consume a number",
            sql: query
                .replace("mn, lo, hi", "mn")
                .replace(", FIRST(id) AS lo, LAST(id) AS hi", "")
                .replace(
                    "ONE ROW PER MATCH PATTERN (rise{2,3})",
                    "ALL ROWS PER MATCH OMIT EMPTY MATCHES PATTERN (rise*)",
                ),
            expected_outcome: Ok("4"),
        },
        BuiltFirstValueTestCase {
            description: "the unconditional prefix starts the next run at its local minimum",
            sql: query
                .replace("mn, lo, hi", "lo")
                .replace("rise{2,3}", "base rise+"),
            expected_outcome: Ok("6"),
        },
        BuiltFirstValueTestCase {
            description: "a conditional prefix cannot be assumed true",
            sql: query
                .replace("rise{2,3}", "base rise+")
                .replace("DEFINE rise", "DEFINE base AS FALSE, rise"),
            expected_outcome: Err("one greedy row pattern"),
        },
        BuiltFirstValueTestCase {
            description: "the short tail does not consume a number",
            sql: query.to_owned(),
            expected_outcome: Ok("2"),
        },
        BuiltFirstValueTestCase {
            description: "the first match consumes three rows",
            sql: query
                .replace("mn, lo, hi", "hi")
                .replace("mn DESC", "mn ASC"),
            expected_outcome: Ok("4"),
        },
        BuiltFirstValueTestCase {
            description: "reluctant repetition",
            sql: query.replace("rise{2,3}", "rise{2,3}?"),
            expected_outcome: Err("one greedy row pattern"),
        },
        BuiltFirstValueTestCase {
            description: "order ties",
            sql: query.replace("(5,4)", "(4,4)"),
            expected_outcome: Err("ambiguous MATCH_RECOGNIZE order"),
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

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::steps::main::marked::marked;
use crate::steps::main::rewritten::rewritten;
use crate::steps::main::sites::sites;
use crate::steps::tests::helpers::{lowered, marked_pair};
use crate::steps::tests::test_types::RewrittenTestCase;
use crate::variants::main::json_array_contains::json_array_contains;

/// ARRAY_CONTAINS's first guard message, as its block raises it before raise IDs are placed.
const NON_ARRAY: &str = "json_fidelity#?: ARRAY_CONTAINS of a value other than an array";
/// A needle whose own text spells the first guard's raise.
const SPELLED_NEEDLE: &str = "CAST(CAST('json_fidelity#?: ARRAY_CONTAINS of a value other than an array' AS INTEGER) AS \"NULL\")";

/// `sql` with the last raise of [`NON_ARRAY`], the block's own, reworded: only the needle still spells it.
fn reworded(sql: &str) -> String {
    let at = sql.rfind(NON_ARRAY).expect("the block raises the guard");
    format!(
        "{}json_fidelity#?: reworded{}",
        &sql[..at],
        &sql[at + NON_ARRAY.len()..]
    )
}

fn contains_site(log: &ProvenanceLog, needle: &str) -> String {
    let site = marked("snowflake.array_contains", &[needle, "a"], log).expect("registered");
    format!("SELECT {site} AS r")
}

#[test]
fn given_step_sites_when_rewriting_for_a_writer_then_each_site_it_lowers_becomes_a_step_call() {
    let test_cases = [
        RewrittenTestCase {
            description: "one site, its operand used twice in the lowering, called once",
            marked: |log| format!("SELECT {} AS r", marked_pair(log, "x.n", "['k']")),
            lowers: true,
            expected_sql: "SELECT sqlbabel_step('test.pair', x.n, ['k']) AS r".to_owned(),
        },
        RewrittenTestCase {
            description: "a writer that lowers no step keeps the reader's SQL",
            marked: |log| format!("SELECT {} AS r", marked_pair(log, "x.n", "['k']")),
            lowers: false,
            expected_sql: format!("SELECT {} AS r", lowered("x.n", "['k']")),
        },
        RewrittenTestCase {
            description: "a site inside an operand becomes a call inside the outer call",
            marked: |log| {
                let inner = marked_pair(log, "1", "l");
                format!("SELECT {}", marked_pair(log, &inner, "m"))
            },
            lowers: true,
            expected_sql: "SELECT sqlbabel_step('test.pair', sqlbabel_step('test.pair', 1, l), m)"
                .to_owned(),
        },
        RewrittenTestCase {
            description: "two sites side by side",
            marked: |log| {
                let first = marked_pair(log, "a", "l");
                format!("SELECT {first}, {}", marked_pair(log, "b", "m"))
            },
            lowers: true,
            expected_sql:
                "SELECT sqlbabel_step('test.pair', a, l), sqlbabel_step('test.pair', b, m)"
                    .to_owned(),
        },
        RewrittenTestCase {
            description: "a guarded site carries each guard message its block raises, after its operands",
            marked: |log| contains_site(log, "v"),
            lowers: true,
            expected_sql: format!(
                "SELECT sqlbabel_step('snowflake.array_contains', v, a, '{NON_ARRAY}', 'json_fidelity#?: ARRAY_CONTAINS comparing decimal or nested values') AS r"
            ),
        },
        RewrittenTestCase {
            description: "a guard message only an operand's own text spells is no guard, so the site keeps its SQL",
            marked: |log| reworded(&contains_site(log, SPELLED_NEEDLE)),
            lowers: true,
            expected_sql: reworded(&format!(
                "SELECT {} AS r",
                json_array_contains((SPELLED_NEEDLE, "a"), &ProvenanceLog::default())
            )),
        },
    ];
    for test_case in test_cases {
        let log = Default::default();
        let marked = (test_case.marked)(&log);
        let (sql, found) = sites(&marked, &log).expect(test_case.description);
        let lowers = test_case.lowers;
        assert_eq!(
            rewritten(&sql, &found, |_| lowers),
            test_case.expected_sql,
            "{}",
            test_case.description
        );
    }
}

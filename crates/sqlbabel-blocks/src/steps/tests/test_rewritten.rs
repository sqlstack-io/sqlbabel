use crate::steps::main::rewritten::rewritten;
use crate::steps::main::sites::sites;
use crate::steps::tests::helpers::{lowered, marked_pair};
use crate::steps::tests::test_types::RewrittenTestCase;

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

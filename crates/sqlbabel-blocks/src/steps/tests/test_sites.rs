use crate::steps::_helpers::marking::opened;
use crate::steps::constants::{MARKER_CLOSE, MARKER_OPEN};
use crate::steps::main::sites::sites;
use crate::steps::tests::helpers::{PAIR, lowered, marked_pair, spanned};
use crate::steps::tests::test_types::{RefusalTestCase, SitesTestCase, SpannedSite};

#[test]
fn given_marked_step_sites_when_stripping_then_the_sql_is_unmarked_and_spans_hold_each_lowering_and_operand()
 {
    let inner = lowered("1", "l");
    let test_cases = [
        SitesTestCase {
            description: "one site, its number operand used twice",
            marked: |log| format!("SELECT {} AS r", marked_pair(log, "x.n", "['k']")),
            expected_sql: format!("SELECT {} AS r", lowered("x.n", "['k']")),
            expected_sites: vec![(
                "test.pair".to_owned(),
                vec![lowered("x.n", "['k']")],
                vec![vec!["x.n".into(), "x.n".into()], vec!["['k']".into()]],
            )],
        },
        SitesTestCase {
            description: "a site inside an operand appears wherever the outer lowering repeats it",
            marked: |log| {
                let inner = marked_pair(log, "1", "l");
                marked_pair(log, &inner, "m")
            },
            expected_sql: lowered(&inner, "m"),
            expected_sites: vec![
                (
                    "test.pair".to_owned(),
                    vec![inner.clone(), inner.clone()],
                    vec![vec!["1".into(); 4], vec!["l".into(); 2]],
                ),
                (
                    "test.pair".to_owned(),
                    vec![lowered(&inner, "m")],
                    vec![vec![inner.clone(), inner.clone()], vec!["m".into()]],
                ),
            ],
        },
        SitesTestCase {
            description: "a registered site whose lowering was dropped is not a site",
            marked: |log| {
                let _ = marked_pair(log, "a", "b");
                "SELECT 1".to_owned()
            },
            expected_sql: "SELECT 1".to_owned(),
            expected_sites: Vec::new(),
        },
    ];
    for test_case in test_cases {
        let log = Default::default();
        let marked = (test_case.marked)(&log);
        let (sql, found) = sites(&marked, &log).expect(test_case.description);
        assert_eq!(sql, test_case.expected_sql, "{}", test_case.description);
        let found: Vec<SpannedSite> = found
            .iter()
            .map(|site| {
                let (lowerings, operands) = spanned(&sql, site);
                (site.step.clone(), lowerings, operands)
            })
            .collect();
        assert_eq!(found, test_case.expected_sites, "{}", test_case.description);
    }
}

#[test]
fn given_malformed_step_markers_when_stripping_then_the_statement_refuses() {
    let test_cases = [
        RefusalTestCase {
            description: "an operand marker closing outside its site",
            expected_reason: "out of order",
            marked: |log| {
                let (site, _) = opened(&PAIR, &["a", "b"], log).expect("two operands");
                format!(
                    "{MARKER_OPEN}s{site}{MARKER_CLOSE}{MARKER_OPEN}o{site}.0{MARKER_CLOSE}a{MARKER_OPEN}/s{site}{MARKER_CLOSE}{MARKER_OPEN}/o{site}.0{MARKER_CLOSE}"
                )
            },
        },
        RefusalTestCase {
            description: "a site the log never registered",
            expected_reason: "unregistered site",
            marked: |_| format!("{MARKER_OPEN}s9{MARKER_CLOSE}x{MARKER_OPEN}/s9{MARKER_CLOSE}"),
        },
        RefusalTestCase {
            description: "an operand past the step's operands",
            expected_reason: "unregistered site",
            marked: |log| {
                let (site, _) = opened(&PAIR, &["a", "b"], log).expect("two operands");
                format!(
                    "{MARKER_OPEN}o{site}.5{MARKER_CLOSE}x{MARKER_OPEN}/o{site}.5{MARKER_CLOSE}"
                )
            },
        },
        RefusalTestCase {
            description: "a marker without its closing delimiter",
            expected_reason: "unclosed step marker",
            marked: |_| format!("{MARKER_OPEN}s0x"),
        },
        RefusalTestCase {
            description: "a site never closed",
            expected_reason: "unbalanced",
            marked: |log| {
                let (site, marked) = opened(&PAIR, &["a", "b"], log).expect("two operands");
                format!("{MARKER_OPEN}s{site}{MARKER_CLOSE}{}", marked[0])
            },
        },
        RefusalTestCase {
            description: "a stray closing delimiter, as text holding one would leave",
            expected_reason: "unbalanced",
            marked: |_| format!("'x{MARKER_CLOSE}'"),
        },
    ];
    for test_case in test_cases {
        let log = Default::default();
        let marked = (test_case.marked)(&log);
        let reason = sites(&marked, &log).err().unwrap_or_default();
        assert!(
            reason.contains(test_case.expected_reason),
            "{}: {reason}",
            test_case.description
        );
    }
    let log = Default::default();
    assert!(
        opened(&PAIR, &["a"], &log).is_err(),
        "one operand for a two-operand step"
    );
}

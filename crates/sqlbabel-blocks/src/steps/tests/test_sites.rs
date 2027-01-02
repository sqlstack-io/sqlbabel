use crate::steps::_helpers::sites::marking::opened;
use crate::steps::constants::{MARKER_CLOSE, MARKER_OPEN};
use crate::steps::main::site_step::site_step;
use crate::steps::main::sites::sites;
use crate::steps::models::{ArrayStep, ElementKind, MapStep, ScalarOperand, TupleStep};
use crate::steps::tests::helpers::{PAIR, forged, lowered, marked_pair, spanned};
use crate::steps::tests::test_types::{
    ConstructorSignatureTestCase, MarkedOperandTestCase, RefusalTestCase, SitesTestCase,
    SpannedSite,
};

#[test]
fn given_resolved_map_keys_when_marking_then_changed_literals_fail_and_positions_stay_paired() {
    let text = ScalarOperand {
        kind: ElementKind::String,
        nullable: false,
    };
    let integer = |signed, bits| ScalarOperand {
        kind: ElementKind::Integer { signed, bits },
        nullable: false,
    };
    let left = ("CAST(1 AS UTINYINT)", integer(false, 8));
    let right = ("CAST(-2 AS SMALLINT)", integer(true, 16));
    let pair = |other| vec![left, ("'a'", text), other, ("'b'", text)];
    let step = MapStep::resolve(&pair(right)).expect("two distinct keys");
    let test_cases = [
        ConstructorSignatureTestCase {
            description: "distinct signed and unsigned keys",
            operands: pair(right),
            expected_accepted: true,
        },
        ConstructorSignatureTestCase {
            description: "same type, different literal",
            operands: pair(("CAST(-3 AS SMALLINT)", right.1)),
            expected_accepted: false,
        },
        ConstructorSignatureTestCase {
            description: "duplicate after widening",
            operands: pair(("CAST(1 AS SMALLINT)", right.1)),
            expected_accepted: false,
        },
    ];
    for test_case in test_cases {
        let log = sqlbabel_diagnostics::provenance::models::ProvenanceLog::default();
        let marked = step.marked(&test_case.operands, &log).ok().map(|sql| {
            let (plain, found) = sites(&sql, &log).expect(test_case.description);
            (site_step(&found[0]), spanned(&plain, &found[0]).1, plain)
        });
        let expected = test_case.expected_accepted.then(|| (
            step.key(),
            test_case.operands.iter().map(|(sql, _)| vec![(*sql).to_owned()]).collect::<Vec<_>>(),
            "map([CAST(CAST(1 AS UTINYINT) AS SMALLINT), CAST(CAST(-2 AS SMALLINT) AS SMALLINT)], [CAST('a' AS VARCHAR), CAST('b' AS VARCHAR)])".to_owned()
        ));
        assert_eq!(
            (marked, step.lower(&test_case.operands).is_ok()),
            (expected, test_case.expected_accepted),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_constructor_signature_when_marking_or_lowering_then_every_operand_must_match() {
    let left = ScalarOperand {
        kind: ElementKind::Float32,
        nullable: false,
    };
    let right = ScalarOperand {
        kind: ElementKind::Integer {
            signed: true,
            bits: 32,
        },
        nullable: true,
    };
    let step = ArrayStep::resolve(&[left, right]).expect("Float32 and nullable Int32");
    let tuple = TupleStep::resolve(&[left, right]).expect("two positional fields");
    let integer = |signed, bits| ScalarOperand {
        kind: ElementKind::Integer { signed, bits },
        ..right
    };
    let test_cases = [
        ConstructorSignatureTestCase {
            description: "the resolved signature",
            operands: vec![("a", left), ("1", right)],
            expected_accepted: true,
        },
        ConstructorSignatureTestCase {
            description: "same value but a narrower signed integer",
            operands: vec![("a", left), ("1", integer(true, 16))],
            expected_accepted: false,
        },
        ConstructorSignatureTestCase {
            description: "same value but an unsigned integer",
            operands: vec![("a", left), ("1", integer(false, 32))],
            expected_accepted: false,
        },
        ConstructorSignatureTestCase {
            description: "missing operand",
            operands: vec![("a", left)],
            expected_accepted: false,
        },
        ConstructorSignatureTestCase {
            description: "reordered operands",
            operands: vec![("a", right), ("b", left)],
            expected_accepted: false,
        },
        ConstructorSignatureTestCase {
            description: "different nullability",
            operands: vec![
                ("a", left),
                (
                    "b",
                    ScalarOperand {
                        nullable: false,
                        ..right
                    },
                ),
            ],
            expected_accepted: false,
        },
    ];
    for test_case in test_cases {
        let log = sqlbabel_diagnostics::provenance::models::ProvenanceLog::default();
        let site_key = |marked: Result<String, String>| {
            let (_, found) = sites(&marked.ok()?, &log).expect(test_case.description);
            let [site] = found.as_slice() else {
                return None;
            };
            Some(site_step(site))
        };
        assert_eq!(
            (
                step.lower(&test_case.operands)
                    .ok()
                    .map(|sql| (step.result(), sql)),
                site_key(step.marked(&test_case.operands, &log)),
                tuple.lower(&test_case.operands).ok(),
                site_key(tuple.marked(&test_case.operands, &log)),
            ),
            (
                test_case.expected_accepted.then(|| (
                    ("Float64", true, "DOUBLE"),
                    "[CAST(a AS DOUBLE), CAST(1 AS DOUBLE)]".to_owned()
                )),
                test_case.expected_accepted.then(|| step.key()),
                test_case.expected_accepted.then(|| "row(a, 1)".to_owned()),
                test_case.expected_accepted.then(|| tuple.key()),
            ),
            "{}",
            test_case.description
        );
    }
}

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
            description: "a query's text spelling a marker without the conversion's nonce stays text beside a real site",
            marked: |log| {
                format!(
                    "SELECT {} AS a, '{MARKER_OPEN}s0{MARKER_CLOSE}x{MARKER_OPEN}/s0{MARKER_CLOSE}' AS t",
                    marked_pair(log, "x.n", "l")
                )
            },
            expected_sql: format!(
                "SELECT {} AS a, '{MARKER_OPEN}s0{MARKER_CLOSE}x{MARKER_OPEN}/s0{MARKER_CLOSE}' AS t",
                lowered("x.n", "l")
            ),
            expected_sites: vec![(
                "test.pair".to_owned(),
                vec![lowered("x.n", "l")],
                vec![vec!["x.n".into(), "x.n".into()], vec!["l".into()]],
            )],
        },
        SitesTestCase {
            description: "delimiters in a query's text with no site registered stay text",
            marked: |_| format!("SELECT '{MARKER_OPEN}ab' = '{MARKER_OPEN}ab', 'x{MARKER_CLOSE}'"),
            expected_sql: format!(
                "SELECT '{MARKER_OPEN}ab' = '{MARKER_OPEN}ab', 'x{MARKER_CLOSE}'"
            ),
            expected_sites: Vec::new(),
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
                let (site, _) = opened(&PAIR, &["a", "b"], &[], log).expect("two operands");
                [
                    forged(log, &format!("s{site}")),
                    forged(log, &format!("o{site}.0")),
                    "a".to_owned(),
                    forged(log, &format!("/s{site}")),
                    forged(log, &format!("/o{site}.0")),
                ]
                .concat()
            },
        },
        RefusalTestCase {
            description: "a site the log never registered",
            expected_reason: "unregistered site",
            marked: |log| {
                let _ = marked_pair(log, "a", "b");
                format!("{}x{}", forged(log, "s9"), forged(log, "/s9"))
            },
        },
        RefusalTestCase {
            description: "an operand past the step's operands",
            expected_reason: "unregistered site",
            marked: |log| {
                let (site, _) = opened(&PAIR, &["a", "b"], &[], log).expect("two operands");
                format!(
                    "{}x{}",
                    forged(log, &format!("o{site}.5")),
                    forged(log, &format!("/o{site}.5"))
                )
            },
        },
        RefusalTestCase {
            description: "a marker without its closing delimiter",
            expected_reason: "unclosed step marker",
            marked: |log| {
                let _ = marked_pair(log, "a", "b");
                forged(log, "s0x").trim_end_matches(MARKER_CLOSE).to_owned()
            },
        },
        RefusalTestCase {
            description: "a site never closed",
            expected_reason: "unbalanced",
            marked: |log| {
                let (site, marked) = opened(&PAIR, &["a", "b"], &[], log).expect("two operands");
                format!("{}{}", forged(log, &format!("s{site}")), marked[0])
            },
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
        opened(&PAIR, &["a"], &[], &log).is_err(),
        "one operand for a two-operand step"
    );
}

#[test]
fn given_a_number_step_over_a_narrow_decimal_literal_when_marking_then_the_stripped_sql_folds_the_literal_as_the_unmarked_lowering_does()
 {
    use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

    use crate::steps::main::all_steps::all_steps;
    use crate::steps::main::marked::marked;

    let column = SnowflakeType::Number {
        precision: 10,
        scale: 0,
    };
    let test_cases = [
        MarkedOperandTestCase {
            description: "a literal cast to a narrower DECIMAL is cast to 38 digits once",
            left: "CAST(10 AS DECIMAL(2,0))",
            left_type: SnowflakeType::Number {
                precision: 2,
                scale: 0,
            },
            expected_widened: "CAST(10 AS DECIMAL(38,0))",
        },
        MarkedOperandTestCase {
            description: "a column keeps its own cast to 38 digits",
            left: "\"INPUT\".\"B\"",
            left_type: column,
            expected_widened: "CAST(\"INPUT\".\"B\" AS DECIMAL(38,0))",
        },
    ];
    let step = all_steps()
        .iter()
        .find(|step| step.id == "snowflake.subtract")
        .expect("the subtract step is registered");
    for test_case in test_cases {
        let log = sqlbabel_diagnostics::provenance::models::ProvenanceLog::default();
        let operands = [test_case.left, "\"INPUT\".\"A\""];
        let types = [test_case.left_type, column];
        let owned: Vec<String> = operands.iter().map(|o| (*o).to_owned()).collect();
        let unmarked = (step.lowering)(&owned, &types, &log).expect(test_case.description);
        let site =
            marked("snowflake.subtract", &operands, &types, &log).expect(test_case.description);
        let (stripped, _) = sites(&site, &log).expect(test_case.description);
        assert_eq!(
            (
                stripped.as_str(),
                unmarked.contains(test_case.expected_widened)
            ),
            (unmarked.as_str(), true),
            "{}",
            test_case.description
        );
    }
}

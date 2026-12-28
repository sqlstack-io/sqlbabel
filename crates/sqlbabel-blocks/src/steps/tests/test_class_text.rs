use crate::steps::_helpers::proofs::classes::class_text;
use crate::steps::tests::test_types::ClassTextTestCase;

#[test]
fn given_a_lowering_when_blanking_its_literals_then_only_its_structure_remains() {
    let test_cases = [
        ClassTextTestCase {
            description: "type-derived numbers are blanked",
            sql: "CAST(x AS DECIMAL(10,10))",
            expected_text: "CAST(x AS DECIMAL(#,#))",
        },
        ClassTextTestCase {
            description: "other numbers give the same structure",
            sql: "CAST(x AS DECIMAL(10,12))",
            expected_text: "CAST(x AS DECIMAL(#,#))",
        },
        ClassTextTestCase {
            description: "a decimal fraction is one literal",
            sql: "x * 0.5 + 0.5 + 5",
            expected_text: "x * # + # + #",
        },
        ClassTextTestCase {
            description: "digits in identifiers and quoted text stay",
            sql: "SELECT c0 + 2 FROM t WHERE m = 'NUMBER(38,2)' AND \"col9\" > 2",
            expected_text: "SELECT c0 + # FROM t WHERE m = 'NUMBER(38,2)' AND \"col9\" > #",
        },
        ClassTextTestCase {
            description: "a trailing dot is not part of the literal",
            sql: "f(1.) + t1.c",
            expected_text: "f(#.) + t1.c",
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            class_text(test_case.sql),
            test_case.expected_text,
            "{}",
            test_case.description
        );
    }
}

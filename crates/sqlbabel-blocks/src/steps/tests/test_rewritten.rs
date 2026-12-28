use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::main::marked::marked;
use crate::steps::main::marked_partner::marked_partner;
use crate::steps::main::query_order::query_order;
use crate::steps::main::rewritten::rewritten;
use crate::steps::main::sites::sites;
use crate::steps::tests::helpers::{
    HELPER_OPERAND, NON_ARRAY, RESORTED_NUMBER, SPELLED_NEEDLE, contains_site, lowered,
    marked_pair, output_site, renamed_helper, reworded,
};
use crate::steps::tests::test_types::RewrittenTestCase;
use crate::variants::main::json_array_contains::json_array_contains;

#[test]
fn given_step_sites_when_rewriting_for_a_writer_then_each_site_it_lowers_becomes_a_step_call() {
    let test_cases = [
        RewrittenTestCase {
            description: "an order key keeps its direction and NULL placement around a nested call",
            marked: |log| {
                let key = marked_pair(log, "x.n", "['k']");
                let term = query_order(&key, true, Some(false), log);
                format!("SELECT * FROM x ORDER BY {term}")
            },
            lowers: true,
            expected_sql: "SELECT * FROM x ORDER BY sqlbabel_step('test.pair', x.n, ['k']) DESC NULLS LAST".to_owned(),
        },
        RewrittenTestCase {
            description: "one site, its operand used twice in the lowering, called once",
            marked: |log| format!("SELECT {} AS r", marked_pair(log, "x.n", "['k']")),
            lowers: true,
            expected_sql: "SELECT sqlbabel_step('test.pair', x.n, ['k']) AS r".to_owned(),
        },
        RewrittenTestCase {
            description: "a NUMBER step's operands are cast to their sites' types, so the writer lowers the class the site names",
            marked: |log| {
                let types = [
                    SnowflakeType::Number {
                        precision: 10,
                        scale: 2,
                    },
                    SnowflakeType::Number {
                        precision: 12,
                        scale: 0,
                    },
                ];
                let site = marked("snowflake.add", &["x.a", "x.b"], &types, log).expect("a sum");
                format!("SELECT {site} AS r")
            },
            lowers: true,
            expected_sql: "SELECT sqlbabel_step('snowflake.add', CAST(x.a AS DECIMAL(10,2)), CAST(x.b AS DECIMAL(12,0))) AS r".to_owned(),
        },
        RewrittenTestCase {
            description: "the same column spelling in separate scopes keeps each dividend's scale",
            marked: |log| {
                let whole = SnowflakeType::Number { precision: 2, scale: 0 };
                let fraction = SnowflakeType::Number { precision: 3, scale: 1 };
                let divisor = SnowflakeType::Number { precision: 1, scale: 0 };
                let first = marked("snowflake.divide", &["t.x", "3"], &[whole, divisor], log).expect("integer quotient");
                let second = marked("snowflake.divide", &["t.x", "3"], &[fraction, divisor], log).expect("fractional quotient");
                format!("SELECT (SELECT {first} FROM a t), (SELECT {second} FROM b t)")
            },
            lowers: true,
            expected_sql: "SELECT (SELECT sqlbabel_step('snowflake.divide', CAST(t.x AS DECIMAL(2,0)), CAST(3 AS DECIMAL(1,0)), 'sqlbabel:100051#?: Division by zero') FROM a t), (SELECT sqlbabel_step('snowflake.divide', CAST(t.x AS DECIMAL(3,1)), CAST(3 AS DECIMAL(1,0)), 'sqlbabel:100051#?: Division by zero') FROM b t)".to_owned(),
        },
        RewrittenTestCase {
            description: "a folded divisor keeps its scale and discharges only the impossible zero guard",
            marked: |log| {
                let left = SnowflakeType::Number { precision: 8, scale: 2 };
                let right = SnowflakeType::Number { precision: 3, scale: 3 };
                marked("snowflake.divide", &["n", "0.025"], &[left, right], log).expect("quotient")
            },
            lowers: true,
            expected_sql: "sqlbabel_step('snowflake.divide', CAST(n AS DECIMAL(8,2)), CAST(0.025 AS DECIMAL(3,3)), 'sqlbabel:100051#?: Division by zero')".to_owned(),
        },
        RewrittenTestCase {
            description: "a regression partner keeps the typed FLOAT conversion around its own step",
            marked: |log| {
                let input = SnowflakeType::Number { precision: 8, scale: 2 };
                let sum = marked("snowflake.add", &["a", "b"], &[input, input], log).expect("sum");
                let ty = SnowflakeType::Number { precision: 9, scale: 2 };
                let partner = marked_partner(&sum, ty, log).expect("partner");
                format!("SELECT {partner} IS NOT NULL")
            },
            lowers: true,
            expected_sql: "SELECT sqlbabel_step('snowflake.number_to_float', CAST(sqlbabel_step('snowflake.add', CAST(a AS DECIMAL(8,2)), CAST(b AS DECIMAL(8,2))) AS DECIMAL(9,2))) IS NOT NULL".to_owned(),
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
        RewrittenTestCase {
            description: "a guard its block's helper macro raises at the site's own call is carried as that call raises it",
            marked: |log| output_site(log, "v"),
            lowers: true,
            expected_sql: format!(
                "SELECT sqlbabel_step('snowflake.json_output', v, '{RESORTED_NUMBER}') AS r"
            ),
        },
        RewrittenTestCase {
            description: "a helper call only an operand holds raises no guard of the site, so the site keeps its SQL",
            marked: |log| renamed_helper(&output_site(log, HELPER_OPERAND)),
            lowers: true,
            expected_sql: format!(
                "SELECT CAST(sqlbabel.unraised('#?', {HELPER_OPERAND}) AS JSON) AS r"
            ),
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

use crate::dialects::constants::{SQL_SERVER, SQLITE};
use crate::dialects::tests::helpers::{name_findings, native_profiles, owned_name_findings, skips};
use crate::dialects::tests::test_types::NameFindingsTestCase;

const UNKNOWN_NOSUCH: (&str, &str) = ("E201", "Unknown column 'nosuch' in table 'orders'");
const UNKNOWN_QUALIFIER_OF_A: (&str, &str) = (
    "E222",
    "Unknown table or alias 'nosuch' referenced by column 'a'",
);

#[test]
fn given_a_field_after_a_column_when_checking_names_then_every_dialect_judges_the_column() {
    let test_cases = [
        NameFindingsTestCase {
            description: "an unknown column",
            sql: "SELECT nosuch AS v FROM orders",
            expected_findings: &[UNKNOWN_NOSUCH],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "an unknown qualifier of a column",
            sql: "SELECT nosuch.b AS v FROM orders",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'nosuch' referenced by column 'b'",
            )],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "an unknown column in brackets before a field",
            sql: "SELECT (nosuch).b AS v FROM orders",
            expected_findings: &[UNKNOWN_NOSUCH],
            skipped: &[&SQLITE, &SQL_SERVER],
        },
        NameFindingsTestCase {
            description: "an unknown qualifier of a column before a field",
            sql: "SELECT nosuch.a.b AS v FROM orders",
            expected_findings: &[UNKNOWN_QUALIFIER_OF_A],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "a qualified unknown column before a field",
            sql: "SELECT orders.nosuch.b AS v FROM orders",
            expected_findings: &[UNKNOWN_NOSUCH],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "an unknown qualifier before a field in WHERE",
            sql: "SELECT 1 AS v FROM orders WHERE nosuch.a.b = 1",
            expected_findings: &[UNKNOWN_QUALIFIER_OF_A],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "a qualified unknown column before a field in WHERE",
            sql: "SELECT 1 AS v FROM orders WHERE orders.nosuch.b = 1",
            expected_findings: &[UNKNOWN_NOSUCH],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "a qualified unknown column before a field in ORDER BY",
            sql: "SELECT 1 AS v FROM orders ORDER BY orders.nosuch.b",
            expected_findings: &[UNKNOWN_NOSUCH],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "a qualified unknown column before a field in GROUP BY",
            sql: "SELECT 1 AS v FROM orders GROUP BY orders.nosuch.b",
            expected_findings: &[UNKNOWN_NOSUCH],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "a field of a qualified struct column",
            sql: "SELECT orders.item.b AS v FROM orders",
            expected_findings: &[],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "a nested field of a struct column",
            sql: "SELECT item.a.b AS v FROM orders",
            expected_findings: &[],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "a nested field of a qualified struct column",
            sql: "SELECT orders.item.a.b AS v FROM orders",
            expected_findings: &[],
            skipped: &[&SQLITE],
        },
        NameFindingsTestCase {
            description: "a field of a struct column read through an alias",
            sql: "SELECT o.item.b AS v FROM orders AS o",
            expected_findings: &[],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "a field of a struct column in WHERE",
            sql: "SELECT 1 AS v FROM orders WHERE orders.item.b = 1",
            expected_findings: &[],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "a column of a schema-qualified table",
            sql: "SELECT shop.products.sku AS v FROM shop.products",
            expected_findings: &[],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "a column of a schema-qualified table written in upper case",
            sql: "SELECT SHOP.PRODUCTS.SKU AS v FROM SHOP.PRODUCTS",
            expected_findings: &[],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "a column of a schema-qualified table written in mixed case",
            sql: "SELECT Shop.Products.sku AS v FROM Shop.Products",
            expected_findings: &[],
            skipped: &[],
        },
        NameFindingsTestCase {
            description: "a column of an outer schema-qualified table in upper case",
            sql: "SELECT 1 AS v FROM SHOP.PRODUCTS AS p WHERE EXISTS (SELECT 1 FROM orders WHERE SHOP.PRODUCTS.SKU = 1)",
            expected_findings: &[],
            skipped: &[],
        },
    ];

    for (profile, parsed) in native_profiles() {
        for test_case in test_cases
            .iter()
            .filter(|test_case| !skips(test_case, profile))
        {
            assert_eq!(
                name_findings(profile, parsed, test_case.sql),
                owned_name_findings(test_case.expected_findings),
                "{:?}: {}",
                profile.dialect(),
                test_case.description
            );
        }
    }
}

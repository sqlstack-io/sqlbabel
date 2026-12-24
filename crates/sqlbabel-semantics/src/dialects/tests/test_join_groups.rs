use crate::dialects::constants::{CLICKHOUSE, SQL_SERVER};
use crate::dialects::tests::helpers::{name_findings, native_profiles, owned_name_findings, skips};
use crate::dialects::tests::test_types::NameFindingsTestCase;

#[test]
fn given_an_aliased_join_group_when_checking_names_then_its_alias_offers_every_members_columns() {
    let test_cases = [
        NameFindingsTestCase {
            description: "a column only the group's second member offers",
            sql: "SELECT j.customer_name AS v FROM (orders AS o JOIN customers AS c ON o.id = c.id) AS j",
            expected_findings: &[],
            skipped: &[&CLICKHOUSE, &SQL_SERVER],
        },
        NameFindingsTestCase {
            description: "a column only the group's first member offers",
            sql: "SELECT j.status AS v FROM (orders AS o JOIN customers AS c ON o.id = c.id) AS j",
            expected_findings: &[],
            skipped: &[&CLICKHOUSE, &SQL_SERVER],
        },
        NameFindingsTestCase {
            description: "a column the second member of a USING group offers",
            sql: "SELECT j.customer_name AS v FROM (orders AS o JOIN customers AS c USING (id)) AS j",
            expected_findings: &[],
            skipped: &[&CLICKHOUSE, &SQL_SERVER],
        },
        NameFindingsTestCase {
            description: "a column no member offers",
            sql: "SELECT j.nosuch AS v FROM (orders AS o JOIN customers AS c ON o.id = c.id) AS j",
            expected_findings: &[("E201", "Unknown column 'nosuch' in table 'orders'")],
            skipped: &[&CLICKHOUSE, &SQL_SERVER],
        },
        NameFindingsTestCase {
            description: "a member alias read outside the group",
            sql: "SELECT j.status AS v FROM (orders AS o JOIN customers AS c ON o.id = c.id) AS j \
                  WHERE o.status = 'open'",
            expected_findings: &[(
                "E222",
                "Unknown table or alias 'o' referenced by column 'status'",
            )],
            skipped: &[&CLICKHOUSE, &SQL_SERVER],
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

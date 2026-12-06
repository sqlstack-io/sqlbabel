//! How the form links account for a key a whole-statement refusal names: a link of its own or a declaration that it names no form, never both or neither.

use crate::databricks::conversion::tests::helpers::accounts_once;
use crate::databricks::conversion::tests::test_types::StatementKeyTestCase;

#[test]
fn given_a_refused_statement_key_when_checking_the_form_links_then_exactly_one_link_or_no_form_entry_accounts_for_it()
 {
    let test_cases = [
        StatementKeyTestCase {
            description: "a link of the key alone accounts for it",
            links: "[[link]]\nconstructs = [\"syntax:stmt_x\"]\nforms = [\"db.x\"]\n",
            key: "syntax:stmt_x",
            expected_accounted: true,
        },
        StatementKeyTestCase {
            description: "a no_form entry listing the key among others accounts for it",
            links: "[[no_form]]\nconstructs = [\"node:y\", \"syntax:stmt_x\"]\nreason = \"r\"\n",
            key: "syntax:stmt_x",
            expected_accounted: true,
        },
        StatementKeyTestCase {
            description: "a key with neither a link nor a no_form entry is not accounted for, though similar keys are",
            links: "[[link]]\nconstructs = [\"syntax:stmt_x_y\"]\nforms = [\"db.x\"]\n\n[[no_form]]\nconstructs = [\"syntax:stmt_xy\"]\nreason = \"r\"\n",
            key: "syntax:stmt_x",
            expected_accounted: false,
        },
        StatementKeyTestCase {
            description: "a link that needs another construct too does not account for the key alone",
            links: "[[link]]\nconstructs = [\"syntax:stmt_x\", \"node:y\"]\nforms = [\"db.x\"]\n",
            key: "syntax:stmt_x",
            expected_accounted: false,
        },
        StatementKeyTestCase {
            description: "a key both linked and declared to name no form is not accounted for once",
            links: "[[no_form]]\nconstructs = [\"syntax:stmt_x\"]\nreason = \"r\"\n\n[[link]]\nconstructs = [\"syntax:stmt_x\"]\nforms = [\"db.x\"]\n",
            key: "syntax:stmt_x",
            expected_accounted: false,
        },
        StatementKeyTestCase {
            description: "a key named only in another section, such as within, is not accounted for",
            links: "[[within]]\nconstructs = [\"syntax:stmt_x\"]\nforms = [\"db.x\"]\n",
            key: "syntax:stmt_x",
            expected_accounted: false,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            accounts_once(test_case.links, test_case.key),
            test_case.expected_accounted,
            "{}",
            test_case.description
        );
    }
}

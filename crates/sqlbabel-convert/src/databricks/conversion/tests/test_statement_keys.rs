//! How the form links account for a key a whole-statement refusal names: a link of its own or a declaration that it names no form, never both or neither.

use std::collections::BTreeSet;

use crate::databricks::conversion::tests::helpers::{FORM_LINKS, accounts_once};
use crate::databricks::conversion::tests::test_types::{
    KeyConstantsTestCase, RefusalKeysTestCase, StatementKeyTestCase,
};
use crate::databricks::statement_keys::constants::TABLE_PROPERTY_KEYS;
use crate::databricks::statement_keys::main::_refusal_keys::refusal_keys;

/// The one file every Databricks statement key is spelled in.
const KEY_CONSTANTS: &str = include_str!("../../statement_keys/constants.rs");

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

#[test]
fn given_every_key_a_refusal_can_name_when_checking_the_form_links_then_each_is_accounted_for_once()
{
    let test_cases = [
        RefusalKeysTestCase {
            description: "every key in refusal_keys has a form link or a no_form entry",
            added_keys: &[],
            expected_unaccounted: &[],
        },
        RefusalKeysTestCase {
            description: "a key added to a table with neither a link nor a no_form entry fails",
            added_keys: &["stmt_set_new_setting"],
            expected_unaccounted: &["stmt_set_new_setting"],
        },
        RefusalKeysTestCase {
            description: "a key added that the links already account for passes",
            added_keys: &["stmt_set_max_file_partition_bytes", "time_literal"],
            expected_unaccounted: &[],
        },
    ];
    let links: String = std::fs::read_to_string(FORM_LINKS).expect("Databricks form links read");
    for test_case in test_cases {
        let keys: BTreeSet<&str> = refusal_keys()
            .into_iter()
            .chain(test_case.added_keys.iter().copied())
            .collect();
        let unaccounted: Vec<&str> = keys
            .into_iter()
            .filter(|key| !accounts_once(&links, &format!("syntax:{key}")))
            .collect();
        assert_eq!(
            unaccounted, test_case.expected_unaccounted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_the_statement_key_constants_when_collecting_refusal_keys_then_every_key_but_a_table_property_is_collected()
 {
    let test_cases = [
        KeyConstantsTestCase {
            description: "every stmt_ key the constants spell is a refusal key or a CREATE TABLE property's",
            constants: KEY_CONSTANTS,
            expected_missing: &[],
        },
        KeyConstantsTestCase {
            description: "a key a new table adds without collecting it is missing",
            constants: "pub const NEW_KEYS: &[(&str, &str)] = &[(\"NEW\", \"stmt_set_new_setting\")];",
            expected_missing: &["stmt_set_new_setting"],
        },
    ];
    let collected: BTreeSet<&str> = refusal_keys()
        .into_iter()
        .chain(TABLE_PROPERTY_KEYS.iter().map(|(_, key)| *key))
        .collect();
    for test_case in test_cases {
        let missing: Vec<&str> = test_case
            .constants
            .split('"')
            .filter(|text| text.starts_with("stmt_"))
            .filter(|key| !collected.contains(key))
            .collect();
        assert_eq!(
            missing, test_case.expected_missing,
            "{}",
            test_case.description
        );
    }
}

//! Every `syntax:` key a Databricks refusal can name.

use std::collections::BTreeSet;

use crate::databricks::conversion::constants::TIME_LITERAL_SPELLING;
use crate::databricks::statement_keys::constants::{
    ALTER_SCHEMA_KEYS, ALTER_TABLE_KEYS, CREATE_SCHEMA_KEYS, DESCRIBE_KEYS, DROP_SCHEMA_KEYS,
    OWN_KEYS, PROPERTY_ACTION_KEYS, SETTING_KEYS, SHOW_KEYS, UNDROP_KEYS, USE_KEYS, UTILITY_KEYS,
};

/// Every `syntax:` key a refusal can name: each statement key of a statement's own form, by table or by its own constant, and the TIME literal's spelling. A CREATE TABLE property's key (`TABLE_PROPERTY_KEYS`) only follows the table's own key, so no refusal names it. A refusal of a whole statement names only a key from here, and each one needs a form link or a `[[no_form]]` entry in coverage/translation-databricks/form-links.toml.
pub(in crate::databricks) fn refusal_keys() -> BTreeSet<&'static str> {
    let named = [
        SETTING_KEYS,
        ALTER_TABLE_KEYS,
        UTILITY_KEYS,
        PROPERTY_ACTION_KEYS,
    ];
    let spelled = [
        CREATE_SCHEMA_KEYS,
        DROP_SCHEMA_KEYS,
        ALTER_SCHEMA_KEYS,
        SHOW_KEYS,
        DESCRIBE_KEYS,
        USE_KEYS,
        UNDROP_KEYS,
    ];
    named
        .into_iter()
        .flatten()
        .map(|(_, key)| *key)
        .chain(spelled.into_iter().flatten().map(|(_, key)| *key))
        .chain(OWN_KEYS)
        .chain([TIME_LITERAL_SPELLING])
        .collect()
}

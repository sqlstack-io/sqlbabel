//! The statement-form keys of a Databricks effect case's statements, as spellings.

use std::collections::BTreeSet;

use sqlbabel_convert::databricks::conversion::main::statement_keys::statement_keys;
use sqlbabel_syntax::Expression;

use crate::statements::constants::SPELLING;

/// The statement-form keys of one statement of a Databricks effect case.
pub(crate) fn databricks_effect_spellings(statement: &Expression) -> BTreeSet<String> {
    let tree = serde_json::to_value(statement).unwrap_or_default();
    statement_keys(&tree)
        .into_iter()
        .map(|key| format!("{SPELLING}{key}"))
        .collect()
}

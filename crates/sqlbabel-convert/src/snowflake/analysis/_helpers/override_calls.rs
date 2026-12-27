//! User overrides, which converted SQL must apply to every call of the function they replace.

use crate::snowflake::conversion::main::override_macro_name::override_macro_name;
use crate::snowflake::conversion::models::ConversionOptions;
use serde_json::Value;
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_syntax::Expression;

use crate::snowflake::analysis::_helpers::volatile_calls::call_nodes;

/// A refusal where `sql`, converted from `statement`, calls an override fewer times than `statement` calls the function it replaces.
pub(crate) fn overrides_applied(
    sql: &str,
    statement: &Expression,
    options: &ConversionOptions,
) -> Result<(), Refusal> {
    if options.overrides.is_empty() {
        return Ok(());
    }
    let tree = serde_json::to_value(statement).unwrap_or_default();
    let log = ProvenanceLog::default();
    let skipped = options.overrides.iter().find(|(replaces, replacement)| {
        let written = call_nodes(&tree, replaces) + dedicated_nodes(&tree, replaces);
        let macro_call = format!(
            "{}(",
            quoted_identifier(&override_macro_name(&replacement.name), &log)
        );
        sql.matches(&macro_call).count() < written
    });
    match skipped {
        None => Ok(()),
        Some((replaces, replacement)) => Err(Refusal {
            construct: None,
            location: None,
            category: RefusalCategory::MissingRule,
            reason: format!(
                "a call of {replaces} the user override {} does not reach here, which SQLBabel \
                 never converts past an override",
                replacement.name
            ),
        }),
    }
}

/// How many nodes the parser keeps as `name`'s own node kind, keyed by its lower-case name.
fn dedicated_nodes(tree: &Value, name: &str) -> usize {
    let key = name.to_ascii_lowercase();
    match tree {
        Value::Object(fields) => fields
            .iter()
            .map(|(field, value)| usize::from(*field == key) + dedicated_nodes(value, name))
            .sum(),
        Value::Array(items) => items.iter().map(|item| dedicated_nodes(item, name)).sum(),
        _ => 0,
    }
}

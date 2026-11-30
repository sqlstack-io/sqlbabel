//! Volatile Python function calls, which converted SQL must not repeat.

use crate::snowflake::conversion::constants::METHOD_CALL_KIND;
use crate::snowflake::conversion::main::_qualified_call_key::qualified_call_key;
use crate::snowflake::conversion::main::_statement_tree::statement_tree;
use crate::snowflake::conversion::models::{ConversionOptions, Converted};
use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_policy::policy::constants::PROJECT_UDF;
use sqlbabel_semantics::schemas::models::Volatility;
use sqlbabel_semantics::snowflake::typing::types::Schema;
use sqlbabel_syntax::Expression;

use crate::snowflake::analysis::constants::CALL_NODE_KINDS;

/// `converted`, or a refusal where its SQL calls a volatile function more often than `statement`.
pub(crate) fn volatile_calls_kept(
    converted: Converted,
    statement: &Expression,
    (schema, options): (&Schema, &ConversionOptions),
) -> Result<Converted, Refusal> {
    let tree = std::cell::OnceCell::new();
    let prefix = format!("{PROJECT_UDF}:");
    let repeated = converted
        .provenance
        .divergences
        .keys()
        .filter_map(|label| label.strip_prefix(&prefix))
        .filter(|name| {
            schema
                .functions
                .get(*name)
                .is_some_and(|spec| spec.traits.volatility == Volatility::Volatile)
        })
        .find(|name| {
            let emitted = converted.sql.matches(&format!("\"{name}\"(")).count();
            let tree = tree.get_or_init(|| statement_tree(statement, options));
            let written = call_nodes(tree, name)
                + qualified_call_nodes(tree, name, (schema, options.current_database.as_ref()));
            emitted > written
        });
    match repeated {
        None => Ok(converted),
        Some(name) => Err(Refusal {
            construct: None,
            location: None,
            category: RefusalCategory::TypeCondition,
            reason: format!(
                "the volatile Python function {name}, which the DuckDB SQL would call more often \
                 than the statement does"
            ),
        }),
    }
}

/// How many call nodes in `tree` name `name`, ignoring case.
pub(crate) fn call_nodes(tree: &Value, name: &str) -> usize {
    match tree {
        Value::Object(fields) => fields
            .iter()
            .map(|(key, value)| {
                let call = CALL_NODE_KINDS.contains(&key.as_str())
                    && value
                        .get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|called| called.eq_ignore_ascii_case(name));
                usize::from(call) + call_nodes(value, name)
            })
            .sum(),
        Value::Array(items) => items.iter().map(|item| call_nodes(item, name)).sum(),
        _ => 0,
    }
}

/// How many qualified call nodes in `tree`, such as `analytics.dev.shout(x)`, call the schema function `key`.
fn qualified_call_nodes(tree: &Value, key: &str, lookup: (&Schema, Option<&String>)) -> usize {
    match tree {
        Value::Object(fields) => fields
            .iter()
            .map(|(kind, value)| {
                let call = kind == METHOD_CALL_KIND
                    && value
                        .as_object()
                        .and_then(|call| qualified_call_key(call, lookup))
                        .is_some_and(|(_, called)| called.is_ok_and(|called| called == key));
                usize::from(call) + qualified_call_nodes(value, key, lookup)
            })
            .sum(),
        Value::Array(items) => items
            .iter()
            .map(|item| qualified_call_nodes(item, key, lookup))
            .sum(),
        _ => 0,
    }
}

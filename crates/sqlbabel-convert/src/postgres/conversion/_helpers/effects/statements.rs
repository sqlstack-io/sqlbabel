//! One statement of an effect case as DuckDB SQL, by its kind.

use crate::analysis::main::conversion_depth::conversion_depth;
use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::postgres::conversion::_helpers::effects::catalog::{Catalog, LastSequence};
use crate::postgres::conversion::_helpers::effects::collations::collated;
use crate::postgres::conversion::_helpers::effects::cursors::uncursored;
use crate::postgres::conversion::_helpers::effects::enums::{fold_enum_calls, mark_enum_casts};
use crate::postgres::conversion::_helpers::effects::objects::{
    alter, comment, create_object, create_table, create_view, drop_object, returned_query,
};
use crate::postgres::conversion::_helpers::effects::range_types::mark_range_casts;
use crate::postgres::conversion::_helpers::effects::routines::create_function;
use crate::postgres::conversion::_helpers::effects::rows::{
    delete, execute, insert, merge, prepare, select_into, truncate, update,
};
use crate::postgres::conversion::_helpers::effects::sequences::{advanced, read_lastval};
use crate::postgres::conversion::_helpers::effects::session::{time_zone_select, utility};
use crate::postgres::conversion::_helpers::support::tree::{node_kind, refused};
use crate::postgres::conversion::constants::{
    CURRVAL_FUNCTION, ENUM_FUNCTIONS, LASTVAL_FUNCTION, MAX_TREE_DEPTH, RUN_NOW_STATEMENTS,
    SCHEMA_PATH_FUNCTIONS, SESSION_RULE, SESSION_ZONE_DIVERGENCE, STATEMENT_CLOCK_FUNCTION,
};

/// `tree` as DuckDB SQL, the catalog updated with what it defines.
pub(crate) fn effect_statement(
    tree: &Expression,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if conversion_depth(tree)? > MAX_TREE_DEPTH {
        return Err(refused(
            "statement",
            format!("the statement nests beyond the {MAX_TREE_DEPTH} levels conversion accepts"),
        ));
    }
    let node = serde_json::to_value(tree)
        .map_err(|error| refused("statement", format!("the tree does not serialise: {error}")))?;
    let deferred = catalog.explicit_transaction
        && !matches!(node_kind(&node), Some((kind, _)) if RUN_NOW_STATEMENTS.contains(&kind));
    if (catalog.before_transaction.is_some() || deferred) && calls(&node, STATEMENT_CLOCK_FUNCTION)
    {
        return Err(refused(
            "statement",
            format!(
                "no rule converts {STATEMENT_CLOCK_FUNCTION} inside an explicit transaction, or kept by a prepared statement, view or definition of a script that opens one, where PostgreSQL reads each statement's start and DuckDB's now() the transaction's"
            ),
        ));
    }
    if !catalog.schemas.is_empty() && SCHEMA_PATH_FUNCTIONS.iter().any(|name| calls(&node, name)) {
        return Err(refused(
            "statement",
            "no rule converts current_schema or current_schemas in a script that created a schema, which PostgreSQL's search path puts first when the session user has its name".to_owned(),
        ));
    }
    if catalog.search_path.is_some()
        && !matches!(
            node_kind(&node),
            Some(("create_table" | "utility_statement", _))
        )
    {
        return Err(refused(
            "statement",
            "no rule converts this statement under a changed search path, which PostgreSQL resolves its names by and DuckDB searches main beside".to_owned(),
        ));
    }
    if catalog.discarded_sequences && calls(&node, CURRVAL_FUNCTION) {
        return Err(refused(
            CURRVAL_FUNCTION,
            "no rule converts currval after DISCARD SEQUENCES or DISCARD ALL, where PostgreSQL raises until the session's next nextval of the sequence and DuckDB returns its last value".to_owned(),
        ));
    }
    let advancing = advanced(&node, catalog);
    let node = match calls(&node, LASTVAL_FUNCTION) {
        true => read_lastval(&node, catalog, &advancing)?,
        false => node,
    };
    let node = match ENUM_FUNCTIONS.iter().any(|name| calls(&node, name)) {
        true => fold_enum_calls(&node, catalog)?,
        false => node,
    };
    let node = match catalog.collations.is_empty() {
        true => node,
        false => {
            let (node, collations) = collated(&node, catalog);
            catalog.collations = collations;
            node
        }
    };
    let node = match catalog.types.is_empty() {
        true => node,
        false => mark_enum_casts(&node, catalog)?,
    };
    let node = match catalog.ranges.is_empty() {
        true => node,
        false => mark_range_casts(&node, catalog),
    };
    let sql = converted(&node, (catalog, log))?;
    if advancing != LastSequence::Undefined {
        catalog.last_sequence = advancing;
    }
    Ok(sql)
}

/// Whether `tree` is a utility statement of one of `kinds`, such as `ROLLBACK TO` a savepoint or `BEGIN`; a tree that does not serialise is none, as its own conversion refuses it.
pub(crate) fn utility_of(kinds: &[&str], tree: &Expression) -> bool {
    let Ok(node) = serde_json::to_value(tree) else {
        return false;
    };
    matches!(
        node_kind(&node),
        Some(("utility_statement", utility))
            if utility.get("kind").and_then(Value::as_str).is_some_and(|kind| kinds.contains(&kind))
    )
}

/// Whether `node` calls the function `name` anywhere within it.
fn calls(node: &Value, name: &str) -> bool {
    match node {
        Value::Object(fields) => {
            let named = fields
                .get("function")
                .and_then(|function| function.get("name"))
                .and_then(Value::as_str)
                .is_some_and(|called| called.eq_ignore_ascii_case(name));
            named || fields.values().any(|child| calls(child, name))
        }
        Value::Array(items) => items.iter().any(|item| calls(item, name)),
        _ => false,
    }
}

/// One statement node as DuckDB SQL; a prepared statement's own statement converts the same way.
fn converted(
    node: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let Some((kind, payload)) = node_kind(node) else {
        return Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        ));
    };
    if matches!(
        kind,
        "alter_object" | "drop_object" | "create_object" | "truncate"
    ) {
        uncursored(catalog)?;
    }
    match kind {
        "create_table" => create_table(payload, (catalog, log)),
        "create_view" => create_view(payload, (catalog, log)),
        "create_function" => create_function(payload, (catalog, log)),
        "create_object" => create_object(payload, (catalog, log)),
        "alter_object" => alter(payload, (catalog, log)),
        "drop_object" => drop_object(payload, (catalog, log)),
        "comment" => comment(payload, (catalog, log)),
        "insert" => insert(payload, (catalog, log)),
        "update" => update(payload, (catalog, log)),
        "delete" => delete(payload, (catalog, log)),
        "truncate" => truncate(payload, (catalog, log)),
        "merge" => merge(payload, (catalog, log)),
        "select" if !payload.get("into").is_none_or(Value::is_null) => {
            select_into(payload, (catalog, log))
        }
        "select" => {
            let _rule = log.rule(SESSION_RULE);
            match time_zone_select(payload, (catalog, log)) {
                Some(converted) => {
                    log.divergence(SESSION_ZONE_DIVERGENCE, "fn:SET_CONFIG");
                    converted
                }
                None => returned_query(node, (catalog, log)),
            }
        }
        "prepare" => prepare(payload, (catalog, log), converted),
        "execute" => execute(payload, (catalog, log)),
        "utility_statement" => utility(payload, (catalog, log)),
        kind => Err(refused(
            kind,
            format!("no rule converts a {kind} statement"),
        )),
    }
}

//! One statement of an effect case as DuckDB SQL, by its kind.

use crate::analysis::main::conversion_depth::conversion_depth;
use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::sqlite::conversion::_helpers::effects::catalog::Catalog;
use crate::sqlite::conversion::_helpers::effects::objects::{
    alter_table, create_index, create_view, drop_index, drop_table, drop_view,
};
use crate::sqlite::conversion::_helpers::effects::rows::{delete, insert, update};
use crate::sqlite::conversion::_helpers::effects::sessions::{begin, commit, pragma, rollback};
use crate::sqlite::conversion::_helpers::effects::tables::create_table;
use crate::sqlite::conversion::_helpers::queries::query::declared_collations_read_directly;
use crate::sqlite::conversion::_helpers::support::parameters::{bind_parameters, has_markers};
use crate::sqlite::conversion::_helpers::support::tree::{node_kind, refused};
use crate::sqlite::conversion::constants::{FAILURE_MODES, MAX_TREE_DEPTH};

/// `tree`, whose SQLite text is `source`, as DuckDB SQL with each parameter marker written as the literal `bindings` bind it to, the catalog updated with what it defines; refused once an earlier statement may have failed in a way that leaves what is defined unknown.
pub(crate) fn effect_statement(
    (tree, source): (&Expression, &str),
    bindings: &[(String, String)],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if conversion_depth(tree)? > MAX_TREE_DEPTH {
        return Err(refused(
            "statement",
            format!("the statement nests beyond the {MAX_TREE_DEPTH} levels conversion accepts"),
        ));
    }
    if let Some(reason) = &catalog.unsettled {
        return Err(refused(
            "statement",
            format!("no rule converts a statement after one that may fail: {reason}"),
        ));
    }
    let node: Value = serde_json::to_value(tree)
        .map_err(|error| refused("statement", format!("the tree does not serialise: {error}")))?;
    if matches!(node_kind(&node), Some(("create_view", _))) && has_markers(source) {
        return Err(refused(
            "create_view",
            "a view names a parameter, which SQLite refuses: parameters are not allowed in views"
                .to_owned(),
        ));
    }
    let (node, _) = bind_parameters(node, source, (bindings, true), log)?;
    let declared: Vec<String> = catalog
        .relations
        .iter()
        .flat_map(|relation| &relation.columns)
        .filter(|column| column.collation.is_some())
        .map(|column| column.name.clone())
        .collect();
    declared_collations_read_directly(&node, &declared)?;
    if catalog.before_transaction.is_some() {
        may_fail_in_transaction(&node, source, catalog)?;
    }
    statement(&node, source, (catalog, log))
}

/// Refused when `node`'s conversion relies on a rule that declares a failure mode: inside a transaction, DuckDB aborts it on the error and SQLite keeps it open. A trial conversion on a copy of the catalog names the rules.
fn may_fail_in_transaction(node: &Value, source: &str, catalog: &Catalog) -> Result<(), Refusal> {
    let trial = ProvenanceLog::default();
    statement(node, source, (&mut catalog.clone(), &trial))?;
    let rules = trial.finish().rules;
    match FAILURE_MODES
        .iter()
        .find(|(rule, modes)| !modes.is_empty() && rules.contains(*rule))
    {
        Some((rule, _)) => Err(refused(
            "transaction",
            format!(
                "the statement relies on {rule}, which may raise inside a transaction that DuckDB then aborts and SQLite keeps open"
            ),
        )),
        None => Ok(()),
    }
}

/// One statement's node as DuckDB SQL, by its kind.
fn statement(
    node: &Value,
    source: &str,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    match node_kind(node) {
        Some(("transaction", payload)) => {
            let sql = begin(payload, log)?;
            catalog.begin()?;
            Ok(sql)
        }
        Some(("commit", payload)) => {
            let sql = commit(payload, log)?;
            catalog.end("commit", true)?;
            Ok(sql)
        }
        Some(("rollback", payload)) => {
            let sql = rollback(payload, log)?;
            catalog.end("rollback", false)?;
            Ok(sql)
        }
        Some(("pragma", payload)) => pragma(payload),
        Some(("create_table", payload)) => create_table(payload, source, (catalog, log)),
        Some(("create_view", payload)) => create_view(payload, source, (catalog, log)),
        Some(("create_index", payload)) => create_index(payload, (catalog, log)),
        Some(("drop_table", payload)) => drop_table(payload, (catalog, log)),
        Some(("drop_view", payload)) => drop_view(payload, (catalog, log)),
        Some(("drop_index", payload)) => drop_index(payload, (catalog, log)),
        Some(("alter_table", payload)) => alter_table(payload, source, (catalog, log)),
        Some(("insert", payload)) => insert(payload, source, (catalog, log)),
        Some(("update", payload)) => update(payload, source, (catalog, log)),
        Some(("delete", payload)) => delete(payload, source, (catalog, log)),
        Some((kind, _)) => Err(refused(
            kind,
            format!("no rule converts a {kind} statement"),
        )),
        None => Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        )),
    }
}

//! One statement of an effect case as DuckDB SQL, by its kind.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::sqlite::conversion::_helpers::effects::catalog::Catalog;
use crate::sqlite::conversion::_helpers::effects::objects::{
    alter_table, create_index, create_view, drop_index, drop_table, drop_view,
};
use crate::sqlite::conversion::_helpers::effects::rows::{delete, insert, update};
use crate::sqlite::conversion::_helpers::effects::sessions::{begin, commit, pragma, rollback};
use crate::sqlite::conversion::_helpers::effects::tables::create_table;
use crate::sqlite::conversion::_helpers::support::tree::{node_kind, refused};
use crate::sqlite::conversion::constants::MAX_TREE_DEPTH;

/// `tree`, whose SQLite text is `source`, as DuckDB SQL, the catalog updated with what it defines; refused once an earlier statement may have failed in a way that leaves what is defined unknown.
pub(crate) fn effect_statement(
    (tree, source): (&Expression, &str),
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if tree.tree_depth() > MAX_TREE_DEPTH {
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
    match node_kind(&node) {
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
            format!("no rule converts a {kind} statement in an effect case"),
        )),
        None => Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        )),
    }
}

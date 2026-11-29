//! One statement of an effect case as DuckDB SQL, by its kind.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::sqlite::conversion::_helpers::effects::catalog::Catalog;
use crate::sqlite::conversion::_helpers::effects::sessions::{begin, commit, pragma, rollback};
use crate::sqlite::conversion::_helpers::support::tree::{node_kind, refused};
use crate::sqlite::conversion::constants::MAX_TREE_DEPTH;

/// `tree`, whose SQLite text is `source`, as DuckDB SQL, the catalog updated with what it defines.
pub(crate) fn effect_statement(
    (tree, _source): (&Expression, &str),
    (_catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if tree.tree_depth() > MAX_TREE_DEPTH {
        return Err(refused(
            "statement",
            format!("the statement nests beyond the {MAX_TREE_DEPTH} levels conversion accepts"),
        ));
    }
    let node: Value = serde_json::to_value(tree)
        .map_err(|error| refused("statement", format!("the tree does not serialise: {error}")))?;
    match node_kind(&node) {
        Some(("transaction", payload)) => begin(payload, log),
        Some(("commit", payload)) => commit(payload, log),
        Some(("rollback", payload)) => rollback(payload, log),
        Some(("pragma", payload)) => pragma(payload),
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

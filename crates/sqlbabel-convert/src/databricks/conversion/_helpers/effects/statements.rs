//! One statement of an effect case as DuckDB SQL, by its kind.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::databricks::conversion::_helpers::effects::alter::alter_table;
use crate::databricks::conversion::_helpers::effects::catalog::Catalog;
use crate::databricks::conversion::_helpers::effects::objects::{
    alter_view, comment, create_table, create_view, drop_table, drop_view,
};
use crate::databricks::conversion::_helpers::effects::rows::{
    delete, insert, merge, truncate, update,
};
use crate::databricks::conversion::_helpers::effects::session::{declare, set, utility};
use crate::databricks::conversion::_helpers::support::tree::{node_kind, refused};
use crate::databricks::conversion::constants::MAX_TREE_DEPTH;

/// `tree` as DuckDB SQL, the catalog updated with what it defines.
pub(crate) fn effect_statement(
    tree: &Expression,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if tree.tree_depth() > MAX_TREE_DEPTH {
        return Err(refused(
            "statement",
            format!("the statement nests beyond the {MAX_TREE_DEPTH} levels conversion accepts"),
        ));
    }
    let node = serde_json::to_value(tree)
        .map_err(|error| refused("statement", format!("the tree does not serialise: {error}")))?;
    let Some((kind, payload)) = node_kind(&node) else {
        return Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        ));
    };
    let convert: fn(&Value, (&mut Catalog, &ProvenanceLog)) -> Result<String, Refusal> = match kind
    {
        "create_table" => create_table,
        "create_view" => create_view,
        "alter_table" => alter_table,
        "alter_view" => alter_view,
        "drop_table" => drop_table,
        "drop_view" => drop_view,
        "comment" => comment,
        "insert" => insert,
        "update" => update,
        "delete" => delete,
        "merge" => merge,
        "truncate" => truncate,
        "declare" => declare,
        "set_statement" => set,
        "utility_statement" => utility,
        kind => {
            return Err(refused(
                kind,
                format!("no rule converts a {kind} statement in an effect case"),
            ));
        }
    };
    convert(payload, (catalog, log))
}

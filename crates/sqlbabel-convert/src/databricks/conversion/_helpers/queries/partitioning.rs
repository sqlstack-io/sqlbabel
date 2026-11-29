//! A block's `DISTRIBUTE BY`, `SORT BY`, `CLUSTER BY` and hints, which say how Databricks partitions and plans the work but not which rows it returns.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    Payload, field, list, node_kind, refused, understood,
};
use crate::databricks::conversion::constants::{HINT_CALL_KIND, RESULT_NEUTRAL_HINTS};

/// Checks the block's partitioning clauses and hints, which the DuckDB SQL leaves out: each expression must convert, a per-partition sort must not choose the rows a LIMIT or OFFSET keeps, and every hint must be one that leaves the result alone.
pub(crate) fn partitioning(select: &Payload, site: Site<'_>) -> Result<(), Refusal> {
    let paged = ["limit", "offset"]
        .iter()
        .any(|clause| !field(select, clause).is_null());
    for (clause, sorted) in [
        ("distribute_by", false),
        ("sort_by", true),
        ("cluster_by", true),
    ] {
        let node = field(select, clause);
        if node.is_null() {
            continue;
        }
        if sorted && paged {
            return Err(refused(
                clause,
                format!(
                    "no rule converts {} with LIMIT or OFFSET, whose rows a per-partition sort chooses",
                    clause.replace('_', " ").to_ascii_uppercase()
                ),
            ));
        }
        let clause_payload = understood(node, clause, &["expressions"])?;
        for item in list(clause_payload, "expressions") {
            let value = match sorted {
                true => field(
                    understood(item, clause, &["this", "desc", "nulls_first"])?,
                    "this",
                ),
                false => item,
            };
            expression(value, site)?;
        }
    }
    let hint = field(select, "hint");
    if !hint.is_null() {
        let hint = understood(hint, "hint", &["expressions"])?;
        for item in list(hint, "expressions") {
            let name = match node_kind(item) {
                Some((HINT_CALL_KIND, call)) => call
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_ascii_uppercase(),
                _ => String::new(),
            };
            if !RESULT_NEUTRAL_HINTS.contains(&name.as_str()) {
                return Err(refused(
                    "hint",
                    format!("no rule shows the hint `{name}` leaves the result alone"),
                ));
            }
        }
    }
    Ok(())
}

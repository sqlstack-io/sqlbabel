//! The temporary JavaScript functions a converted statement calls, which BigQuery must define before it.

use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::duckdb::conversion::constants::JAVASCRIPT_HELPERS;

/// Each helper of `JAVASCRIPT_HELPERS` that the BigQuery statement `tree` calls, once, in that table's order: its name and the statement defining it.
pub(crate) fn called_helpers(tree: &Expression) -> Vec<(&'static str, &'static str)> {
    let names: Vec<&str> = tree
        .dfs()
        .filter_map(|node| match node {
            Expression::Function(call) => Some(call.name.as_str()),
            _ => None,
        })
        .collect();
    JAVASCRIPT_HELPERS
        .iter()
        .filter(|(helper, _)| names.iter().any(|name| name.eq_ignore_ascii_case(helper)))
        .copied()
        .collect()
}

/// The DuckDB function `helper` ports, named as the refusal names it.
pub(crate) fn ported(helper: &str) -> &str {
    helper.strip_prefix("sqlbabel_").unwrap_or(helper)
}

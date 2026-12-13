//! The temporary JavaScript functions a converted statement calls, which BigQuery must define before it.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::duckdb::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::duckdb::conversion::constants::{
    GAMMA_DIVERGENCE, GAMMA_NAME, JAVASCRIPT_HELPERS, JAVASCRIPT_VIEW_REFUSAL,
};

/// Each helper of `JAVASCRIPT_HELPERS` that the BigQuery statement `tree` calls, once, in that table's order: its name and the statement defining it.
pub(crate) fn called_helpers(tree: &Expression) -> Vec<(&'static str, &'static str)> {
    let names: std::collections::BTreeSet<String> = tree
        .dfs()
        .filter_map(|node| match node {
            Expression::Function(call) => Some(call.name.to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    JAVASCRIPT_HELPERS
        .iter()
        .filter(|(helper, _)| names.contains(*helper))
        .copied()
        .collect()
}

/// The DuckDB function `helper` ports, named as the refusal names it.
pub(crate) fn ported(helper: &str) -> &str {
    helper.strip_prefix("sqlbabel_").unwrap_or(helper)
}

/// Accept only direct result columns, after expansion of stars and lateral aliases.
fn gamma_columns(tree: &Expression, log: &ProvenanceLog) -> Result<(), Refusal> {
    let gamma = |node: &Expression| match node {
        Expression::Function(call) if call.name.eq_ignore_ascii_case(GAMMA_NAME) => {
            match call.args.last() {
                Some(Expression::Boolean(flag)) if flag.value => Some("lgamma"),
                _ => Some("gamma"),
            }
        }
        _ => None,
    };
    let mut direct = 0;
    if let Expression::Select(select) = tree
        && !select.distinct
    {
        for (column, item) in select.expressions.iter().enumerate() {
            if let Expression::Alias(alias) = item
                && let Some(name) = gamma(&alias.this)
            {
                let mark = log.divergence_mark();
                log.divergence(GAMMA_DIVERGENCE, name);
                log.column_divergences(mark..mark + 1, column);
                direct += 1;
            }
        }
    }
    if let Some(name) = tree.dfs().filter_map(gamma).nth(direct) {
        return Err(outside_function(
            name,
            "the gamma rounding bound applies only to a direct result column without DISTINCT"
                .to_owned(),
        ));
    }
    Ok(())
}

/// Definitions for a query, after checking view and rounding restrictions.
pub(crate) fn javascript_setup(
    tree: &Expression,
    view: bool,
    log: &ProvenanceLog,
) -> Result<Vec<String>, Refusal> {
    let called = called_helpers(tree);
    if view && let Some((helper, _)) = called.first() {
        return Err(refused_function(
            ported(helper),
            JAVASCRIPT_VIEW_REFUSAL.to_owned(),
        ));
    }
    if called.iter().any(|(name, _)| *name == GAMMA_NAME) {
        gamma_columns(tree, log)?;
    }
    Ok(called
        .iter()
        .map(|(_, definition)| (*definition).to_owned())
        .collect())
}

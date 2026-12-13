//! The temporary JavaScript functions a converted statement calls, which BigQuery must define before it.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::duckdb::conversion::_helpers::support::tree::outside_function;
use crate::duckdb::conversion::constants::{GAMMA_DIVERGENCE, JAVASCRIPT_HELPERS};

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

/// A rounding bound on gamma does not bound arithmetic or comparisons made with it.
/// Accept only direct result columns, after expansion of stars and lateral aliases.
pub(crate) fn gamma_columns(tree: &Expression, log: &ProvenanceLog) -> Result<(), Refusal> {
    let gamma = |node: &Expression| match node {
        Expression::Function(call) if call.name.eq_ignore_ascii_case("sqlbabel_gamma") => {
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

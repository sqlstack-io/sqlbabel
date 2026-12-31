//! The findings of one parsed statement, each finding once, in polyglot's order.

use rustc_hash::FxHashMap;

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::ExpressionWalk;

use crate::dialects::main::dialect_rules::dialect_rules;
use crate::lineage::_helpers::findings::levels::query_findings;
use crate::lineage::_helpers::tracing::reuse::{Analysis, Reuse, analysing, reusing};
use crate::lineage::constants::NAME_PHASE;
use crate::lineage::models::{LineageContext, NameFinding};

/// Every finding of `statement`: scope rules, names, then types, each phase in polyglot's order.
pub(crate) fn statement_findings(
    statement: &Expression,
    context: LineageContext<'_>,
) -> Vec<NameFinding> {
    let rules = dialect_rules(context.profile);
    let mut found: Vec<NameFinding> = {
        let _analysis: Analysis = analysing();
        rules.reported_findings_in(statement, analysed_findings(statement, context), context)
    };
    found.extend(rules.statement_refusals(statement, context));
    ordered_findings(statement, found)
}

/// Every finding of `statement` within the analysis already running, in the order walked.
pub(crate) fn analysed_findings(
    statement: &Expression,
    context: LineageContext<'_>,
) -> Vec<NameFinding> {
    let _reuse: Reuse = reusing(&[]);
    if let Some(clause) = statement.own_parse_only_clause() {
        return vec![NameFinding {
            code: "parse_only_clause",
            message: format!("lineage is unavailable for {clause}"),
            span: None,
            written: String::new(),
            phase: crate::lineage::constants::SCOPE_PHASE,
            node: std::ptr::from_ref(statement) as usize,
        }];
    }
    query_findings(statement, (&[], None, &[]), context)
}

/// `found` once each, scope rules and names first, then each other phase in `statement`'s order.
pub(crate) fn ordered_findings(
    statement: &Expression,
    found: Vec<NameFinding>,
) -> Vec<NameFinding> {
    let mut distinct: Vec<NameFinding> = Vec::new();
    for finding in found {
        if !distinct.contains(&finding) {
            distinct.push(finding);
        }
    }
    if distinct.iter().all(|finding| finding.phase == NAME_PHASE) {
        return distinct;
    }
    let order: FxHashMap<usize, usize> = statement
        .dfs()
        .enumerate()
        .map(|(position, node)| (std::ptr::from_ref(node) as usize, position))
        .collect();
    let mut keyed: Vec<((u8, usize), usize, NameFinding)> = distinct
        .into_iter()
        .enumerate()
        .map(|(emitted, finding)| {
            let place: usize = match finding.phase {
                NAME_PHASE => 0,
                _ => order.get(&finding.node).copied().unwrap_or(usize::MAX),
            };
            ((finding.phase, place), emitted, finding)
        })
        .collect();
    keyed.sort_by_key(|(key, emitted, _)| (*key, *emitted));
    keyed.into_iter().map(|(_, _, finding)| finding).collect()
}

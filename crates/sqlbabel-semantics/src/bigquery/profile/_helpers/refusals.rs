//! The statements BigQuery parses and then refuses before it reads any table.

use sqlbabel_syntax::Expression;

use crate::bigquery::profile::constants::{SUBPIPELINE_REFUSAL, SUBPIPELINE_RULE, SUBPIPELINE_TAG};
use crate::lineage::constants::SCOPE_PHASE;
use crate::lineage::models::NameFinding;

/// BigQuery's refusal of `statement` when it is a statement BigQuery's analyzer does not support.
pub(crate) fn statement_refusals(statement: &Expression) -> Vec<NameFinding> {
    let Expression::Tuple(tuple) = statement else {
        return Vec::new();
    };
    match tuple.expressions.first() {
        Some(Expression::Var(tag)) if tag.this == SUBPIPELINE_TAG => vec![NameFinding {
            code: SUBPIPELINE_RULE,
            message: SUBPIPELINE_REFUSAL.to_owned(),
            span: None,
            written: String::new(),
            phase: SCOPE_PHASE,
            node: std::ptr::from_ref(statement) as usize,
        }],
        _ => Vec::new(),
    }
}

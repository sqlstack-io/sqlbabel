//! `bound_operands`: operands of a parsed DuckDB template.

use crate::steps::_helpers::sites::binding::bind;
use crate::steps::constants::STEP_HOLES;
use crate::steps::types::Bound;
use serde_json::Value;

/// Bind a parsed template, refusing parse gaps and inconsistent repeated operands.
pub fn bound_operands<'a>(node: &'a Value, template: &Value) -> Option<Bound<'a>> {
    if template.is_null() {
        return None;
    }
    bind(node, template, [None; STEP_HOLES.len()])
}

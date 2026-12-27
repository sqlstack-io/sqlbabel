//! Shared patterns for unmarked H3 lists.
use crate::h3::main::h3_cell_list::h3_cell_list;
use crate::h3::main::h3_compact_action::h3_compact_action;
use crate::h3::main::h3_ordered_cells::h3_ordered_cells;
use crate::h3::main::h3_uncompact_action::h3_uncompact_action;
use crate::spatial::constants::H3_COMPACT_CELLS;
use crate::steps::constants::{CELL_STEPS, STEP_HOLES};
use crate::steps::main::bound_operands::bound_operands;
use crate::steps::types::Bound;
use serde_json::Value;
use std::sync::OnceLock;

/// Bind a complete compact or uncompact expression, including its validation and order checks.
pub fn cell_list(node: &Value, parse: fn(&str) -> Value) -> Option<(&'static str, Bound<'_>)> {
    static FORMS: OnceLock<Vec<(&str, Value)>> = OnceLock::new();
    node.get("subscript")?;
    let forms = FORMS.get_or_init(|| {
        let [text, guard, level, second] = STEP_HOLES;
        let native = H3_COMPACT_CELLS;
        let mut templates: Vec<(&str, Value)> = Vec::new();
        for (strings, ids) in [false, true].into_iter().zip(CELL_STEPS) {
            let actions = [
                h3_compact_action(native, guard),
                h3_compact_action(&h3_ordered_cells(native, second), guard),
                h3_uncompact_action(level, second, guard),
            ];
            for (id, action) in ids.into_iter().zip(&actions) {
                templates.push((id, parse(&h3_cell_list(text, strings, action, guard))));
            }
        }
        templates
    });
    for (id, form) in forms {
        if let Some(args) = bound_operands(node, form) {
            return Some((*id, args));
        }
    }
    None
}

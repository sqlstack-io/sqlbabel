//! Bind a complete guarded cell list to its JSON operand and raise.
use crate::h3::main::h3_ordered_json::h3_ordered_json;
use crate::steps::constants::STEP_HOLES;
use crate::steps::main::bound_operands::bound_operands;
use serde_json::Value;
use std::sync::OnceLock;

/// Neither operand may change between the length test and the result.
pub fn ordered_cells(node: &Value, parse: fn(&str) -> Value) -> Option<[&Value; 2]> {
    static FORM: OnceLock<Value> = OnceLock::new();
    node.get("subscript")?;
    let form = FORM.get_or_init(|| parse(&h3_ordered_json(STEP_HOLES[0], STEP_HOLES[1])));
    let [Some(cells), Some(order), ..] = bound_operands(node, form)? else {
        return None;
    };
    Some([cells, order])
}

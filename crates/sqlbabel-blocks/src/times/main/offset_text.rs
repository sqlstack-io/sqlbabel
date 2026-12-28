//! `offset_text`: bind the validated wall-clock formatter on direct DuckDB input.

use crate::steps::constants::{OFFSET_TEXT_ID, STEP_HOLES};
use crate::steps::main::block_lowering::block_lowering;
use crate::steps::main::bound_operands::bound_operands;
use serde_json::{Value, json};
use std::sync::OnceLock;

/// Match both uses of the same text. The caller must still check the timestamp spelling.
pub fn offset_text(node: &Value, parse: fn(&str) -> Value) -> Option<[Value; 2]> {
    static FORMAT: OnceLock<Value> = OnceLock::new();
    node.get("concat")?;
    let template = FORMAT.get_or_init(|| {
        block_lowering(OFFSET_TEXT_ID, &[])
            .map(|sql| parse(&sql.replace("{stamp}", STEP_HOLES[0])))
            .unwrap_or_default()
    });
    let arg = bound_operands(node, template)?[0]?;
    Some([
        json!({"literal":{"literal_type":"string", "value":OFFSET_TEXT_ID}}),
        arg.clone(),
    ])
}

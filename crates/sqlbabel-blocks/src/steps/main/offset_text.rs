//! `offset_text`: bind the validated wall-clock formatter on direct DuckDB input.

use crate::steps::_helpers::catalogue::temporal::OFFSET_TEXT;
use crate::steps::constants::STEP_HOLES;
use crate::steps::main::bound_operands::bound_operands;
use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use std::sync::OnceLock;

/// Match both uses of the same text. The caller must still check the timestamp spelling.
pub fn offset_text(node: &Value, parse: fn(&str) -> Value) -> Option<[Value; 2]> {
    static FORMAT: OnceLock<Value> = OnceLock::new();
    node.get("concat")?;
    let template = FORMAT.get_or_init(|| {
        let sql =
            (OFFSET_TEXT.lowering)(&[STEP_HOLES[0].to_owned()], &[], &ProvenanceLog::default());
        sql.map(|s| parse(&s)).unwrap_or_default()
    });
    let arg = bound_operands(node, template)?[0]?;
    Some([
        json!({"literal":{"literal_type":"string", "value":OFFSET_TEXT.id}}),
        arg.clone(),
    ])
}

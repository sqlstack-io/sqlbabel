//! `nanosecond_date`: the day of a nanosecond timestamp.

use crate::steps::constants::STEP_HOLES;
use crate::steps::main::bound_operands::bound_operands;
use crate::temporal::main::truncate_timestamp_to_date::truncate_timestamp_to_date;
use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use std::sync::OnceLock;

/// The DATE operand of a weekday shift that floors a TIMESTAMP_NS, even before 1970.
pub fn nanosecond_date(node: &Value, parse: fn(&str) -> Value) -> Option<&Value> {
    static DATE: OnceLock<Value> = OnceLock::new();
    node.get("cast")?;
    let template = DATE.get_or_init(|| {
        parse(&truncate_timestamp_to_date(
            STEP_HOLES[0],
            9,
            &ProvenanceLog::default(),
        ))
    });
    bound_operands(node, template)?[0]
}

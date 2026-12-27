//! `weekday`: recognize the two plain DuckDB weekday shifts.

use crate::steps::_helpers::catalogue::temporal::{NEXT_DAY, PREVIOUS_DAY};
use crate::steps::constants::STEP_HOLES;
use crate::steps::main::bound_operands::bound_operands;
use crate::weekdays::main::weekday_shift::weekday_shift;
use serde_json::{Value, json};
use std::sync::OnceLock;

/// Only a complete shift, including the failing INTEGER cast, may supply operands and error text.
pub fn weekday(node: &Value, parse: fn(&str) -> Value) -> Option<[Value; 4]> {
    static SHIFTS: OnceLock<[(&str, Value); 2]> = OnceLock::new();
    node.get("subscript")?;
    let shifts = SHIFTS.get_or_init(|| {
        [(NEXT_DAY.id, "+"), (PREVIOUS_DAY.id, "-")].map(|(id, direction)| {
            let guard = format!("CAST(CAST({} AS INTEGER) AS \"NULL\")", STEP_HOLES[2]);
            (
                id,
                parse(&weekday_shift(
                    STEP_HOLES[0],
                    STEP_HOLES[1],
                    direction,
                    &guard,
                )),
            )
        })
    });
    for (id, template) in shifts {
        if let Some([Some(date), Some(day), Some(message), _]) = bound_operands(node, template)
            && matches!(message["literal"]["literal_type"].as_str(), Some("string"))
            && let Some(text) = message["literal"]["value"].as_str()
            && text.starts_with(|c: char| c.is_ascii_alphabetic())
            && text.contains(' ')
        {
            let name = json!({"literal": {"literal_type": "string", "value": id}});
            return Some([name, date.clone(), day.clone(), message.clone()]);
        }
    }
    None
}

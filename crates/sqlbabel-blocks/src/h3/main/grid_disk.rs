//! Bind plain DuckDB grid disks to the same operations as reader-marked sites.
use crate::h3::main::h3_grid_disk::h3_grid_disk;
use crate::raises::main::raised::raised;
use crate::steps::constants::STEP_HOLES;
use crate::steps::constants::{DISK_ID, DISK_STRINGS_ID};
use crate::steps::main::all_steps::all_steps;
use crate::steps::main::bound_operands::bound_operands;
use crate::steps::models::Step;
use serde_json::Value;
use std::sync::OnceLock;

/// Bind the cell, radius and negative-radius expression; the caller validates that raise.
pub fn grid_disk(node: &Value, parse: fn(&str) -> Value) -> Option<(&'static Step, [&Value; 3])> {
    static DISKS: OnceLock<Vec<(&Step, Value)>> = OnceLock::new();
    node.get("subscript")?;
    let forms = DISKS.get_or_init(|| {
        let [cell, radius, invalid, _] = STEP_HOLES;
        let mut patterns: Vec<(&Step, Value)> = Vec::new();
        for step in all_steps() {
            if !matches!(step.id, DISK_ID | DISK_STRINGS_ID) {
                continue;
            }
            let strings = step.id == DISK_STRINGS_ID;
            patterns.push((
                step,
                parse(&h3_grid_disk(
                    (cell, radius),
                    strings,
                    (invalid, &raised(step.guards[1].raises)),
                )),
            ));
        }
        patterns
    });
    for (step, template) in forms {
        if let Some([Some(cell), Some(radius), Some(invalid), _]) = bound_operands(node, template) {
            return Some((step, [cell, radius, invalid]));
        }
    }
    None
}

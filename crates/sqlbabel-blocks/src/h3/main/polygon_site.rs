//! Bind complete H3 polygon formulas to a native step, retaining the original error sites.
use crate::h3::main::h3_polygon_cells::h3_polygon_cells;
use crate::raises::main::raised::raised;
use crate::spatial::constants::POLYGON_GUARD;
use crate::steps::constants::{POLYGONS, STEP_HOLES};
use crate::steps::main::bound_operands::bound_operands;
use crate::steps::types::{Bound, PolygonForm};
use serde_json::Value;
use std::sync::OnceLock;

/// Bind WKT, level and the two optional failure expressions.
pub fn polygon_site(
    node: &Value,
    parse: fn(&str) -> Value,
) -> Option<((bool, bool, bool), bool, Bound<'_>)> {
    static FORMS: OnceLock<Vec<PolygonForm>> = OnceLock::new();
    node.get("subscript")?;
    let forms = FORMS.get_or_init(|| {
        let [wkt, level, invalid, overflow] = STEP_HOLES;
        let guard = raised(POLYGON_GUARD);
        let mut forms: Vec<PolygonForm> = Vec::new();
        for &(_, kind @ (strings, coverage, attempt)) in POLYGONS {
            let raises = if attempt {
                ("NULL", "NULL")
            } else {
                (invalid, overflow)
            };
            for allow in [false, true] {
                let sql = h3_polygon_cells(
                    (wkt, level),
                    (strings, coverage, &allow.to_string()),
                    (&guard, raises.0, raises.1),
                );
                forms.push((kind, allow, parse(&sql)));
            }
        }
        // Match TRY's literal NULLs before the strict error slots, which can bind any expression.
        forms.sort_by_key(|((_, _, attempt), _, _)| !attempt);
        forms
    });
    for (kind, allow, form) in forms {
        if let Some(args) = bound_operands(node, form) {
            return Some((*kind, *allow, args));
        }
    }
    None
}

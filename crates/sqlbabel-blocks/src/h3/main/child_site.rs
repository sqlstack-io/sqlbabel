//! Recognize a complete hierarchy read, including the resolution and cell guards.
use crate::h3::main::child_read::child_read;
use crate::steps::constants::STEP_HOLES;
use crate::steps::main::bound_operands::bound_operands;
use serde_json::Value;
use std::sync::OnceLock;

/// The decoded source, literal target and optional literal member. A missing target always raises on a non-null cell.
pub fn child_site(
    node: &Value,
    parse: fn(&str) -> Value,
) -> Option<(&Value, Option<&Value>, Option<&Value>)> {
    static FORMS: OnceLock<[Value; 3]> = OnceLock::new();
    node.get("subscript")?;
    let forms = FORMS.get_or_init(|| {
        let [source, target, member, _] = STEP_HOLES;
        [
            parse(&child_read(source, Some(target), None)),
            parse(&child_read(
                source,
                Some(target),
                Some(&format!("{member}::BIGINT")),
            )),
            parse(&child_read(source, None, None)),
        ]
    });
    for form in forms {
        if let Some([Some(source), target, member, _]) = bound_operands(node, form) {
            return Some((source, target, member));
        }
    }
    None
}

//! Bind a complete DuckDB expression to a step template, checking every repeated occurrence.

use crate::steps::constants::STEP_HOLES;
use crate::steps::main::identified::identified;
use crate::steps::main::same::same;
use crate::steps::types::Bound;
use serde_json::Value;

fn hole(template: &Value) -> Option<usize> {
    let column = template.get("column")?;
    if !column["table"].is_null() {
        return None;
    }
    let label = column["name"]["identifier"]["name"].as_str()?;
    STEP_HOLES.iter().position(|hole| *hole == label)
}

/// `bound` extended so that `node` matches `template`, or None when it cannot.
pub(crate) fn bind<'a>(node: &'a Value, template: &Value, bound: Bound<'a>) -> Option<Bound<'a>> {
    if let Some(index) = hole(template) {
        return match bound[index] {
            Some(earlier) => same(earlier, node).then_some(bound),
            None => {
                let mut next = bound;
                next[index] = Some(node);
                Some(next)
            }
        };
    }
    match (node, template) {
        (Value::Object(x), Value::Object(y)) if x.len() == y.len() => {
            x.iter().try_fold(bound, |next, (k, v)| match y.get(k) {
                Some(_) if matches!(k.as_str(), "span") => Some(next),
                Some(w) => bind(v, w, next),
                None => None,
            })
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .try_fold(bound, |next, (v, w)| bind(v, w, next)),
        (Value::String(x), Value::String(y)) => (x == y || identified(x, y)).then_some(bound),
        _ => (node == template).then_some(bound),
    }
}

//! ARRAY_SORT comparators whose ordering follows a single key.

use serde_json::Value;

use crate::databricks::conversion::_helpers::expressions::literals::{bound, typed};
use crate::databricks::conversion::_helpers::support::tree::{identifier, node_kind, understood};
use crate::databricks::conversion::constants::{LAMBDA_ELEMENT, LAMBDA_INDEX, LAMBDA_TOTAL};
use crate::databricks::conversion::models::{Element, Emitted};

/// Sort stably by difference or CASE; when NULL ties every key, accept only a single nondecreasing run.
pub(crate) fn sorted(
    body: &Value,
    [left, right]: [&str; 2],
    element: Element,
    array: &Emitted,
) -> Option<Emitted> {
    let (a, x, i) = (LAMBDA_TOTAL, LAMBDA_ELEMENT, LAMBDA_INDEX);
    let sql = match node_kind(body)? {
        ("sub", _) if element == Element::Int => {
            let sub = fields(body, "sub", &["left", "right"])?;
            let order = if operands(sub, left, right, false) {
                "ASC"
            } else if operands(sub, right, left, false) {
                "DESC"
            } else {
                return None;
            };
            format!(
                "CASE WHEN len({a}) > 1 AND (list_count({a}) < len({a}) OR \
                     list_max({a})::BIGINT - list_min({a})::BIGINT > {limit}) \
                     THEN error('ARRAY_SORT difference may be NULL or overflow INT') \
                     ELSE list_sort({a}, '{order}') END",
                limit = i32::MAX
            )
        }
        ("case", _) if matches!(element, Element::Int | Element::String) => {
            let (descending, length, nulls) = ordering(body, left, right)?;
            if length && element != Element::String {
                return None;
            }
            let (order, position, inversion) = if descending {
                ("DESC", "-", ">")
            } else {
                ("ASC", "", "<")
            };
            let key = if length {
                format!("length({x})")
            } else {
                x.to_owned()
            };
            let flag = if nulls == Some(descending) {
                "IS NULL"
            } else {
                "IS NOT NULL"
            };
            let sorted = format!(
                "list_select({a}, list_grade_up(list_transform({a}, lambda {x}, {i}: \
                                  row({x} {flag}, {key}, {position}{i})), '{order}'))"
            );
            if nulls.is_some() {
                sorted
            } else {
                let previous = format!("{a}[{i} - 1]");
                let previous = if length {
                    format!("length({previous})")
                } else {
                    previous
                };
                format!(
                    "CASE WHEN list_count({a}) = len({a}) THEN {sorted} \
                         WHEN list_contains(list_transform({a}, lambda {x}, {i}: {key} {inversion} {previous}), TRUE) \
                         THEN error('ARRAY_SORT cannot order multiple runs with NULL ties') ELSE {a} END"
                )
            }
        }
        _ => return None,
    };
    Some(typed(bound(&array.sql, a, &sql), array.data_type))
}

/// Whether keys descend, whether to compare lengths, and whether NULLs explicitly come first.
fn ordering(body: &Value, left: &str, right: &str) -> Option<(bool, bool, Option<bool>)> {
    let case = fields(body, "case", &["whens", "else_"])?;
    if sign(&case["else_"])? != 0 {
        return None;
    }
    let [prefix @ .., less, greater] = case["whens"].as_array()?.as_slice() else {
        return None;
    };
    let nulls = match prefix {
        [] => None,
        [both, first, second] => {
            let and = fields(&both[0], "and", &["left", "right"])?;
            if sign(&both[1])? != 0
                || !is_null(&and["left"], left)
                || !is_null(&and["right"], right)
                || !is_null(&first[0], left)
                || !is_null(&second[0], right)
            {
                return None;
            }
            Some(negative_first(first, second)?)
        }
        _ => return None,
    };
    let lt = fields(&less[0], "lt", &["left", "right"])?;
    let gt = fields(&greater[0], "gt", &["left", "right"])?;
    let length = [false, true]
        .into_iter()
        .find(|&length| operands(lt, left, right, length) && operands(gt, left, right, length))?;
    Some((!negative_first(less, greater)?, length, nulls))
}

/// Two opposite, nonzero comparator results.
fn negative_first(first: &Value, second: &Value) -> Option<bool> {
    match (sign(&first[1])?, sign(&second[1])?) {
        (-1, 1) => Some(true),
        (1, -1) => Some(false),
        _ => None,
    }
}

/// Only literal INT results, never a cast or a captured expression.
fn sign(node: &Value) -> Option<i8> {
    let neg = fields(node, "neg", &["this"]);
    let literal = fields(
        neg.map_or(node, |n| &n["this"]),
        "literal",
        &["literal_type", "value"],
    )?;
    if literal["literal_type"].as_str() != Some("number") {
        return None;
    }
    match literal["value"].as_str()? {
        "0" => Some(0),
        "1" if neg.is_some() => Some(-1),
        "1" => Some(1),
        _ => None,
    }
}

/// The same key expression on the corresponding parameter of each side.
fn operands(binary: &Value, left: &str, right: &str, length: bool) -> bool {
    [("left", left), ("right", right)].into_iter().all(|(side, name)| {
        let node = &binary[side];
        if !length { return parameter(node, name); }
        let Some(call) = fields(node, "function", &["name", "args", "set_quantifier"]) else { return false; };
        call["name"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("length"))
            && call["set_quantifier"].as_str() == Some("none")
            && matches!(call["args"].as_array().map(Vec::as_slice), Some([arg]) if parameter(arg, name))
    })
}

/// An unnegated NULL test of this parameter.
fn is_null(node: &Value, name: &str) -> bool {
    fields(node, "is_null", &["this"]).is_some_and(|test| parameter(&test["this"], name))
}

/// A bare reference to the parameter, never a qualified column.
fn parameter(node: &Value, name: &str) -> bool {
    fields(node, "column", &["name"]).is_some_and(|column| {
        identifier(&column["name"]).is_ok_and(|id| id.eq_ignore_ascii_case(name))
    })
}

/// Match only the requested node with no other active fields.
fn fields<'a>(node: &'a Value, kind: &str, names: &[&str]) -> Option<&'a Value> {
    let (actual, payload) = node_kind(node)?;
    if actual != kind {
        return None;
    }
    match understood(payload, kind, names) {
        Ok(_) => Some(payload),
        Err(_) => None,
    }
}

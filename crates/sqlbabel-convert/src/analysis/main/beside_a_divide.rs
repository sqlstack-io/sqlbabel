//! `beside_a_divide`: the operands of an operation that could hide a divide by zero.

use serde_json::Value;

use crate::analysis::constants::{
    ARITHMETIC_CALLS, DIVIDE_CALLS, PAIRED_OPERATIONS, POWER_SYMBOLS, WHOLE_DIVIDE,
};

/// Where `payload`, an operation of `kind`, holds its operands that are no literal, when there are several and one can divide by zero; `None` for any other. An engine may answer NULL for such an operation without working out every operand. `divides` are the node kinds that raise on a zero divisor in the source, besides `//` and the calls that divide.
pub(crate) fn beside_a_divide(
    kind: &str,
    payload: &Value,
    divides: &[&str],
) -> Option<Vec<String>> {
    let operands: Vec<String> = match kind {
        kind if PAIRED_OPERATIONS.contains(&kind) => vec!["/left".to_owned(), "/right".to_owned()],
        "operator"
            if symbol(payload).is_some_and(|symbol| {
                symbol == WHOLE_DIVIDE || POWER_SYMBOLS.contains(&symbol)
            }) =>
        {
            vec!["/this".to_owned(), "/expression".to_owned()]
        }
        "between" => ["/this", "/low", "/high"].map(str::to_owned).to_vec(),
        "in" if payload["query"].is_null() => {
            let listed = payload["expressions"].as_array().map_or(0, Vec::len);
            std::iter::once("/this".to_owned())
                .chain((0..listed).map(|index| format!("/expressions/{index}")))
                .collect()
        }
        "function" if calls(payload, ARITHMETIC_CALLS) => {
            vec!["/args/0".to_owned(), "/args/1".to_owned()]
        }
        _ => return None,
    };
    let computed: Vec<String> = operands
        .into_iter()
        .filter(|operand| !payload.pointer(operand).is_none_or(is_literal))
        .collect();
    (computed.len() > 1
        && computed.iter().any(|operand| {
            payload
                .pointer(operand)
                .is_some_and(|operand| can_divide_by_zero(operand, divides))
        }))
    .then_some(computed)
}

/// Whether `node` holds a divide or remainder that raises on a zero divisor, its divisor being no number known to differ from 0.
pub(crate) fn can_divide_by_zero(node: &Value, divides: &[&str]) -> bool {
    match node {
        Value::Object(fields) => fields.iter().any(|(kind, payload)| {
            let divisor = match kind.as_str() {
                kind if divides.contains(&kind) => payload.get("right"),
                "operator" if symbol(payload) == Some(WHOLE_DIVIDE) => payload.get("expression"),
                "function" if calls(payload, DIVIDE_CALLS) => payload.pointer("/args/1"),
                _ => None,
            };
            divisor.is_some_and(|divisor| !is_nonzero(divisor))
                || can_divide_by_zero(payload, divides)
        }),
        Value::Array(items) => items.iter().any(|item| can_divide_by_zero(item, divides)),
        _ => false,
    }
}

fn symbol(operator: &Value) -> Option<&str> {
    operator.pointer("/operator/var/this")?.as_str()
}

/// Whether `call` passes two arguments to one of `names`.
fn calls(call: &Value, names: &[&str]) -> bool {
    call["name"]
        .as_str()
        .is_some_and(|name| names.contains(&name.to_ascii_lowercase().as_str()))
        && call["args"].as_array().is_some_and(|args| args.len() == 2)
}

/// The value inside parentheses, signs and casts.
fn bare(node: &Value) -> &Value {
    ["paren", "neg", "pos", "cast"]
        .iter()
        .find_map(|kind| node.get(kind)?.get("this"))
        .map_or(node, bare)
}

fn is_literal(node: &Value) -> bool {
    ["literal", "boolean", "null"]
        .iter()
        .any(|kind| bare(node).get(kind).is_some())
}

/// Whether `node` is a whole number other than 0, which no cast to a number turns into 0.
fn is_nonzero(node: &Value) -> bool {
    bare(node)
        .pointer("/literal/value")
        .and_then(Value::as_str)
        .is_some_and(|digits| {
            digits.bytes().all(|digit| digit.is_ascii_digit()) && digits.bytes().any(|d| d != b'0')
        })
}

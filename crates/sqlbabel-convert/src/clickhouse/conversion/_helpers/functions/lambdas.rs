//! Bind array and map parameters before looking up free columns in the outer query.

use serde_json::Value;
use sqlbabel_blocks::steps::models::{ArrayLambda, ElementKind, MapStep, ScalarOperand, ZipLambda};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::functions::collections::element_type;
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, understood,
};
use crate::clickhouse::conversion::_helpers::support::typing::parsed_type;
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted};

/// Resolve the binder positions separately from the collection arguments.
pub(crate) fn binary_lambda(
    name: &str,
    payload: &Value,
    inputs: &[Value],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let unsupported = || {
        outside(
            "lambda",
            format!("{name} requires a supported binary lambda over a map or equal-length arrays"),
        )
    };
    let lambda = understood(
        payload,
        "lambda",
        &["parameters", "parameter_types", "body"],
    )?;
    let [a, b] = list(lambda, "parameters") else {
        return Err(unsupported());
    };
    let (a, b) = (identifier(a)?, identifier(b)?);
    if a == b
        || !matches!(
            list(lambda, "parameter_types"),
            [] | [Value::Null, Value::Null]
        )
    {
        return Err(unsupported());
    }
    let (operator, binary) = node_kind(field(lambda, "body")).ok_or_else(unsupported)?;
    let binary = understood(binary, operator, &["left", "right"])?;
    let binder = |side| {
        let Some(("column", column)) = node_kind(field(binary, side)) else {
            return Err(unsupported());
        };
        let column = understood(column, "column", &["name"])?;
        identifier(field(column, "name"))
    };
    let (left, right) = (binder("left")?, binder("right")?);
    if let [input] = inputs
        && name.starts_with("map")
    {
        if !matches!(operator, "gt")
            || left != b
            || right == a
            || right == b
            || site.scope.alias(&right).is_some()
            || site.scope.column(&right).is_none()
            || [&a, &b]
                .iter()
                .any(|key| site.scope.column(key).is_some() || site.scope.alias(key).is_some())
        {
            return Err(unsupported());
        }
        let capture = expression(field(binary, "right"), site)?;
        let ClickHouseType::Integer { signed, bits } = capture.data_type else {
            return Err(unsupported());
        };
        let map = expression(input, site)?;
        let ClickHouseType::Map(types) = &map.data_type else {
            return Err(unsupported());
        };
        if map.nullable {
            return Err(unsupported());
        }
        let ty = ScalarOperand {
            kind: ElementKind::Integer { signed, bits },
            nullable: capture.nullable,
        };
        let (sql, filtered) =
            MapStep::predicate(name, (&map.sql, &types.0), (&capture.sql, ty), site.log)
                .ok_or_else(unsupported)?;
        return Ok(Emitted::typed(
            sql,
            if filtered {
                map.data_type
            } else {
                ClickHouseType::Integer {
                    signed: false,
                    bits: 8,
                }
            },
            false,
        ));
    }
    let [first, second] = inputs else {
        return Err(unsupported());
    };
    if !(left == a && right == b || left == b && right == a) {
        return Err(unsupported());
    }
    let length = |node: &Value| match node_kind(node) {
        Some(("array", array)) => {
            let items = list(array.as_object()?, "expressions");
            items
                .iter()
                .all(|item| {
                    matches!(
                        node_kind(item),
                        Some(("column" | "literal" | "null", _))
                    ) || matches!(node_kind(item), Some(("neg", neg)) if matches!(node_kind(&neg["this"]),Some(("literal",_))))
                })
                .then_some(items.len())
        }
        Some(("function", call))
            if call["name"].as_str()?.starts_with("emptyArray")
                && list(call.as_object()?, "args").is_empty() =>
        {
            Some(0)
        }
        _ => None,
    };
    let n = length(first).ok_or_else(unsupported)?;
    if length(second) != Some(n) {
        return Err(unsupported());
    }
    let first = expression(first, site)?;
    let second = expression(second, site)?;
    let step = ZipLambda {
        name,
        operator,
        reversed: left == b,
        length: n,
        inputs: [
            (&first.sql, element_type(&first).ok_or_else(unsupported)?),
            (&second.sql, element_type(&second).ok_or_else(unsupported)?),
        ],
    };
    let (sql, result) = step.marked(site.log).ok_or_else(unsupported)?;
    let Some(result) = result else {
        return Ok(Emitted::typed(sql, first.data_type, false));
    };
    let ty = match result.kind {
        ElementKind::Integer { signed, bits } => ClickHouseType::Integer { signed, bits },
        ElementKind::Float64 => ClickHouseType::Float64,
        _ => return Err(unsupported()),
    };
    Ok(Emitted::typed(sql, ty, result.nullable))
}

/// Only the bound name may occur on the left. The right must be an independent integer.
pub(crate) fn array_map(
    payload: &Value,
    input: &Value,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let unsupported = || {
        outside("lambda", "arrayMap requires identity, addition or multiplication with one independent integer capture".to_owned())
    };
    let lambda = understood(
        payload,
        "lambda",
        &["parameters", "parameter_types", "body"],
    )?;
    let [name] = list(lambda, "parameters") else {
        return Err(unsupported());
    };
    if !matches!(list(lambda, "parameter_types"), [] | [Value::Null]) {
        return Err(unsupported());
    }
    let binder = identifier(name)?;
    let reference = |node: &Value| {
        let Some(("column", payload)) = node_kind(node) else {
            return Err(unsupported());
        };
        let column = understood(payload, "column", &["name"])?;
        identifier(field(column, "name"))
    };
    let integer = |ty: &ClickHouseType, nullable| match *ty {
        ClickHouseType::Integer { signed, bits } => Ok(ScalarOperand {
            kind: ElementKind::Integer { signed, bits },
            nullable,
        }),
        _ => Err(unsupported()),
    };
    let body = field(lambda, "body");
    let captured;
    let transform = match node_kind(body) {
        Some(("column", _)) if reference(body)? == binder => ArrayLambda::Identity,
        Some((kind @ ("add" | "mul"), binary)) => {
            let binary = understood(binary, kind, &["left", "right"])?;
            if reference(field(binary, "left"))? != binder {
                return Err(unsupported());
            }
            let right = field(binary, "right");
            match node_kind(right) {
                Some(("column", _)) => {
                    let name = reference(right)?;
                    if name == binder || site.scope.alias(&name).is_some() {
                        return Err(unsupported());
                    }
                }
                Some(("literal", _)) => {}
                _ => return Err(unsupported()),
            }
            captured = expression(right, site)?;
            let operand = integer(&captured.data_type, captured.nullable)?;
            match kind {
                "add" => ArrayLambda::Add(&captured.sql, operand),
                _ => ArrayLambda::Multiply(&captured.sql, operand),
            }
        }
        _ => return Err(unsupported()),
    };
    let array = expression(input, site)?;
    let ClickHouseType::Array {
        element, nullable, ..
    } = array.data_type
    else {
        return Err(unsupported());
    };
    let (ty, _) = parsed_type(element).ok_or_else(unsupported)?;
    let (sql, output) = transform
        .marked(&array.sql, integer(&ty, nullable)?, site.log)
        .map_err(|reason| outside("lambda", reason))?;
    let (element, nullable, target) = output.result();
    Ok(Emitted::typed(
        sql,
        ClickHouseType::Array {
            element,
            nullable,
            target,
        },
        false,
    ))
}

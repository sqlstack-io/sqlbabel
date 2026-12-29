//! Bind array and map parameters before looking up free columns in the outer query.

use serde_json::Value;
use sqlbabel_blocks::steps::models::{
    ArrayLambda, ArrayStep, ElementKind, MapComparison, MapStep, ScalarOperand, ZipLambda,
};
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
    let parameters = list(lambda, "parameters");
    let types = list(lambda, "parameter_types");
    if !types.is_empty() && (types.len() != parameters.len() || !types.iter().all(Value::is_null)) {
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
    if let ([parameter], [input]) = (parameters, inputs)
        && name.starts_with("array")
    {
        let param = identifier(parameter)?;
        let reversed = binder("right").is_ok_and(|id| id == param);
        if !reversed && binder("left")? != param {
            return Err(unsupported());
        }
        let scalar = field(binary, if reversed { "left" } else { "right" });
        if !matches!(node_kind(scalar), Some(("literal", _)) | Some(("neg", _)))
            || (scalar.get("neg").is_some() && scalar["neg"]["this"].get("literal").is_none())
        {
            return Err(unsupported());
        }
        return zip(name, (operator, reversed), ([input, scalar], true), site);
    }
    let [a, b] = parameters else {
        return Err(unsupported());
    };
    let (a, b) = (identifier(a)?, identifier(b)?);
    if a == b {
        return Err(unsupported());
    }
    if let [input] = inputs
        && name.starts_with("map")
    {
        if [&a, &b]
            .iter()
            .any(|key| site.scope.column(key).is_some() || site.scope.alias(key).is_some())
        {
            return Err(unsupported());
        }
        let (nodes, connective) = match operator {
            "and" | "or" => (
                vec![field(binary, "left"), field(binary, "right")],
                Some(operator),
            ),
            _ => (vec![field(lambda, "body")], None),
        };
        let mut comparisons: Vec<MapComparison<'_>> = Vec::new();
        for node in nodes {
            let (operator, cmp) = node_kind(node).ok_or_else(unsupported)?;
            let cmp = understood(cmp, operator, &["left", "right"])?;
            let binding = |node: &Value| match node_kind(node) {
                Some(("column", column)) => {
                    let column = understood(column, "column", &["name"])?;
                    let id = identifier(field(column, "name"))?;
                    if id == a || id == b {
                        Ok(Some(id == b))
                    } else if site.scope.column(&id).is_some() && site.scope.alias(&id).is_none() {
                        Ok(None)
                    } else {
                        Err(unsupported())
                    }
                }
                Some(("literal", _)) => Ok(None),
                Some(("neg", n)) if n["this"].get("literal").is_some() => Ok(None),
                _ => Err(unsupported()),
            };
            let (left, right) = (field(cmp, "left"), field(cmp, "right"));
            let (value, reversed, free) = match (binding(left)?, binding(right)?) {
                (Some(v), None) => (v, false, right),
                (None, Some(v)) => (v, true, left),
                _ => return Err(unsupported()),
            };
            let capture = expression(free, site)?;
            let kind = match capture.data_type {
                ClickHouseType::Integer { signed, bits } => ElementKind::Integer { signed, bits },
                ClickHouseType::String => ElementKind::String,
                _ => return Err(unsupported()),
            };
            comparisons.push(MapComparison {
                operator,
                value,
                reversed,
                capture: (
                    capture.sql,
                    ScalarOperand {
                        kind,
                        nullable: capture.nullable,
                    },
                ),
            });
        }
        let map = expression(input, site)?;
        let ClickHouseType::Map(types) = &map.data_type else {
            return Err(unsupported());
        };
        if map.nullable {
            return Err(unsupported());
        }
        let (sql, filtered) = MapStep::predicate(
            name,
            (&map.sql, &types.0),
            (&comparisons, connective),
            site.log,
        )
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
    let (left, right) = (binder("left")?, binder("right")?);
    if !(left == a && right == b || left == b && right == a) {
        return Err(unsupported());
    }
    zip(name, (operator, left == b), ([first, second], false), site)
}

fn zip(
    name: &str,
    (operator, reversed): (&str, bool),
    ([first, second], scalar): ([&Value; 2], bool),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let unsupported = || {
        outside(
            "lambda",
            format!(
                "{name} requires a supported binary lambda over equal-length integer arrays or a comparison with a literal"
            ),
        )
    };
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
    if !scalar && length(second) != Some(n) {
        return Err(unsupported());
    }
    let first = expression(first, site)?;
    let second = expression(second, site)?;
    let other = if scalar {
        let ClickHouseType::Integer { signed, bits } = second.data_type else {
            return Err(unsupported());
        };
        ScalarOperand {
            kind: ElementKind::Integer { signed, bits },
            nullable: second.nullable,
        }
    } else {
        element_type(&second).ok_or_else(unsupported)?
    };
    let step = ZipLambda {
        name,
        operator,
        reversed,
        scalar,
        length: n,
        inputs: [
            (&first.sql, element_type(&first).ok_or_else(unsupported)?),
            (&second.sql, other),
        ],
    };
    let (sql, result) = step.marked(site.log).ok_or_else(unsupported)?;
    let Some(result) = result else {
        return Ok(Emitted::typed(sql, first.data_type, false));
    };
    if matches!(name, "arrayMap") {
        let (element, nullable, target) = ArrayStep::resolve(&[result])
            .map_err(|_| unsupported())?
            .result();
        return Ok(Emitted::typed(
            sql,
            ClickHouseType::Array {
                element,
                nullable,
                target,
            },
            false,
        ));
    }
    let ty = match result.kind {
        ElementKind::Integer { signed, bits } => ClickHouseType::Integer { signed, bits },
        ElementKind::Float64 => ClickHouseType::Float64,
        _ => return Err(unsupported()),
    };
    Ok(Emitted::typed(sql, ty, result.nullable))
}

/// Only the bound name may occur on the left. The right must be an independent integer.
pub(crate) fn transform_values(
    operation: &str,
    payload: &Value,
    input: &Value,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let unsupported = || {
        outside(
            "lambda",
            format!(
                "{operation} requires identity, addition or multiplication with one independent integer capture and unchanged map keys"
            ),
        )
    };
    let lambda = understood(
        payload,
        "lambda",
        &["parameters", "parameter_types", "body"],
    )?;
    let parameters = list(lambda, "parameters");
    let types = list(lambda, "parameter_types");
    if !types.is_empty() && (types.len() != parameters.len() || !types.iter().all(Value::is_null)) {
        return Err(unsupported());
    }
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
    let (binder, body) = match (operation, parameters, node_kind(body)) {
        ("arrayMap", [name], _) => (identifier(name)?, body),
        ("mapApply", [key, value], Some(("tuple", tuple))) => {
            let tuple = understood(tuple, "tuple", &["expressions"])?;
            let [returned, body] = list(tuple, "expressions") else {
                return Err(unsupported());
            };
            let (key, value) = (identifier(key)?, identifier(value)?);
            if key == value
                || reference(returned)? != key
                || [&key, &value]
                    .iter()
                    .any(|n| site.scope.alias(n).is_some() || site.scope.column(n).is_some())
            {
                return Err(unsupported());
            }
            (value, body)
        }
        _ => return Err(unsupported()),
    };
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
                Some(("column", _)) if matches!(operation, "arrayMap") => {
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
    if matches!(operation, "mapApply") {
        let ClickHouseType::Map(types) = &array.data_type else {
            return Err(unsupported());
        };
        if array.nullable {
            return Err(unsupported());
        }
        let (key, value) = types
            .0
            .strip_prefix("Map(")
            .and_then(|s| s.strip_suffix(')'))
            .and_then(|s| s.split_once(", "))
            .ok_or_else(unsupported)?;
        let key = match parsed_type(key).ok_or_else(unsupported)? {
            (ClickHouseType::String, false) => ScalarOperand {
                kind: ElementKind::String,
                nullable: false,
            },
            (ty, false) => integer(&ty, false)?,
            _ => return Err(unsupported()),
        };
        let (ty, nullable) = parsed_type(value).ok_or_else(unsupported)?;
        let (sql, types) = MapStep::apply(
            &array.sql,
            [key, integer(&ty, nullable)?],
            transform,
            site.log,
        )
        .map_err(|reason| outside("lambda", reason))?;
        return Ok(Emitted::typed(
            sql,
            ClickHouseType::Map(Box::new(types)),
            false,
        ));
    }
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

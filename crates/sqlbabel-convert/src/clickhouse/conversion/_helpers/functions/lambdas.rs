//! Bind a unary arrayMap parameter before looking up a free column in the outer query.

use serde_json::Value;
use sqlbabel_blocks::steps::models::{ArrayLambda, ElementKind, ScalarOperand};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, understood,
};
use crate::clickhouse::conversion::_helpers::support::typing::parsed_type;
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted};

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

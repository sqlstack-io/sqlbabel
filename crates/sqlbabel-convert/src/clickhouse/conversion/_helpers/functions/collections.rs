//! Bind typed collections. Bitmap states cannot escape as lists.

use serde_json::Value;
use sqlbabel_blocks::steps::models::{ElementKind, ScalarOperand, TupleStep};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{field, list, node_kind, understood};
use crate::clickhouse::conversion::_helpers::support::typing::parsed_type;
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

pub(crate) fn list_operation(name: &str, values: &[Emitted], site: Site<'_>) -> Option<Emitted> {
    let left = values.first()?;
    let element = element_type(left)?;
    let right = match values {
        [_] => None,
        [_, value]
            if !value.nullable
                && matches!(
                    value.data_type,
                    ClickHouseType::Integer {
                        signed: false,
                        bits: 8
                    }
                ) =>
        {
            let Some(Literal::Integer(n)) = value.literal else {
                return None;
            };
            let Ok(n) = u8::try_from(n) else {
                return None;
            };
            Some((value.sql.as_str(), n))
        }
        _ => return None,
    };
    let (sql, output) = element.list_operation(name, &left.sql, right, site.log)?;
    let Some(output) = output else {
        return Some(Emitted::typed(sql, left.data_type.clone(), false));
    };
    let ElementKind::Integer { signed, bits } = output.kind else {
        return None;
    };
    Some(Emitted::typed(
        sql,
        ClickHouseType::Integer { signed, bits },
        output.nullable,
    ))
}

/// A list type alone cannot prove that a vector has two coordinates.
pub(crate) fn vector_metric(
    name: &str,
    args: &[Value],
    values: &[Emitted],
    site: Site<'_>,
) -> Option<Emitted> {
    for node in args {
        let ("array", payload) = node_kind(node)? else {
            return None;
        };
        let [_, _] = list(payload.as_object()?, "expressions") else {
            return None;
        };
    }
    let left = values.first()?;
    let right = match values {
        [_] => None,
        [_, value] => Some((value.sql.as_str(), element_type(value)?)),
        _ => return None,
    };
    let sql = element_type(left)?.vector_metric(name, &left.sql, right, site.log)?;
    Some(Emitted::typed(sql, ClickHouseType::Float64, false))
}

/// Keep the syntactic distinction between a scalar and a singleton row.
pub(crate) fn tuple_operation(
    name: &str,
    args: &[Value],
    values: &[Emitted],
    site: Site<'_>,
) -> Option<Emitted> {
    let left = values.first()?;
    let ClickHouseType::Tuple(fields) = &left.data_type else {
        return None;
    };
    if left.nullable {
        return None;
    }
    let mut types: Vec<ScalarOperand> = Vec::new();
    for (ty, nullable) in fields {
        let &ClickHouseType::Integer { signed, bits } = ty else {
            return None;
        };
        types.push(ScalarOperand {
            kind: ElementKind::Integer { signed, bits },
            nullable: *nullable,
        });
    }
    let Ok(step) = TupleStep::resolve(&types) else {
        return None;
    };
    let mut literals: Vec<u8> = Vec::new();
    let right = match (args, values) {
        ([_], [_]) => None,
        ([_, node], [_, value]) => {
            let (items, scalar) = match node_kind(node)? {
                ("tuple", payload) => (list(payload.as_object()?, "expressions"), false),
                ("literal", _) => (std::slice::from_ref(node), true),
                _ => return None,
            };
            for item in items {
                let ("literal", literal) = node_kind(item)? else {
                    return None;
                };
                if field(literal.as_object()?, "literal_type")
                    != crate::clickhouse::conversion::constants::NUMBER_LITERAL
                {
                    return None;
                }
                let Ok(n) = field(literal.as_object()?, "value").as_str()?.parse::<u8>() else {
                    return None;
                };
                literals.push(n);
            }
            Some((value.sql.as_str(), literals.as_slice(), scalar))
        }
        _ => return None,
    };
    let (sql, output) = step
        .arithmetic(name, &left.sql, right, site.log)
        .or_else(|| {
            if right.is_some() {
                return None;
            }
            step.normalize(name, &left.sql, site.log)
        })?;
    let mut fields: Vec<(ClickHouseType, bool)> = Vec::new();
    for field in output {
        let ty = match field.kind {
            ElementKind::Integer { signed, bits } => ClickHouseType::Integer { signed, bits },
            ElementKind::Float64 => ClickHouseType::Float64,
            _ => return None,
        };
        fields.push((ty, field.nullable));
    }
    Some(Emitted::typed(
        sql,
        ClickHouseType::Tuple(fields.into_boxed_slice()),
        false,
    ))
}

pub(crate) fn element_type(value: &Emitted) -> Option<ScalarOperand> {
    let ClickHouseType::Array {
        element, nullable, ..
    } = value.data_type
    else {
        return None;
    };
    let (ClickHouseType::Integer { signed, bits }, false) = parsed_type(element)? else {
        return None;
    };
    (!value.nullable).then_some(ScalarOperand {
        kind: ElementKind::Integer { signed, bits },
        nullable,
    })
}

fn build(node: &Value) -> Option<&Value> {
    let ("function", payload) = node_kind(node)? else {
        return None;
    };
    let Ok(call) = understood(payload, "function", &["name", "args", "set_quantifier"]) else {
        return None;
    };
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return None;
    }
    let (Some("bitmapBuild"), [array]) = (field(call, "name").as_str(), list(call, "args")) else {
        return None;
    };
    Some(array)
}

/// Only scalar observations can discard the insertion order of a small bitmap.
pub(crate) fn bitmap(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let Some(left) = args.first().and_then(build) else {
        return Ok(None);
    };
    let left = expression(left, site)?;
    let Some(element) = element_type(&left) else {
        return Ok(None);
    };
    let right;
    let other = match args {
        [_] => None,
        [_, node] => {
            let Some(array) = build(node) else {
                return Ok(None);
            };
            right = expression(array, site)?;
            let Some(ty) = element_type(&right) else {
                return Ok(None);
            };
            Some((right.sql.as_str(), ty))
        }
        _ => return Ok(None),
    };
    let Some((sql, bits)) = element.bitmap_result(name, &left.sql, other, site.log) else {
        return Ok(None);
    };
    let data_type = ClickHouseType::Integer {
        signed: false,
        bits,
    };
    Ok(Some(Emitted::typed(sql, data_type, false)))
}

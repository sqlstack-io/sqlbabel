//! Bind typed collections. Bitmap states cannot escape as lists.

use serde_json::Value;
use sqlbabel_blocks::steps::models::{ArrayStep, ElementKind, MapStep, ScalarOperand, TupleStep};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{
    field, list, node_kind, outside, understood,
};
use crate::clickhouse::conversion::_helpers::support::typing::parsed_type;
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

fn scalar(ty: &ClickHouseType, nullable: bool) -> Option<ScalarOperand> {
    let kind = match *ty {
        ClickHouseType::String => ElementKind::String,
        ClickHouseType::Integer { signed, bits } => ElementKind::Integer { signed, bits },
        ClickHouseType::Nothing if nullable => ElementKind::Nothing,
        _ => return None,
    };
    Some(ScalarOperand { kind, nullable })
}

pub(crate) fn map_arrays(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let invalid = || {
        outside(
            "mapFromArrays",
            "expected distinct keys and equal-length typed arrays".to_owned(),
        )
    };
    let [keys, values] = args else {
        return Err(invalid());
    };
    let result = match (node_kind(keys), node_kind(values)) {
        (Some(("array", keys)), Some(("array", values))) => {
            let items = |array: &Value| {
                list(understood(array, "array", &["expressions"])?, "expressions")
                    .iter()
                    .map(|item| expression(item, site))
                    .collect::<Result<Vec<_>, _>>()
            };
            let keys = items(keys)?;
            let values = items(values)?;
            let operands = keys
                .iter()
                .chain(&values)
                .map(|item| {
                    Ok((
                        item.sql.as_str(),
                        scalar(&item.data_type, item.nullable).ok_or_else(invalid)?,
                    ))
                })
                .collect::<Result<Vec<_>, Refusal>>()?;
            let (keys, values) = operands.split_at(keys.len());
            MapStep::from_arrays(keys, values, None, site.log)
        }
        (Some(("function", a)), Some(("function", b)))
            if [a, b].iter().all(|f| {
                f["name"]
                    .as_str()
                    .is_some_and(|n| n.starts_with("emptyArray"))
                    && f["args"].as_array().is_some_and(Vec::is_empty)
            }) =>
        {
            let keys = expression(keys, site)?;
            let values = expression(values, site)?;
            let element = |array: &Emitted| {
                let ClickHouseType::Array {
                    element,
                    nullable: false,
                    ..
                } = array.data_type
                else {
                    return None;
                };
                scalar(&parsed_type(element)?.0, false)
            };
            MapStep::from_arrays(
                &[],
                &[],
                Some([
                    (&keys.sql, element(&keys).ok_or_else(invalid)?),
                    (&values.sql, element(&values).ok_or_else(invalid)?),
                ]),
                site.log,
            )
        }
        _ => return Err(invalid()),
    };
    let (sql, types) = result.map_err(|reason| outside("mapFromArrays", reason))?;
    Ok(Emitted::typed(
        sql,
        ClickHouseType::Map(Box::new(types)),
        false,
    ))
}

pub(crate) fn map_access(name: &str, values: &[Emitted], site: Site<'_>) -> Option<Emitted> {
    let [map, rest @ ..] = values else {
        return None;
    };
    let ClickHouseType::Map(types) = &map.data_type else {
        return None;
    };
    if map.nullable {
        return None;
    }
    let lookup = match rest {
        [] => None,
        [key] => Some((key.sql.as_str(), scalar(&key.data_type, key.nullable)?)),
        _ => return None,
    };
    let (sql, result, list) = MapStep::access(name, (&map.sql, &types.0), lookup, site.log)?;
    let (ty, nullable) = parsed_type(result)?;
    if !list {
        return Some(Emitted::typed(sql, ty, nullable));
    }
    let Ok(array) = ArrayStep::resolve(&[scalar(&ty, nullable)?]) else {
        return None;
    };
    let (element, nullable, target) = array.result();
    Some(Emitted::typed(
        sql,
        ClickHouseType::Array {
            element,
            nullable,
            target,
        },
        false,
    ))
}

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
    let (sql, output) = step.arithmetic(name, &left.sql, right, site.log)?;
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

//! Bind array expressions only under a complete bitmap consumer. States cannot escape as lists.

use serde_json::Value;
use sqlbabel_blocks::steps::models::{ElementKind, ScalarOperand};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{field, list, node_kind, understood};
use crate::clickhouse::conversion::_helpers::support::typing::parsed_type;
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted};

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

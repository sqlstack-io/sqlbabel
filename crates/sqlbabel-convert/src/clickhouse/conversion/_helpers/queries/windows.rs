//! Bind the direct column operands of a projected integer window.

use serde_json::Value;
use sqlbabel_blocks::steps::models::{
    ElementKind, IntegerWindow, ScalarOperand, SortOrder, WindowFrame,
};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{
    digits_value, field, identifier, list, node_kind, outside, quoted, understood,
};
use crate::clickhouse::conversion::constants::{COLUMN_RULE, NUMBER_LITERAL};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted};

/// Resolve each name against the input, never inheriting facts through a projection alias.
pub(crate) fn window(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let unsupported = || {
        outside(
            "window_function",
            "expected a supported integer window with a verified frame and ordering".to_owned(),
        )
    };
    let window = understood(payload, "window_function", &["this", "over"])?;
    let Some(("function", call)) = node_kind(field(window, "this")) else {
        return Err(unsupported());
    };
    let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return Err(unsupported());
    }
    let name = field(call, "name").as_str().ok_or_else(unsupported)?;
    let over = understood(
        field(window, "over"),
        "over",
        &["partition_by", "order_by", "frame"],
    )?;
    let [order] = list(over, "order_by") else {
        return Err(unsupported());
    };
    let order = understood(order, "ordered", &["this", "desc", "nulls_first"])?;
    let bind = |node: &Value| {
        let Some(("column", column)) = node_kind(node) else {
            return Err(unsupported());
        };
        let column = understood(column, "column", &["name"])?;
        let key = identifier(field(column, "name"))?;
        if site.scope.alias(&key).is_some() {
            return Err(unsupported());
        }
        let column = site.scope.column(&key).ok_or_else(unsupported)?;
        let kind = match column.data_type {
            ClickHouseType::Integer { signed, bits } => ElementKind::Integer { signed, bits },
            ClickHouseType::String => ElementKind::String,
            _ => return Err(unsupported()),
        };
        let _rule = site.log.rule(COLUMN_RULE);
        let ty = ScalarOperand {
            kind,
            nullable: column.nullable,
        };
        Ok((quoted(&key), ty, column.unique_integer))
    };
    let key = bind(field(order, "this"))?;
    let partition = match list(over, "partition_by") {
        [] => None,
        [column] => Some(bind(column)?),
        _ => return Err(unsupported()),
    };
    let number = |offset: &Value| {
        let Some(("literal", literal)) = node_kind(offset) else {
            return Err(unsupported());
        };
        let literal = understood(literal, "literal", &["literal_type", "value"])?;
        if field(literal, "literal_type") != NUMBER_LITERAL {
            return Err(unsupported());
        }
        let n = field(literal, "value")
            .as_str()
            .and_then(digits_value)
            .ok_or_else(unsupported)?;
        Ok(i32::try_from(n).map_err(|_| unsupported())?.unsigned_abs())
    };
    let frame = field(over, "frame");
    let frame = if frame.is_null() {
        None
    } else {
        let frame = understood(frame, "frame", &["kind", "kind_text", "start", "end"])?;
        let bound = |v: &Value, side: &str| {
            if matches!(v.as_str(), Some("CurrentRow")) {
                Ok(Some(0))
            } else if v.as_str() == Some(&format!("Unbounded{side}")) {
                Ok(None)
            } else if let Some(n) = v.get(side) {
                number(n).map(Some)
            } else {
                Err(unsupported())
            }
        };
        Some(WindowFrame {
            range: match field(frame, "kind").as_str() {
                Some("Range") => true,
                Some("Rows") => false,
                _ => return Err(unsupported()),
            },
            preceding: bound(field(frame, "start"), "Preceding")?,
            following: if field(frame, "end").is_null() {
                Some(0)
            } else {
                bound(field(frame, "end"), "Following")?
            },
        })
    };
    let (value, position, fallback) = match list(call, "args") {
        [] => (None, None, None),
        [buckets] if matches!(name, "ntile") => (None, Some(number(buckets)?), None),
        [column] => (Some(bind(column)?), None, None),
        [column, offset] => (Some(bind(column)?), Some(number(offset)?), None),
        [column, offset, default] => {
            if !matches!(node_kind(default), Some(("literal", _)))
                && default["neg"]["this"].get("literal").is_none()
            {
                return Err(unsupported());
            }
            let fallback = expression(default, site)?;
            let ClickHouseType::Integer { signed, bits } = fallback.data_type else {
                return Err(unsupported());
            };
            (
                Some(bind(column)?),
                Some(number(offset)?),
                Some((
                    fallback.sql,
                    ScalarOperand {
                        kind: ElementKind::Integer { signed, bits },
                        nullable: false,
                    },
                )),
            )
        }
        _ => return Err(unsupported()),
    };
    let step = IntegerWindow {
        name,
        position,
        value: value.as_ref().map(|(sql, ty, _)| (sql.as_str(), *ty)),
        partition: partition.as_ref().map(|(sql, ty, _)| (sql.as_str(), *ty)),
        key: (&key.0, key.1, key.2),
        order: SortOrder {
            descending: field(order, "desc") == true,
            first: field(order, "nulls_first") == true,
        },
        frame,
        fallback: fallback.as_ref().map(|(sql, ty)| (sql.as_str(), *ty)),
    };
    let (sql, result) = step.marked(site.log).ok_or_else(unsupported)?;
    let ty = match result.kind {
        ElementKind::Integer { signed, bits } => ClickHouseType::Integer { signed, bits },
        ElementKind::Float64 => ClickHouseType::Float64,
        _ => return Err(unsupported()),
    };
    Ok(Emitted::typed(sql, ty, result.nullable))
}

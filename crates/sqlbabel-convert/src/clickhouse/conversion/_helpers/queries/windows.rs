//! Bind the direct column operands of a projected integer window.

use serde_json::Value;
use sqlbabel_blocks::steps::models::{ElementKind, IntegerWindow, ScalarOperand, SortOrder};
use sqlbabel_diagnostics::refusals::models::Refusal;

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
        let ClickHouseType::Integer { signed, bits } = column.data_type else {
            return Err(unsupported());
        };
        let _rule = site.log.rule(COLUMN_RULE);
        let ty = ScalarOperand {
            kind: ElementKind::Integer { signed, bits },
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
    let frame = field(over, "frame");
    if !frame.is_null() {
        let frame = understood(frame, "frame", &["kind", "kind_text", "start", "end"])?;
        if !matches!(
            (
                field(frame, "kind").as_str(),
                field(frame, "start").as_str(),
                field(frame, "end").as_str()
            ),
            (
                Some("Rows"),
                Some("UnboundedPreceding"),
                Some("UnboundedFollowing")
            )
        ) {
            return Err(unsupported());
        }
    }
    let (value, position) = match list(call, "args") {
        [] => (None, None),
        [column] => (Some(bind(column)?), None),
        [column, offset] => {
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
            let n = i32::try_from(n).map_err(|_| unsupported())?.unsigned_abs();
            (Some(bind(column)?), Some(n))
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
        full_rows: !frame.is_null(),
    };
    let (sql, result) = step.marked(site.log).ok_or_else(unsupported)?;
    let ty = match result.kind {
        ElementKind::Integer { signed, bits } => ClickHouseType::Integer { signed, bits },
        ElementKind::Float64 => ClickHouseType::Float64,
        _ => return Err(unsupported()),
    };
    Ok(Emitted::typed(sql, ty, result.nullable))
}

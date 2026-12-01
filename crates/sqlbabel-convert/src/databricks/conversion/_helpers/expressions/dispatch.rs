//! One expression to DuckDB: each node kind a rule handles, every other kind refused.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::bitwise::{
    bitwise, bitwise_not, concat_operator, plus, shift, truth_test,
};
use crate::databricks::conversion::_helpers::expressions::literals::{
    boolean, cast, literal, negated, null, quoted_text, try_cast, typed,
};
use crate::databricks::conversion::_helpers::expressions::operators::{
    arithmetic, between, case, comparison, division, in_list, logical, not, null_test,
};
use crate::databricks::conversion::_helpers::expressions::patterns::{like, trim};
use crate::databricks::conversion::_helpers::expressions::windows::window;
use crate::databricks::conversion::_helpers::functions::calls::{call, within_group};
use crate::databricks::conversion::_helpers::functions::dates::extract;
use crate::databricks::conversion::_helpers::functions::indexes::subscripted;
use crate::databricks::conversion::_helpers::functions::intervals::interval_literal;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, node_kind, outside, quoted, refused, understood,
};
use crate::databricks::conversion::constants::{
    COLLATION_KIND, COLUMN_RULE, INDEX_RULE, NULL_FOLDED_OPERATORS, NULL_OPERAND_REASON,
    STRUCT_RULE,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted, StructField};

/// `node` as DuckDB SQL with its Databricks type, or the refusal of the first unhandled part.
pub(crate) fn expression(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some((kind, payload)) = node_kind(node) else {
        return Err(refused(
            "expression",
            "the expression is no single node".to_owned(),
        ));
    };
    if site.scope.reads_values
        && NULL_FOLDED_OPERATORS.contains(&kind)
        && null_beside_raising(payload)
    {
        return Err(outside(kind, NULL_OPERAND_REASON.to_owned()));
    }
    let free = site.order_free;
    let site = site.order_free(false);
    match kind {
        "column" => column(payload, site),
        "literal" => literal(payload, site),
        "boolean" => boolean(payload, site),
        "null" => Ok(null(site)),
        "cast" => cast(payload, site),
        "try_cast" => try_cast(payload, site),
        "interval" => interval_literal(payload, site),
        "paren" => {
            let paren = understood(payload, "paren", &["this"])?;
            let inner = expression(field(paren, "this"), site.order_free(free))?;
            Ok(Emitted {
                sql: format!("({})", inner.sql),
                ..inner
            })
        }
        "neg" => {
            let neg = understood(payload, "neg", &["this"])?;
            negated(expression(field(neg, "this"), site)?)
        }
        "add" | "sub" | "mul" => arithmetic(kind, payload, site),
        "div" | "mod" => division(kind, payload, site),
        "eq" | "neq" | "lt" | "lte" | "gt" | "gte" | "null_safe_eq" => {
            comparison(kind, payload, site)
        }
        "and" | "or" => logical(kind, payload, site),
        "not" => not(payload, site),
        "is_null" => null_test(payload, site),
        "between" => between(payload, site),
        "in" => in_list(payload, site),
        "case" => case(payload, site),
        "like" | "i_like" => like(kind, payload, site),
        "trim" => trim(payload, site),
        "bitwise_and" | "bitwise_or" | "bitwise_xor" => bitwise(kind, payload, site),
        "bitwise_not" => bitwise_not(payload, site),
        "bitwise_left_shift" | "bitwise_right_shift" => shift(kind, payload, site),
        "pos" => plus(payload, site),
        "concat" => concat_operator(payload, site),
        "is_true" | "is_false" => truth_test(kind, payload, site),
        "function" | "aggregate_function" => call(kind, payload, site.order_free(free)),
        "within_group" => within_group(payload, site),
        "extract" => extract(payload, site),
        "window_function" => window(payload, site),
        "subscript" => subscript(payload, site),
        "dot" => field_access(payload, site),
        COLLATION_KIND => collate(payload, site),
        _ => Err(refused(kind, format!("no rule converts {kind}"))),
    }
}

/// Whether one operand of the binary operator `payload` is a NULL literal and the other can raise.
fn null_beside_raising(payload: &Value) -> bool {
    let (left, right) = (&payload["left"], &payload["right"]);
    (null_literal(left) && can_raise(right)) || (null_literal(right) && can_raise(left))
}

/// Whether `node` is `NULL`, cast or parenthesised.
fn null_literal(node: &Value) -> bool {
    match node_kind(node) {
        Some(("null", _)) => true,
        Some(("paren" | "cast" | "try_cast", inner)) => null_literal(&inner["this"]),
        _ => false,
    }
}

/// Whether evaluating `node` could raise: anything but a literal, a column or NULL.
fn can_raise(node: &Value) -> bool {
    match node_kind(node) {
        Some(("literal" | "boolean" | "column", _)) => false,
        Some(("paren", inner)) => can_raise(&inner["this"]),
        _ => !null_literal(node),
    }
}

/// `x COLLATE name` as a value, which Databricks types `STRING COLLATE name`, a type no rule claims; ORDER BY and comparisons read a collation themselves.
fn collate(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (name, _) = collation(payload, site)?;
    Err(refused(
        COLLATION_KIND,
        format!(
            "no rule types a value under the collation {name}, which Databricks types STRING COLLATE {name}"
        ),
    ))
}

/// The upper-cased collation name of `x COLLATE name` and `x`, refused unless `x` is a STRING.
pub(crate) fn collation(payload: &Value, site: Site<'_>) -> Result<(String, Emitted), Refusal> {
    let collation = understood(
        payload,
        COLLATION_KIND,
        &["this", "collation", "quoted", "double_quoted"],
    )?;
    let name = field(collation, "collation")
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let text = expression(field(collation, "this"), site)?;
    if text.data_type != DatabricksType::String {
        return Err(refused(
            COLLATION_KIND,
            format!(
                "no rule gives a {} a collation, which Databricks gives only strings",
                text.data_type.name()
            ),
        ));
    }
    Ok((name, text))
}

/// `value[index]` of an array or a map.
fn subscript(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let subscript = understood(payload, "subscript", &["this", "index"])?;
    let value = expression(field(subscript, "this"), site)?;
    let index = expression(field(subscript, "index"), site)?;
    let _rule = site.log.rule(INDEX_RULE);
    subscripted(&value, &index).ok_or_else(|| {
        refused(
            "subscript",
            format!(
                "no rule converts a subscript of a {} by a {}",
                value.data_type.name(),
                index.data_type.name()
            ),
        )
    })
}

/// `value.field` of a struct: the one field whose name matches in any case, as Databricks resolves it.
fn field_access(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let dot = understood(payload, "dot", &["this", "field"])?;
    let value = expression(field(dot, "this"), site)?;
    let name = identifier(field(dot, "field"))?;
    let _rule = site.log.rule(STRUCT_RULE);
    let DatabricksType::Struct(fields) = value.data_type else {
        return Err(refused(
            "dot",
            format!("no rule reads a field of a {}", value.data_type.name()),
        ));
    };
    let named: Vec<&StructField> = fields
        .iter()
        .filter(|field| field.name.eq_ignore_ascii_case(&name))
        .collect();
    match named.as_slice() {
        [found] => Ok(typed(
            format!("struct_extract({}, {})", value.sql, quoted_text(found.name)),
            found.data_type,
        )),
        _ => Err(refused(
            "dot",
            format!(
                "`{name}` names no single field of a {}",
                value.data_type.name()
            ),
        )),
    }
}

/// A column of the relation the block reads, or in `ORDER BY` one of the block's outputs.
fn column(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let column = understood(payload, "column", &["name", "table"])?;
    let name = identifier(field(column, "name"))?;
    let _rule = site.log.rule(COLUMN_RULE);
    let qualifier = match field(column, "table") {
        Value::Null => None,
        table => Some(identifier(table)?),
    };
    if let (None, Some(parameter)) = (&qualifier, site.scope.parameter(&name)) {
        return Ok(parameter.clone());
    }
    let (input, unread) = match (site.scope.read(qualifier.as_deref(), &name), &qualifier) {
        (Ok((_, emitted)), _) => (Some(emitted), String::new()),
        (Err(reason), Some(_)) => return Err(refused("column", reason)),
        (Err(reason), None) => (None, reason),
    };
    let output = match (site.outputs, &qualifier) {
        (true, None) => site.scope.output(&name).map(|(_, emitted)| emitted),
        _ => None,
    };
    match (input, output) {
        (Some(input), None) => Ok(input),
        (Some(input), Some(output)) if input.sql == output.sql => Ok(input),
        (None, Some(output)) if output.data_type.is_interval() => Err(refused(
            "column",
            format!(
                "`{name}` names an interval output, which the query returns as Databricks's text"
            ),
        )),
        (None, Some(output)) => Ok(Emitted {
            sql: quoted(&name),
            literal: None,
            ..output.clone()
        }),
        (Some(_), Some(_)) => Err(refused(
            "column",
            format!("`{name}` names both an input column and a different output"),
        )),
        (None, None) => Err(refused("column", unread)),
    }
}

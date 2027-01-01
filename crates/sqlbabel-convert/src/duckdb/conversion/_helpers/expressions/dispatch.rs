//! Expressions to BigQuery, by node kind.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::analysis::main::beside_a_divide::beside_a_divide;
use crate::duckdb::conversion::_helpers::expressions::aggregates::{aggregate, within_group};
use crate::duckdb::conversion::_helpers::expressions::casts::cast;
use crate::duckdb::conversion::_helpers::expressions::conditionals::{case, in_list};
use crate::duckdb::conversion::_helpers::expressions::date_functions::shifted;
use crate::duckdb::conversion::_helpers::expressions::datetimes::{clock, extract_node};
use crate::duckdb::conversion::_helpers::expressions::functions::call;
use crate::duckdb::conversion::_helpers::expressions::hidden_divides::{
    plain_operation, worked_out,
};
use crate::duckdb::conversion::_helpers::expressions::intervals::interval_node;
use crate::duckdb::conversion::_helpers::expressions::json::{Read, json_read};
use crate::duckdb::conversion::_helpers::expressions::lambdas::comprehension;
use crate::duckdb::conversion::_helpers::expressions::list_functions::list_function;
use crate::duckdb::conversion::_helpers::expressions::lists::{
    Bounds, element_at, list_literal, sliced_list,
};
use crate::duckdb::conversion::_helpers::expressions::literals::{literal, null};
use crate::duckdb::conversion::_helpers::expressions::operators::{
    Arithmetic, arithmetic, between, bitwise, bitwise_not, comparison, logical, negated, not,
    null_test, plus, shift,
};
use crate::duckdb::conversion::_helpers::expressions::patterns::{
    glob_node, insensitive_match, like_node, similar_node,
};
use crate::duckdb::conversion::_helpers::expressions::step_calls::step_call;
use crate::duckdb::conversion::_helpers::expressions::strings::{
    concatenated, sliced, string_function, subscripted,
};
use crate::duckdb::conversion::_helpers::expressions::structs::{member, struct_literal, tuple};
use crate::duckdb::conversion::_helpers::expressions::subqueries::{
    exists, quantified, scalar_subquery,
};
use crate::duckdb::conversion::_helpers::expressions::windows::window;
use crate::duckdb::conversion::_helpers::support::recognition::weekday;
use crate::duckdb::conversion::_helpers::support::scope::{Limits, Site};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, identifier, node_kind, refused, understood, unresolved_node,
};
use crate::duckdb::conversion::constants::{
    CASE_KIND, FUNCTION_KIND, IN_KIND, LITERAL_RULE, PARAMETER_REFUSAL, SOURCE_DIVIDES,
    WITHIN_GROUP_KIND,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted, ListNull};

/// The BigQuery SQL and DuckDB type of an expression node, or the refusal of its first unhandled part.
pub(crate) fn expression(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some((kind, payload)) = node_kind(node) else {
        return Err(refused(
            "expression",
            "the expression is no single node".to_owned(),
        ));
    };
    if site.limits == Limits::BigQuery {
        if let Some(operation) = plain_operation((kind, payload)) {
            return expression(&operation, site);
        }
        if let Some(operands) = beside_a_divide(kind, payload, SOURCE_DIVIDES) {
            return worked_out(node, (kind, payload), &operands, site);
        }
    }
    converted(node, (kind, payload), site)
}

/// `node` by the rule for its kind.
pub(crate) fn converted(
    node: &Value,
    (kind, payload): (&str, &Value),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    match kind {
        "column" => column(payload, site),
        "literal" => {
            let _rule = site.log.rule(LITERAL_RULE);
            literal(payload, site)
        }
        "boolean" => {
            let _rule = site.log.rule(LITERAL_RULE);
            let value = flag(understood(payload, "boolean", &["value"])?, "value");
            Ok(constant(Constant::Bool(value), DuckdbType::Boolean))
        }
        "null" => {
            let _rule = site.log.rule(LITERAL_RULE);
            if !payload.is_null() {
                understood(payload, "null", &[])?;
            }
            Ok(null())
        }
        "parameter" => Err(refused("parameter", PARAMETER_REFUSAL.to_owned())),
        "array" => list_literal(payload, site),
        "struct" => struct_literal(payload, site),
        "tuple" => tuple(payload, site),
        "paren" => expression(
            field(understood(payload, "paren", &["this"])?, "this"),
            site,
        ),
        "neg" => negated(field(understood(payload, "neg", &["this"])?, "this"), site),
        "pos" => plus(field(understood(payload, "pos", &["this"])?, "this"), site),
        "add" => arithmetic(kind, payload, Arithmetic::Add, site),
        "sub" => arithmetic(kind, payload, Arithmetic::Subtract, site),
        "mul" => arithmetic(kind, payload, Arithmetic::Multiply, site),
        "div" => arithmetic(kind, payload, Arithmetic::Divide, site),
        "mod" => arithmetic(kind, payload, Arithmetic::Modulo, site),
        "operator" => operator(payload, site),
        "eq" | "neq" | "gt" | "gte" | "lt" | "lte" | "null_safe_eq" | "null_safe_neq" => {
            comparison(kind, payload, site)
        }
        "and" | "or" => logical(kind, payload, site),
        "not" => not(payload, site),
        "is_null" => null_test(payload, site),
        "between" => between(payload, site),
        CASE_KIND => case(payload, site),
        IN_KIND => in_list(payload, site),
        "bitwise_and" | "bitwise_or" => bitwise(kind, payload, site),
        "bitwise_left_shift" | "bitwise_right_shift" => shift(kind, payload, site),
        "bitwise_not" => bitwise_not(payload, site),
        "cast" | "try_cast" => cast(kind, payload, site),
        "extract" => extract_node(payload, site),
        "at_time_zone" => {
            let at = understood(payload, "at_time_zone", &["this", "zone"])?;
            let x = expression(field(at, "this"), site)?;
            let zone = expression(field(at, "zone"), site)?;
            shifted("at_time_zone", (&zone, &x), site)
        }
        "interval" => interval_node(payload, site),
        "like" | "i_like" => like_node(kind, payload, site),
        "subscript" => {
            if let Some(args) = weekday(node) {
                return step_call(&args, None, site);
            }
            let node = understood(payload, "subscript", &["this", "index"])?;
            let this = expression(field(node, "this"), site)?;
            if let Some(("slice", slice)) = node_kind(field(node, "index")) {
                let slice =
                    understood(slice, "slice", &["this", "expression", "step", "end_dash"])?;
                let bound = |name: &str| match field(slice, name) {
                    Value::Null => Ok(None),
                    bound => expression(bound, site).map(Some),
                };
                let bounds = Bounds {
                    start: bound("this")?,
                    end: bound("expression")?,
                    step: bound("step")?,
                };
                return sliced_list("slice", this, bounds, site);
            }
            let index = expression(field(node, "index"), site)?;
            match this.data_type {
                DuckdbType::List(_) => element_at("subscript", &this, &index, site),
                DuckdbType::Struct => member("subscript", &this, &index, site),
                _ => subscripted("subscript", this, index, site),
            }
        }
        "array_slice" => {
            let node = understood(payload, "array_slice", &["this", "start", "end"])?;
            let bound = |name: &str| match field(node, name) {
                Value::Null => Ok(None),
                bound => expression(bound, site).map(Some),
            };
            let this = expression(field(node, "this"), site)?;
            let (start, end) = (bound("start")?, bound("end")?);
            match this.data_type {
                DuckdbType::List(_) => {
                    let step = None;
                    sliced_list("slice", this, Bounds { start, end, step }, site)
                }
                _ => sliced("slice", this, (start, end), site),
            }
        }
        "lambda" => Err(refused(
            "lambda",
            "no rule converts a lambda outside the list function that applies it".to_owned(),
        )),
        "comprehension" => comprehension(payload, site),
        "glob" => glob_node(payload, site),
        "similar_to" => similar_node(payload, site),
        "concat" => {
            let concat = understood(payload, "concat", &["left", "right"])?;
            let left = expression(field(concat, "left"), site)?;
            let right = expression(field(concat, "right"), site)?;
            match (left.data_type, right.data_type) {
                (DuckdbType::List(_), _) | (_, DuckdbType::List(_)) => {
                    list_function("||", &[left, right], site).unwrap_or_else(|| {
                        Err(refused("concat", "no rule joins these lists".to_owned()))
                    })
                }
                _ => concatenated(left, right, site),
            }
        }
        "j_s_o_n_extract" => {
            let node = understood(payload, kind, &["this", "expression"])?;
            let x = expression(field(node, "this"), site)?;
            let path = expression(field(node, "expression"), site)?;
            json_read("->", (&x, Some(&path)), Read::Json, site)
        }
        FUNCTION_KIND => call(payload, site),
        "aggregate_function" => aggregate(kind, payload, site),
        WITHIN_GROUP_KIND => within_group(payload, site),
        "window_function" => window(payload, site),
        "subquery" => scalar_subquery(payload, site),
        "exists" => exists(payload, site),
        "any" => quantified(kind, payload, false, site),
        "all" => quantified(kind, payload, true, site),
        kind => Err(refused(
            kind,
            format!("no rule converts a {kind} expression"),
        )),
    }
}

/// A known value of `data_type`, written as BigQuery reads it.
pub(crate) fn constant(value: Constant, data_type: DuckdbType) -> Emitted {
    Emitted {
        sql: crate::duckdb::conversion::_helpers::support::text::constant_sql(&value, data_type),
        data_type,
        constant: Some(value),
        atomic: true,
        integer_literal: false,
        json_read: None,
        list_null: ListNull::Unknown,
        fields: Vec::new(),
    }
}

/// `x // y`, `x ** y` and `x ^ y`, which the parser keeps as named operators.
fn operator(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let operator = understood(payload, "operator", &["this", "operator", "expression"])?;
    let name = match node_kind(field(operator, "operator")) {
        Some(("var", var)) => field(understood(var, "var", &["this"])?, "this")
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        _ => String::new(),
    };
    let mut pair = serde_json::Map::new();
    pair.insert("left".to_owned(), field(operator, "this").clone());
    pair.insert("right".to_owned(), field(operator, "expression").clone());
    let pair = Value::Object(pair);
    match name.as_str() {
        "//" => arithmetic("operator", &pair, Arithmetic::IntegerDivide, site),
        "**" | "^" => arithmetic("operator", &pair, Arithmetic::Power, site),
        "~*" => insensitive_match(
            expression(field(operator, "this"), site)?,
            expression(field(operator, "expression"), site)?,
            site,
        ),
        "^@" => {
            let args = [
                expression(field(operator, "this"), site)?,
                expression(field(operator, "expression"), site)?,
            ];
            string_function("starts_with", &args, site)
                .unwrap_or_else(|| Err(refused("operator", "no rule converts `^@`".to_owned())))
        }
        "&&" | "@>" | "<@" | "<->" | "<=>" => {
            let args = [
                expression(field(operator, "this"), site)?,
                expression(field(operator, "expression"), site)?,
            ];
            list_function(&name, &args, site)
                .unwrap_or_else(|| Err(refused("operator", format!("no rule converts `{name}`"))))
        }
        "->" | "->>" => {
            let x = expression(field(operator, "this"), site)?;
            let path = expression(field(operator, "expression"), site)?;
            let read = match name.as_str() {
                "->" => Read::Json,
                _ => Read::Text,
            };
            json_read(&name, (&x, Some(&path)), read, site)
        }
        _ => Err(refused(
            "operator",
            format!("no rule converts the operator `{name}`"),
        )),
    }
}

/// A column the query reads, optionally qualified by its relation's name; in `ORDER BY`, also an output name.
fn column(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let column = understood(payload, "column", &["name", "table"])?;
    let name = identifier(field(column, "name"))?;
    match field(column, "table") {
        Value::Null => {}
        table => {
            let qualifier = identifier(table)?;
            if site.outputs && site.scope.output(&qualifier).is_some() {
                return Err(unresolved_node(
                    "column",
                    format!(
                        "an ORDER BY output alias hides the relation {qualifier:?} in BigQuery"
                    ),
                ));
            }
            if let Some(read) = site.scope.qualified(&qualifier, &name) {
                return read.map_err(|reason| unresolved_node("column", reason));
            }
            if let Ok(parent) = site.scope.read(&qualifier)
                && parent.data_type == DuckdbType::Struct
            {
                let key = constant(Constant::Text(name), DuckdbType::Varchar);
                return member("column", &parent, &key, site);
            }
            return match site.scope.outer_read(Some(&qualifier), &name) {
                Some(read) => read.map_err(|reason| unresolved_node("column", reason)),
                None => Err(unresolved_node(
                    "column",
                    format!("`{qualifier}` names no relation the query reads"),
                )),
            };
        }
    }
    if site.outputs
        && let Some(output) = site.scope.output(&name)
    {
        return Ok(output.clone());
    }
    let read = site.scope.read(&name);
    if read.is_err()
        && site.scope.lateral
        && !site.scope.names_column(&name)
        && let Some(output) = site.scope.output(&name)
    {
        return match site.scope.outer_read(None, &name).is_some() || clock(&name, site).is_some() {
            true => Err(refused(
                "column",
                format!("`{name}` names both an earlier result and an outer column or a clock"),
            )),
            false => Ok(output.clone()),
        };
    }
    read.or_else(|reason| match site.scope.outer_read(None, &name) {
        Some(read) => read.map_err(|reason| unresolved_node("column", reason)),
        None => clock(&name, site).ok_or_else(|| unresolved_node("column", reason)),
    })
}

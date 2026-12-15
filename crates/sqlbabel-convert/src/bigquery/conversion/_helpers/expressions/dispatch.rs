//! Expressions to DuckDB, by node kind, and the coercions BigQuery applies between their types.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::casts::cast;
use crate::bigquery::conversion::_helpers::expressions::conditionals::case;
use crate::bigquery::conversion::_helpers::expressions::literals::{
    boolean, float, literal, null, number, numeric, text_value,
};
use crate::bigquery::conversion::_helpers::expressions::operators::{
    arithmetic, between, bitwise, bitwise_not, comparison, division, logical, negated, not,
    null_test, operands, shift, truth_test,
};
use crate::bigquery::conversion::_helpers::expressions::temporal::interval;
use crate::bigquery::conversion::_helpers::functions::aggregates::aggregate_node;
use crate::bigquery::conversion::_helpers::functions::arrays::subscript;
use crate::bigquery::conversion::_helpers::functions::calls::{call, function};
use crate::bigquery::conversion::_helpers::functions::dates::extract;
use crate::bigquery::conversion::_helpers::functions::strings::{concatenated, like};
use crate::bigquery::conversion::_helpers::functions::structs::{field_named, struct_call};
use crate::bigquery::conversion::_helpers::functions::windows::window_node;
use crate::bigquery::conversion::_helpers::queries::subqueries::{
    exists, membership, scalar_subquery,
};
use crate::bigquery::conversion::_helpers::support::guards::float_value;
use crate::bigquery::conversion::_helpers::support::scope::{Scope, Site};
use crate::bigquery::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, outside, refused, understood, unresolved_node,
};
use crate::bigquery::conversion::constants::{
    FUNCTION_KIND, LITERAL_RULE, STRING_RULE, STRUCT_RULE, TEMPORAL_RULE, WITH_EXPRESSION_ITEMS,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// The DuckDB SQL and BigQuery type of an expression node, or the refusal of its first unhandled part.
pub(crate) fn expression(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let value = including_geography(node, site)?;
    if value.data_type == BigqueryType::Geography {
        return Err(outside(
            "expression",
            "use ST_ASTEXT or IS NULL: DuckDB has no spherical GEOGRAPHY type".to_owned(),
        ));
    }
    Ok(value)
}

/// Only consumers that preserve the distinction between a point and its text may read both.
pub(crate) fn including_geography(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some((kind, payload)) = node_kind(node) else {
        return Err(refused(
            "expression",
            "the expression is no single node".to_owned(),
        ));
    };
    match kind {
        "column" => column(payload, site),
        "parameter"
            if field_text(payload, "style") == Some("DoubleAt")
                && field_text(payload, "name")
                    .is_some_and(|name| name.eq_ignore_ascii_case("time_zone")) =>
        {
            understood(payload, kind, &["style", "name"])?;
            let _rule = site.log.rule(LITERAL_RULE);
            Ok(text_value("UTC"))
        }
        "literal" => {
            let _rule = site.log.rule(LITERAL_RULE);
            literal(payload, site.log)
        }
        "boolean" => {
            let _rule = site.log.rule(LITERAL_RULE);
            let value = understood(payload, "boolean", &["value"])?;
            Ok(boolean(flag(value, "value")))
        }
        "null" => {
            let _rule = site.log.rule(LITERAL_RULE);
            if !payload.is_null() {
                understood(payload, "null", &[])?;
            }
            Ok(null())
        }
        "paren" => expression(
            field(understood(payload, "paren", &["this"])?, "this"),
            site,
        ),
        "neg" => {
            let this = field(understood(payload, "neg", &["this"])?, "this");
            match node_kind(this) {
                Some(("literal", literal_node))
                    if field_text(literal_node, "literal_type") == Some("number") =>
                {
                    let _rule = site.log.rule(LITERAL_RULE);
                    number(&format!(
                        "-{}",
                        field_text(literal_node, "value").unwrap_or("")
                    ))
                }
                _ => negated(expression(this, site)?, site, false),
            }
        }
        "pos" => {
            let operand = expression(field(understood(payload, "pos", &["this"])?, "this"), site)?;
            match operand.data_type.is_numeric() {
                true => Ok(operand),
                false => Err(refused(
                    "pos",
                    "unary plus applies only to numbers".to_owned(),
                )),
            }
        }
        "add" | "sub" | "mul" => arithmetic(kind, payload, site),
        "div" => division(payload, site),
        "bitwise_and" | "bitwise_or" | "bitwise_xor" => bitwise(kind, payload, site),
        "bitwise_not" => bitwise_not(payload, site),
        "bitwise_left_shift" | "bitwise_right_shift" => shift(kind, payload, site),
        "eq" | "neq" | "lt" | "lte" | "gt" | "gte" | "null_safe_eq" | "null_safe_neq" => {
            comparison(kind, payload, site)
        }
        "concat" => {
            let (left, right) = operands(payload, kind, site)?;
            let _rule = site.log.rule(STRING_RULE);
            concatenated(kind, &[left, right]).map_err(|refusal| outside(kind, refusal.reason))
        }
        "like" => like(payload, site),
        "between" => between(payload, site),
        "in" => membership(payload, site),
        "subquery" => scalar_subquery(payload, site),
        "exists" => exists(payload, site),
        "and" | "or" => logical(kind, payload, site),
        "not" => not(payload, site),
        "is_null" | "is_true" | "is_false" => truth_test(kind, payload, site),
        "is" => null_test(payload, site),
        "case" => case(payload, site),
        "cast" | "try_cast" => cast(kind, payload, site),
        "interval" => {
            let _rule = site.log.rule(TEMPORAL_RULE);
            interval(payload, site)
        }
        "extract" => extract(payload, site),
        FUNCTION_KIND => function(payload, site),
        "aggregate_function" | "within_group" => aggregate_node(kind, payload, site),
        "window_function" => window_node(payload, site),
        "subscript" => subscript(payload, site),
        "method_call" => method_call(payload, site),
        "tuple" => tuple_expression(payload, site),
        "dot" => dot(payload, site),
        _ => Err(refused(kind, format!("no rule converts {kind}"))),
    }
}

/// A string field of a payload.
fn field_text<'a>(payload: &'a Value, name: &str) -> Option<&'a str> {
    payload.get(name).and_then(Value::as_str)
}

/// A column or a `WITH(...)` variable, read by name; in `ORDER BY` a name may be an output's.
fn column(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let column = understood(payload, "column", &["name", "table"])?;
    let name = identifier(field(column, "name"))?;
    if let table @ Value::Object(_) = field(column, "table") {
        let table = identifier(table)?;
        if !site.scope.has_table(&table)
            && let Ok(value) = site.scope.read(&table)
            && matches!(value.data_type, BigqueryType::Struct(_))
        {
            let _rule = site.log.rule(STRUCT_RULE);
            return field_named(&value, &name);
        }
        if !site.scope.has_table(&table) {
            return match site.scope.read_enclosing(&table, &name) {
                Some(read) => read.map_err(|reason| unresolved_node("column", reason)),
                None => Err(refused(
                    "column",
                    "no rule reads a qualified column of a relation the query block does not read"
                        .to_owned(),
                )),
            };
        }
        return site
            .scope
            .read_qualified(&table, &name)
            .map_err(|reason| unresolved_node("column", reason));
    }
    if site.outputs
        && let Some(output) = site.scope.output(&name)
        && !site
            .scope
            .columns
            .iter()
            .any(|(column, _)| column.eq_ignore_ascii_case(&name))
    {
        return Ok(output.clone());
    }
    site.scope
        .read(&name)
        .map_err(|reason| unresolved_node("column", reason))
}

/// `x.name`: the field `name` of the STRUCT `x`.
fn dot(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "dot", &["this", "field"])?;
    let value = expression(field(node, "this"), site)?;
    let name = identifier(field(node, "field"))?;
    let _rule = site.log.rule(STRUCT_RULE);
    field_named(&value, &name)
}

/// `(x).F(args)`, which BigQuery reads as `F(x, args)`.
fn method_call(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let method = understood(payload, "method_call", &["this", "method", "args"])?;
    let name = identifier(field(method, "method"))?;
    let mut arguments: Vec<Value> = vec![field(method, "this").clone()];
    arguments.extend(list(method, "args").iter().cloned());
    call(&name, &arguments, false, site)
}

/// A tuple makes an anonymous STRUCT. `WITH(a AS e, ..., result)` shares the tuple node.
fn tuple_expression(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let tuple = understood(payload, "tuple", &["expressions"])?;
    let items = list(tuple, "expressions");
    let opening = items.first().and_then(node_kind);
    let starts_with =
        matches!(opening, Some(("var", var)) if field_text(var, "this") == Some("WITH"));
    if !starts_with && matches!(items, [_, _, ..]) {
        return struct_call(items, site, true);
    }
    if !starts_with || items.len() < WITH_EXPRESSION_ITEMS {
        return Err(refused("tuple", "no rule converts a tuple".to_owned()));
    }
    let mut scope: Scope = site.scope.clone();
    let (last, variables) = items[1..].split_last().unwrap_or((&items[1], &[]));
    for variable in variables {
        let Some(("alias", alias)) = node_kind(variable) else {
            return Err(refused(
                "with_expression",
                "each WITH variable is `name AS expression`".to_owned(),
            ));
        };
        let alias = understood(alias, "alias", &["this", "alias"])?;
        let name = identifier(field(alias, "alias"))?;
        let inner = Site {
            scope: &scope,
            ..site
        };
        let value = expression(lambda_body(field(alias, "this")), inner)?;
        let value = Emitted {
            sql: match value.constant.is_some() {
                true => value.sql,
                false => format!("({})", value.sql),
            },
            ..value
        };
        scope.variables.push((name, value));
    }
    let inner = Site {
        scope: &scope,
        ..site
    };
    expression(lambda_body(last), inner)
}

/// The body of the lambda the parser makes of a `WITH(...)` item reading earlier variables, or the item itself.
fn lambda_body(node: &Value) -> &Value {
    match node_kind(node) {
        Some(("lambda", lambda)) => lambda.get("body").unwrap_or(node),
        _ => node,
    }
}

/// The BigQuery type both values coerce to: one numeric type widened to the other, or a NULL taking the other's type.
pub(crate) fn supertype(left: BigqueryType, right: BigqueryType) -> Option<BigqueryType> {
    use BigqueryType::{Float64, Int64, Null, Numeric};
    match (left, right) {
        (left, right) if left == right => Some(left),
        (Null, other) | (other, Null) => Some(other),
        (Int64, Numeric) | (Numeric, Int64) => Some(Numeric),
        (Float64, Int64 | Numeric) | (Int64 | Numeric, Float64) => Some(Float64),
        _ => None,
    }
}

/// The supertype of several values, `None` when two have none.
pub(crate) fn common_type(values: &[Emitted]) -> Option<BigqueryType> {
    values.iter().try_fold(BigqueryType::Null, |common, value| {
        supertype(common, value.data_type)
    })
}

/// `value` coerced to `target`, which must be its supertype with some type.
pub(crate) fn coerced(value: &Emitted, target: BigqueryType) -> Emitted {
    if value.data_type == target {
        return value.clone();
    }
    match (&value.constant, target) {
        (Some(Constant::Null), _) => Emitted {
            sql: format!("CAST(NULL AS {})", target.duckdb_name()),
            data_type: target,
            constant: Some(Constant::Null),
        },
        (Some(Constant::Int(number)), BigqueryType::Numeric) => numeric(number.to_string()),
        (Some(constant), BigqueryType::Float64) if let Some(number) = float_value(constant) => {
            float(number)
        }
        _ => Emitted {
            sql: format!("CAST({} AS {})", value.sql, target.duckdb_name()),
            data_type: target,
            constant: None,
        },
    }
}

/// An INT64 constant as BIGINT: DuckDB types a small integer literal as INTEGER.
pub(crate) fn rendered(value: &Emitted) -> String {
    match (&value.constant, value.data_type) {
        (Some(Constant::Int(number)), _)
            if (i64::from(i32::MIN)..=i64::from(i32::MAX)).contains(number) =>
        {
            format!("CAST({number} AS BIGINT)")
        }
        (Some(Constant::Null), _) => {
            format!("CAST(NULL AS {})", value.data_type.duckdb_name())
        }
        _ => value.sql.clone(),
    }
}

/// An INT64 constant as written, for the converter's folds.
pub(crate) fn int_constant(value: &Emitted) -> Option<i64> {
    match value.constant {
        Some(Constant::Int(number)) => Some(number),
        _ => None,
    }
}

/// Whether the value is known NULL.
pub(crate) fn is_null(value: &Emitted) -> bool {
    value.constant == Some(Constant::Null)
}

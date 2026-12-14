//! One expression to DuckDB: each node kind a rule handles, every other kind refused.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::DATABRICKS_SESSION_ZONE;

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
use crate::databricks::conversion::_helpers::functions::arrays::known;
use crate::databricks::conversion::_helpers::functions::calls::{call, within_group};
use crate::databricks::conversion::_helpers::functions::dates::extract;
use crate::databricks::conversion::_helpers::functions::indexes::subscripted;
use crate::databricks::conversion::_helpers::functions::intervals::interval_literal;
use crate::databricks::conversion::_helpers::functions::jsons::json_path;
use crate::databricks::conversion::_helpers::queries::grouping::{aggregates, holds};
use crate::databricks::conversion::_helpers::support::scope::{Scope, Site};
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, node_kind, outside, quoted, refused, understood,
};
use crate::databricks::conversion::constants::{
    AGGREGATE_CALL_KIND, ARITHMETIC_RULE, BINARY_COLLATION, COLLATION_KIND, COLUMN_RULE,
    FUNCTION_KIND, INDEX_RULE, JSON_EXTRACT_KIND, LOWER_CASE_READ, MAP_DOT_KIND, MAP_RULE,
    NAMED_ARGUMENT_KIND, NULL_ARGUMENTS_RECORDED, NULL_EVALUATED_RECORDED, NULL_FIRST_RECORDED,
    NULL_FIRST_SUMMARY_RECORDED, NULL_FOLDED_OPERATORS, NULL_FOLDED_RECORDED, NULL_OPERAND_REASON,
    STRUCT_RULE, SUBQUERY_KINDS, WINDOW_KIND,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, StructField};

/// `node` as DuckDB SQL with its Databricks type, or the refusal of the first unhandled part.
pub(crate) fn expression(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some((kind, payload)) = node_kind(node) else {
        return Err(refused(
            "expression",
            "the expression is no single node".to_owned(),
        ));
    };
    let folded = site.scope.reads_values
        && null_beside_raising(kind, payload, site.scope.derived)
        && !null_recorded_alike(kind, payload, site.scope);
    let free = site.order_free;
    let site = site.order_free(false);
    if folded && let Some(evaluated) = evaluated_null(kind, payload, site)? {
        return Ok(evaluated);
    }
    let converted = match kind {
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
            let signed = matches!(node_kind(field(neg, "this")), Some(("literal", _)));
            negated(expression(field(neg, "this"), site)?, signed)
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
        JSON_EXTRACT_KIND => json_path(payload, site),
        COLLATION_KIND => collate(payload, site),
        _ => Err(refused(kind, format!("no rule converts {kind}"))),
    };
    if let Ok(emitted) = &converted
        && emitted.data_type.zoned()
    {
        site.log
            .divergence(DATABRICKS_SESSION_ZONE, &construct_key(kind, payload));
    }
    match converted {
        Ok(_) if folded => Err(outside(kind, NULL_OPERAND_REASON.to_owned())),
        Ok(emitted) if emitted.data_type == DatabricksType::LowerCaseString => {
            Err(refused(kind, LOWER_CASE_READ.to_owned()))
        }
        converted => converted,
    }
}

/// The key of the construct the node `kind` is: its function's name for a call, the node otherwise.
fn construct_key(kind: &str, payload: &Value) -> String {
    match kind {
        FUNCTION_KIND | AGGREGATE_CALL_KIND => format!(
            "fn:{}",
            payload["name"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_uppercase()
        ),
        _ => format!("node:{kind}"),
    }
}

/// An operand that may be a bare UTF8_LCASE column: a comparison's side, a NULL test's subject or a projected value, where `compared` and the projection read it by its collation; any other node as `expression` converts it.
pub(crate) fn operand(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    match node_kind(node) {
        Some(("column", payload)) => column(payload, site),
        _ => expression(node, site),
    }
}

/// Whether `node` reads a UTF8_LCASE column of `scope` anywhere, as a join or MERGE condition may not: Databricks matches the rows by the column's lower case.
pub(crate) fn reads_lower_case(node: &Value, scope: &Scope) -> bool {
    match node {
        Value::Object(fields) => {
            let read = match node_kind(node) {
                Some(("column", column)) => {
                    let part = |key: &str| {
                        column
                            .get(key)
                            .filter(|part| !part.is_null())
                            .map(identifier)
                            .transpose()
                    };
                    match (part("table"), part("name")) {
                        (Ok(qualifier), Ok(Some(name))) => {
                            match scope.read(qualifier.as_deref(), &name) {
                                Ok((_, read)) => read.data_type == DatabricksType::LowerCaseString,
                                Err(_) => false,
                            }
                        }
                        _ => false,
                    }
                }
                _ => false,
            };
            read || fields.values().any(|value| reads_lower_case(value, scope))
        }
        Value::Array(items) => items.iter().any(|item| reads_lower_case(item, scope)),
        _ => false,
    }
}

/// Whether a node DuckDB may fold to NULL for a NULL literal operand has one beside an operand that can raise: a folded operator, a simple CASE's subject and a WHEN value, BETWEEN's subject and a bound, or the arguments of any function call no recorded case shows behaving alike. A column can raise when `derived`.
fn null_beside_raising(kind: &str, payload: &Value, derived: bool) -> bool {
    let pairs: Vec<(&Value, &Value)> = match kind {
        _ if NULL_FOLDED_OPERATORS.contains(&kind) => vec![(&payload["left"], &payload["right"])],
        "like" | "i_like" => vec![(&payload["left"], &payload["right"])],
        "trim" => vec![(&payload["this"], &payload["characters"])],
        "subscript" => vec![(&payload["this"], &payload["index"])],
        "between" => vec![
            (&payload["this"], &payload["low"]),
            (&payload["this"], &payload["high"]),
        ],
        "case" if !payload["operand"].is_null() => payload["whens"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|when| (&payload["operand"], &when[0]))
            .collect(),
        FUNCTION_KIND | AGGREGATE_CALL_KIND
            if !payload["name"].as_str().is_some_and(|name| {
                NULL_ARGUMENTS_RECORDED
                    .iter()
                    .any(|(recorded, _)| recorded.eq_ignore_ascii_case(name))
            }) =>
        {
            let args: &[Value] = payload["args"].as_array().map_or(&[], Vec::as_slice);
            return args.iter().any(null_literal) && args.iter().any(|arg| can_raise(arg, derived));
        }
        _ => Vec::new(),
    };
    pairs.into_iter().any(|(left, right)| {
        (null_literal(left) && can_raise(right, derived))
            || (null_literal(right) && can_raise(left, derived))
    })
}

/// `x + NULL` on rows a block reads, written so DuckDB evaluates `x` and raises where it raises, as the recorded cases of NULL_EVALUATED_RECORDED show Databricks doing: the NULL second, typed as `x` or untyped, and `x` a row-level INT or DOUBLE the projection of a block without GROUP BY reads from the input rows or a join. `None` for any other shape, which stays refused.
fn evaluated_null(kind: &str, payload: &Value, site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    let recorded = NULL_EVALUATED_RECORDED
        .iter()
        .any(|(recorded, _)| *recorded == kind);
    let projected = site.windows && !site.outputs;
    let rows = projected && (!site.scope.derived || site.scope.folds_null);
    let row_level = !aggregates(&payload["left"])
        && !holds(&payload["left"], &[WINDOW_KIND])
        && !holds(&payload["left"], SUBQUERY_KINDS);
    if !recorded
        || !rows
        || !row_level
        || null_literal(&payload["left"])
        || !null_literal(&payload["right"])
    {
        return Ok(None);
    }
    let operand = expression(&payload["left"], site)?;
    let null = expression(&payload["right"], site)?;
    let numeric = matches!(
        operand.data_type,
        DatabricksType::Int | DatabricksType::Double
    );
    let typed_alike = null.data_type == DatabricksType::Null || null.data_type == operand.data_type;
    if !(numeric && typed_alike) {
        return Ok(None);
    }
    let _rule = site.log.rule(ARITHMETIC_RULE);
    Ok(Some(typed(
        format!(
            "CAST((CASE WHEN {} IS NULL THEN NULL END) AS {})",
            operand.sql,
            operand.data_type.duckdb_name()
        ),
        operand.data_type,
    )))
}

/// Whether a recorded case shows Databricks returning NULL, as DuckDB does, for this NULL literal beside an operand that can raise, on rows a block reads and no column of which may read an expression a query defines: an operator or function of NULL_FIRST_RECORDED whose first operand is the NULL, or an operator of NULL_FOLDED_RECORDED on rows of a join or a stored table. Beside an aggregate or a window, only a NULL first operand of an operator of NULL_FIRST_SUMMARY_RECORDED is recorded alike; a subquery is no row-level operand any case records.
fn null_recorded_alike(kind: &str, payload: &Value, scope: &Scope) -> bool {
    let recorded = |list: &[(&str, &str)], name: &str| {
        list.iter()
            .any(|(recorded, _)| recorded.eq_ignore_ascii_case(name))
    };
    if scope.derived || scope.relations.is_empty() || holds(payload, SUBQUERY_KINDS) {
        return false;
    }
    if aggregates(payload) || holds(payload, &[WINDOW_KIND]) {
        return null_literal(&payload["left"]) && recorded(NULL_FIRST_SUMMARY_RECORDED, kind);
    }
    let first: Option<&Value> = match kind {
        FUNCTION_KIND => payload["name"]
            .as_str()
            .filter(|name| recorded(NULL_FIRST_RECORDED, name))
            .and_then(|_| payload["args"].as_array())
            .and_then(|args| args.first()),
        _ if recorded(NULL_FIRST_RECORDED, kind) => Some(&payload["left"]),
        _ => None,
    };
    first.is_some_and(null_literal) || (scope.folds_null && recorded(NULL_FOLDED_RECORDED, kind))
}

/// Whether `node` is `NULL`, cast, parenthesised, negated, passed as a named argument, or an operator DuckDB folds to NULL for a NULL operand.
fn null_literal(node: &Value) -> bool {
    match node_kind(node) {
        Some(("null", _)) => true,
        Some(("paren" | "cast" | "try_cast" | "neg" | "pos", inner)) => {
            null_literal(&inner["this"])
        }
        Some((kind, operator)) if NULL_FOLDED_OPERATORS.contains(&kind) => {
            null_literal(&operator["left"]) || null_literal(&operator["right"])
        }
        Some((NAMED_ARGUMENT_KIND, named)) => null_literal(&named["value"]),
        _ => false,
    }
}

/// Whether evaluating `node` could raise: anything but a literal or NULL, or a column unless it may read an expression (`derived`).
fn can_raise(node: &Value, derived: bool) -> bool {
    match node_kind(node) {
        Some(("literal" | "boolean", _)) => false,
        Some(("neg", inner)) if matches!(node_kind(&inner["this"]), Some(("literal", _))) => false,
        Some(("column", _)) => derived,
        Some(("paren", inner)) => can_raise(&inner["this"], derived),
        Some((NAMED_ARGUMENT_KIND, named)) => can_raise(&named["value"], derived),
        _ => !null_literal(node),
    }
}

/// `x COLLATE name` as a value: under UTF8_BINARY, the default every string has, it is `x` typed `STRING COLLATE UTF8_BINARY` as Databricks types it, no longer a literal so that no rule reads it as one beside another explicit collation; any other collation gives a type no rule claims. ORDER BY and comparisons read a collation themselves.
fn collate(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (name, text) = collation(payload, site)?;
    if name == BINARY_COLLATION {
        return Ok(Emitted {
            literal: None,
            data_type: DatabricksType::BinaryString,
            ..text
        });
    }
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
    if !value.data_type.is_nested() && value.data_type != DatabricksType::Null {
        return Err(outside(
            "subscript",
            format!(
                "Databricks rejects a subscript of a {}: it extracts only from an array, map or struct",
                value.data_type.name()
            ),
        ));
    }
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

/// `value.field` of a struct: the one field whose name matches in any case, as Databricks resolves it; or `map.key` of a STRING-keyed map, the value for the key the identifier spells, NULL for a key it lacks. A dot on any other map is refused as the map dot.
fn field_access(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let dot = understood(payload, "dot", &["this", "field"])?;
    let value = expression(field(dot, "this"), site)?;
    let name = identifier(field(dot, "field"))?;
    if let DatabricksType::Map(Element::String, entry) = value.data_type
        && let Some(entry) = known(entry)
    {
        let _rule = site.log.rule(MAP_RULE);
        return Ok(typed(
            format!("map_extract_value({}, {})", value.sql, quoted_text(&name)),
            entry.scalar(),
        ));
    }
    let _rule = site.log.rule(STRUCT_RULE);
    let DatabricksType::Struct(fields) = value.data_type else {
        let kind = match value.data_type {
            DatabricksType::Map(..) => MAP_DOT_KIND,
            _ => "dot",
        };
        return Err(refused(
            kind,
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

/// `qualifier.name` read as the field `name` of the struct column `qualifier`, as Databricks reads it when no relation it reads has that column: the one field whose name matches in any case. `None` for any other column.
fn struct_field_read(qualifier: &str, name: &str, site: Site<'_>) -> Option<Emitted> {
    let Ok((_, value)) = site.scope.read(None, qualifier) else {
        return None;
    };
    let DatabricksType::Struct(fields) = value.data_type else {
        return None;
    };
    let mut named = fields
        .iter()
        .filter(|field| field.name.eq_ignore_ascii_case(name));
    match (named.next(), named.next()) {
        (Some(found), None) => Some(typed(
            format!("struct_extract({}, {})", value.sql, quoted_text(found.name)),
            found.data_type,
        )),
        _ => None,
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
        (Err(reason), Some(qualifier)) => {
            return struct_field_read(qualifier, &name, site)
                .ok_or_else(|| refused("column", reason));
        }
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
            srid: None,
            ..output.clone()
        }),
        (Some(_), Some(_)) => Err(refused(
            "column",
            format!("`{name}` names both an input column and a different output"),
        )),
        (None, None) => Err(refused("column", unread)),
    }
}

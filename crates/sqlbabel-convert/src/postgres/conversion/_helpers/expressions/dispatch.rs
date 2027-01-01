//! One expression to DuckDB: each node kind a rule handles, every other kind refused.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::analysis::main::beside_a_divide::beside_a_divide;
use crate::postgres::conversion::_helpers::expressions::arrays::{
    array_concat, constructor, slice, subscript,
};
use crate::postgres::conversion::_helpers::expressions::bits::{bitwise_not, operator};
use crate::postgres::conversion::_helpers::expressions::bitstrings::bit_concat;
use crate::postgres::conversion::_helpers::expressions::bytes::bytea_concat;
use crate::postgres::conversion::_helpers::expressions::datetimes::{at_local, at_time_zone};
use crate::postgres::conversion::_helpers::expressions::hidden_divides::worked_out;
use crate::postgres::conversion::_helpers::expressions::json::{
    json_concat, json_constructor, json_predicate,
};
use crate::postgres::conversion::_helpers::expressions::literals::{
    boolean, cast, literal, negated, null,
};
use crate::postgres::conversion::_helpers::expressions::operators::{
    arithmetic, between, case, comparison, division, in_list, logical, not, null_test, truth_test,
    unknown_test,
};
use crate::postgres::conversion::_helpers::expressions::patterns::{like, similar};
use crate::postgres::conversion::_helpers::expressions::periods::overlaps;
use crate::postgres::conversion::_helpers::expressions::spellings::plain_spelling;
use crate::postgres::conversion::_helpers::expressions::strings::{collate, text_concat};
use crate::postgres::conversion::_helpers::expressions::tsearch::tsearch;
use crate::postgres::conversion::_helpers::expressions::windows::window;
use crate::postgres::conversion::_helpers::expressions::xml::xml_call;
use crate::postgres::conversion::_helpers::functions::aggregates::{aggregate, ordered_set};
use crate::postgres::conversion::_helpers::functions::calls::call;
use crate::postgres::conversion::_helpers::queries::subqueries::{
    any_all, array_of, exists, scalar,
};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::postgres::conversion::constants::{
    AT_LOCAL_FUNCTION, COLUMN_RULE, SESSION_ZONE_DIVERGENCE, SOURCE_DIVIDES,
};
use crate::postgres::conversion::models::{Emitted, PostgresType};

/// `node` as DuckDB SQL with its PostgreSQL type, or the refusal of the first unhandled part. A value of a type the session time zone writes or reads relies on both sessions running in UTC.
pub(crate) fn expression(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let emitted = converted(node, site)?;
    if emitted.data_type.is_zoned() {
        let construct = match node_kind(node) {
            Some(("function", call)) => format!(
                "fn:{}",
                call.get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_ascii_uppercase()
            ),
            Some((kind, _)) => format!("node:{kind}"),
            None => "node:expression".to_owned(),
        };
        site.log.divergence(SESSION_ZONE_DIVERGENCE, &construct);
    }
    Ok(emitted)
}

/// `node` as DuckDB SQL with its PostgreSQL type, by the rule for its kind.
fn converted(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    if let Some(plain) = plain_spelling(node, site.scope)? {
        return expression(&plain, site);
    }
    let Some((kind, payload)) = node_kind(node) else {
        return Err(refused(
            "expression",
            "the expression is no single node".to_owned(),
        ));
    };
    if let Some(operands) = beside_a_divide(kind, payload, SOURCE_DIVIDES)
        && let Some(noticed) = worked_out((kind, payload), &operands, site)?
    {
        return Ok(noticed);
    }
    by_kind((kind, payload), site)
}

/// An operation of `kind` by its rule.
pub(crate) fn by_kind((kind, payload): (&str, &Value), site: Site<'_>) -> Result<Emitted, Refusal> {
    match kind {
        "column" => column(payload, site),
        "literal" => literal(payload, site),
        "boolean" => boolean(payload, site),
        "null" => Ok(null(site)),
        "cast" => cast(payload, site),
        "paren" => {
            let paren = understood(payload, "paren", &["this"])?;
            let inner = expression(field(paren, "this"), site)?;
            Ok(Emitted {
                sql: format!("({})", inner.sql),
                ..inner
            })
        }
        "neg" => {
            let neg = understood(payload, "neg", &["this"])?;
            negated(expression(field(neg, "this"), site)?)
        }
        "pos" => {
            let pos = understood(payload, "pos", &["this"])?;
            let operand = expression(field(pos, "this"), site)?;
            match operand.data_type.is_exact() || operand.data_type.is_float() {
                true => Ok(operand),
                false => Err(outside(
                    "pos",
                    format!("PostgreSQL has no unary + of {}", operand.data_type.name()),
                )),
            }
        }
        "add" | "sub" | "mul" => arithmetic(kind, payload, site),
        "div" | "mod" => division(kind, payload, site),
        "eq" | "neq" | "lt" | "lte" | "gt" | "gte" | "null_safe_eq" | "null_safe_neq" => {
            comparison(kind, payload, site)
        }
        "and" | "or" => logical(kind, payload, site),
        "not" => not(payload, site),
        "is_null" => null_test(payload, site),
        "is_true" | "is_false" => truth_test(kind, payload, site),
        "is" => unknown_test(payload, site),
        "between" => between(payload, site),
        "overlaps" => overlaps(payload, site),
        "in" => in_list(payload, site),
        "case" => case(payload, site),
        "operator" => operator(payload, site),
        "bitwise_not" => bitwise_not(payload, site),
        "function" if payload.get("name").and_then(Value::as_str) == Some(AT_LOCAL_FUNCTION) => {
            let local = understood(
                payload,
                "function",
                &["name", "qualified_name", "args", "set_quantifier"],
            )?;
            match (list(local, "args"), field(local, "set_quantifier").as_str()) {
                ([value], None | Some("none")) => at_local(&expression(value, site)?, site),
                _ => Err(refused(
                    "function",
                    format!("no rule converts {AT_LOCAL_FUNCTION} with these arguments"),
                )),
            }
        }
        "function" if payload.get("name").and_then(Value::as_str) == Some("ARRAY") => {
            let array = understood(payload, "function", &["name", "args", "set_quantifier"])?;
            array_of(list(array, "args"), site)
        }
        "function" => call(payload, site),
        "at_time_zone" => {
            let at = understood(payload, "at_time_zone", &["this", "zone"])?;
            at_time_zone(
                &expression(field(at, "this"), site)?,
                &expression(field(at, "zone"), site)?,
                site,
            )
        }
        "aggregate_function" => aggregate(payload, site),
        "within_group" => ordered_set(payload, site),
        "window_function" => window(payload, site),
        "concat" => {
            let concat = understood(payload, "concat", &["left", "right"])?;
            let left = expression(field(concat, "left"), site)?;
            let right = expression(field(concat, "right"), site)?;
            if let Some(joined) = array_concat(&left, &right, site) {
                return joined;
            }
            if let Some(joined) = json_concat(&left, &right, site) {
                return joined;
            }
            if let Some(joined) = tsearch("||", &[left.clone(), right.clone()], site) {
                return joined;
            }
            let is = |data_type: fn(PostgresType) -> bool| {
                data_type(left.data_type) || data_type(right.data_type)
            };
            match (
                is(|data_type| matches!(data_type, PostgresType::Bit { .. })),
                is(|data_type| data_type == PostgresType::Bytea),
            ) {
                (true, _) => bit_concat(&left, &right, site),
                (false, true) => bytea_concat(&left, &right, site),
                (false, false) => text_concat(&left, &right, site),
            }
        }
        "subscript" => subscript(payload, site),
        "subquery" => scalar(payload, site),
        "exists" => exists(payload, site),
        "any" | "all" => any_all(kind, payload, site),
        "array_slice" => slice(payload, site),
        "array_func" => constructor(payload, site),
        "like" | "i_like" => like(kind, payload, site),
        "similar_to" => similar(payload, site),
        "collation" => collate(payload, site),
        "is_json" => json_predicate(payload, site),
        "keyword_call"
            if payload
                .get("kind")
                .and_then(Value::as_str)
                .is_some_and(|kind| kind.starts_with("XML")) =>
        {
            xml_call(payload, site)
        }
        "keyword_call" => json_constructor(payload, site),
        _ => Err(refused(kind, format!("no rule converts {kind}"))),
    }
}

/// A column of the relation the block reads, or in `ORDER BY` one of the block's outputs, which PostgreSQL reads first.
fn column(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let column = understood(payload, "column", &["name", "table"])?;
    let name = identifier(field(column, "name"))?;
    let _rule = site.log.rule(COLUMN_RULE);
    let qualifier = match field(column, "table") {
        Value::Null => None,
        table => Some(identifier(table)?),
    };
    if qualifier.is_none()
        && let Some((_, held)) = site.scope.held.iter().find(|(held, _)| *held == name)
    {
        return Ok(held.clone());
    }
    let joined = !site.scope.joined.is_empty();
    let aliased = qualifier
        .as_deref()
        .and_then(|qualifier| site.scope.join_alias(qualifier));
    let input = match (&qualifier, aliased) {
        (Some(qualifier), Some(columns)) => {
            match columns.iter().find(|(column, _)| *column == name) {
                Some((_, merged)) => Some(merged.clone()),
                None => {
                    return Err(outside(
                        "column",
                        format!(
                            "PostgreSQL rejects `{qualifier}.{name}`: a USING join's alias offers only the columns it joins on"
                        ),
                    ));
                }
            }
        }
        (Some(qualifier), None) if joined => match site.scope.qualified(qualifier, &name) {
            None => {
                return Err(unread(
                    site,
                    format!("`{qualifier}.{name}` names no relation the query reads"),
                ));
            }
            Some(column) => column.map(|(written, data_type)| Emitted {
                sql: format!("{}.{}", quoted(qualifier), quoted(written)),
                data_type: *data_type,
                literal: None,
            }),
        },
        (Some(qualifier), None) if site.scope.relation.as_deref() != Some(qualifier.as_str()) => {
            return Err(unread(
                site,
                format!("`{qualifier}.{name}` names no relation the query reads"),
            ));
        }
        (None, _)
            if joined
                && site.scope.ambiguous(&name)
                && !(site.outputs && site.scope.output(&name).is_some()) =>
        {
            return Err(outside(
                "column",
                format!(
                    "PostgreSQL rejects `{name}` as ambiguous: more than one joined column has the name"
                ),
            ));
        }
        (None, _) if joined => site
            .scope
            .row
            .iter()
            .find(|(column, _)| *column == name)
            .map(|(_, emitted)| emitted.clone()),
        _ => site
            .scope
            .column(&name)
            .map(|(written, data_type)| Emitted {
                sql: quoted(written),
                data_type: *data_type,
                literal: None,
            }),
    };
    let output = match (site.outputs, &qualifier) {
        (true, None) => site.scope.output(&name).map(|(_, emitted)| emitted),
        _ => None,
    };
    match (input, output) {
        (_, Some(output)) => Ok(Emitted {
            sql: quoted(&name),
            literal: None,
            ..output.clone()
        }),
        (Some(input), None) => match (site.aggregates, &site.scope.groups) {
            (true, Some(groups))
                if joined
                    && !site
                        .scope
                        .identity(qualifier.as_deref(), &name)
                        .is_some_and(|identity| groups.contains(&identity)) =>
            {
                Err(outside(
                    "column",
                    format!(
                        "PostgreSQL rejects `{name}` outside an aggregate unless the query groups by it"
                    ),
                ))
            }
            (true, Some(groups)) if !joined && !groups.contains(&name) => Err(outside(
                "column",
                format!(
                    "PostgreSQL rejects `{name}` outside an aggregate unless the query groups by it"
                ),
            )),
            _ => Ok(input),
        },
        (None, None) => Err(unread(
            site,
            format!("`{name}` names no column the query reads"),
        )),
    }
}

/// A column the block cannot read: PostgreSQL rejects it in the statement's own block, while a subquery's may read an enclosing query, which no rule does.
fn unread(site: Site<'_>, reason: String) -> Refusal {
    match site.scope.top {
        true => outside("column", reason),
        false => refused("column", reason),
    }
}

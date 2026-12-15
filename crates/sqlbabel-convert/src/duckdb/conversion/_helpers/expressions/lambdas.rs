//! DuckDB's lambdas and list comprehensions: each element bound to the lambda's parameters in an `UNNEST` of the list.

use serde_json::Value;
use sqlbabel_diagnostics::failures::constants::EMPTY_REDUCTION;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::lists::{
    Rows, list_element, list_type, unless_null,
};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::strings::is_null;
use crate::duckdb::conversion::_helpers::support::scope::{Scope, Site};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, refused, refused_function, understood,
};
use crate::duckdb::conversion::constants::{
    INTEGER_OVERFLOW_ERROR, LAMBDA_RULE, LIST_REDUCE_REASON,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// What a lambda does with each element.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Apply<'a> {
    /// Keeps the lambda's value of each element.
    Transform,
    /// Keeps the elements for which the lambda is true.
    Filter,
    /// Adds the elements, starting with the seed or the first element.
    Reduce(Option<&'a Value>),
}

/// A call of `name` with a lambda among `args`, the unconverted argument nodes; `None` where no argument is a lambda.
pub(crate) fn lambda_call(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let lambda = args
        .iter()
        .position(|arg| matches!(node_kind(arg), Some(("lambda", _))))?;
    let apply = match name {
        "list_transform" | "array_transform" | "apply" | "list_apply" | "array_apply" => {
            Apply::Transform
        }
        "list_filter" | "array_filter" | "filter" => Apply::Filter,
        "list_reduce" | "array_reduce" | "reduce" => {
            if !matches!(args, [_, _] | [_, _, _]) {
                return Some(Err(refused_function(name, LIST_REDUCE_REASON.to_owned())));
            }
            Apply::Reduce(args.get(2))
        }
        _ => {
            return Some(Err(refused_function(
                name,
                format!("no rule converts {name} with a lambda"),
            )));
        }
    };
    if !matches!(apply, Apply::Reduce(_)) && !matches!(args, [_, _]) {
        return Some(Err(refused_function(
            name,
            format!("no rule converts {name} with {} arguments", args.len()),
        )));
    };
    if lambda != 1 {
        return Some(Err(refused_function(
            name,
            format!("{name} takes its lambda second"),
        )));
    }
    Some(applied(name, args, apply, site))
}

/// `name(list, lambda)`: the lambda applied to each element, or used to keep elements, in the list's order.
fn applied(
    name: &str,
    args: &[Value],
    apply: Apply<'_>,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let items = expression(&args[0], site)?;
    let Some(("lambda", lambda)) = node_kind(&args[1]) else {
        return Err(refused_function(name, format!("{name} takes a lambda")));
    };
    let lambda = understood(
        lambda,
        "lambda",
        &["body", "parameters", "parameter_types", "colon"],
    )?;
    if list(lambda, "parameter_types")
        .iter()
        .any(|typed| !typed.is_null())
    {
        return Err(refused(
            "lambda",
            "no rule converts typed lambda parameters".to_owned(),
        ));
    }
    let names: Vec<String> = list(lambda, "parameters")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    let body = field(lambda, "body");
    let (body, filter) = match apply {
        Apply::Transform => (Some(body), None),
        Apply::Filter => (None, Some(body)),
        Apply::Reduce(seed) => return reduced(name, (&items, seed), (&names, body), site),
    };
    mapped(name, (&items, &names), (body, filter), site)
}

/// A bare lambda or comprehension variable, never a qualified column.
fn variable(value: &Value) -> Result<String, Refusal> {
    match node_kind(value) {
        Some(("column", column)) => {
            identifier(field(understood(column, "column", &["name"])?, "name"))
        }
        _ => Err(refused(
            "lambda",
            "expected an unqualified variable".to_owned(),
        )),
    }
}

/// Each prefix before the first NULL must fit INTEGER, even if a later term cancels the overflow.
fn reduced(
    name: &str,
    (items, seed): (&Emitted, Option<&Value>),
    (names, body): (&[String], &Value),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let unsupported = || refused_function(name, LIST_REDUCE_REASON.to_owned());
    let ([a, b], Some(("add", add))) = (names, node_kind(body)) else {
        return Err(unsupported());
    };
    let pair = understood(add, "add", &["left", "right"])?;
    if list_element(name, items)? != DuckdbType::INTEGER
        || a.eq_ignore_ascii_case(b)
        || !variable(field(pair, "left")).is_ok_and(|x| x.eq_ignore_ascii_case(a))
        || !variable(field(pair, "right")).is_ok_and(|x| x.eq_ignore_ascii_case(b))
    {
        return Err(unsupported());
    }
    let _rule = site.log.rule(LAMBDA_RULE);
    let (initial, empty) = if let Some(seed) = seed {
        let seed = expression(seed, site)?;
        let (DuckdbType::INTEGER, Some(Constant::Int(initial))) = (seed.data_type, seed.constant)
        else {
            return Err(unsupported());
        };
        (initial, initial.to_string())
    } else {
        (0, format!("ERROR('{EMPTY_REDUCTION}')"))
    };
    let rows = Rows::at(site);
    let from = rows.from(items);
    let Rows {
        element: e,
        position: o,
    } = rows;
    let sql = format!(
        "(SELECT CASE WHEN COUNTIF(n = 0 AND s NOT BETWEEN -2147483648 AND 2147483647) > 0 \
         THEN ERROR('{INTEGER_OVERFLOW_ERROR} in INT32 addition') WHEN MAX(n) > 0 THEN NULL \
         ELSE IFNULL(MAX_BY(s, {o}), {empty}) END FROM (SELECT {o}, {initial} + SUM({e}) OVER w AS s, \
         COUNTIF({e} IS NULL) OVER w AS n {from} WINDOW w AS (ORDER BY {o} ROWS UNBOUNDED PRECEDING)))"
    );
    Ok(unless_null(
        &[items],
        computed(sql, DuckdbType::INTEGER, true),
        site,
    ))
}

/// A list comprehension `[body FOR x[, i] IN list IF condition]`.
pub(crate) fn comprehension(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(
        payload,
        "comprehension",
        &["this", "expression", "position", "iterator", "condition"],
    )?;
    let names: Vec<String> = match field(node, "position") {
        Value::Null => vec![variable(field(node, "expression"))?],
        position => vec![variable(field(node, "expression"))?, variable(position)?],
    };
    let list = expression(field(node, "iterator"), site)?;
    let condition = match field(node, "condition") {
        Value::Null => None,
        condition => Some(condition),
    };
    mapped(
        "comprehension",
        (&list, &names),
        (Some(field(node, "this")), condition),
        site,
    )
}

/// The list of `body` of each element of `list` for which `filter` holds, the element and its 1-based index bound to `names`; NULL of a NULL list.
fn mapped(
    name: &str,
    (list, names): (&Emitted, &[String]),
    (body, filter): (Option<&Value>, Option<&Value>),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let element = list_element(name, list)?;
    if !matches!(names, [_] | [_, _]) {
        return Err(refused_function(
            name,
            format!(
                "a lambda over a list takes 1 or 2 parameters, not {}",
                names.len()
            ),
        ));
    }
    let _rule = site.log.rule(LAMBDA_RULE);
    let rows = Rows::at(site);
    let mut bound = site.scope.bound.clone();
    bound.push((
        names[0].clone(),
        computed(rows.element.clone(), element, true),
    ));
    if let Some(index) = names.get(1) {
        bound.push((
            index.clone(),
            computed(format!("({} + 1)", rows.position), DuckdbType::BIGINT, true),
        ));
    }
    let mut aliases = site.scope.aliases.clone();
    aliases.extend([rows.element.clone(), rows.position.clone()]);
    let scope = Scope {
        bound,
        aliases,
        ..site.scope.clone()
    };
    let inner = Site {
        scope: &scope,
        outputs: false,
        aggregates: false,
        ..site
    };
    let clauses = match filter {
        None => String::new(),
        Some(filter) => {
            let condition = expression(filter, inner)?;
            if !matches!(condition.data_type, DuckdbType::Boolean | DuckdbType::Null) {
                return Err(outside(
                    "lambda",
                    format!(
                        "a filter keeps elements by a BOOLEAN, and DuckDB casts the {} first",
                        condition.data_type.name()
                    ),
                ));
            }
            format!(" WHERE {}", condition.sql)
        }
    };
    let (select, data_type) = match body {
        None => (rows.element.clone(), list.data_type),
        Some(body) => {
            let value = expression(body, inner)?;
            if matches!(value.data_type, DuckdbType::List(_)) {
                return Err(outside(
                    "lambda",
                    "BigQuery holds no array of arrays, which a lambda returning lists needs"
                        .to_owned(),
                ));
            }
            let value_type = match value.data_type {
                DuckdbType::Null => element,
                data_type => data_type,
            };
            let sql = match is_null(&value) {
                true => constant(Constant::Null, value_type).sql,
                false => value.sql,
            };
            (sql, list_type("list_transform", value_type)?)
        }
    };
    if is_null(list) {
        return Ok(constant(Constant::Null, data_type));
    }
    Ok(unless_null(
        &[list],
        rows.array(list, &select, &clauses, data_type),
        site,
    ))
}

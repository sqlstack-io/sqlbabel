//! DuckDB's lambdas and list comprehensions: each element bound to the lambda's parameters in an `UNNEST` of the list.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::lists::{
    Rows, list_element, list_type, unless_null,
};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::strings::is_null;
use crate::duckdb::conversion::_helpers::support::scope::{Scope, Site};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, outside_function, understood,
};
use crate::duckdb::conversion::constants::{LAMBDA_RULE, LIST_REDUCE_REASON};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// What a lambda does with each element.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Apply {
    /// Keeps the lambda's value of each element.
    Transform,
    /// Keeps the elements for which the lambda is true.
    Filter,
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
            return Some(Err(outside_function(name, LIST_REDUCE_REASON.to_owned())));
        }
        _ => {
            return Some(Err(outside_function(
                name,
                format!("no rule converts {name} with a lambda"),
            )));
        }
    };
    let [list, function] = args else {
        return Some(Err(outside_function(
            name,
            format!("no rule converts {name} with {} arguments", args.len()),
        )));
    };
    if lambda != 1 {
        return Some(Err(outside_function(
            name,
            format!("{name} takes its lambda second"),
        )));
    }
    Some(applied(name, (list, function), apply, site))
}

/// `name(list, lambda)`: the lambda applied to each element, or used to keep elements, in the list's order.
fn applied(
    name: &str,
    (items, function): (&Value, &Value),
    apply: Apply,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let items = expression(items, site)?;
    let Some(("lambda", lambda)) = node_kind(function) else {
        return Err(outside_function(name, format!("{name} takes a lambda")));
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
        return Err(outside(
            "lambda",
            "no rule converts typed lambda parameters".to_owned(),
        ));
    }
    let names: Vec<String> = list(lambda, "parameters")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    let (body, filter) = match apply {
        Apply::Transform => (Some(field(lambda, "body")), None),
        Apply::Filter => (None, Some(field(lambda, "body"))),
    };
    mapped(name, (&items, &names), (body, filter), site)
}

/// A list comprehension `[body FOR x[, i] IN list IF condition]`.
pub(crate) fn comprehension(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(
        payload,
        "comprehension",
        &["this", "expression", "iterator", "condition"],
    )?;
    let names = match node_kind(field(node, "iterator")) {
        Some(("column", column)) => vec![identifier(field(
            understood(column, "column", &["name"])?,
            "name",
        ))?],
        Some(("tuple", tuple)) => understood(tuple, "tuple", &["expressions"])?
            .get("expressions")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|item| match node_kind(item) {
                Some(("column", column)) => {
                    identifier(field(understood(column, "column", &["name"])?, "name"))
                }
                _ => Err(outside(
                    "comprehension",
                    "a comprehension names its variables".to_owned(),
                )),
            })
            .collect::<Result<_, _>>()?,
        _ => {
            return Err(outside(
                "comprehension",
                "a comprehension names its variables".to_owned(),
            ));
        }
    };
    let list = expression(field(node, "expression"), site)?;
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
        return Err(outside_function(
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

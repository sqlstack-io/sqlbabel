//! Calls of the SQL functions an effect case made, each a DuckDB macro: scalar functions in expressions, table functions in FROM.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::effects::statements::assigned;
use crate::bigquery::conversion::_helpers::expressions::dispatch::expression;
use crate::bigquery::conversion::_helpers::queries::query::{Context, Source};
use crate::bigquery::conversion::_helpers::support::scope::{Scope, Site, UserFunction};
use crate::bigquery::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, outside_function, refused_function, understood,
};
use crate::bigquery::conversion::constants::FUNCTION_KIND;
use crate::bigquery::conversion::models::Emitted;

/// Functions whose every evaluation gives another value: a macro may evaluate an argument once per use of its parameter, where BigQuery evaluates it once.
const VOLATILE_FUNCTIONS: &[&str] = &["RAND", "GENERATE_UUID"];

/// The function a call names: a TEMP function by its name, a persistent one by `dataset.name`; BigQuery finds no persistent function by its name alone, so such a call is refused. BigQuery compares a TEMP function's name without case; a persistent one's matching only without case is refused.
pub(crate) fn find<'a>(
    functions: &'a [UserFunction],
    called: &str,
) -> Option<Result<&'a UserFunction, Refusal>> {
    let (dataset, name) = match called.split_once('.') {
        Some((dataset, name)) => (Some(dataset), name),
        None => (None, called),
    };
    let temporary = || {
        functions
            .iter()
            .find(|function| function.dataset.is_none() && function.name.eq_ignore_ascii_case(name))
    };
    let persistent = |dataset: &str| {
        functions.iter().find(|function| {
            function.dataset.as_deref() == Some(dataset) && function.name.eq_ignore_ascii_case(name)
        })
    };
    let found = match dataset {
        Some(dataset) => persistent(dataset)?,
        None => match temporary() {
            Some(found) => found,
            None => {
                let persistent = functions
                    .iter()
                    .find(|function| function.name.eq_ignore_ascii_case(name))?;
                return Some(Err(outside_function(
                    called,
                    format!(
                        "BigQuery finds the persistent function `{}` only named with its dataset",
                        persistent.name
                    ),
                )));
            }
        },
    };
    if found.dataset.is_some() && found.name != name {
        return Some(Err(refused_function(
            called,
            format!(
                "`{called}` names the function `{}` only without case",
                found.name
            ),
        )));
    }
    Some(match found.unqualified {
        true => Err(refused_function(
            called,
            format!(
                "`{}` names a table without its dataset, which no rule shows BigQuery reads in a persistent function",
                found.name
            ),
        )),
        false => Ok(found),
    })
}

/// `name(arguments)` of a scalar function the case made, `None` where `name` names none.
pub(crate) fn user_call(node: &Payload, site: Site<'_>) -> Option<Result<Emitted, Refusal>> {
    let name = field(node, "name").as_str()?;
    let found = find(&site.scope.functions, name)?;
    Some(found.and_then(|function| {
        if function.columns.is_some() {
            return Err(outside_function(
                name,
                "BigQuery reads a table function only in FROM".to_owned(),
            ));
        }
        Ok(Emitted {
            sql: format!(
                "{}({})",
                function.sql(),
                arguments(function, name, list(node, "args"), site)?
            ),
            data_type: function.returns,
            constant: None,
        })
    }))
}

/// `FROM name(arguments) [AS alias]` of a table function the case made, `None` for any other relation. DuckDB names a table macro's rows by no name of its own, so the alias is always written.
pub(crate) fn table_call(node: &Value, cx: Context<'_>) -> Option<Result<Source, Refusal>> {
    let (call, alias) = match node_kind(node)? {
        ("function", call) => (call, None),
        ("alias", aliased) => match node_kind(aliased.get("this")?)? {
            ("function", call) => (call, Some(aliased)),
            _ => return None,
        },
        _ => return None,
    };
    let name = call.get("name").and_then(Value::as_str)?;
    let found = find(cx.functions, name)?;
    Some(found.and_then(|function| {
        let Some(columns) = &function.columns else {
            return Err(outside_function(
                name,
                "BigQuery reads a scalar function only in an expression".to_owned(),
            ));
        };
        let call = understood(
            call,
            "function",
            &["name", "args", "qualified_name", "set_quantifier"],
        )?;
        let scope = Scope {
            functions: cx.functions.to_vec(),
            ..Scope::default()
        };
        let site = Site {
            log: cx.log,
            scope: &scope,
            outputs: false,
        };
        let written = arguments(function, name, list(call, "args"), site)?;
        let qualifier = match alias {
            Some(alias) => identifier(field(
                understood(alias, "alias", &["this", "alias", "alias_explicit_as"])?,
                "alias",
            ))?,
            None => function.name.clone(),
        };
        Ok(Source {
            sql: format!("{}({written})", function.sql()),
            alias: Some(qualifier.clone()),
            qualifier: Some(qualifier),
            columns: columns.clone(),
            ..Source::default()
        })
    }))
}

/// The arguments as DuckDB SQL, each converted to its parameter's type as BigQuery converts it.
fn arguments(
    function: &UserFunction,
    name: &str,
    arguments: &[Value],
    site: Site<'_>,
) -> Result<String, Refusal> {
    if arguments.len() != function.parameters.len() {
        return Err(outside_function(
            name,
            format!(
                "{} arguments for {} parameters, which BigQuery rejects",
                arguments.len(),
                function.parameters.len()
            ),
        ));
    }
    let written = arguments
        .iter()
        .zip(&function.parameters)
        .map(|(argument, (parameter, data_type))| {
            if volatile(argument) {
                return Err(refused_function(
                    name,
                    format!("no rule passes a volatile argument to `{parameter}`, which the macro may read more than once"),
                ));
            }
            Ok(assigned(&expression(argument, site)?, *data_type, "function")?.sql)
        })
        .collect::<Result<Vec<String>, Refusal>>()?;
    Ok(written.join(", "))
}

/// Whether `node` calls an aggregate function the case made, outside any subquery's own block; such a call is no key of `GROUP BY ALL`.
pub(crate) fn calls_aggregate(node: &Value, functions: &[UserFunction]) -> bool {
    match node {
        Value::Object(object) => object.iter().any(|(key, value)| match key.as_str() {
            "subquery" | "select" | "exists" => false,
            "function" => {
                value
                    .get("name")
                    .and_then(Value::as_str)
                    .and_then(|name| find(functions, name))
                    .is_some_and(|found| found.is_ok_and(|function| function.aggregate))
                    || calls_aggregate(value, functions)
            }
            _ => calls_aggregate(value, functions),
        }),
        Value::Array(values) => values.iter().any(|value| calls_aggregate(value, functions)),
        _ => false,
    }
}

/// Whether an argument calls a function giving another value at each evaluation.
fn volatile(node: &Value) -> bool {
    match node {
        Value::Object(object) => object.iter().any(|(key, value)| {
            (key == FUNCTION_KIND
                && value
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(volatile_name))
                || volatile(value)
        }),
        Value::Array(values) => values.iter().any(volatile),
        _ => false,
    }
}

/// Whether `name` names a function giving another value at each evaluation.
fn volatile_name(name: &str) -> bool {
    VOLATILE_FUNCTIONS
        .iter()
        .any(|volatile| volatile.eq_ignore_ascii_case(name))
}

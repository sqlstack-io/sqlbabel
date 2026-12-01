//! A call of a SQL function the script created, as a call of the DuckDB macro that holds it.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::written_name;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::operators::coerced;
use crate::postgres::conversion::_helpers::support::scope::{Routine, Site};
use crate::postgres::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, refused_function, understood,
};
use crate::postgres::conversion::constants::{
    NON_IMMUTABLE_FUNCTIONS, NULL_NODE, PUBLIC_SCHEMA, ROUTINE_RULE,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// The call `payload` converted, where it names a function of `site`'s scope as PostgreSQL resolves the name: unqualified or in `public` for one the script created in `public`, else in the function's own schema; `None` for any other call.
pub(crate) fn routine_call(payload: &Value, site: Site<'_>) -> Option<Result<Emitted, Refusal>> {
    let name = payload.get("name").and_then(Value::as_str)?;
    let name = name
        .strip_prefix(&format!("{PUBLIC_SCHEMA}."))
        .unwrap_or(name);
    let routine = site
        .scope
        .routines
        .iter()
        .find(|routine| routine.name == name)?;
    Some(converted_call(payload, routine, site))
}

/// The call of `routine`: each argument converted to its parameter's type as PostgreSQL's implicit casts allow.
fn converted_call(payload: &Value, routine: &Routine, site: Site<'_>) -> Result<Emitted, Refusal> {
    let call = understood(
        payload,
        "function",
        &[
            "name",
            "qualified_name",
            "args",
            "set_quantifier",
            "no_parens",
        ],
    )?;
    let _rule = site.log.rule(ROUTINE_RULE);
    let name = &routine.name;
    if flag(call, "no_parens")
        || !matches!(field(call, "set_quantifier").as_str(), None | Some("none"))
    {
        return Err(refused_function(
            name,
            "no rule converts this call of a SQL function".to_owned(),
        ));
    }
    let args = list(call, "args");
    if args.len() != routine.parameters.len() {
        return Err(refused_function(
            name,
            format!(
                "`{name}` takes {} arguments, and no rule reads a call passing {}",
                routine.parameters.len(),
                args.len()
            ),
        ));
    }
    let null_argument = args.iter().any(holds_null);
    let mut written: Vec<String> = Vec::new();
    for (index, (argument, (parameter, target))) in args.iter().zip(&routine.parameters).enumerate()
    {
        if matches!(
            node_kind(argument),
            Some(("named_argument" | "variadic", _))
        ) {
            return Err(refused_function(
                name,
                "no rule converts named or VARIADIC arguments of a SQL function".to_owned(),
            ));
        }
        if let Some(reason) = impure(argument) {
            return Err(refused_function(
                name,
                format!(
                    "an argument {reason}, which a DuckDB macro may evaluate once for each use of its parameter where PostgreSQL evaluates it once"
                ),
            ));
        }
        let value = expression(argument, site)?;
        if (null_argument || !routine.evaluates(index)) && !settled(argument, &value) {
            return Err(refused_function(
                name,
                format!(
                    "the macro may never evaluate the argument for `{parameter}`, where PostgreSQL folds a constant argument when it plans the call and raises any error it hits"
                ),
            ));
        }
        if !implicit(&value, *target) {
            return Err(refused_function(
                name,
                format!(
                    "PostgreSQL passes a {} argument to a {} parameter only by a cast no rule shows it makes implicitly",
                    value.data_type.name(),
                    target.name()
                ),
            ));
        }
        written.push(coerced(&value, *target, "function")?);
    }
    Ok(Emitted {
        sql: format!("{}({})", written_name(name), written.join(", ")),
        data_type: routine.returns,
        literal: None,
    })
}

/// Whether `node` holds a NULL constant, which lets DuckDB fold an operator over it to NULL without evaluating the other operand, so a macro may skip every other argument.
fn holds_null(node: &Value) -> bool {
    match node {
        Value::Array(items) => items.iter().any(holds_null),
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| key == NULL_NODE || holds_null(value)),
        _ => false,
    }
}

/// Whether `argument` can raise no error however PostgreSQL evaluates it: a column, NULL, or a literal the converter has read.
fn settled(argument: &Value, value: &Emitted) -> bool {
    value.literal.is_some()
        || matches!(
            node_kind(argument),
            Some(("column" | "null" | "literal" | "boolean", _))
        )
}

/// Whether PostgreSQL passes `value` to a `target` parameter without an explicit cast: the same type, NULL, an untyped string, a wider integer, a float from an integer, or `double precision` from `real`.
fn implicit(value: &Emitted, target: PostgresType) -> bool {
    use PostgresType as T;
    let rank = |data_type: T| match data_type {
        T::SmallInt => Some(1),
        T::Integer => Some(2),
        T::BigInt => Some(3),
        _ => None,
    };
    match (value.data_type, target) {
        (from, to) if from == to => true,
        (T::Null, _) | (T::Varchar, T::Text) => true,
        _ if matches!(value.literal, Some(Literal::Text(_))) => true,
        (from, to) if rank(from).is_some() && rank(to).is_some() => rank(from) <= rank(to),
        (from, T::Real | T::Double) if rank(from).is_some() => true,
        (T::Real, T::Double) => true,
        _ => false,
    }
}

/// Why `node` may give another value each time it is evaluated, or depend on more than its own operands: a call of a function `pg_catalog` marks stable or volatile, a clock value written without parentheses, or a value of a type with a time zone, which reads the session's zone; `None` when it does neither.
pub(crate) fn impure(node: &Value) -> Option<String> {
    match node {
        Value::Array(items) => items.iter().find_map(impure),
        Value::Object(fields) => {
            let call = ["function", "aggregate_function"]
                .iter()
                .find_map(|kind| fields.get(*kind));
            if let Some(call) = call {
                let name = call.get("name").and_then(Value::as_str).unwrap_or_default();
                if call.get("no_parens") == Some(&Value::Bool(true))
                    || NON_IMMUTABLE_FUNCTIONS.lines().any(|line| line == name)
                {
                    return Some(format!(
                        "calls `{name}`, which PostgreSQL marks stable or volatile"
                    ));
                }
            }
            if fields.get("timezone") == Some(&Value::Bool(true)) {
                return Some("reads a type with a time zone".to_owned());
            }
            fields.values().find_map(impure)
        }
        _ => None,
    }
}

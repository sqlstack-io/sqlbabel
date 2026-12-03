//! A call of a SQL function the script created, as a call of the DuckDB macro that holds it.

use serde_json::Value;

use crate::postgres::conversion::_helpers::effects::enums::enum_constant;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{assignable, row_site, written_name};
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::operators::coerced;
use crate::postgres::conversion::_helpers::support::scope::{
    Columns, Generic, Pseudo, Routine, Scope, Site,
};
use crate::postgres::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside_function, refused_function, understood,
};
use crate::postgres::conversion::constants::{
    NON_IMMUTABLE_FUNCTIONS, NULL_NODE, PUBLIC_SCHEMA, ROUTINE_ARGUMENTS, ROUTINE_RULE,
    STORED_TYPES,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType, Subtype};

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
    if routine.record.is_some() {
        return Some(Err(refused_function(
            name,
            "no rule converts a record value, which PostgreSQL writes as its parenthesised fields; a call in FROM with a column definition list converts".to_owned(),
        )));
    }
    Some(converted_call(payload, routine, site))
}

/// A call in `FROM` of a function of the script returning `record`: DuckDB's call of its table macro, and the macro's columns; `None` where the call names no such function.
pub(crate) fn record_call<'a>(
    payload: &Value,
    site: Site<'a>,
) -> Option<Result<(String, &'a [Emitted]), Refusal>> {
    let name = payload.get("name").and_then(Value::as_str)?;
    let name = name
        .strip_prefix(&format!("{PUBLIC_SCHEMA}."))
        .unwrap_or(name);
    let routine = site
        .scope
        .routines
        .iter()
        .find(|routine| routine.name == name)?;
    let columns = routine.record.as_deref()?;
    Some(converted_call(payload, routine, site).map(|call| (call.sql, columns)))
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
    let mut values: Vec<Emitted> = Vec::new();
    for argument in args {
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
        values.push(expression(argument, site)?);
    }
    let (targets, returns) = match &routine.generic {
        None => (
            routine
                .parameters
                .iter()
                .map(|(_, data_type)| *data_type)
                .collect(),
            routine.returns,
        ),
        Some(generic) => resolved(name, routine, generic, &values)?,
    };
    for (index, ((argument, value), (parameter, _))) in args
        .iter()
        .zip(&values)
        .zip(&routine.parameters)
        .enumerate()
    {
        if (null_argument || !routine.evaluates(index)) && !settled(argument, value) {
            return Err(refused_function(
                name,
                format!(
                    "the macro may never evaluate the argument for `{parameter}`, where PostgreSQL folds a constant argument when it plans the call and raises any error it hits"
                ),
            ));
        }
    }
    let mut written: Vec<String> = Vec::new();
    for (value, target) in values.iter().zip(&targets) {
        if !implicit(value, *target) {
            return Err(refused_function(
                name,
                format!(
                    "PostgreSQL passes a {} argument to a {} parameter only by a cast no rule shows it makes implicitly",
                    value.data_type.name(),
                    target.name()
                ),
            ));
        }
        written.push(coerced(value, *target, "function")?);
    }
    let Some(generic) = &routine.generic else {
        return Ok(Emitted {
            sql: format!("{}({})", written_name(name), written.join(", ")),
            data_type: returns,
            literal: None,
        });
    };
    inlined(routine, generic, (&written, &targets, returns), site)
}

/// The types a call of the polymorphic `routine` gives each parameter and its result, as PostgreSQL resolves them from the arguments: `anyelement`, `anynonarray`, `anyenum`, which must be an enum, and the elements of `anyarray` one type; `anycompatible` and its kin the arguments' common type, here one type or the widest integer. Refused where an argument in a polymorphic place is an untyped literal or NULL, which PostgreSQL types from the others or rejects, and where a type is one no macro parameter holds.
fn resolved(
    name: &str,
    routine: &Routine,
    generic: &Generic,
    values: &[Emitted],
) -> Result<(Vec<PostgresType>, PostgresType), Refusal> {
    use PostgresType as T;
    let rank = |data_type: T| match data_type {
        T::SmallInt => Some(1),
        T::Integer => Some(2),
        T::BigInt => Some(3),
        _ => None,
    };
    let absent = || {
        outside_function(
            name,
            format!(
                "PostgreSQL has no {name} of {}",
                values
                    .iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    };
    let (mut element, mut compatible): (Vec<T>, Vec<(T, bool)>) = (Vec::new(), Vec::new());
    for (value, kind) in values.iter().zip(&generic.parameters) {
        let Some(kind) = kind else { continue };
        if value.data_type == T::Null || matches!(value.literal, Some(Literal::Text(_))) {
            return Err(refused_function(
                name,
                "no rule resolves a polymorphic parameter from an untyped literal or NULL, which PostgreSQL types from the other arguments or rejects".to_owned(),
            ));
        }
        let of = match (kind, value.data_type) {
            (Pseudo::Array | Pseudo::CompatibleArray, data_type) => {
                data_type.element().ok_or_else(absent)?
            }
            (Pseudo::Range | Pseudo::CompatibleRange, T::Range(sub))
            | (Pseudo::Multirange | Pseudo::CompatibleMultirange, T::Multirange(sub)) => {
                sub.element().ok_or_else(|| {
                    refused_function(
                        name,
                        "no rule resolves a polymorphic numrange, whose bounds each keep a scale"
                            .to_owned(),
                    )
                })?
            }
            (
                Pseudo::Range
                | Pseudo::CompatibleRange
                | Pseudo::Multirange
                | Pseudo::CompatibleMultirange,
                _,
            ) => return Err(absent()),
            (_, data_type) => data_type,
        };
        match kind.compatible() {
            false => element.push(of),
            true => compatible.push((of, *kind == Pseudo::CompatibleArray)),
        }
    }
    let element = match element.split_first() {
        None => None,
        Some((first, rest)) if rest.iter().all(|other| other == first) => Some(*first),
        Some(_) => return Err(absent()),
    };
    let common = match compatible.split_first() {
        None => None,
        Some(((first, _), rest)) if rest.iter().all(|(other, _)| other == first) => Some(*first),
        Some(_)
            if compatible
                .iter()
                .all(|(of, array)| rank(*of).is_some() && !array) =>
        {
            compatible
                .iter()
                .map(|(of, _)| *of)
                .max_by_key(|of| rank(*of))
        }
        Some(_) => {
            return Err(refused_function(
                name,
                "no rule resolves these arguments' common type as PostgreSQL does".to_owned(),
            ));
        }
    };
    let place = |kind: Pseudo| -> Result<T, Refusal> {
        let of = match kind.compatible() {
            false => element,
            true => common,
        }
        .ok_or_else(absent)?;
        let array = of.element().is_some() || of == T::NameArray;
        if array && matches!(kind, Pseudo::NonArray | Pseudo::CompatibleNonArray) {
            return Err(absent());
        }
        let enumerated = matches!(of, T::Enum { .. });
        if kind == Pseudo::Enum && !enumerated {
            return Err(absent());
        }
        if !STORED_TYPES.contains(&of) && !enumerated {
            return Err(refused_function(
                name,
                format!(
                    "no rule converts a polymorphic call resolving to {}",
                    of.name()
                ),
            ));
        }
        let ranged = || {
            Subtype::ALL
                .into_iter()
                .find(|sub| sub.element() == Some(of))
        };
        match kind {
            Pseudo::Array | Pseudo::CompatibleArray => of.array().ok_or_else(|| {
                refused_function(name, format!("no rule holds an array of {}", of.name()))
            }),
            Pseudo::Range | Pseudo::CompatibleRange => ranged().map(T::Range).ok_or_else(absent),
            Pseudo::Multirange | Pseudo::CompatibleMultirange => {
                ranged().map(T::Multirange).ok_or_else(absent)
            }
            _ => Ok(of),
        }
    };
    let targets = routine
        .parameters
        .iter()
        .zip(&generic.parameters)
        .map(|((_, declared), kind)| kind.map_or(Ok(*declared), place))
        .collect::<Result<Vec<T>, Refusal>>()?;
    let returns = generic.returns.map_or(Ok(routine.returns), place)?;
    Ok((targets, returns))
}

/// A call of a polymorphic SQL function inline: its body converted with the resolved parameter types and read once over the `written` arguments, each evaluated once as PostgreSQL passes it, the result cast to `returns`; under `STRICT` a NULL argument returns NULL without the body.
fn inlined(
    routine: &Routine,
    generic: &Generic,
    (written, targets, returns): (&[String], &[PostgresType], PostgresType),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let key = |index: usize| format!("a{}", index + 1);
    let columns: Columns = routine
        .parameters
        .iter()
        .zip(targets)
        .map(|((parameter, _), data_type)| (parameter.clone(), *data_type))
        .collect();
    let mut scope = Scope {
        top: true,
        columns: columns.clone(),
        ..Scope::default()
    };
    scope.joined.push((routine.name.clone(), columns.clone()));
    scope.row = columns
        .iter()
        .enumerate()
        .map(|(index, (parameter, data_type))| {
            (
                parameter.clone(),
                Emitted {
                    sql: format!("{ROUTINE_ARGUMENTS}['{}']", key(index)),
                    data_type: *data_type,
                    literal: None,
                },
            )
        })
        .collect();
    let value = expression(&generic.body, row_site(&scope, site.log))?;
    let body = returned(&value, returns, "function")?;
    let body = match routine.strict {
        false => body,
        true => {
            let nulls: Vec<String> = (0..written.len())
                .map(|index| format!("{ROUTINE_ARGUMENTS}['{}'] IS NULL", key(index)))
                .collect();
            format!("CASE WHEN {} THEN NULL ELSE {body} END", nulls.join(" OR "))
        }
    };
    let arguments: Vec<String> = written
        .iter()
        .enumerate()
        .map(|(index, sql)| format!("'{}': {sql}", key(index)))
        .collect();
    Ok(Emitted {
        sql: format!(
            "list_transform([{{{}}}], lambda {ROUTINE_ARGUMENTS}: {body})[1]",
            arguments.join(", ")
        ),
        data_type: returns,
        literal: None,
    })
}

/// A SQL function body's `value` as its declared result: cast as PostgreSQL's assignment does, or, for `void`, evaluated and dropped, so its errors still raise, leaving NULL. The void value is the empty filter of a list holding the body, which DuckDB evaluates where it folds a NULL-valued `CASE` away.
pub(crate) fn returned(
    value: &Emitted,
    returns: PostgresType,
    syntax: &str,
) -> Result<String, Refusal> {
    match (returns, value.data_type) {
        (PostgresType::Void, _) => Ok(format!(
            "CAST(list_filter([{}], lambda x: false)[1] AS VARCHAR)",
            value.sql
        )),
        (_, PostgresType::Null) => Ok(format!("CAST(NULL AS {})", returns.duckdb_name())),
        _ => {
            assignable(value, returns)?;
            coerced(value, returns, syntax)
        }
    }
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

/// Whether `argument` can raise no error however PostgreSQL evaluates it: a column, NULL or a cast of NULL, or a literal the converter has read.
fn settled(argument: &Value, value: &Emitted) -> bool {
    value.literal.is_some()
        || enum_constant(argument)
        || matches!(node_kind(argument), Some(("cast", cast))
            if cast.get("this").is_some_and(|this| matches!(node_kind(this), Some(("null", _)))))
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

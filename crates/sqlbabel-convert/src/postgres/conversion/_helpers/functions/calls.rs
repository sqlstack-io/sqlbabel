//! Function calls: the scalar functions DuckDB computes as PostgreSQL does, and function-style casts.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::literals::{cast_value, double_constant, typed};
use crate::postgres::conversion::_helpers::expressions::operators::{
    coerced, common_type, comparable, divide,
};
use crate::postgres::conversion::_helpers::functions::maths::{
    degrees, radians, rounding, sign, sqrt,
};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, list, outside_function, refused_function, understood,
};
use crate::postgres::conversion::constants::{
    CAST_FUNCTIONS, CAST_RULE, NUMBER_FUNCTION_RULE, SAME_FUNCTION_RULE,
};
use crate::postgres::conversion::models::{Emitted, PostgresType};

/// A call the parser kept as a function: its name, already folded to lower case unless quoted.
pub(crate) fn call(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let call = understood(payload, "function", &["name", "args", "set_quantifier"])?;
    let name = field(call, "name").as_str().unwrap_or_default().to_owned();
    match field(call, "set_quantifier").as_str() {
        None | Some("none") => {}
        Some(other) => {
            return Err(refused_function(
                &name,
                format!("no rule reads the set quantifier `{other}` of a scalar function"),
            ));
        }
    }
    let args: Vec<Emitted> = list(call, "args")
        .iter()
        .map(|argument| expression(argument, site))
        .collect::<Result<_, _>>()?;
    if let Some((_, target)) = CAST_FUNCTIONS.iter().find(|(function, _)| *function == name) {
        let _rule = site.log.rule(CAST_RULE);
        return match args.as_slice() {
            [value] => cast_value(value, *target).ok_or_else(|| {
                outside_function(
                    &name,
                    format!(
                        "no rule shows DuckDB casts {} to {} as PostgreSQL does",
                        value.data_type.name(),
                        target.name()
                    ),
                )
            }),
            _ => Err(refused_function(
                &name,
                format!("{name} as a cast takes one argument"),
            )),
        };
    }
    match name.as_str() {
        "abs" | "@" | "coalesce" | "greatest" | "least" | "nullif" => {
            same_function(&name, &args, site)
        }
        "mod" => match args.as_slice() {
            [left, right] => divide("mod", left.clone(), right.clone(), site),
            _ => Err(refused_function(&name, "mod takes two arguments".to_owned())),
        },
        _ => number_function(&name, &args, site),
    }
}

/// A function DuckDB has under the same name with the same results, its arguments resolved as PostgreSQL resolves them.
fn same_function(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(SAME_FUNCTION_RULE);
    match (name, args) {
        ("abs" | "@", [value]) => match value.data_type {
            data_type if data_type.is_exact() || data_type.is_float() => {
                Ok(typed(format!("abs({})", value.sql), data_type))
            }
            other => Err(outside_function(
                name,
                format!("PostgreSQL has no {name} of {}", other.name()),
            )),
        },
        ("nullif", [left, right]) => {
            let common = common_type(name, args)?;
            if common != left.data_type {
                return Err(refused_function(
                    name,
                    "no rule converts NULLIF whose arguments resolve to a type other than the first's"
                        .to_owned(),
                ));
            }
            let (left_sql, right_sql) = comparable(name, left, right)?;
            Ok(typed(format!("nullif({left_sql}, {right_sql})"), common))
        }
        ("coalesce" | "greatest" | "least", values) if !values.is_empty() => {
            let common = common_type(name, values)?;
            let sqls: Vec<String> = values
                .iter()
                .map(|value| coerced(value, common, name))
                .collect::<Result<_, _>>()?;
            Ok(typed(format!("{name}({})", sqls.join(", ")), common))
        }
        _ => Err(refused_function(
            name,
            format!("no rule converts {name} of {} arguments", args.len()),
        )),
    }
}

/// A number function whose result DuckDB computes exactly as PostgreSQL does.
fn number_function(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    let number = |value: &Emitted| {
        value.data_type.is_exact()
            || value.data_type.is_float()
            || value.data_type == PostgresType::Null
    };
    let converted = match (name, args) {
        ("pi", []) => Some(double_constant(std::f64::consts::PI)),
        (_, [value]) if !number(value) => {
            return Err(outside_function(
                name,
                format!("no rule converts {name} of {}", value.data_type.name()),
            ));
        }
        ("degrees", [value]) => degrees(value, site),
        ("radians", [value]) => radians(value, site),
        ("sqrt" | "|/", [value]) if !value.data_type.is_numeric() => sqrt(value),
        ("ceil" | "ceiling" | "floor" | "trunc" | "round", [value]) => rounding(name, value),
        ("sign", [value]) => sign(value),
        _ => {
            return Err(refused_function(
                name,
                format!(
                    "no rule converts {name} of {}",
                    args.iter()
                        .map(|value| value.data_type.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
    };
    converted.ok_or_else(|| {
        outside_function(
            name,
            format!(
                "no rule converts {name} of {}",
                args.iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    })
}

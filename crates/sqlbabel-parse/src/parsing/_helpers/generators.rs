//! Unqualified calls producing a sequence in relation position.

use sqlbabel_syntax::expressions::functions::models::{Function, SetQuantifier};
use sqlbabel_syntax::expressions::operators::models::NamedArgSeparator;
use sqlbabel_syntax::{Dialect, Expression};

pub(crate) fn generates(mut item: &Expression, dialect: Dialect) -> bool {
    loop {
        item = match item {
            Expression::Alias(alias) => &alias.this,
            Expression::Lateral(lateral) => &lateral.this,
            _ => break,
        };
    }
    let Some(call) = plain_call(item) else {
        return false;
    };
    let name = call.name.to_ascii_uppercase();
    let args = call.args.as_slice();
    match (dialect, name.as_str(), args) {
        (Dialect::DuckDB, "RANGE" | "GENERATE_SERIES", _) => positional(call, 1..=3),
        (Dialect::PostgreSQL, "GENERATE_SERIES", _) => positional(call, 2..=4),
        (Dialect::Databricks, "RANGE", _) => positional(call, 1..=4),
        (Dialect::Databricks, "EXPLODE", [arg]) => plain_call(arg).is_some_and(|inner| {
            inner.name.eq_ignore_ascii_case("sequence") && positional(inner, 2..=3)
        }),
        (Dialect::BigQuery, "UNNEST", [arg]) => {
            plain_call(arg).is_some_and(|inner| match inner.name.to_ascii_uppercase().as_str() {
                "GENERATE_ARRAY" | "GENERATE_DATE_ARRAY" => positional(inner, 2..=3),
                "GENERATE_TIMESTAMP_ARRAY" => positional(inner, 3..=3),
                _ => false,
            })
        }
        (Dialect::Snowflake, "TABLE", [arg]) => plain_call(arg).is_some_and(generator),
        _ => false,
    }
}

fn plain_call(node: &Expression) -> Option<&Function> {
    let Expression::Function(call) = node else {
        return None;
    };
    (!call.quoted
        && call.qualified_name.is_empty()
        && call.name_clause.is_none()
        && call.argument_modifier.is_none()
        && call.set_quantifier == SetQuantifier::None
        && !call.no_parens
        && !call.use_bracket_syntax)
        .then_some(call)
}

fn positional(call: &Function, arity: std::ops::RangeInclusive<usize>) -> bool {
    arity.contains(&call.args.len())
        && !call
            .args
            .iter()
            .any(|arg| matches!(arg, Expression::NamedArgument(_) | Expression::Star(_)))
}

fn generator(call: &Function) -> bool {
    if !call.name.eq_ignore_ascii_case("generator")
        || !matches!(call.args.as_slice(), [] | [_] | [_, _])
    {
        return false;
    }
    let mut previous: Option<&str> = None;
    for arg in &call.args {
        let Expression::NamedArgument(arg) = arg else {
            return false;
        };
        let name = arg.name.name.as_str();
        if arg.name.quoted
            || arg.separator != NamedArgSeparator::DArrow
            || !(name.eq_ignore_ascii_case("rowcount") || name.eq_ignore_ascii_case("timelimit"))
            || previous.is_some_and(|other| name.eq_ignore_ascii_case(other))
        {
            return false;
        }
        previous = Some(name);
    }
    true
}

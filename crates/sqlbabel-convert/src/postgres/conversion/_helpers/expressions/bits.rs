//! The bitwise operators on integers: `&`, `|`, `#` (exclusive or) and `~`.

use crate::postgres::conversion::constants::TEXT_SEARCH_MATCH;
use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::arrays::array_operator;
use crate::postgres::conversion::_helpers::expressions::bitstrings::{
    bit_binary, bit_not, bit_shift,
};
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::json::{json_contains, json_operator};
use crate::postgres::conversion::_helpers::expressions::jsonpath::jsonpath_call;
use crate::postgres::conversion::_helpers::expressions::literals::typed;
use crate::postgres::conversion::_helpers::expressions::network::network;
use crate::postgres::conversion::_helpers::expressions::operators::coerced;
use crate::postgres::conversion::_helpers::expressions::patterns::regex_operator;
use crate::postgres::conversion::_helpers::expressions::ranges::ranges;
use crate::postgres::conversion::_helpers::expressions::shapes::geometric;
use crate::postgres::conversion::_helpers::expressions::tsearch::tsearch;
use crate::postgres::conversion::_helpers::functions::floats::float_function;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, identifier, node_kind, outside, refused, understood,
};
use crate::postgres::conversion::_helpers::support::typing::wider_integer;
use crate::postgres::conversion::constants::{
    BITWISE_RULE, JSON_RULE, NUMBER_FUNCTION_RULE, PATTERN_OPERATORS,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// A named operator, `x <op> y`, such as `&`, `|` or `#`. `@?` and `@@` read jsonb, and `@@` also text for text search; PostgreSQL reads a string literal or NULL on the left as the type its candidates take, which is refused for want of a rule, and rejects any other left operand, which is refused as outside the rule.
pub(crate) fn operator(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let operator = understood(payload, "operator", &["this", "operator", "expression"])?;
    let name = match node_kind(field(operator, "operator")) {
        Some(("identifier", name)) => identifier(name)?,
        _ => {
            return Err(refused("operator", "the operator has no name".to_owned()));
        }
    };
    let kind = format!("operator {name}");
    let function = match name.as_str() {
        "&" => "&",
        "|" => "|",
        "#" => "xor",
        "<<" | ">>" => {
            return shift(
                &name,
                field(operator, "this"),
                field(operator, "expression"),
                site,
            );
        }
        pattern if PATTERN_OPERATORS.contains(&pattern) => {
            let left = expression(field(operator, "this"), site)?;
            let right = expression(field(operator, "expression"), site)?;
            return regex_operator(pattern, &left, &right, site);
        }
        "->" | "->>" | "#>" | "#>>" | "#-" | "?" | "?|" | "?&" => {
            let left = expression(field(operator, "this"), site)?;
            let right = expression(field(operator, "expression"), site)?;
            if let Some(converted) = ranges(&name, &[left.clone(), right.clone()], site)
                .or_else(|| tsearch(&name, &[left.clone(), right.clone()], site))
                .or_else(|| network(&name, &[left.clone(), right.clone()], site))
                .or_else(|| geometric(&name, &[left.clone(), right.clone()], site))
            {
                return converted;
            }
            return json_operator(&name, &left, &right, site).unwrap_or_else(|| {
                Err(outside(
                    &kind,
                    format!("PostgreSQL has no {name} of {}", left.data_type.name()),
                ))
            });
        }
        "@?" | "@@" => {
            let left = expression(field(operator, "this"), site)?;
            let right = expression(field(operator, "expression"), site)?;
            if [&left, &right].iter().any(|value| {
                matches!(
                    value.data_type,
                    PostgresType::TsVector | PostgresType::TsQuery
                )
            }) && let Some(matched) = tsearch(&name, &[left.clone(), right.clone()], site)
            {
                return matched;
            }
            let _rule = site.log.rule(JSON_RULE);
            let untyped = matches!(left.literal, Some(Literal::Text(_)))
                || left.data_type == PostgresType::Null;
            let searchable = untyped
                || name == TEXT_SEARCH_MATCH
                    && matches!(
                        left.data_type,
                        PostgresType::Text
                            | PostgresType::Varchar
                            | PostgresType::Bpchar { .. }
                            | PostgresType::Name
                            | PostgresType::Null
                    );
            return jsonpath_call(&name, &[left.clone(), right]).unwrap_or_else(|| {
                Err(if searchable {
                    refused(&kind, format!("no rule converts the {name} operator"))
                } else {
                    outside(
                        &kind,
                        format!("PostgreSQL has no {name} of {}", left.data_type.name()),
                    )
                })
            });
        }
        "^" => {
            let left = expression(field(operator, "this"), site)?;
            let right = expression(field(operator, "expression"), site)?;
            let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
            return float_function("power", &[left, right]).unwrap_or_else(|| {
                Err(refused(&kind, "no rule converts the ^ operator".to_owned()))
            });
        }
        "&&" | "@>" | "<@" => {
            let left = expression(field(operator, "this"), site)?;
            let right = expression(field(operator, "expression"), site)?;
            if let Some(converted) = ranges(&name, &[left.clone(), right.clone()], site)
                .or_else(|| tsearch(&name, &[left.clone(), right.clone()], site))
                .or_else(|| network(&name, &[left.clone(), right.clone()], site))
                .or_else(|| geometric(&name, &[left.clone(), right.clone()], site))
            {
                return converted;
            }
            if let Some(contained) = json_contains(&name, &left, &right, site) {
                return contained;
            }
            return array_operator(&name, &left, &right, site).unwrap_or_else(|| {
                Err(refused(
                    &kind,
                    format!("no rule converts the {name} operator of these operands"),
                ))
            });
        }
        _ => {
            let left = expression(field(operator, "this"), site)?;
            let right = expression(field(operator, "expression"), site)?;
            return ranges(&name, &[left.clone(), right.clone()], site)
                .or_else(|| tsearch(&name, &[left.clone(), right.clone()], site))
                .or_else(|| network(&name, &[left.clone(), right.clone()], site))
                .or_else(|| geometric(&name, &[left, right], site))
                .unwrap_or_else(|| {
                    Err(refused(
                        &kind,
                        format!("no rule converts the {name} operator"),
                    ))
                });
        }
    };
    let left = expression(field(operator, "this"), site)?;
    let right = expression(field(operator, "expression"), site)?;
    if let Some(converted) = ranges(&name, &[left.clone(), right.clone()], site)
        .or_else(|| tsearch(&name, &[left.clone(), right.clone()], site))
        .or_else(|| network(&name, &[left.clone(), right.clone()], site))
        .or_else(|| geometric(&name, &[left.clone(), right.clone()], site))
    {
        return converted;
    }
    if is_bits(&left) || is_bits(&right) {
        return bit_binary(&name, &left, &right, site);
    }
    let _rule = site.log.rule(BITWISE_RULE);
    let common = integers(&kind, &left, &right)?;
    let (a, b) = (
        coerced(&left, common, &kind)?,
        coerced(&right, common, &kind)?,
    );
    let sql = match function {
        "xor" => format!("xor({a}, {b})"),
        symbol => format!("({a} {symbol} {b})"),
    };
    Ok(typed(sql, common))
}

/// `x << n` or `x >> n` as PostgreSQL's C shifts compute them: count modulo 32 (64 for `bigint`, `smallint` as `int`), left shifts wrapping.
fn shift(name: &str, value: &Value, count: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let kind = format!("operator {name}");
    let left = expression(value, site)?;
    let right = expression(count, site)?;
    if let Some(converted) = ranges(name, &[left.clone(), right.clone()], site)
        .or_else(|| tsearch(name, &[left.clone(), right.clone()], site))
        .or_else(|| network(name, &[left.clone(), right.clone()], site))
        .or_else(|| geometric(name, &[left.clone(), right.clone()], site))
    {
        return converted;
    }
    if is_bits(&left) {
        return bit_shift(name, &left, &right, site);
    }
    let _rule = site.log.rule(BITWISE_RULE);
    let (data_type, count) = match (left.data_type, right.data_type) {
        (data_type, PostgresType::Integer) if data_type.is_integral() => (data_type, right),
        (from, by) => {
            return Err(outside(
                &kind,
                format!(
                    "PostgreSQL has no {name} of {} by {}",
                    from.name(),
                    by.name()
                ),
            ));
        }
    };
    let width: u32 = match data_type {
        PostgresType::BigInt => 64,
        _ => 32,
    };
    let bits: u32 = match data_type {
        PostgresType::SmallInt => 16,
        _ => width,
    };
    let by = match &count.literal {
        Some(Literal::Number(text)) => match text.parse::<i64>() {
            Ok(value) => (value & i64::from(width - 1)).to_string(),
            Err(_) => return Err(refused(&kind, "the shift count is no integer".to_owned())),
        },
        _ => format!("({} & {})", count.sql, width - 1),
    };
    let name_sql = data_type.duckdb_name();
    let sql = match name {
        "<<" => {
            let modulus = 1u128 << bits;
            let half = 1u128 << (bits - 1);
            format!(
                "CAST((((((CAST({x} AS HUGEINT) & {mask}) << {by}) & {mask}) + {half}) % {modulus}) - {half} AS {name_sql})",
                x = left.sql,
                mask = modulus - 1,
            )
        }
        _ => match data_type {
            PostgresType::SmallInt => {
                format!("CAST((CAST({} AS INTEGER) >> {by}) AS SMALLINT)", left.sql)
            }
            _ => format!("({} >> {by})", left.sql),
        },
    };
    Ok(typed(sql, data_type))
}

/// `~x` on an integer.
pub(crate) fn bitwise_not(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let not = understood(payload, "bitwise_not", &["this"])?;
    let operand = expression(field(not, "this"), site)?;
    if let Some(converted) = network("~", std::slice::from_ref(&operand), site) {
        return converted;
    }
    if is_bits(&operand) {
        return Ok(bit_not(&operand, site));
    }
    let _rule = site.log.rule(BITWISE_RULE);
    match operand.data_type {
        data_type if data_type.is_integral() => {
            Ok(typed(format!("(~ {})", operand.sql), data_type))
        }
        other => Err(outside(
            "bitwise_not",
            format!("no rule converts ~ of a {}", other.name()),
        )),
    }
}

/// Whether `value` is a bit string.
fn is_bits(value: &Emitted) -> bool {
    matches!(value.data_type, PostgresType::Bit { .. })
}

/// The wider of two integer operands' types, or the refusal of any other operand.
fn integers(kind: &str, left: &Emitted, right: &Emitted) -> Result<PostgresType, Refusal> {
    match wider_integer(left.data_type, right.data_type) {
        Some(wider) => Ok(wider),
        None => Err(outside(
            kind,
            format!(
                "no rule converts {kind} of {} and {}",
                left.data_type.name(),
                right.data_type.name()
            ),
        )),
    }
}

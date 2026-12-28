//! Function calls: the operators' functions, comparisons, logic, NULLs, conditionals and conversions by name.

use serde_json::Value;
use sqlbabel_blocks::steps::models::{ArrayStep, ElementKind, ScalarOperand};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::conversions::{
    accurate_call, conversion_call, conversion_function, parse_datetime, same_value,
};
use crate::clickhouse::conversion::_helpers::expressions::dispatch::{
    constructor, distinct, expression,
};
use crate::clickhouse::conversion::_helpers::expressions::literals::{condition, predicate};
use crate::clickhouse::conversion::_helpers::expressions::operators::{
    ZeroDivisor, arithmetic, comparison, conditional, divide, integer_division, logical, negate,
    not, nothing, null_test, xor,
};
use crate::clickhouse::conversion::_helpers::expressions::strings::{concat_call, cut_to_zero};
use crate::clickhouse::conversion::_helpers::functions::collections::{
    bitmap, element_type, list_operation, tuple_operation, vector_metric,
};
use crate::clickhouse::conversion::_helpers::functions::lambdas::array_map;
use crate::clickhouse::conversion::_helpers::functions::numbers::number_call;
use crate::clickhouse::conversion::_helpers::functions::strings::{
    multi_search, string_call, text_split,
};
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{
    field, list, node_kind, outside_function, refused_function, understood,
};
use crate::clickhouse::conversion::_helpers::support::typing::{coerced, supertype};
use crate::clickhouse::conversion::constants::{DECIMAL_OVERFLOW, NULL_RULE, TYPE_DEFAULT};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// Bind a lone projection so another alias cannot replace the physical input.
pub(crate) fn type_property(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let outside = || {
        outside_function(
            name,
            format!("{name} has no verified physical type for these arguments"),
        )
    };
    let [arg] = args else {
        return Err(outside());
    };
    if name == TYPE_DEFAULT {
        if matches!(node_kind(arg), Some(("literal", _)))
            && let Some(Literal::Text(text)) = expression(arg, site)?.literal
            && let Some(sql) = ScalarOperand::type_default(&text, site.log)
        {
            return Ok(Emitted::typed(
                sql,
                ClickHouseType::integer(false, 32),
                false,
            ));
        }
        return Err(outside());
    }
    let input = if name == DECIMAL_OVERFLOW {
        let Some(("function", payload)) = node_kind(arg) else {
            return Err(outside());
        };
        let call = understood(payload, "function", &["name", "args", "set_quantifier"])?;
        let [input, scale] = list(call, "args") else {
            return Err(outside());
        };
        if field(call, "name").as_str() != Some("toDecimal32")
            || !matches!(field(call, "set_quantifier").as_str(), None | Some("none"))
            || !matches!(node_kind(scale), Some(("literal", _)))
            || expression(scale, site)?.literal != Some(Literal::Integer(2))
        {
            return Err(outside());
        }
        input
    } else {
        arg
    };
    if !matches!(node_kind(input), Some(("column", _))) {
        return Err(outside());
    }
    let value = expression(input, site)?;
    let ClickHouseType::Integer { signed, bits } = value.data_type else {
        return Err(outside());
    };
    let ty = ScalarOperand {
        kind: ElementKind::Integer { signed, bits },
        nullable: value.nullable,
    };
    let sql = ty
        .type_property(name, &value.sql, site.log)
        .ok_or_else(outside)?;
    if name == DECIMAL_OVERFLOW {
        Ok(Emitted::typed(sql, value.data_type, value.nullable))
    } else {
        Ok(Emitted::typed(sql, ClickHouseType::String, false))
    }
}

/// A call of a function a rule converts, by its name as ClickHouse matches it: case-sensitively. `toLowCardinality` gives its argument, as it changes only how ClickHouse stores a column.
pub(crate) fn call(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let function = understood(payload, "function", &["name", "args", "set_quantifier"])?;
    let name = field(function, "name")
        .as_str()
        .unwrap_or_default()
        .to_owned();
    if !matches!(
        field(function, "set_quantifier").as_str(),
        None | Some("none")
    ) {
        return Err(refused_function(
            &name,
            "no rule converts DISTINCT or ALL in a call".to_owned(),
        ));
    }
    let wrong = || outside_function(&name, "no rule takes these arguments".to_owned());
    let args = list(function, "args");
    if matches!(
        name.as_str(),
        "toTypeName" | "toColumnTypeName" | DECIMAL_OVERFLOW | TYPE_DEFAULT
    ) {
        return Err(outside_function(
            &name,
            format!("{name} requires a single direct projection"),
        ));
    }
    if args.is_empty()
        && let Some((sql, element, target)) = ArrayStep::empty(&name, site.log)
    {
        return Ok(Emitted::typed(
            sql,
            ClickHouseType::Array {
                element,
                nullable: false,
                target,
            },
            false,
        ));
    }
    if name.starts_with("bitmap")
        && let Some(value) = bitmap(&name, args, site)?
    {
        return Ok(value);
    }
    if let ("arrayMap", [lambda, input]) = (name.as_str(), args)
        && let Some(("lambda", payload)) = node_kind(lambda)
    {
        return array_map(payload, input, site);
    }
    if name.starts_with("multiSearch")
        && let [input, needles] = args
        && let Some(("array", array)) = node_kind(needles)
    {
        let array = understood(array, "array", &["expressions"])?;
        let patterns = list(array, "expressions")
            .iter()
            .map(|item| expression(item, site))
            .collect::<Result<Vec<_>, _>>()?;
        return multi_search(&name, &expression(input, site)?, &patterns, site).ok_or_else(wrong);
    }
    let arguments = args
        .iter()
        .map(|argument| expression(argument, site))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(value) = text_split(&name, args, &arguments, site)
        .or_else(|| list_operation(&name, &arguments, site))
    {
        return Ok(value);
    }
    if let Some(value) = vector_metric(&name, args, &arguments, site) {
        return Ok(value);
    }
    if let Some(value) = tuple_operation(&name, args, &arguments, site) {
        return Ok(value);
    }
    if let [value] = arguments.as_slice()
        && let Some(element) = element_type(value)
        && let Some((sql, output)) = element.project_array(&name, &value.sql, site.log)
    {
        let (element, nullable, target) = output.result();
        return Ok(Emitted::typed(
            sql,
            ClickHouseType::Array {
                element,
                nullable,
                target,
            },
            false,
        ));
    }
    let pair = |arguments: Vec<Emitted>| -> Result<(Emitted, Emitted), Refusal> {
        match <[Emitted; 2]>::try_from(arguments) {
            Ok([left, right]) => Ok((left, right)),
            Err(_) => Err(wrong()),
        }
    };
    let one = |arguments: Vec<Emitted>| -> Result<Emitted, Refusal> {
        match <[Emitted; 1]>::try_from(arguments) {
            Ok([value]) => Ok(value),
            Err(_) => Err(wrong()),
        }
    };
    match name.as_str() {
        "array" | "tuple" | "map" => {
            constructor(&name, &arguments, site).map_err(|reason| outside_function(&name, reason))
        }
        "plus" => arithmetic(("+", "add"), pair(arguments)?, site),
        "minus" => arithmetic(("-", "sub"), pair(arguments)?, site),
        "multiply" => arithmetic(("*", "mul"), pair(arguments)?, site),
        "divide" => divide("div", pair(arguments)?, site),
        "intDiv" | "intDivOrZero" | "intDivOrNull" | "modulo" | "moduloOrZero" | "moduloOrNull"
        | "mod" | "modOrNull" => {
            let operator = match name.starts_with("intDiv") {
                true => "intDiv",
                false => "%",
            };
            let zero = match name.as_str() {
                "intDivOrZero" | "moduloOrZero" => ZeroDivisor::Zero,
                "intDivOrNull" | "moduloOrNull" | "modOrNull" => ZeroDivisor::Null,
                _ => ZeroDivisor::Raises,
            };
            integer_division((operator, &name), pair(arguments)?, zero, site)
        }
        "negate" => negate(one(arguments)?, site),
        "equals" | "notEquals" | "less" | "greater" | "lessOrEquals" | "greaterOrEquals" => {
            let symbol = match name.as_str() {
                "equals" => "=",
                "notEquals" => "<>",
                "less" => "<",
                "greater" => ">",
                "lessOrEquals" => "<=",
                _ => ">=",
            };
            comparison((symbol, &name), pair(arguments)?, site)
        }
        "isNotDistinctFrom" => distinct(false, pair(arguments)?, site),
        "isDistinctFrom" => distinct(true, pair(arguments)?, site),
        "and" | "or" if matches!(arguments.as_slice(), [_, _, ..]) => {
            logical(&name, &arguments, site)
        }
        "xor" if matches!(arguments.as_slice(), [_, _, ..]) => xor(&arguments, site),
        "not" => not(&one(arguments)?, site),
        "isNull" => Ok(null_test(&one(arguments)?, false, site)),
        "isNotNull" => Ok(null_test(&one(arguments)?, true, site)),
        "isZeroOrNull" => {
            let value = one(arguments)?;
            let _rule = site.log.rule(NULL_RULE);
            let test = condition(&value, &name)?;
            Ok(predicate(format!("coalesce(NOT {test}, true)"), false))
        }
        "isNullable" => {
            let value = one(arguments)?;
            let _rule = site.log.rule(NULL_RULE);
            Ok(predicate(value.nullable.to_string(), false))
        }
        "toNullable" | "toLowCardinality" => {
            let value = one(arguments)?;
            match value.data_type {
                ClickHouseType::Map(_) => Err(outside_function(
                    &name,
                    format!("clickhouse.map: {name} cannot wrap a Map"),
                )),
                ClickHouseType::Tuple(_) => Err(outside_function(
                    &name,
                    format!("clickhouse.tuple: {name} cannot wrap a Tuple"),
                )),
                ClickHouseType::Array { .. } => Err(outside_function(
                    &name,
                    format!("clickhouse.array: {name} cannot wrap an Array"),
                )),
                _ if matches!(name.as_str(), "toNullable") => {
                    let _rule = site.log.rule(NULL_RULE);
                    Ok(same_value(value, true))
                }
                ClickHouseType::Nothing => Err(wrong()),
                _ => Ok(value),
            }
        }
        "coalesce" | "ifNull" => {
            if matches!(name.as_str(), "ifNull") && !matches!(arguments.as_slice(), [_, _])
                || arguments.is_empty()
            {
                return Err(wrong());
            }
            coalesce(&name, &arguments, site)
        }
        "nullIf" => {
            let (left, right) = pair(arguments)?;
            null_if(&name, left, right, site)
        }
        "if" => match <[Emitted; 3]>::try_from(arguments) {
            Ok([test, then, otherwise]) => {
                conditional(&[(test, then)], Some(otherwise), site, &name)
            }
            Err(_) => Err(wrong()),
        },
        "multiIf" | "caseWithoutExpr" | "caseWithoutExpression"
            if matches!(arguments.as_slice(), [_, _, _, ..])
                && !arguments.len().is_multiple_of(2) =>
        {
            let mut arguments = arguments;
            let otherwise = arguments.pop();
            let mut branches: Vec<(Emitted, Emitted)> = Vec::new();
            let mut values = arguments.into_iter();
            while let (Some(test), Some(value)) = (values.next(), values.next()) {
                branches.push((test, value));
            }
            conditional(&branches, otherwise, site, &name)
        }
        "concat" => concat_call(&name, &arguments, site),
        "str_to_date" => parse_datetime("parseDateTimeOrNull", &arguments, site),
        "TO_UNIXTIME" => parse_datetime(&name, &arguments, site),
        _ if name.starts_with("parseDateTime") => parse_datetime(&name, &arguments, site),
        "concatAssumeInjective"
            if matches!(arguments.as_slice(), [_, _, ..])
                && arguments
                    .iter()
                    .all(|arg| arg.data_type == ClickHouseType::String) =>
        {
            concat_call(&name, &arguments, site)
        }
        "toStringCutToZero" => cut_to_zero(&name, &arguments, site),
        "accurateCast" | "accurateCastOrNull" | "accurateCastOrDefault" => {
            accurate_call(&name, &arguments, site)
        }
        _ => match (
            string_call(&name, &arguments, site)
                .map(Ok)
                .or_else(|| number_call(&name, &arguments, site)),
            conversion_function(&name),
        ) {
            (Some(converted), _) => converted,
            (None, Some(conversion)) => conversion_call(&name, conversion, &arguments, site),
            (None, None) => Err(refused_function(&name, format!("no rule converts {name}"))),
        },
    }
}

/// Check the nullable result type even when comparison with NULL needs no coercion.
fn null_if(name: &str, left: Emitted, right: Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    match left.data_type {
        ClickHouseType::Nothing => return Ok(nothing()),
        ClickHouseType::Array { .. } | ClickHouseType::Map(_) => {
            return Err(outside_function(
                name,
                format!(
                    "{name} cannot return Nullable({})",
                    left.data_type.written()
                ),
            ));
        }
        _ => {}
    }
    let test = comparison(("=", name), (left.clone(), right), site)?;
    let _rule = site.log.rule(NULL_RULE);
    let test = condition(&test, name)?;
    Ok(Emitted::typed(
        format!("CASE WHEN {test} THEN NULL ELSE {} END", left.sql),
        left.data_type,
        true,
    ))
}

/// `coalesce` or `ifNull`: the first value not NULL, in the supertype of the values.
fn coalesce(name: &str, values: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let types: Vec<&ClickHouseType> = values.iter().map(|value| &value.data_type).collect();
    let Some(result) = supertype(&types) else {
        return match types
            .iter()
            .all(|data_type| **data_type == ClickHouseType::Nothing)
        {
            true => Ok(nothing()),
            false => Err(outside_function(
                name,
                "ClickHouse finds no common type of these values here".to_owned(),
            )),
        };
    };
    let _rule = site.log.rule(NULL_RULE);
    let present: Vec<&Emitted> = values
        .iter()
        .filter(|value| value.data_type != ClickHouseType::Nothing)
        .collect();
    let nullable = present.iter().all(|value| value.nullable);
    let mut parts: Vec<String> = Vec::new();
    for value in present {
        parts.push(coerced(value, &result));
        if !value.nullable {
            break;
        }
    }
    let sql = match parts.as_slice() {
        [only] => only.clone(),
        _ => format!("coalesce({})", parts.join(", ")),
    };
    Ok(Emitted::typed(sql, result, nullable))
}

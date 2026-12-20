//! Keep a private DECFLOAT column in fixed point only when every input and rounded result fits.

use serde_json::{Value, json};
use sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION;

use crate::snowflake::conversion::_helpers::expressions::casts::{
    data_type_name, number_literal_text,
};
use crate::snowflake::conversion::_helpers::expressions::scalar::call_name;
use crate::snowflake::conversion::_helpers::expressions::structured::plain_cast;
use crate::snowflake::conversion::_helpers::support::scope::Context;
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, column, flag, identifier_name, integer_literal, list, unexpected_fields,
};
use crate::snowflake::conversion::constants::{FLOAT_MATH, LOGARITHM, POWER_RULE};

fn function<'a>(item: &'a Value, context: &Context<'_>) -> Option<(String, &'a [Value])> {
    let (operand, target) = plain_cast(item.pointer("/alias/this")?)?;
    if !matches!(data_type_name(target)?.as_str(), "VARCHAR") {
        return None;
    }
    let function = operand.get("function")?;
    let name = call_name(function);
    if !unexpected_fields(function.as_object()?, &["name", "args"]).is_empty()
        || context.schema.functions.contains_key(&name)
        || context.options.overrides.contains_key(&name)
    {
        return None;
    }
    Some((name, list(function.as_object()?, "args")))
}

fn reader(item: &Value, context: &Context<'_>) -> Option<String> {
    let (name, args) = function(item, context)?;
    if !matches!(
        name.as_str(),
        "ROUND" | "TRUNC" | "TRUNCATE" | "CEIL" | "FLOOR"
    ) {
        return None;
    }
    let parts = if matches!(name.as_str(), "ROUND") && args.first()?.get("named_argument").is_some()
    {
        super::super::expressions::numeric_functions::named_round(args)?
    } else {
        args.iter().collect()
    };
    let [input, places] = parts.as_slice() else {
        return None;
    };
    if integer_literal(places)? > u64::from(MAX_PRECISION) {
        return None;
    }
    column(input)
}

fn rows(query: Value, visit: &impl Fn(&mut [Value]) -> Option<()>) -> Option<Value> {
    let mut query = query;
    if let Some(union) = query.get_mut("union").and_then(Value::as_object_mut) {
        if !flag(union, "all") || !unexpected_fields(union, &["left", "right", "all"]).is_empty() {
            return None;
        }
        for side in ["left", "right"] {
            let branch = union.get_mut(side)?;
            *branch = rows(branch.take(), visit)?;
        }
    } else {
        let select = query.get_mut("select")?.as_object_mut()?;
        if !unexpected_fields(select, &["expressions"]).is_empty() {
            return None;
        }
        visit(select.get_mut("expressions")?.as_array_mut()?)?;
    }
    Some(query)
}

fn decimal<'a>(field: &'a Value, name: &str) -> Option<&'a Value> {
    let (source, target) = plain_cast(field.pointer("/alias/this")?)?;
    if identifier_name(field.pointer("/alias/alias")?)? != name
        || !matches!(data_type_name(target)?.as_str(), "DECFLOAT")
    {
        return None;
    }
    Some(source)
}

/// Only terminating reciprocals can be represented without rounding.
fn power(raw: &str, exponent: i32) -> Option<String> {
    let scale = raw.split_once('.').map_or(0, |(_, f)| f.len());
    if raw.len() > usize::from(MAX_PRECISION) || exponent.unsigned_abs() > u32::from(MAX_PRECISION)
    {
        return None;
    }
    let Ok(base) = raw.replace('.', "").parse::<i128>() else {
        return None;
    };
    if base == 0 && exponent <= 0 {
        return None;
    }
    let mut coefficient = base.checked_pow(exponent.unsigned_abs())?;
    let Ok(magnitude) = usize::try_from(exponent.unsigned_abs()) else {
        return None;
    };
    let mut places = scale * magnitude;
    if exponent < 0 {
        let Ok(shift) = u32::try_from(places) else {
            return None;
        };
        let mut numerator = 10_i128.checked_pow(shift)?;
        places = 0;
        while numerator.checked_rem(coefficient)? != 0 {
            numerator = numerator.checked_mul(10)?;
            places += 1;
        }
        coefficient = numerator.checked_div(coefficient)?;
    }
    let mut text = format!("{:0width$}", coefficient.unsigned_abs(), width = places + 1);
    if text.len() > usize::from(MAX_PRECISION) {
        return None;
    }
    if places > 0 {
        text.insert(text.len() - places, '.');
        text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    }
    if coefficient < 0 {
        text.insert(0, '-');
    }
    Some(text)
}

pub(super) fn project(select: &Payload, context: &Context<'_>) -> Option<Payload> {
    let [cte] = list(select.get("with")?.as_object()?, "ctes") else {
        return None;
    };
    let [table] = list(select.get("from")?.as_object()?, "expressions") else {
        return None;
    };
    if identifier_name(table.pointer("/table/name")?)? != identifier_name(cte.get("alias")?)?
        || !unexpected_fields(table.get("table")?.as_object()?, &["name"]).is_empty()
        || !list(cte.as_object()?, "columns").is_empty()
        || !unexpected_fields(select, &["with", "expressions", "from", "order_by"]).is_empty()
    {
        return None;
    }
    let items = list(select, "expressions");
    let (op, args) = function(items.first()?, context)?;
    let (name, exponent) = match (op.as_str(), args) {
        ("SQUARE" | "SQRT" | "LN" | "EXP", [base]) => (column(base)?, None),
        ("POWER" | "POW", [base, exp]) => (column(base)?, Some(column(exp)?)),
        _ => (reader(items.first()?, context)?, None),
    };
    if exponent.as_ref() == Some(&name)
        || items.iter().any(|item| {
            item.pointer("/alias/alias")
                .and_then(identifier_name)
                .as_ref()
                == Some(&name)
        })
    {
        return None;
    }
    if let Some(order) = select.get("order_by").and_then(Value::as_object) {
        for key in list(order, "expressions") {
            let field = column(key.get("this")?)?;
            if field == name
                || exponent.as_ref() == Some(&field)
                || items.iter().any(|item| {
                    item.pointer("/alias/alias")
                        .and_then(identifier_name)
                        .as_ref()
                        == Some(&field)
                })
            {
                return None;
            }
        }
    }
    let mut result = select.clone();
    let query = result.get_mut("with")?.pointer_mut("/ctes/0/this")?;
    let decimal_math = matches!(op.as_str(), "SQRT" | "LN" | "EXP");
    let folded = decimal_math || matches!(op.as_str(), "SQUARE" | "POWER" | "POW");
    if folded && items.len() != 1 {
        return None;
    }
    if !folded {
        for item in items {
            if reader(item, context)? != name {
                return None;
            }
        }
    }
    let width = std::cell::Cell::new((0, 0));
    *query = rows(query.take(), &|fields| {
        let (fields, exp) = if let Some(y) = &exponent {
            let (last, rest) = fields.split_last_mut()?;
            let value = decimal(last, y)?;
            let Ok(exp) = number_literal_text(value)?.parse::<i32>() else {
                return None;
            };
            last["alias"]["this"] = value.clone();
            (rest, exp)
        } else {
            (fields, 2)
        };
        let (last, leading) = fields.split_last_mut()?;
        for field in leading {
            integer_literal(field.pointer("/alias/this")?)?;
        }
        let source = decimal(last, &name)?;
        if source.get("null").is_some() && !folded {
            return Some(());
        }
        let raw = number_literal_text(source)?;
        let digits = raw.strip_prefix('-').unwrap_or(&raw);
        let (w, f) = digits.split_once('.').unwrap_or((digits, ""));
        if !w.bytes().chain(f.bytes()).all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (whole, scale): (usize, usize) = width.get();
        width.set((whole.max(w.len()), scale.max(f.len())));
        if folded {
            let text = if decimal_math {
                super::decimal_math::evaluate(&op, &raw)?
            } else {
                power(&raw, exp)?
            };
            last["alias"]["this"] = json!({"literal":{"literal_type":"string","value":text}});
        }
        Some(())
    })?;
    if folded {
        let _rule = context.log.rule(if decimal_math {
            LOGARITHM
        } else if exponent.is_some() {
            POWER_RULE
        } else {
            FLOAT_MATH
        });
        result
            .get_mut("expressions")?
            .pointer_mut("/0/alias/this/cast")?["this"] = args.first()?.clone();
    } else {
        let (whole, scale) = width.get();
        if whole + scale >= usize::from(MAX_PRECISION) {
            return None;
        }
        *query = rows(query.take(), &|fields| {
            fields.last_mut()?["alias"]["this"]["cast"]["to"] =
                json!({"data_type":"decimal","precision":MAX_PRECISION,"scale":scale});
            Some(())
        })?;
    }
    Some(result)
}

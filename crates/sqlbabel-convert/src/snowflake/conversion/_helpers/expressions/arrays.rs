//! Sorting, flattening, set, slicing and range functions over VARIANT arrays held as JSON.

use serde_json::Value;
use sqlbabel_blocks::arrays::constants::ARRAY_SORT_ORDER;
use sqlbabel_blocks::arrays::main::json_array_distinct::json_array_distinct;
use sqlbabel_blocks::arrays::main::json_array_extreme::json_array_extreme;
use sqlbabel_blocks::arrays::main::json_array_flatten::json_array_flatten;
use sqlbabel_blocks::arrays::main::json_array_intersection::json_array_intersection;
use sqlbabel_blocks::arrays::main::json_array_range::json_array_range;
use sqlbabel_blocks::arrays::main::json_array_remove::json_array_remove;
use sqlbabel_blocks::arrays::main::json_array_remove_at::json_array_remove_at;
use sqlbabel_blocks::arrays::main::json_array_reverse::json_array_reverse;
use sqlbabel_blocks::arrays::main::json_array_slice::json_array_slice;
use sqlbabel_blocks::arrays::main::json_array_sort::json_array_sort;
use sqlbabel_blocks::arrays::main::json_arrays_overlap::json_arrays_overlap;
use sqlbabel_blocks::arrays::main::json_arrays_zip::json_arrays_zip;
use sqlbabel_blocks::arrays::main::json_to_array::json_to_array;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::JSON_FIDELITY;
use sqlbabel_blocks::variants::main::json_array_cat::json_array_cat;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::{NON_STRING_KEY, UNEQUAL_ARRAY_LENGTHS};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::objects::{
    free_variant, refused, semi_structured, variant,
};
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::text_functions::integer_operand;
use crate::snowflake::conversion::_helpers::expressions::variants::{
    array_construct, counted_array, reader_array, scalar_slots,
};
use crate::snowflake::conversion::_helpers::support::divergence::diverge;
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::typed_leaves::compared_by_text;
use crate::snowflake::conversion::constants::{
    ARRAY_APPEND_RULE, ARRAY_EXTREME_RULE, ARRAY_FLATTEN_RULE, ARRAY_MAX_NAME, ARRAY_RANGE_RULE,
    ARRAY_REMOVE_AT_RULE, ARRAY_REVERSE_RULE, ARRAY_SET_RULE, ARRAY_SLICE_RULE, ARRAY_SORT_RULE,
    ARRAYS_ZIP_RULE, TO_ARRAY_RULE,
};

/// One of this module's array functions, or `None` for another name or arity.
pub(crate) fn array_function(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let log = site.context.log;
    Some(match (name, arguments) {
        ("ARRAY_SORT", [array]) => {
            let _rule = log.rule(ARRAY_SORT_RULE);
            diverge(site.context, ARRAY_SORT_ORDER, construct)
                .and_then(|()| free_variant(array, construct, site))
                .map(|(array, _)| semi_structured(json_array_sort(&array, log)))
        }
        ("ARRAY_SORT", [array, ascending, nulls @ ..]) if nulls.len() <= 1 => {
            let _rule = log.rule(ARRAY_SORT_RULE);
            let flag = |arg| {
                let value = convert_expression(arg, site)?;
                match value.data_type {
                    SnowflakeType::Boolean | SnowflakeType::Null => Ok(value.sql),
                    _ => Err(refused(construct, "expected a boolean ARRAY_SORT flag")),
                }
            };
            (|| {
                if super::temporal_functions::builtin(array, "PARSE_JSON", site).is_none() {
                    return Err(refused(
                        construct,
                        "ARRAY_SORT flags require a parsed JSON array; SQL NULL slots in constructed arrays are undefined, distinct from JSON null",
                    ));
                }
                diverge(site.context, ARRAY_SORT_ORDER, construct)?;
                let sorted = json_array_sort(&variant(array, construct, site)?, log);
                let ascending = flag(ascending)?;
                let placement = match nulls {
                    [arg] => flag(arg)?,
                    _ => "FALSE".to_owned(),
                };
                Ok(semi_structured(format!(
                    "list_transform([row({sorted}, {ascending}, {placement})], lambda s: \
                     CASE WHEN s[2] IS NULL OR s[3] IS NULL THEN NULL WHEN s[2] THEN s[1] \
                     ELSE to_json(list_reverse(s[1]::JSON[])) END)[1]"
                )))
            })()
        }
        ("ARRAY_FLATTEN", [array]) => {
            let _rule = log.rule(ARRAY_FLATTEN_RULE);
            reader_array(array, name, construct, site)
                .map(|array| semi_structured(json_array_flatten(&array, log)))
        }
        ("TO_ARRAY", [value]) => to_array(value, construct, site),
        ("ARRAYS_TO_OBJECT", [keys, values]) => arrays_to_object(keys, values, construct, site),
        ("ARRAY_REMOVE_AT", [array, position]) => {
            let _rule = log.rule(ARRAY_REMOVE_AT_RULE);
            variant(array, construct, site).and_then(|array| {
                let position = integer_operand(position, construct, site)?;
                Ok(semi_structured(json_array_remove_at(
                    &array, &position, log,
                )))
            })
        }
        ("ARRAYS_ZIP", arrays) if (1..=3).contains(&arrays.len()) => {
            let _rule = log.rule(ARRAYS_ZIP_RULE);
            arrays
                .iter()
                .map(|array| counted_array(array, construct, site))
                .collect::<Result<Vec<_>, _>>()
                .map(|arrays| semi_structured(json_arrays_zip(&arrays, log)))
        }
        ("ARRAY_REVERSE", [array]) => {
            let _rule = log.rule(ARRAY_REVERSE_RULE);
            variant(array, construct, site)
                .map(|array| semi_structured(json_array_reverse(&array, log)))
        }
        ("ARRAY_MAX" | "ARRAY_MIN", [array]) => {
            let _rule = log.rule(ARRAY_EXTREME_RULE);
            diverge(site.context, ARRAY_SORT_ORDER, construct)
                .and_then(|()| reader_array(array, name, construct, site))
                .map(|array| {
                    semi_structured(json_array_extreme(&array, name == ARRAY_MAX_NAME, log))
                })
        }
        ("ARRAY_INTERSECTION" | "ARRAYS_OVERLAP", [left, right]) => {
            compared_arrays(name, (left, Some(right)), construct, site)
        }
        ("ARRAY_DISTINCT", [array]) => compared_arrays(name, (array, None), construct, site),
        ("ARRAY_REMOVE", [array, value]) => array_remove((array, value), construct, site),
        ("ARRAY_APPEND" | "ARRAY_PREPEND", [array, value]) => {
            array_extend(name, (array, value), construct, site)
        }
        ("ARRAY_INSERT", [array, position, value]) => {
            array_insert((array, position, value), construct, site)
        }
        ("ARRAY_REPEAT", [value, count]) => array_repeat((value, count), construct, site),
        ("ARRAY_SLICE", [array, from, to]) => {
            let _rule = log.rule(ARRAY_SLICE_RULE);
            array_slice((array, from, to), construct, site)
        }
        ("ARRAY_GENERATE_RANGE", [start, end, step @ ..]) if step.len() <= 1 => {
            let _rule = log.rule(ARRAY_RANGE_RULE);
            array_range((start, end, step.first()), construct, site)
        }
        _ => return None,
    })
}

/// Pair before removing missing keys so subsequent values keep their original positions.
fn arrays_to_object(
    keys: &Value,
    values: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site
        .context
        .log
        .rule(crate::snowflake::conversion::constants::ARRAY_PAIR_RULE);
    let keys = counted_array(keys, construct, site)?;
    let values = counted_array(values, construct, site)?;
    let unequal = raised(&tagged_message(
        UNEQUAL_ARRAY_LENGTHS,
        "Key array and value array had unequal lengths in ARRAYS_TO_OBJECT",
    ));
    let invalid = raised(&tagged_message(
        NON_STRING_KEY,
        "Key supplied for ARRAYS_TO_OBJECT does not have string type",
    ));
    let unsupported = raised("Expected two arrays");
    Ok(semi_structured(format!(
        "list_transform([[{keys},{values}]],lambda a: CASE WHEN list_count(a)<2 THEN NULL \
        WHEN json_type(a[1])<>'ARRAY' OR json_type(a[2])<>'ARRAY' THEN {unsupported} \
        WHEN json_array_length(a[1])<>json_array_length(a[2]) THEN {unequal} ELSE \
        list_transform([list_filter(list_zip(json_extract(a[1],'$[*]'),json_extract(a[2],'$[*]')),lambda p: json_type(p[1])<>'NULL')],lambda pairs: \
        to_json(map_from_entries(list_transform(pairs,lambda p: (CASE WHEN json_type(p[1])='VARCHAR' THEN json_extract_string(p[1],'$') ELSE {invalid} END,p[2])))))[1] END)[1]"
    )))
}

/// TO_ARRAY: a VARIANT array kept, NULL and JSON null as NULL, another value in a one-element array.
fn to_array(value: &Value, construct: &Construct, site: Site<'_>) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(TO_ARRAY_RULE);
    let emitted = convert_expression(value, site)?;
    if emitted.data_type == SnowflakeType::SemiStructured {
        return Ok(semi_structured(json_to_array(&emitted.sql, log)));
    }
    let wrapped = array_construct(std::slice::from_ref(value), false, construct, site)?;
    if wrapped.is_variant_held() {
        return Err(refused(
            construct,
            "TO_ARRAY of a FLOAT, which DuckDB holds apart from JSON",
        ));
    }
    Ok(semi_structured(format!(
        "(CASE WHEN {} IS NULL THEN NULL ELSE {} END)",
        emitted.sql, wrapped.sql
    )))
}

/// ARRAY_INTERSECTION, ARRAYS_OVERLAP and ARRAY_DISTINCT, elements equal where Snowflake writes them alike.
fn compared_arrays(
    name: &str,
    (left, right): (&Value, Option<&Value>),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(ARRAY_SET_RULE);
    diverge(site.context, JSON_FIDELITY, construct)?;
    if let Some(other) = right
        && let Some(a) = scalar_slots(left, site)?
        && let Some(b) = scalar_slots(other, site)?
    {
        return Ok(match name {
            "ARRAY_INTERSECTION" => semi_structured(json_array_intersection((&a, &b), true, log)),
            _ => Emitted::new(format!("list_has_any({a}, {b})"), SnowflakeType::Boolean),
        });
    }
    let reads = site.context.typed.reads();
    let (left, left_unordered) = free_variant(left, construct, site)?;
    let right = right
        .map(|right| free_variant(right, construct, site))
        .transpose()?;
    compared_by_text(site.context.typed.since(reads), construct, site.context)?;
    let unordered = left_unordered || right.as_ref().is_some_and(|(_, unordered)| *unordered);
    Ok(match (name, right) {
        ("ARRAY_INTERSECTION", Some((right, _))) => Emitted {
            unordered,
            ..semi_structured(json_array_intersection((&left, &right), false, log))
        },
        (_, Some((right, _))) => Emitted::new(
            json_arrays_overlap((&left, &right), log),
            SnowflakeType::Boolean,
        ),
        (_, None) => Emitted {
            unordered,
            ..semi_structured(json_array_distinct(&left, log))
        },
    })
}

/// ARRAY_REMOVE of a VARIANT value: elements equal to it as Snowflake writes them are removed.
fn array_remove(
    (array, value): (&Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(ARRAY_SET_RULE);
    diverge(site.context, JSON_FIDELITY, construct)?;
    let reads = site.context.typed.reads();
    let (array, unordered) = free_variant(array, construct, site)?;
    let removed = convert_expression(value, site)?;
    let removed = match removed.data_type {
        SnowflakeType::SemiStructured if !removed.is_variant_held() => removed.sql,
        SnowflakeType::Null => "CAST(NULL AS JSON)".to_owned(),
        other => {
            return Err(refused(
                construct,
                &format!("ARRAY_REMOVE of a {other} value, which Snowflake rejects (error 1044)"),
            ));
        }
    };
    compared_by_text(site.context.typed.since(reads), construct, site.context)?;
    Ok(Emitted {
        unordered,
        ..semi_structured(json_array_remove((&array, &removed), log))
    })
}

/// Concatenate a singleton so a nested array stays one element.
fn array_extend(
    name: &str,
    (array, value): (&Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(ARRAY_APPEND_RULE);
    let (array, unordered) = free_variant(array, construct, site)?;
    let single = singleton(value, construct, site)?;
    let parts: (&str, &str) = match name {
        "ARRAY_PREPEND" => (&single, &array),
        _ => (&array, &single),
    };
    Ok(Emitted {
        unordered,
        ..semi_structured(json_array_cat(parts, log))
    })
}

fn singleton(value: &Value, construct: &Construct, site: Site<'_>) -> Result<String, Refusal> {
    let single = array_construct(std::slice::from_ref(value), false, construct, site)?;
    if single.is_variant_held() {
        return Err(refused(
            construct,
            "a FLOAT element, which DuckDB holds apart from JSON",
        ));
    }
    Ok(single.sql)
}

fn array_insert(
    (array, position, value): (&Value, &Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(ARRAY_APPEND_RULE);
    let array = variant(array, construct, site)?;
    let position = integer_operand(position, construct, site)?;
    let single = singleton(value, construct, site)?;
    let error = raised(&format!(
        "{JSON_FIDELITY}: expected an array and a position without undefined padding"
    ));
    Ok(semi_structured(format!(
        "list_transform([({array}, {position}, {single})], lambda args: CASE \
        WHEN args[1] IS NULL OR args[2] IS NULL THEN NULL \
        WHEN json_type(args[1]) <> 'ARRAY' THEN CAST({error} AS JSON) ELSE \
        list_transform([json_extract(args[1], '$[*]')], lambda items: \
        list_transform([CASE WHEN args[2] < 0 THEN len(items) + args[2] ELSE args[2] END], lambda pos: \
        CASE WHEN pos NOT BETWEEN 0 AND len(items) THEN CAST({error} AS JSON) ELSE \
        to_json(list_concat(items[:pos], json_extract(args[3], '$[*]'), items[pos + 1:])) END)[1])[1] END)[1]"
    )))
}

fn array_repeat(
    (value, count): (&Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(ARRAY_APPEND_RULE);
    let count = integer_operand(count, construct, site)?;
    let single = singleton(value, construct, site)?;
    Ok(semi_structured(format!(
        "list_transform([{count}], lambda n: CASE WHEN n IS NULL THEN NULL \
        WHEN n <= 0 THEN CAST('[]' AS JSON) ELSE to_json(repeat(json_extract({single}, '$[*]'), n)) END)[1]"
    )))
}

/// ARRAY_SLICE with whole-number bounds.
fn array_slice(
    (array, from, to): (&Value, &Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let array = variant(array, construct, site)?;
    let from = integer_operand(from, construct, site)?;
    let to = integer_operand(to, construct, site)?;
    Ok(semi_structured(json_array_slice(
        (&array, &from, &to),
        site.context.log,
    )))
}

/// ARRAY_GENERATE_RANGE with whole-number bounds and step, the step 1 when omitted.
fn array_range(
    (start, end, step): (&Value, &Value, Option<&Value>),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let start = integer_operand(start, construct, site)?;
    let end = integer_operand(end, construct, site)?;
    let step = match step {
        Some(step) => integer_operand(step, construct, site)?,
        None => "1".to_owned(),
    };
    Ok(semi_structured(json_array_range(
        (&start, &end, &step),
        site.context.log,
    )))
}

//! Arrays: the `array(...)` constructor and the array functions whose NULLs and bounds DuckDB matches.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::databricks::conversion::_helpers::expressions::operators::{as_type, common_type};
use crate::databricks::conversion::_helpers::expressions::texts::beside_integer;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::_helpers::functions::structs::interned;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, node_kind, outside_function, refused_function, understood,
};
use crate::databricks::conversion::_helpers::support::typing::wider_integer;
use crate::databricks::conversion::constants::{
    ARRAY_LENGTH_ERROR, ARRAY_LENGTH_LIMIT, JOINED, LAMBDA_ELEMENT, LAMBDA_INDEX, LAMBDA_TOTAL,
    SEQUENCE_SPAN_ERROR, SEQUENCE_STEP_ERROR,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, StructField};
use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

/// The rewrite of the array function `name`, `None` when no rewrite handles it.
pub(crate) fn array_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "ARRAY" => construct,
        "SIZE" | "CARDINALITY" | "ARRAY_SIZE" => size,
        "ARRAY_MAX" => array_max,
        "ARRAY_MIN" => array_min,
        "GET" => get,
        "ARRAY_JOIN" => array_join,
        "ARRAYS_OVERLAP" => arrays_overlap,
        "ARRAY_CONTAINS" => array_contains,
        "ARRAY_APPEND" => array_append,
        "ARRAY_PREPEND" => array_prepend,
        "ARRAY_COMPACT" => array_compact,
        "FLATTEN" => flatten,
        "REVERSE" => array_reverse,
        "ARRAY_DISTINCT" => array_distinct,
        "ARRAY_UNION" => array_union,
        "SORT_ARRAY" => sort_array,
        "ARRAY_SORT" => array_sort,
        "ARRAY_POSITION" => array_position,
        "ARRAY_REMOVE" => array_remove,
        "ARRAY_EXCEPT" => array_except,
        "ARRAY_INTERSECT" => array_intersect,
        _ => return None,
    };
    Some(rewrite)
}

/// `ARRAYS_ZIP(a, b, ...)` of columns: an array of structs, each field named after its column, as long as the longest array, a shorter array's missing elements NULL; NULL if any array is NULL.
pub(crate) fn arrays_zip(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let mut fields: Vec<(String, DatabricksType)> = Vec::new();
    let mut arrays: Vec<String> = Vec::new();
    for argument in args {
        let value = expression(argument, site)?;
        let Some(element) = element(&value).and_then(known) else {
            return Err(outside_function(
                name,
                format!(
                    "Databricks rejects {name} of a {}: it zips only arrays",
                    value.data_type.name()
                ),
            ));
        };
        let Some(column) = zipped_name(argument, site)? else {
            return Err(refused_function(
                name,
                format!("no rule names the field {name} makes of an argument that is no column"),
            ));
        };
        if captured(&value.sql)
            || fields
                .iter()
                .any(|(field, _)| field.eq_ignore_ascii_case(&column))
        {
            return Err(refused_function(
                name,
                format!("no rule converts {name} of a column given twice or inside a lambda"),
            ));
        }
        fields.push((column, element.scalar()));
        arrays.push(value.sql);
    }
    let Some(data_type) =
        DatabricksType::struct_array(interned(&fields)).filter(|_| !arrays.is_empty())
    else {
        return Err(refused_function(
            name,
            format!("only {name} of at least one array converts"),
        ));
    };
    let i = LAMBDA_INDEX;
    let members: Vec<String> = fields
        .iter()
        .zip(&arrays)
        .map(|((column, _), array)| format!("{}: {array}[{i}]", quoted_text(column)))
        .collect();
    let lengths: Vec<String> = arrays.iter().map(|array| format!("len({array})")).collect();
    let nulls: Vec<String> = arrays
        .iter()
        .map(|array| format!("{array} IS NULL"))
        .collect();
    Ok(typed(
        format!(
            "(CASE WHEN {} THEN NULL ELSE CAST(list_transform(range(1, greatest({}) + 1), \
             lambda {i}: {{{}}}) AS {}) END)",
            nulls.join(" OR "),
            lengths.join(", "),
            members.join(", "),
            data_type.duckdb_name()
        ),
        data_type,
    ))
}

/// The column `argument` names, as its column is spelled, for an argument that is a column read as spelled; `None` otherwise.
fn zipped_name(argument: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    let Some(("column", payload)) = node_kind(argument) else {
        return Ok(None);
    };
    let column = understood(payload, "column", &["name", "table"])?;
    let written = identifier(field(column, "name"))?;
    let qualifier = match field(column, "table") {
        Value::Null => None,
        table => Some(identifier(table)?),
    };
    Ok(match site.scope.read(qualifier.as_deref(), &written) {
        Ok((defined, _)) if defined == written => Some(written),
        _ => None,
    })
}

/// `array(a, b, ...)`: a DuckDB list of the arguments' common type; `array()` holds VOID, structs widen field by field, and arrays to their elements' common type.
fn construct(values: &[Emitted]) -> Option<Emitted> {
    if let Some(element) = common_array(values) {
        let items: Vec<String> = values
            .iter()
            .map(|value| as_type(value, DatabricksType::Array(element)))
            .collect();
        return Some(typed(
            format!("[{}]", items.join(", ")),
            DatabricksType::nested_array(element)?,
        ));
    }
    if let Some(fields) = common_struct(values) {
        let items: Vec<String> = values
            .iter()
            .map(|value| as_type(value, DatabricksType::Struct(fields)))
            .collect();
        return Some(typed(
            format!("[{}]", items.join(", ")),
            DatabricksType::struct_array(fields)?,
        ));
    }
    let element = Element::of(common_type(values)?)?;
    let items: Vec<String> = values
        .iter()
        .map(|value| as_type(value, element.scalar()))
        .collect();
    Some(typed(
        format!("[{}]", items.join(", ")),
        DatabricksType::Array(element),
    ))
}

/// The element type that arrays and NULLs widen to, as Databricks types an array of them, VOID when every array is `array()`; `None` without an array or with any other value.
fn common_array(values: &[Emitted]) -> Option<Element> {
    let mut elements: Vec<Emitted> = Vec::new();
    for value in values {
        match value.data_type {
            DatabricksType::Array(element) => {
                elements.push(typed(String::new(), element.scalar()));
            }
            DatabricksType::Null => {}
            _ => return None,
        }
    }
    match elements.is_empty() {
        true => None,
        false => Element::of(common_type(&elements)?),
    }
}

/// The struct that structs of the same field names and NULLs widen to, each field to its values' common type, as Databricks types an array of them; `None` without a struct or with any other value.
fn common_struct(values: &[Emitted]) -> Option<&'static [StructField]> {
    let mut shapes: Vec<&'static [StructField]> = Vec::new();
    for value in values {
        match value.data_type {
            DatabricksType::Struct(fields) => shapes.push(fields),
            DatabricksType::Null => {}
            _ => return None,
        }
    }
    let (first, rest) = shapes.split_first()?;
    let names = |fields: &[StructField]| fields.iter().map(|field| field.name).collect::<Vec<_>>();
    if rest.iter().any(|fields| names(fields) != names(first)) {
        return None;
    }
    let mut widened: Vec<(String, DatabricksType)> = Vec::new();
    for (position, field) in first.iter().enumerate() {
        let members: Vec<Emitted> = shapes
            .iter()
            .filter_map(|fields| fields.get(position))
            .map(|member| typed(String::new(), member.data_type))
            .collect();
        widened.push((field.name.to_owned(), common_type(&members)?));
    }
    Some(interned(&widened))
}

/// `SIZE`, `CARDINALITY` and `ARRAY_SIZE`: the element or entry count as INT, NULL for a NULL array or map.
fn size(values: &[Emitted]) -> Option<Emitted> {
    let [array] = values else { return None };
    if let DatabricksType::Map(..) = array.data_type {
        return Some(typed(
            format!("CAST(cardinality({}) AS INTEGER)", array.sql),
            DatabricksType::Int,
        ));
    }
    if !matches!(array.data_type, DatabricksType::StructArray(_)) {
        element(array)?;
    }
    Some(typed(
        format!("CAST(len({}) AS INTEGER)", array.sql),
        DatabricksType::Int,
    ))
}

fn array_max(values: &[Emitted]) -> Option<Emitted> {
    extreme(values, "list_max")
}

fn array_min(values: &[Emitted]) -> Option<Emitted> {
    extreme(values, "list_min")
}

/// `ARRAY_MAX` or `ARRAY_MIN`: NULL elements skipped, NULL for an empty array, in both engines.
fn extreme(values: &[Emitted], function: &str) -> Option<Emitted> {
    let [array] = values else { return None };
    let element = known(element(array)?)?;
    Some(typed(
        format!("{function}({})", array.sql),
        element.scalar(),
    ))
}

/// `GET(a, i)`: the element at the 0-based `i`, NULL out of bounds, where DuckDB counts negatives from the end.
fn get(values: &[Emitted]) -> Option<Emitted> {
    let [array, index] = values else { return None };
    let element = known(element(array)?)?;
    small_index(index)?;
    Some(typed(
        format!(
            "CASE WHEN {index} < 0 THEN NULL ELSE {array}[CAST({index} AS BIGINT) + 1] END",
            index = index.sql,
            array = array.sql
        ),
        element.scalar(),
    ))
}

/// `ARRAY_POSITION(a, v)` of a value of the array's element type: the 1-based first place of `v` as BIGINT, 0 when absent, NULL for a NULL argument; NULL elements never match.
fn array_position(values: &[Emitted]) -> Option<Emitted> {
    let [array, value] = values else { return None };
    same_element(array, value)?;
    Some(typed(
        format!(
            "CASE WHEN {a} IS NULL OR {v} IS NULL THEN NULL \
             ELSE CAST(coalesce(list_position({a}, {v}), 0) AS BIGINT) END",
            a = array.sql,
            v = value.sql
        ),
        DatabricksType::BigInt,
    ))
}

/// `ARRAY_REMOVE(a, v)` of a value of the array's element type: every element equal to `v` dropped, NULL elements kept, NULL for a NULL argument.
fn array_remove(values: &[Emitted]) -> Option<Emitted> {
    let [array, value] = values else { return None };
    same_element(array, value)?;
    if captured(&value.sql) {
        return None;
    }
    Some(typed(
        format!(
            "CASE WHEN {a} IS NULL OR {v} IS NULL THEN NULL \
             ELSE list_filter({a}, lambda {LAMBDA_ELEMENT}: {LAMBDA_ELEMENT} IS NULL OR {LAMBDA_ELEMENT} <> {v}) END",
            a = array.sql,
            v = value.sql
        ),
        array.data_type,
    ))
}

/// The element type of `array` when `value` has it, `None` otherwise or for an array of VOID.
fn same_element(array: &Emitted, value: &Emitted) -> Option<Element> {
    let element = known(element(array)?)?;
    (element.scalar() == value.data_type).then_some(element)
}

fn array_except(values: &[Emitted]) -> Option<Emitted> {
    filtered_by(values, "IS NULL")
}

fn array_intersect(values: &[Emitted]) -> Option<Emitted> {
    filtered_by(values, "IS NOT NULL")
}

/// `ARRAY_EXCEPT` or `ARRAY_INTERSECT` of one element type: each element of `a` at its first place whose place in `b` `found` tests, NULL equal to NULL, NULL for a NULL array.
fn filtered_by(values: &[Emitted], found: &str) -> Option<Emitted> {
    let [left, right] = values else { return None };
    known(element(left)?)?;
    if left.data_type != right.data_type || captured(&left.sql) || captured(&right.sql) {
        return None;
    }
    Some(typed(
        format!(
            "CASE WHEN {a} IS NULL OR {b} IS NULL THEN NULL \
             ELSE list_filter({a}, lambda {LAMBDA_ELEMENT}, {LAMBDA_INDEX}: \
             list_position({a}, {LAMBDA_ELEMENT}) = {LAMBDA_INDEX} AND list_position({b}, {LAMBDA_ELEMENT}) {found}) END",
            a = left.sql,
            b = right.sql
        ),
        left.data_type,
    ))
}

/// The rewrites of `SEQUENCE` and `ARRAY_REPEAT`, which raise for a rejected step or more elements than an array holds; `None` for any other function.
pub(crate) fn array_length_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "SEQUENCE" => sequence,
        "ARRAY_REPEAT" => array_repeat,
        _ => return None,
    };
    Some(rewrite)
}

/// `SEQUENCE(start, stop[, step])` of INT or BIGINT bounds, BIGINT when any is, and without a step a STRING column bound beside an integer one read as BIGINT, as Databricks casts it: every value from `start` to `stop` inclusive, by 1 or -1 toward `stop` without a step; a step of 0 only when the bounds are equal; a step away from `stop`, or more elements than an array holds, rejected.
fn sequence(values: &[Emitted]) -> Option<Emitted> {
    let bounds;
    let (start, stop, step) = match values {
        [start, stop] => {
            bounds = beside_integer((start.clone(), stop.clone()), DatabricksType::BigInt);
            (&bounds.0, &bounds.1, None)
        }
        [start, stop, step] => (start, stop, Some(step)),
        _ => return None,
    };
    let integral = |value: &Emitted| {
        matches!(
            value.data_type,
            DatabricksType::Int | DatabricksType::BigInt
        )
    };
    if !integral(start) || !integral(stop) || !step.is_none_or(integral) {
        return None;
    }
    let bound = match [start, stop]
        .into_iter()
        .chain(step)
        .any(|value| value.data_type == DatabricksType::BigInt)
    {
        true => DatabricksType::BigInt,
        false => DatabricksType::Int,
    };
    let (x, y) = (&start.sql, &stop.sql);
    let (nulls, by) = match step {
        None => (
            String::new(),
            format!("(CASE WHEN {x} <= {y} THEN 1 ELSE -1 END)"),
        ),
        Some(step) => (format!(" OR {} IS NULL", step.sql), step.sql.clone()),
    };
    let element = Element::of(bound)?;
    let name = DatabricksType::Array(element).duckdb_name();
    Some(typed(
        format!(
            "CASE WHEN {x} IS NULL OR {y} IS NULL{nulls} THEN NULL \
             WHEN {x} = {y} THEN [CAST({x} AS {scalar})] \
             WHEN {by} = 0 OR ({by} > 0) <> ({x} < {y}) \
             THEN CAST(error('{ARGUMENT_REJECTED}: {SEQUENCE_STEP_ERROR}') AS {name}) \
             WHEN CAST({y} AS HUGEINT) - {x} NOT BETWEEN {} AND {} \
             THEN CAST(error('{SEQUENCE_SPAN_ERROR}') AS {name}) \
             WHEN (CAST({y} AS HUGEINT) - {x}) // {by} + 1 > {ARRAY_LENGTH_LIMIT} \
             THEN CAST(error('{ARGUMENT_REJECTED}: {ARRAY_LENGTH_ERROR}') AS {name}) \
             ELSE list_transform(range(CAST((CAST({y} AS HUGEINT) - {x}) // {by} + 1 AS BIGINT)), \
             lambda {LAMBDA_ELEMENT}: CAST(CAST({x} AS HUGEINT) + CAST({LAMBDA_ELEMENT} AS HUGEINT) * {by} AS {scalar})) END",
            i64::MIN,
            i64::MAX,
            scalar = element.scalar().duckdb_name(),
        ),
        DatabricksType::Array(element),
    ))
}

/// `ARRAY_JOIN(a, d[, r])` of strings or integers: NULL elements skipped or replaced, NULL for a NULL `a`, `d` or `r`.
fn array_join(values: &[Emitted]) -> Option<Emitted> {
    let (array, delimiter, replacement) = match values {
        [array, delimiter] => (array, delimiter, None),
        [array, delimiter, replacement] => (array, delimiter, Some(replacement)),
        _ => return None,
    };
    let text = |value: &Emitted| {
        matches!(
            value.data_type,
            DatabricksType::String | DatabricksType::Null
        )
    };
    let element = element(array)?;
    let joinable =
        matches!(element, Element::String | Element::Null) || element.scalar().is_integral();
    if !joinable || !text(delimiter) || !replacement.is_none_or(text) {
        return None;
    }
    let texts = format!(
        "list_transform({}, lambda {LAMBDA_ELEMENT}: CAST({LAMBDA_ELEMENT} AS VARCHAR))",
        array.sql
    );
    let (nulls, parts) = match replacement {
        None => (
            String::new(),
            format!("list_filter({texts}, lambda {LAMBDA_ELEMENT}: {LAMBDA_ELEMENT} IS NOT NULL)"),
        ),
        Some(replacement) => (
            format!(" OR {} IS NULL", replacement.sql),
            format!(
                "list_transform({texts}, lambda {LAMBDA_ELEMENT}: coalesce({LAMBDA_ELEMENT}, {}))",
                replacement.sql
            ),
        ),
    };
    Some(typed(
        format!(
            "CASE WHEN {a} IS NULL OR {d} IS NULL{nulls} THEN NULL \
             ELSE substr(list_reduce(list_prepend('', {parts}), lambda {JOINED}, {LAMBDA_ELEMENT}: \
             {JOINED} || {d} || {LAMBDA_ELEMENT}), length({d}) + 1) END",
            a = array.sql,
            d = delimiter.sql
        ),
        DatabricksType::String,
    ))
}

/// `ARRAYS_OVERLAP(a, b)`: TRUE on a shared element, else NULL if both are non-empty and one holds NULL.
fn arrays_overlap(values: &[Emitted]) -> Option<Emitted> {
    let [left, right] = values else { return None };
    let (left_element, right_element) = (element(left)?, element(right)?);
    let common = match (left_element, right_element) {
        (left, right) if left == right => left,
        (Element::Null, other) | (other, Element::Null) => other,
        (left, right) => Element::of(wider_integer(left.scalar(), right.scalar())?)?,
    };
    let array = DatabricksType::Array(common);
    let (left, right) = (as_type(left, array), as_type(right, array));
    Some(typed(
        format!(
            "CASE WHEN {left} IS NULL OR {right} IS NULL THEN NULL \
             WHEN list_has_any({left}, {right}) THEN TRUE \
             WHEN len({left}) > 0 AND len({right}) > 0 AND \
             (list_position({left}, NULL) IS NOT NULL OR list_position({right}, NULL) IS NOT NULL) \
             THEN NULL ELSE FALSE END"
        ),
        DatabricksType::Boolean,
    ))
}

/// `ARRAY_CONTAINS(a, v)` of a value of the array's element type: NULL for a NULL argument, TRUE when found, else NULL when the array holds a NULL, else FALSE.
fn array_contains(values: &[Emitted]) -> Option<Emitted> {
    let [array, value] = values else { return None };
    let element = element(array)?;
    if element == Element::Null || element.scalar() != value.data_type {
        return None;
    }
    Some(typed(
        format!(
            "CASE WHEN {a} IS NULL OR {v} IS NULL THEN NULL \
             WHEN list_contains({a}, {v}) THEN TRUE \
             WHEN list_position({a}, NULL) IS NOT NULL THEN NULL ELSE FALSE END",
            a = array.sql,
            v = value.sql
        ),
        DatabricksType::Boolean,
    ))
}

fn array_append(values: &[Emitted]) -> Option<Emitted> {
    added(values, |array, value| {
        format!("list_append({array}, {value})")
    })
}

fn array_prepend(values: &[Emitted]) -> Option<Emitted> {
    added(values, |array, value| {
        format!("list_prepend({value}, {array})")
    })
}

/// `ARRAY_APPEND` or `ARRAY_PREPEND`: NULL for a NULL array, where DuckDB starts a new list.
fn added(values: &[Emitted], list: fn(&str, &str) -> String) -> Option<Emitted> {
    let [array, value] = values else { return None };
    let element = known(element(array)?)?;
    let fits = value.data_type == DatabricksType::Null
        || wider_integer(element.scalar(), value.data_type) == Some(element.scalar())
        || value.data_type == element.scalar();
    if !fits {
        return None;
    }
    let value = as_type(value, element.scalar());
    Some(typed(
        format!(
            "CASE WHEN {array} IS NULL THEN NULL ELSE {} END",
            list(&array.sql, &value),
            array = array.sql
        ),
        array.data_type,
    ))
}

/// `ARRAY_COMPACT(a)`: the array without its NULL elements.
fn array_compact(values: &[Emitted]) -> Option<Emitted> {
    let [array] = values else { return None };
    element(array)?;
    Some(typed(
        format!(
            "list_filter({}, lambda {LAMBDA_ELEMENT}: {LAMBDA_ELEMENT} IS NOT NULL)",
            array.sql
        ),
        array.data_type,
    ))
}

/// `FLATTEN(a)` of an array of arrays: their elements in order, NULL when the array or any array in it is NULL.
fn flatten(values: &[Emitted]) -> Option<Emitted> {
    let [array] = values else { return None };
    let DatabricksType::NestedArray(element) = array.data_type else {
        return None;
    };
    Some(typed(
        format!(
            "CASE WHEN list_bool_or(list_transform({a}, lambda {LAMBDA_ELEMENT}: {LAMBDA_ELEMENT} IS NULL)) THEN NULL ELSE flatten({a}) END",
            a = array.sql
        ),
        DatabricksType::Array(element),
    ))
}

/// `REVERSE` of an array, or of a string by code points as Spark reverses it, where DuckDB keeps grapheme clusters whole.
fn array_reverse(values: &[Emitted]) -> Option<Emitted> {
    let [array] = values else { return None };
    if array.data_type == DatabricksType::String {
        return Some(typed(
            format!(
                "array_to_string(list_reverse(regexp_extract_all({}, '(?s).')), '')",
                array.sql
            ),
            DatabricksType::String,
        ));
    }
    element(array)?;
    Some(typed(
        format!("list_reverse({})", array.sql),
        array.data_type,
    ))
}

/// `ARRAY_DISTINCT(a)`: each element at its first position, one NULL kept, as Spark keeps them.
fn array_distinct(values: &[Emitted]) -> Option<Emitted> {
    let [array] = values else { return None };
    element(array)?;
    if captured(&array.sql) {
        return None;
    }
    Some(typed(
        format!(
            "list_filter({a}, lambda {LAMBDA_ELEMENT}, {LAMBDA_INDEX}: list_position({a}, {LAMBDA_ELEMENT}) = {LAMBDA_INDEX})",
            a = array.sql
        ),
        array.data_type,
    ))
}

/// `ARRAY_UNION(a, b)` of one element type: each element of `a` then `b` at its first position, one NULL kept, NULL for a NULL array.
fn array_union(values: &[Emitted]) -> Option<Emitted> {
    let [left, right] = values else { return None };
    known(element(left)?)?;
    if left.data_type != right.data_type || captured(&left.sql) || captured(&right.sql) {
        return None;
    }
    let both = format!("list_concat({}, {})", left.sql, right.sql);
    Some(typed(
        format!(
            "CASE WHEN {a} IS NULL OR {b} IS NULL THEN NULL \
             ELSE list_filter({both}, lambda {LAMBDA_ELEMENT}, {LAMBDA_INDEX}: list_position({both}, {LAMBDA_ELEMENT}) = {LAMBDA_INDEX}) END",
            a = left.sql,
            b = right.sql
        ),
        left.data_type,
    ))
}

/// `SORT_ARRAY(a[, asc])`: NULLs first ascending, last descending, the order a constant chooses.
fn sort_array(values: &[Emitted]) -> Option<Emitted> {
    let (array, ascending) = match values {
        [array] => (array, true),
        [array, order] => match order.sql.as_str() {
            "TRUE" => (array, true),
            "FALSE" => (array, false),
            _ => return None,
        },
        _ => return None,
    };
    let order = match ascending {
        true => "'ASC', 'NULLS FIRST'",
        false => "'DESC', 'NULLS LAST'",
    };
    sorted(array, order)
}

/// `ARRAY_SORT(a)` without a comparator: ascending with NULLs last.
fn array_sort(values: &[Emitted]) -> Option<Emitted> {
    let [array] = values else { return None };
    sorted(array, "'ASC', 'NULLS LAST'")
}

fn sorted(array: &Emitted, order: &str) -> Option<Emitted> {
    known(element(array)?)?;
    Some(typed(
        format!("list_sort({}, {order})", array.sql),
        array.data_type,
    ))
}

/// The element type of an array argument, `None` for any other argument.
pub(crate) fn element(value: &Emitted) -> Option<Element> {
    match value.data_type {
        DatabricksType::Array(element) => Some(element),
        _ => None,
    }
}

/// `ARRAY_REPEAT(x, n)` by an INT count: empty for `n` of zero or less, NULL for a NULL `n`, rejected for more elements than an array holds.
fn array_repeat(values: &[Emitted]) -> Option<Emitted> {
    let [value, count] = values else { return None };
    if count.data_type != DatabricksType::Int {
        return None;
    }
    let element = known(Element::of(value.data_type)?)?;
    let name = DatabricksType::Array(element).duckdb_name();
    Some(typed(
        format!(
            "CASE WHEN {n} IS NULL THEN NULL WHEN {n} > {ARRAY_LENGTH_LIMIT} \
             THEN CAST(error('{ARGUMENT_REJECTED}: {ARRAY_LENGTH_ERROR}') AS {name}) \
             ELSE list_transform(range(greatest(CAST({n} AS BIGINT), 0)), \
             lambda {LAMBDA_ELEMENT}: {x}) END",
            n = count.sql,
            x = value.sql
        ),
        DatabricksType::Array(element),
    ))
}

/// An element type other than VOID, whose single values have a type.
pub(crate) fn known(element: Element) -> Option<Element> {
    match element {
        Element::Null => None,
        element => Some(element),
    }
}

/// Whether `sql` may name a lambda parameter, which a lambda holding it would capture.
pub(crate) fn captured(sql: &str) -> bool {
    let sql = sql.to_lowercase();
    [LAMBDA_ELEMENT, LAMBDA_INDEX, LAMBDA_TOTAL]
        .iter()
        .any(|name| sql.contains(name))
}

/// An index Databricks takes as INT without a cast.
pub(crate) fn small_index(index: &Emitted) -> Option<()> {
    match index.data_type {
        DatabricksType::TinyInt | DatabricksType::SmallInt | DatabricksType::Int => Some(()),
        _ => None,
    }
}

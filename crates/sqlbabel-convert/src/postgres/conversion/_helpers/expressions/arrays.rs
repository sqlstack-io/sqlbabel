//! Arrays: `integer[]` and `text[]` of one dimension from 1, as DuckDB lists, their functions, operators, subscripts and slices, and PostgreSQL's text of them.

use crate::postgres::conversion::constants::ARRAY_FILL_FUNCTION;
use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};

use crate::postgres::conversion::_helpers::expressions::bitstrings::{guarded, rejected};
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::operators::{coerced, common_type};
use crate::postgres::conversion::_helpers::expressions::texts::array_items;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, list, node_kind, outside, outside_function, outside_syntax, refused, refused_function,
    understood,
};
use crate::postgres::conversion::constants::{
    ARRAY_CONCAT, ARRAY_CONTAINED, ARRAY_CONTAINS, ARRAY_FUNCTIONS, ARRAY_LIMIT_ERROR, ARRAY_RULE,
    ARRAY_SPECIAL_CHARACTERS, MATCHING_DIMENSIONS_ERROR, MAX_ARRAY_DIMENSIONS, MAX_ARRAY_SIZE,
    NULL_DIMENSION_ERROR, NULL_DIMENSIONS_ERROR, NULL_ELEMENT, ONE_DIGITS, SAMPLE_SIZE_ERROR,
    TRIM_ARRAY_ERROR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// Whether `value` takes the place of an array of `array`: one, a NULL or a string PostgreSQL reads as one.
fn fits_array(value: &Emitted, array: PostgresType) -> bool {
    value.data_type == array
        || value.data_type == PostgresType::Null
        || matches!(value.literal, Some(Literal::Text(_)))
}

/// Whether `value` takes the place of an element of `array` without PostgreSQL widening the array to another type.
fn fits_element(value: &Emitted, array: PostgresType) -> bool {
    use PostgresType as T;
    let element = array.element();
    value.data_type == T::Null
        || matches!(value.literal, Some(Literal::Text(_)))
        || Some(value.data_type) == element
        || matches!(
            (value.data_type, element),
            (T::SmallInt, Some(T::Integer)) | (T::Varchar | T::Name, Some(T::Text))
        )
}

/// `value` as an array of `array` in DuckDB, a NULL typed as the list.
fn array_sql(value: &Emitted, array: PostgresType, kind: &str) -> Result<String, Refusal> {
    match value.data_type {
        PostgresType::Null => Ok(format!("CAST(NULL AS {})", array.duckdb_name())),
        _ => coerced(value, array, kind),
    }
}

/// `value` as an element of `array` in DuckDB, a NULL typed as the element.
fn element_sql(value: &Emitted, array: PostgresType, kind: &str) -> Result<String, Refusal> {
    let element = array.element().unwrap_or(PostgresType::Null);
    match value.data_type {
        PostgresType::Null => Ok(format!("CAST(NULL AS {})", element.duckdb_name())),
        _ => coerced(value, element, kind),
    }
}

/// The list `x` in a random order, each element drawn with its own random key, as PostgreSQL shuffles an array's first dimension.
fn shuffled(x: &str) -> String {
    format!(
        "list_transform(list_sort(list_transform({x}, lambda shuffled_value: \
         {{'key': random(), 'value': shuffled_value}})), lambda shuffled_pair: struct_extract(shuffled_pair, 'value'))"
    )
}

/// The array type of the first array argument.
fn array_type(args: &[&Emitted]) -> Option<PostgresType> {
    args.iter()
        .map(|value| value.data_type)
        .find(|data_type| data_type.element().is_some())
}

/// An array function of an `integer[]` or `text[]` argument; `None` for other names or when no argument is such an array.
pub(crate) fn array_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if name == ARRAY_FILL_FUNCTION {
        let _rule = site.log.rule(ARRAY_RULE);
        return Some(array_fill(args));
    }
    if !ARRAY_FUNCTIONS.contains(&name) {
        return None;
    }
    let typed_apart = |value: &Emitted| {
        value.data_type != PostgresType::Null && !matches!(value.literal, Some(Literal::Text(_)))
    };
    let Some(array) = array_type(&args.iter().collect::<Vec<_>>()) else {
        if !args.is_empty() && args.iter().all(typed_apart) {
            let types: Vec<String> = args.iter().map(|value| value.data_type.name()).collect();
            return Some(Err(outside_function(
                name,
                format!("PostgreSQL has no {name} of {}", types.join(", ")),
            )));
        }
        return None;
    };
    let _rule = site.log.rule(ARRAY_RULE);
    Some(
        array_call(name, args, array).map_err(|refusal| match refusal.category {
            RefusalCategory::MissingRule => refused_function(name, refusal.reason),
            _ => outside_function(name, refusal.reason),
        }),
    )
}

/// One array function, its arguments resolved as PostgreSQL resolves them.
fn array_call(name: &str, args: &[Emitted], array: PostgresType) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let mismatch = || {
        refused(
            name,
            format!(
                "PostgreSQL resolves {name} of {} to another type or none",
                args.iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    };
    let typed_apart = |value: &Emitted| {
        value.data_type != T::Null && !matches!(value.literal, Some(Literal::Text(_)))
    };
    let a = |value: &Emitted| match fits_array(value, array) {
        true => array_sql(value, array, name),
        false if typed_apart(value) && value.data_type.element().is_none() => Err(outside(
            name,
            format!(
                "PostgreSQL has no {name} taking {} for an array",
                value.data_type.name()
            ),
        )),
        false => Err(mismatch()),
    };
    let e = |value: &Emitted| match (fits_element(value, array), array.element()) {
        (true, _) => element_sql(value, array, name),
        (false, Some(element)) if typed_apart(value) => {
            common_type(name, &[value.clone(), typed(String::new(), element)])?;
            Err(mismatch())
        }
        (false, _) => Err(mismatch()),
    };
    let index = |value: &Emitted| match value.data_type {
        T::Integer | T::SmallInt | T::Null => Ok(value.sql.clone()),
        _ => Err(mismatch()),
    };
    let integer = |sql: String| Ok(typed(format!("CAST({sql} AS INTEGER)"), T::Integer));
    let same = |sql: String| Ok(typed(sql, array));
    match (name, args) {
        ("array_append", [list, item]) => same(format!("list_append({}, {})", a(list)?, e(item)?)),
        ("array_prepend", [item, list]) => {
            same(format!("list_prepend({}, {})", e(item)?, a(list)?))
        }
        ("array_cat", [left, right]) => same(concatenated(&a(left)?, &a(right)?)),
        ("array_length" | "array_upper", [list, dimension]) => integer(first_dimension(
            dimension,
            &index(dimension)?,
            &format!("nullif(len({}), 0)", a(list)?),
        )),
        ("array_lower", [list, dimension]) => integer(first_dimension(
            dimension,
            &index(dimension)?,
            &format!("CASE WHEN len({}) > 0 THEN 1 END", a(list)?),
        )),
        ("array_ndims", [list]) => integer(format!("CASE WHEN len({}) > 0 THEN 1 END", a(list)?)),
        ("array_dims", [list]) => {
            let x = a(list)?;
            Ok(typed(
                format!("CASE WHEN len({x}) > 0 THEN '[1:' || len({x}) || ']' END"),
                T::Text,
            ))
        }
        ("cardinality", [list]) => integer(format!("len({})", a(list)?)),
        ("array_position", [list, item]) => {
            integer(format!("list_position({}, {})", a(list)?, e(item)?))
        }
        ("array_positions", [list, item]) => {
            let x = a(list)?;
            Ok(typed(
                format!(
                    "CAST(list_filter(range(1, len({x}) + 1), lambda i: {x}[i] IS NOT DISTINCT FROM {}) AS INTEGER[])",
                    e(item)?
                ),
                T::IntegerArray,
            ))
        }
        ("array_remove", [list, item]) => same(format!(
            "list_filter({}, lambda v: v IS DISTINCT FROM {})",
            a(list)?,
            e(item)?
        )),
        ("array_replace", [list, from, to]) => same(format!(
            "list_transform({}, lambda v: CASE WHEN v IS NOT DISTINCT FROM {} THEN {} ELSE v END)",
            a(list)?,
            e(from)?,
            e(to)?
        )),
        ("array_reverse", [list]) => same(format!("list_reverse({})", a(list)?)),
        ("array_shuffle", [list]) => same(shuffled(&a(list)?)),
        ("array_sample", [list, count]) => {
            let (x, n) = (a(list)?, index(count)?);
            Ok(typed(
                guarded(
                    args,
                    &[(
                        format!("NOT ({n} BETWEEN 0 AND len({x}))"),
                        format!("{} || len({x})", rejected(SAMPLE_SIZE_ERROR)),
                    )],
                    &format!("{}[1:{n}]", shuffled(&x)),
                    &array.duckdb_name(),
                ),
                array,
            ))
        }
        ("array_sort", [list]) => same(format!("list_sort({}, 'ASC', 'NULLS LAST')", a(list)?)),
        ("array_sort", [list, descending]) => {
            let order = match descending.sql.as_str() {
                "true" => "'DESC', 'NULLS FIRST'",
                "false" => "'ASC', 'NULLS LAST'",
                _ => return Err(mismatch()),
            };
            same(format!("list_sort({}, {order})", a(list)?))
        }
        ("array_to_string", [list, separator]) => joined(&a(list)?, separator, None),
        ("array_to_string", [list, separator, null]) => joined(&a(list)?, separator, Some(null)),
        ("trim_array", [list, count]) => {
            let (x, n) = (a(list)?, index(count)?);
            Ok(typed(
                guarded(
                    args,
                    &[(
                        format!("NOT ({n} BETWEEN 0 AND len({x}))"),
                        format!("{} || len({x})", rejected(TRIM_ARRAY_ERROR)),
                    )],
                    &format!("{x}[1:len({x}) - {n}]"),
                    &array.duckdb_name(),
                ),
                array,
            ))
        }
        _ => Err(refused_function(
            name,
            format!("no rule converts {name} with these arguments"),
        )),
    }
}

/// `body`, a value of the first dimension, where `dimension` names it: folded for a literal.
fn first_dimension(dimension: &Emitted, index: &str, body: &str) -> String {
    match (&dimension.literal, dimension.data_type) {
        (_, PostgresType::Null) => "NULL".to_owned(),
        (Some(Literal::Number(digits)), _) if digits == ONE_DIGITS => body.to_owned(),
        (Some(Literal::Number(_)), _) => "NULL".to_owned(),
        _ => format!("CASE WHEN {index} = 1 THEN {body} END"),
    }
}

/// Two arrays joined, NULL only when both are, as `array_cat` and `||` join them.
fn concatenated(left: &str, right: &str) -> String {
    format!(
        "(CASE WHEN {left} IS NOT NULL OR {right} IS NOT NULL THEN list_concat({left}, {right}) END)"
    )
}

/// `array_to_string`: the elements' text joined by `separator`, NULLs left out or written as `null`; a NULL separator makes NULL. DuckDB joins by a constant only, so for a separator column the text is folded from the first element, with the empty array's ''.
fn joined(list: &str, separator: &Emitted, null: Option<&Emitted>) -> Result<Emitted, Refusal> {
    let text = |value: &Emitted| match value.data_type {
        PostgresType::Null => Ok("NULL".to_owned()),
        data_type if data_type.is_text() || matches!(value.literal, Some(Literal::Text(_))) => {
            coerced(value, PostgresType::Text, "array_to_string")
        }
        _ => Err(refused(
            "array_to_string",
            format!(
                "PostgreSQL has no array_to_string with a {} separator",
                value.data_type.name()
            ),
        )),
    };
    let sep = text(separator)?;
    let items = match null {
        None => list.to_owned(),
        Some(null) => format!(
            "list_transform({list}, lambda v: coalesce(CAST(v AS VARCHAR), {}))",
            text(null)?
        ),
    };
    let sql = match separator.literal {
        Some(Literal::Text(_)) => format!("array_to_string({items}, {sep})"),
        _ => {
            let w = format!("CAST(list_filter({items}, lambda v: v IS NOT NULL) AS VARCHAR[])");
            format!(
                "CASE WHEN {sep} IS NOT NULL AND {list} IS NOT NULL THEN \
                 coalesce(list_reduce({w}[2:], lambda x, y: x || {sep} || y, {w}[1]), '') END"
            )
        }
    };
    Ok(typed(sql, PostgresType::Text))
}

/// `&&`, `@>` or `<@` of two arrays of one type; `None` when neither operand is an array.
pub(crate) fn array_operator(
    name: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let array = array_type(&[left, right])?;
    let kind = format!("operator {name}");
    let _rule = site.log.rule(ARRAY_RULE);
    if !(fits_array(left, array) && fits_array(right, array)) {
        return Some(Err(typed_refusal(
            name,
            format!(
                "PostgreSQL has no {name} of {} and {}",
                left.data_type.name(),
                right.data_type.name()
            ),
        )));
    }
    let sides =
        array_sql(left, array, &kind).and_then(|a| Ok((a, array_sql(right, array, &kind)?)));
    let (a, b) = match sides {
        Ok(sides) => sides,
        Err(refusal) => return Some(Err(refusal)),
    };
    let sql = match name {
        "&&" => format!("list_has_any({a}, {b})"),
        "@>" => contains(&a, &b),
        _ => contains(&b, &a),
    };
    Some(Ok(typed(sql, PostgresType::Boolean)))
}

/// The refusal of an array operator outside its rule's types, naming `@>` and `<@` by their array forms, which their spelling alone does not tell from the JSON ones.
fn typed_refusal(name: &str, reason: String) -> Refusal {
    match name {
        "@>" => outside_syntax(ARRAY_CONTAINS, reason),
        "<@" => outside_syntax(ARRAY_CONTAINED, reason),
        _ => outside(&format!("operator {name}"), reason),
    }
}

/// Whether `outer` holds every element of `inner`, which a NULL element never matches.
fn contains(outer: &str, inner: &str) -> String {
    format!(
        "(CASE WHEN list_position({inner}, NULL) IS NULL THEN list_has_all({outer}, {inner}) WHEN {outer} IS NOT NULL THEN false END)"
    )
}

/// `||` with an array operand: two arrays joined, or an element appended or prepended; `None` when neither operand is an array.
pub(crate) fn array_concat(
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let array = array_type(&[left, right])?;
    let _rule = site.log.rule(ARRAY_RULE);
    let call = match (left.data_type == array, right.data_type == array) {
        (true, _) if fits_array(right, array) => "array_cat",
        (_, true) if fits_array(left, array) => "array_cat",
        (true, false) => "array_append",
        _ => "array_prepend",
    };
    Some(
        array_call(call, &[left.clone(), right.clone()], array)
            .map_err(|refusal| outside_syntax(ARRAY_CONCAT, refusal.reason)),
    )
}

/// `array[index]`: an element, NULL outside the array, which DuckDB reads from the end for a negative index.
pub(crate) fn subscript(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "subscript", &["this", "index"])?;
    let value = expression(field(node, "this"), site)?;
    let index = expression(field(node, "index"), site)?;
    let Some(element) = value.data_type.element() else {
        return Err(outside(
            "subscript",
            format!("no rule subscripts a {}", value.data_type.name()),
        ));
    };
    let _rule = site.log.rule(ARRAY_RULE);
    let i = bound(&index, "subscript")?;
    let x = &value.sql;
    let sql = match (&index.literal, index.data_type) {
        (_, PostgresType::Null) | (Some(Literal::Number(_)), _) if !positive(&index) => {
            format!("CAST(NULL AS {})", element.duckdb_name())
        }
        (Some(Literal::Number(_)), _) => format!("{x}[{i}]"),
        _ => format!("(CASE WHEN {i} > 0 THEN {x}[{i}] END)"),
    };
    Ok(typed(sql, element))
}

/// `array[lower:upper]`, either bound left out: PostgreSQL clamps each bound to the array, where DuckDB reads a negative one from the end.
pub(crate) fn slice(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "array_slice", &["this", "start", "end"])?;
    let value = expression(field(node, "this"), site)?;
    if value.data_type.element().is_none() {
        return Err(outside(
            "array_slice",
            format!("no rule slices a {}", value.data_type.name()),
        ));
    }
    let _rule = site.log.rule(ARRAY_RULE);
    let mut nulls: Vec<String> = Vec::new();
    let mut bounds: Vec<String> = Vec::new();
    for end in [field(node, "start"), field(node, "end")] {
        if end.is_null() {
            bounds.push(String::new());
            continue;
        }
        let end = expression(end, site)?;
        let b = bound(&end, "array_slice")?;
        bounds.push(match &end.literal {
            Some(Literal::Number(digits)) if !digits.starts_with('-') => b,
            Some(Literal::Number(_)) => "0".to_owned(),
            _ => {
                nulls.push(format!("{b} IS NULL"));
                format!("greatest({b}, 0)")
            }
        });
    }
    let sliced = format!("{}[{}:{}]", value.sql, bounds[0], bounds[1]);
    let sql = match nulls.is_empty() {
        true => sliced,
        false => format!(
            "(CASE WHEN {} THEN NULL ELSE {sliced} END)",
            nulls.join(" OR ")
        ),
    };
    Ok(typed(sql, value.data_type))
}

/// Whether `value` is a literal integer above 0.
fn positive(value: &Emitted) -> bool {
    matches!(&value.literal, Some(Literal::Number(digits)) if !digits.starts_with('-') && !digits.trim_start_matches('0').is_empty())
}

/// A subscript's or a slice bound's SQL: an integer, as PostgreSQL takes one.
fn bound(value: &Emitted, kind: &str) -> Result<String, Refusal> {
    match value.data_type {
        PostgresType::Integer | PostgresType::SmallInt | PostgresType::Null => {
            Ok(value.sql.clone())
        }
        other => Err(outside(
            kind,
            format!("no rule converts a {} array subscript", other.name()),
        )),
    }
}

/// `ARRAY[...]` of integers or text, its elements resolved to one type as PostgreSQL resolves them.
pub(crate) fn constructor(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "array_func", &["expressions", "bracket_notation"])?;
    let items: Vec<Emitted> = list(node, "expressions")
        .iter()
        .map(|item| expression(item, site))
        .collect::<Result<_, _>>()?;
    let typed_items = items.iter().filter(|item| {
        item.data_type != PostgresType::Null && !matches!(item.literal, Some(Literal::Text(_)))
    });
    if typed_items.clone().count() > 0
        && typed_items
            .clone()
            .all(|item| item.data_type == PostgresType::SmallInt)
    {
        return Err(refused(
            "array_func",
            "no rule holds smallint[], whose elements PostgreSQL keeps as smallint".to_owned(),
        ));
    }
    let typed_items: Vec<PostgresType> = typed_items
        .map(|item| match item.data_type {
            PostgresType::SmallInt => PostgresType::Integer,
            PostgresType::Varchar | PostgresType::Name => PostgresType::Text,
            other => other,
        })
        .collect();
    let element = match typed_items.first() {
        Some(first) if typed_items.iter().all(|other| other == first) => *first,
        None if items
            .iter()
            .any(|item| matches!(item.literal, Some(Literal::Text(_)))) =>
        {
            PostgresType::Text
        }
        _ => {
            common_type("array_func", &items)?;
            return Err(refused(
                "array_func",
                "no rule types this array's elements as PostgreSQL does".to_owned(),
            ));
        }
    };
    if let Some(nested) = nested(node, &items, element) {
        let _rule = site.log.rule(ARRAY_RULE);
        return nested;
    }
    let Some(array) = element.array() else {
        return Err(refused(
            "array_func",
            format!("no rule holds an array of {}", element.name()),
        ));
    };
    let _rule = site.log.rule(ARRAY_RULE);
    let sql: Vec<String> = items
        .iter()
        .map(|item| element_sql(item, array, "array_func"))
        .collect::<Result<_, _>>()?;
    Ok(typed(format!("[{}]", sql.join(", ")), array))
}

/// An array as PostgreSQL writes it: `{...}`, NULL elements as `NULL`, a text element quoted when empty, spelled NULL, or holding a brace, quote, comma, backslash or space.
pub(crate) fn array_text(sql: &str, data_type: PostgresType) -> String {
    let item = element_text("v", data_type);
    format!("'{{' || array_to_string(list_transform({sql}, lambda v: {item}), ',') || '}}'")
}

/// An element `v` of an array of `data_type` as `array_out` writes it: `NULL` for NULL, a text element quoted when empty, spelled NULL, or holding a brace, quote, comma, backslash or space.
fn element_text(v: &str, data_type: PostgresType) -> String {
    match data_type {
        PostgresType::TextArray | PostgresType::NameArray | PostgresType::TextArrayText => format!(
            "CASE WHEN {v} IS NULL THEN 'NULL' \
             WHEN {v} = '' OR lower({v}) = 'null' OR regexp_matches({v}, '[{{}}\",\\\\ \\t\\n\\r\\x0B\\f]') \
             THEN '\"' || regexp_replace({v}, '([\"\\\\])', '\\\\\\1', 'g') || '\"' ELSE {v} END"
        ),
        _ => format!("coalesce(CAST({v} AS VARCHAR), 'NULL')"),
    }
}

/// Whether `character` makes `array_out` quote the element holding it.
fn array_special(character: char) -> bool {
    ARRAY_SPECIAL_CHARACTERS.contains(&character)
}

/// PostgreSQL's text of an array of labels, as `array_out` writes it: an element quoted when empty, when it spells NULL, or when it holds a brace, quote, comma, backslash or white space, with each quote and backslash escaped.
pub(crate) fn labels_text(labels: &[String]) -> String {
    let elements: Vec<String> = labels
        .iter()
        .map(|label| {
            let quoted = label.is_empty()
                || label.eq_ignore_ascii_case(NULL_ELEMENT)
                || label.chars().any(array_special);
            match quoted {
                true => format!("\"{}\"", label.replace('\\', "\\\\").replace('"', "\\\"")),
                false => label.clone(),
            }
        })
        .collect();
    format!("{{{}}}", elements.join(","))
}

/// `ARRAY[a, b, ...]` of one-dimensional `integer[]` or `text[]` arrays, held as PostgreSQL's text of the two-dimensional array: empty when every array is NULL or empty, raising as PostgreSQL does when only some are NULL or their lengths differ. A sub-array written as `ARRAY[...]` is never NULL and its length is known, which folds the checks away. `None` for an element type that is no such array.
fn nested(
    node: &serde_json::Map<String, Value>,
    items: &[Emitted],
    element: PostgresType,
) -> Option<Result<Emitted, Refusal>> {
    use PostgresType as T;
    let held = match element {
        T::IntegerArray => T::IntegerArrayText,
        T::TextArray => T::TextArrayText,
        _ => return None,
    };
    let built = || -> Result<Emitted, Refusal> {
        let subs: Vec<String> = items
            .iter()
            .map(|item| array_sql(item, element, "array_func"))
            .collect::<Result<_, _>>()?;
        let lengths: Vec<Option<usize>> = list(node, "expressions")
            .iter()
            .map(|item| match node_kind(item) {
                Some(("array_func", constructor)) => constructor
                    .get("expressions")
                    .and_then(Value::as_array)
                    .map(Vec::len),
                _ => None,
            })
            .collect();
        let raised = format!(
            "CAST(error({}) AS VARCHAR)",
            rejected(MATCHING_DIMENSIONS_ERROR)
        );
        let texts: Vec<String> = subs.iter().map(|sub| array_text(sub, element)).collect();
        let joined = format!("'{{' || {} || '}}'", texts.join(" || ',' || "));
        let sql = match lengths.iter().copied().collect::<Option<Vec<usize>>>() {
            Some(known) => match known.first() {
                Some(first) if known.iter().any(|length| length != first) => raised,
                Some(0) | None => "'{}'".to_owned(),
                Some(_) => joined,
            },
            None => {
                let first = &subs[0];
                let all_null: Vec<String> =
                    subs.iter().map(|sub| format!("{sub} IS NULL")).collect();
                let unmatched: Vec<String> = subs
                    .iter()
                    .map(|sub| format!("{sub} IS NULL"))
                    .chain(
                        subs[1..]
                            .iter()
                            .map(|sub| format!("len({sub}) <> len({first})")),
                    )
                    .collect();
                format!(
                    "(CASE WHEN {} THEN '{{}}' WHEN {} THEN {raised} WHEN len({first}) = 0 THEN '{{}}' ELSE {joined} END)",
                    all_null.join(" AND "),
                    unmatched.join(" OR ")
                )
            }
        };
        Ok(typed(sql, held))
    };
    Some(built())
}

/// `array_fill(value, dimensions)`: an `integer[]` or `text[]` of the dimensions, each element `value`, held as PostgreSQL's text of it. Dimensions known at convert time fold PostgreSQL's checks; others are checked as PostgreSQL checks them, in its order.
fn array_fill(args: &[Emitted]) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let name = "array_fill";
    let [value, dimensions] = args else {
        return Err(refused_function(
            name,
            "no rule converts array_fill with lower bounds".to_owned(),
        ));
    };
    let (held, array) = match value.data_type {
        T::Integer => (T::IntegerArrayText, T::IntegerArray),
        T::Text => (T::TextArrayText, T::TextArray),
        T::Null => {
            return Err(outside_function(
                name,
                "PostgreSQL cannot choose the element type of an untyped NULL".to_owned(),
            ));
        }
        _ if matches!(value.literal, Some(Literal::Text(_))) => {
            return Err(outside_function(
                name,
                "PostgreSQL cannot choose the element type of an untyped string".to_owned(),
            ));
        }
        other => {
            return Err(refused_function(
                name,
                format!("no rule holds an array of {}", other.name()),
            ));
        }
    };
    if !fits_array(dimensions, T::IntegerArray) {
        return Err(outside_function(
            name,
            format!(
                "PostgreSQL has no array_fill of {} dimensions",
                dimensions.data_type.name()
            ),
        ));
    }
    let element = match &value.literal {
        Some(Literal::Number(digits)) => quoted_text(digits),
        Some(Literal::Text(text)) => {
            let written = labels_text(std::slice::from_ref(text));
            quoted_text(&written[1..written.len() - 1])
        }
        _ => element_text(&value.sql, array),
    };
    let raise = |message: &str| {
        typed(
            format!("CAST(error({}) AS VARCHAR)", rejected(message)),
            held,
        )
    };
    let written =
        match (&dimensions.literal, dimensions.data_type) {
            (_, T::Null) => Some(None),
            (Some(Literal::Text(text)), _) => Some(Some(array_items(text).ok_or_else(|| {
                refused_function(name, "no rule reads these dimensions".to_owned())
            })?)),
            _ => None,
        };
    if let Some(written) = written {
        let Some(items) = written else {
            return Ok(raise(NULL_DIMENSIONS_ERROR));
        };
        let Some(counts) = items
            .iter()
            .map(|item| item.as_deref().map(dimension))
            .collect::<Option<Result<Vec<i64>, _>>>()
        else {
            return Ok(raise(NULL_DIMENSION_ERROR));
        };
        let counts = counts
            .map_err(|_| refused_function(name, "no rule reads these dimensions".to_owned()))?;
        if counts.len() > MAX_ARRAY_DIMENSIONS
            || counts.iter().any(|count| *count < 0)
            || counts
                .iter()
                .try_fold(1_i64, |size, count| size.checked_mul(*count))
                .is_none_or(|size| size > MAX_ARRAY_SIZE)
        {
            return Err(refused_function(
                name,
                "no rule raises PostgreSQL's array limits".to_owned(),
            ));
        }
        if counts.is_empty() || counts.contains(&0) {
            return Ok(typed("'{}'".to_owned(), held));
        }
        let mut text = element;
        for count in counts.iter().rev() {
            text = format!("'{{' || left(repeat({text} || ',', {count}), -1) || '}}'");
        }
        return Ok(typed(format!("({text})"), held));
    }
    let d = &dimensions.sql;
    Ok(typed(
        format!(
            "(CASE WHEN {d} IS NULL THEN CAST(error({}) AS VARCHAR) \
             WHEN list_contains(list_transform({d}, lambda n: n IS NULL), TRUE) THEN CAST(error({}) AS VARCHAR) \
             WHEN len({d}) > {MAX_ARRAY_DIMENSIONS} OR list_min({d}) < 0 \
             OR list_product(list_transform({d}, lambda n: CAST(n AS DOUBLE))) > {MAX_ARRAY_SIZE} \
             THEN CAST(error({}) AS VARCHAR) \
             WHEN len({d}) = 0 OR list_contains({d}, 0) THEN '{{}}' \
             ELSE list_reduce(list_reverse({d}), lambda text, n: '{{' || left(repeat(text || ',', n), -1) || '}}', {element}) END)",
            rejected(NULL_DIMENSIONS_ERROR),
            rejected(NULL_DIMENSION_ERROR),
            quoted_text(ARRAY_LIMIT_ERROR),
        ),
        held,
    ))
}

/// One dimension of `array_fill`'s written dimensions, read as `array_in` reads an integer element, blanks around it.
fn dimension(count: &str) -> Result<i64, std::num::ParseIntError> {
    count.trim().parse::<i64>()
}

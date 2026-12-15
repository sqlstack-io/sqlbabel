//! DuckDB's list functions and operators, written with BigQuery's array functions or an `UNNEST` of the list.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::casts::converted;
use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::list_aggregates::list_aggregate;
use crate::duckdb::conversion::_helpers::expressions::list_texts::list_text_function;
use crate::duckdb::conversion::_helpers::expressions::lists::{
    Bounds, Rows, array_slice, element_at, emptied, end_element, following, list_element,
    list_type, listed, never, never_null, sliced_list, unless_null,
};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::strings::{
    integer, is_null, known_integer, known_text,
};
use crate::duckdb::conversion::_helpers::expressions::text::arity;
use crate::duckdb::conversion::_helpers::expressions::vectors::vector_function;
use crate::duckdb::conversion::_helpers::queries::table_functions::integer_series;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, list as items, node_kind, outside_function, refused_function, understood,
};
use crate::duckdb::conversion::constants::{
    FUNCTION_KIND, GENERATE_ARRAY_LIMIT, INT64_RAISE_DIVERGENCE, LIST_ANY_ORDER,
    LIST_HASH_ORDER_REASON, LIST_RULE, LIST_SIZE_DIVERGENCE, MAX_VECTOR_SIZE, NULL_MASK_ERROR,
    REPEAT_FOLD_LIMIT, RESIZE_NEGATIVE_ERROR,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// Functions of a list that share a name with a text function, converted here only when their first argument is a list.
const SHARED_NAMES: &[&str] = &[
    "length",
    "len",
    "contains",
    "concat",
    "repeat",
    "array_extract",
    "array_slice",
    "list_slice",
];

/// Shared names converted here when any argument, not only the first, is a list.
const JOINS_ANY: &[&str] = &["concat"];

/// Functions whose value no order of their list's elements changes, so they take `list_distinct`'s list as BigQuery orders it.
const ORDER_BLIND: &[&str] = &[
    "list_sort",
    "array_sort",
    "list_reverse_sort",
    "array_reverse_sort",
    "length",
    "len",
    "array_length",
    "list_unique",
    "array_unique",
    "contains",
    "list_contains",
    "list_has",
    "array_contains",
    "array_has",
    "list_has_any",
    "array_has_any",
    "list_has_all",
    "array_has_all",
];

/// Read the length without generating positions. Restrict this to two column arguments so no fill is skipped or size expression duplicated.
pub(crate) fn sequence_length(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let [arg] = args else { return None };
    if !matches!(name, "length" | "len" | "array_length") {
        return None;
    }
    let inner = arg.get(FUNCTION_KIND)?;
    let name = inner.get("name")?.as_str()?.to_ascii_lowercase();
    let repeat = match name.as_str() {
        "repeat" => true,
        "list_resize" | "array_resize" => false,
        _ => return None,
    };
    let Ok(inner) = understood(inner, FUNCTION_KIND, &["name", "args", "set_quantifier"]) else {
        return None;
    };
    let [list, size] = items(inner, "args") else {
        return None;
    };
    if !matches!(field(inner, "set_quantifier").as_str(), None | Some("none"))
        || list.get("column").is_none()
        || size.get("column").is_none()
    {
        return None;
    }
    if site.outputs || !site.scope.bound.is_empty() || !site.scope.sources.is_empty() {
        return None;
    }
    let (Ok(list), Ok(size)) = (expression(list, site), expression(size, site)) else {
        return None;
    };
    if !matches!(list.data_type, DuckdbType::List(_)) {
        return None;
    }
    let bound = |value: &Emitted| {
        site.scope
            .sequence_bounds
            .iter()
            .find_map(|(column, n)| (column == &value.sql).then_some(*n))
    };
    let width = if repeat { bound(&list)? } else { 1 };
    if bound(&size)?.checked_mul(width)? > MAX_VECTOR_SIZE {
        return None;
    }
    let converted = || {
        let size = integer(&name, &size, 64)?;
        let _rule = site.log.rule(LIST_RULE);
        let n = size.operand();
        let sql = if repeat {
            format!("ARRAY_LENGTH({}) * GREATEST({n}, 0)", list.sql)
        } else {
            format!(
                "CASE WHEN {n} < 0 THEN ERROR({}) WHEN {} IS NULL THEN NULL ELSE IFNULL({n}, 0) END",
                string_literal(RESIZE_NEGATIVE_ERROR),
                list.operand()
            )
        };
        Ok(computed(sql, DuckdbType::BIGINT, false))
    };
    Some(converted())
}

/// `name(list_distinct(list), ...)` of the unconverted argument nodes `args`, where `name` reads no order; `None` for any other call.
pub(crate) fn distinct_within(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let (first, rest) = args.split_first()?;
    let Some((FUNCTION_KIND, inner)) = node_kind(first) else {
        return None;
    };
    let inner_name = inner.get("name")?.as_str()?.to_ascii_lowercase();
    if !ORDER_BLIND.contains(&name)
        || !matches!(
            inner_name.as_str(),
            "list_distinct" | "array_distinct" | "list_intersect" | "array_intersect"
        )
    {
        return None;
    }
    let converted = || -> Result<Emitted, Refusal> {
        let inner = understood(inner, FUNCTION_KIND, &["name", "args", "set_quantifier"])?;
        if !matches!(field(inner, "set_quantifier").as_str(), None | Some("none")) {
            return Err(refused_function(
                &inner_name,
                "no rule converts DISTINCT in a call".to_owned(),
            ));
        }
        let list = match items(inner, "args") {
            [list] if inner_name.ends_with("distinct") => {
                distinct(&inner_name, &expression(list, site)?, site)?
            }
            [left, right] if inner_name.ends_with("intersect") => intersected(
                &inner_name,
                &expression(left, site)?,
                &expression(right, site)?,
                site,
            )?,
            args => return Err(arity(&inner_name, args.len())),
        };
        let mut args = vec![list];
        for arg in rest {
            args.push(expression(arg, site)?);
        }
        list_function(name, &args, site).unwrap_or_else(|| {
            Err(refused_function(
                name,
                format!("no rule converts {name} of a list"),
            ))
        })
    };
    Some(converted())
}

/// `list_intersect(left, right)`, in an order only an order-blind caller may read: each value of `left` but NULL that `right` holds, once.
fn intersected(
    name: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let element = common(name, list_element(name, left)?, list_element(name, right)?)?;
    let _rule = site.log.rule(LIST_RULE);
    let data_type = list_type(name, element)?;
    if is_null(left) {
        return Ok(constant(Constant::Null, data_type));
    }
    if is_null(right) {
        return Ok(unless_null(
            &[left],
            constant(Constant::List(Vec::new()), data_type),
            site,
        ));
    }
    let (e, f) = (site.scope.fresh("e"), site.scope.fresh("f"));
    let sql = format!(
        "ARRAY(SELECT DISTINCT {e} FROM UNNEST({}) AS {e} WHERE {e} IS NOT NULL AND EXISTS(SELECT 1 FROM UNNEST({}) AS {f} WHERE {}))",
        left.sql,
        right.sql,
        joined_equal(&e, &f, element)
    );
    Ok(unless_null(
        &[left],
        never(computed(sql, data_type, true)),
        site,
    ))
}

/// `list_distinct(list)`, in an order only an order-blind caller may read: each value but NULL once.
fn distinct(name: &str, list: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    list_element(name, list)?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) {
        return Ok(list.clone());
    }
    let e = site.scope.fresh("e");
    let sql = format!(
        "ARRAY(SELECT DISTINCT {e} FROM UNNEST({}) AS {e} WHERE {e} IS NOT NULL)",
        list.sql
    );
    Ok(unless_null(
        &[list],
        never(computed(sql, list.data_type, true)),
        site,
    ))
}

/// The list function `name` of converted arguments; `None` where no list rule takes the name.
pub(crate) fn list_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let first_list = args
        .first()
        .is_some_and(|first| matches!(first.data_type, DuckdbType::List(_)));
    let any_list = args
        .iter()
        .any(|arg| matches!(arg.data_type, DuckdbType::List(_)));
    if SHARED_NAMES.contains(&name) && !first_list && !(any_list && JOINS_ANY.contains(&name)) {
        return None;
    }
    if let Some(converted) = list_text_function(name, args, site) {
        return Some(converted);
    }
    if let Some(converted) = list_aggregate(name, args, site) {
        return Some(converted);
    }
    if let Some(converted) = vector_function(name, args, site) {
        return Some(converted);
    }
    let converted = match (name, args) {
        ("list_zip", [left, right]) => zipped(left, right, false, site),
        ("list_zip", [left, right, flag]) => match flag.constant {
            Some(Constant::Bool(truncate)) => zipped(left, right, truncate, site),
            _ => Err(refused_function(
                name,
                "only a constant boolean truncate flag is supported".to_owned(),
            )),
        },
        ("list_value" | "list_pack" | "unpivot_list", args) => listed(name, args, site),
        ("array_value", [_, ..]) => listed(name, args, site).map(|list| match list.data_type {
            DuckdbType::List(element) => Emitted {
                data_type: DuckdbType::Array {
                    element,
                    size: args.len() as u32,
                },
                ..list
            },
            _ => list,
        }),
        ("length" | "len" | "array_length", [list]) => length(name, list, site),
        ("list_extract" | "list_element" | "array_extract", [list, index]) => {
            element_at(name, list, index, site)
        }
        ("list_first" | "list_last" | "list_any_value", [list]) => end_element(name, list, site),
        ("array_pop_back", [list]) => popped(name, list, (0, -2), site),
        ("array_pop_front", [list]) => popped(name, list, (1, -1), site),
        ("list_append" | "array_append" | "array_push_back", [list, value]) => {
            appended(name, (list, value), false, site)
        }
        ("array_push_front", [list, value]) | ("list_prepend" | "array_prepend", [value, list]) => {
            appended(name, (list, value), true, site)
        }
        ("list_concat" | "list_cat" | "array_concat" | "array_cat" | "concat", args) => {
            concatenated_lists(name, args, site)
        }
        ("||", [left, right]) => joined(left, right, site),
        (
            "contains" | "list_contains" | "list_has" | "array_contains" | "array_has",
            [list, value],
        ) => contains(name, list, value, site),
        ("list_position" | "list_indexof" | "array_position" | "array_indexof", [list, value]) => {
            position(name, list, value, site)
        }
        ("list_has_any" | "array_has_any" | "&&", [left, right]) => {
            overlap(name, (left, right), true, site)
        }
        ("list_has_all" | "array_has_all" | "@>", [left, right]) => {
            overlap(name, (left, right), false, site)
        }
        ("<@", [left, right]) => overlap(name, (right, left), false, site),
        ("list_reverse" | "array_reverse", [list]) => reversed(name, list, site),
        ("list_sort" | "array_sort", [list, rest @ ..]) => sorted(name, (list, rest), false, site),
        ("list_reverse_sort" | "array_reverse_sort", [list, rest @ ..]) => {
            sorted(name, (list, rest), true, site)
        }
        ("list_grade_up" | "array_grade_up" | "grade_up", [list, rest @ ..]) => {
            graded(name, list, rest, site)
        }
        ("list_unique" | "array_unique", [list]) => unique(name, list, site),
        ("list_distinct" | "array_distinct", [list]) if site.options.list_any_order => {
            site.log.divergence(LIST_ANY_ORDER, name);
            distinct(name, list, site)
        }
        ("list_intersect" | "array_intersect", [left, right]) if site.options.list_any_order => {
            site.log.divergence(LIST_ANY_ORDER, name);
            intersected(name, left, right, site)
        }
        ("list_distinct" | "array_distinct", [_])
        | ("list_intersect" | "array_intersect", [_, _]) => {
            Err(refused_function(name, LIST_HASH_ORDER_REASON.to_owned()))
        }
        ("list_select" | "array_select", [list, indexes]) => selected(name, list, indexes, site),
        ("list_where" | "array_where", [list, mask]) => masked(name, list, mask, site),
        ("list_resize" | "array_resize", [list, size, rest @ ..]) => {
            resized(name, list, (size, rest.first()), site)
        }
        ("repeat", [list, count]) => repeated(name, list, count, site),
        ("generate_series", [_, ..]) => series(name, args, true, site),
        ("range", [_, ..]) => series(name, args, false, site),
        ("list_slice" | "array_slice", [list, start, end, rest @ ..]) if rest.len() <= 1 => {
            let bounds = Bounds {
                start: Some(start.clone()),
                end: Some(end.clone()),
                step: rest.first().cloned(),
            };
            sliced_list(name, list.clone(), bounds, site)
        }
        (
            "list_first" | "list_last" | "list_any_value" | "list_reverse" | "array_reverse"
            | "list_unique" | "array_unique" | "array_pop_back" | "array_pop_front",
            args,
        ) => Err(arity(name, args.len())),
        _ => return None,
    };
    Some(converted)
}

/// Drive offsets from the longer list (shorter when truncating); a NULL list contributes no positions.
fn zipped(
    left: &Emitted,
    right: &Emitted,
    truncate: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (DuckdbType::List(a), DuckdbType::List(b)) = (left.data_type, right.data_type) else {
        return Err(refused_function(
            "list_zip",
            "expected two lists".to_owned(),
        ));
    };
    let _rule = site.log.rule(LIST_RULE);
    let rows = Rows::at(site);
    let o = &rows.position;
    let pair = format!(
        "({}[SAFE_OFFSET({o})], {}[SAFE_OFFSET({o})])",
        left.operand(),
        right.operand()
    );
    let data_type = DuckdbType::Pairs(a, b);
    let comparison = if truncate { "<=" } else { ">=" };
    let sql = format!(
        "IF(IFNULL(ARRAY_LENGTH({}), 0) {comparison} IFNULL(ARRAY_LENGTH({}), 0), {}, {})",
        left.sql,
        right.sql,
        rows.array(left, &pair, "", data_type).sql,
        rows.array(right, &pair, "", data_type).sql
    );
    Ok(never(computed(sql, data_type, true)))
}

/// `length(list)`: its number of elements, NULLs among them.
fn length(name: &str, list: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    list_element(name, list)?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) {
        return Ok(constant(Constant::Null, DuckdbType::BIGINT));
    }
    if let Some(Constant::List(items)) = &list.constant {
        return Ok(constant(
            Constant::Int(items.len() as i128),
            DuckdbType::BIGINT,
        ));
    }
    Ok(computed(
        format!("ARRAY_LENGTH({})", list.sql),
        DuckdbType::BIGINT,
        true,
    ))
}

/// `generate_series` and `range` of integers as a list, `generate_series` ending at its end (`inclusive`) and `range` before it. A series of constants folds as the table functions fold theirs; any other is `GENERATE_ARRAY`, NULL where an argument is NULL as in DuckDB, which raises past 1,048,576 values where DuckDB builds longer lists. The step is absent or a constant, as DuckDB returns an empty list for a step of 0 where BigQuery raises. `range` ends one step's sign before a constant end when converting, and before a computed one when the query runs, which BigQuery raises on past INT64.
fn series(
    name: &str,
    args: &[Emitted],
    inclusive: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let args: Vec<Emitted> = args
        .iter()
        .map(|arg| integer(name, arg, 64))
        .collect::<Result<_, _>>()?;
    let _rule = site.log.rule(LIST_RULE);
    let data_type = list_type(name, DuckdbType::BIGINT)?;
    if args.iter().any(is_null) {
        return Ok(constant(Constant::Null, data_type));
    }
    let (start, stop, step) = match args.as_slice() {
        [stop] => (None, stop, 1),
        [start, stop] => (Some(start), stop, 1),
        [start, stop, step] => (
            Some(start),
            stop,
            known_integer(step).ok_or_else(|| {
                refused_function(
                    name,
                    format!(
                        "no rule converts {name} with a step known only when the query runs: DuckDB returns an empty list for a step of 0, where BigQuery raises"
                    ),
                )
            })?,
        ),
        _ => return Err(arity(name, args.len())),
    };
    let operands: Vec<&Emitted> = args.iter().collect();
    let empty = unless_null(
        &operands,
        never(computed("ARRAY<INT64>[]".to_owned(), data_type, true)),
        site,
    );
    if step == 0 {
        return Ok(empty);
    }
    if args.iter().all(|arg| arg.constant.is_some()) {
        let sql = integer_series(name, &args, inclusive)?;
        return Ok(never(computed(sql, data_type, true)));
    }
    let last = match (inclusive, known_integer(stop)) {
        (true, _) => stop.sql.clone(),
        (false, Some(end)) => match i64::try_from(end - step.signum()) {
            Ok(last) => last.to_string(),
            Err(_) => return Ok(empty),
        },
        (false, None) => {
            site.log.divergence(INT64_RAISE_DIVERGENCE, name);
            let sign = if step > 0 { '-' } else { '+' };
            format!("{} {sign} 1", stop.operand())
        }
    };
    site.log.divergence(LIST_SIZE_DIVERGENCE, name);
    let start = start.map_or_else(|| "0".to_owned(), |start| start.sql.clone());
    let sql = match step {
        1 => format!("GENERATE_ARRAY({start}, {last})"),
        _ => format!("GENERATE_ARRAY({start}, {last}, {step})"),
    };
    Ok(following(computed(sql, data_type, true), &operands, site))
}

/// `array_pop_back` and `array_pop_front`: the list without its last or first element, as ARRAY_SLICE of the offsets `range`.
fn popped(
    name: &str,
    list: &Emitted,
    (start, end): (i128, i128),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    list_element(name, list)?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) {
        return Ok(list.clone());
    }
    Ok(following(array_slice(list, start, end), &[list], site))
}

/// `list_append`, `list_prepend` and their aliases: `value` added at the end, or the front when `front`; a NULL list reads as empty.
fn appended(
    name: &str,
    (list, value): (&Emitted, &Emitted),
    front: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let element = list_element(name, list)?;
    let _rule = site.log.rule(LIST_RULE);
    let joined = common(name, element, value.data_type)?;
    let data_type = list_type(name, joined)?;
    let item = match is_null(value) {
        true => constant(Constant::Null, joined).sql,
        false => value.sql.clone(),
    };
    let base = or_empty(list, data_type, site);
    let sql = match front {
        true => format!("ARRAY_CONCAT([{item}], {base})"),
        false => format!("ARRAY_CONCAT({base}, [{item}])"),
    };
    Ok(never(computed(sql, data_type, true)))
}

/// `list_concat`, `concat` of lists and their aliases: the lists joined in order, a NULL one read as empty, so never NULL.
fn concatenated_lists(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(LIST_RULE);
    let mut element = DuckdbType::Null;
    for arg in args {
        let of = match arg.data_type {
            DuckdbType::Null => DuckdbType::Null,
            _ => list_element(name, arg)?,
        };
        element = common(name, element, of)?;
    }
    let data_type = list_type(name, element)?;
    let lists: Vec<String> = args
        .iter()
        .filter(|arg| !is_null(arg))
        .map(|arg| or_empty(arg, data_type, site))
        .collect();
    Ok(match lists.as_slice() {
        [] => constant(Constant::List(Vec::new()), data_type),
        [one] if args.len() == 1 => never(computed(one.clone(), data_type, true)),
        lists => never(computed(
            format!("ARRAY_CONCAT({})", lists.join(", ")),
            data_type,
            true,
        )),
    })
}

/// `left || right` of lists: NULL where either is.
fn joined(left: &Emitted, right: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(LIST_RULE);
    let element_of_side = |side: &Emitted| match side.data_type {
        DuckdbType::Null => Ok(DuckdbType::Null),
        _ => list_element("||", side),
    };
    let element = common("||", element_of_side(left)?, element_of_side(right)?)?;
    let data_type = list_type("||", element)?;
    if is_null(left) || is_null(right) {
        return Ok(constant(Constant::Null, data_type));
    }
    let sql = computed(
        format!("{} || {}", left.operand(), right.operand()),
        data_type,
        false,
    );
    Ok(match never_null(left, site) && never_null(right, site) {
        true => never(sql),
        false => sql,
    })
}

/// `contains(list, value)` and its aliases: whether an element equals `value`, NULL elements never doing so; NULL where either is.
fn contains(
    name: &str,
    list: &Emitted,
    value: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let element = list_element(name, list)?;
    equatable(name, common(name, element, value.data_type)?)?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) || is_null(value) {
        return Ok(constant(Constant::Null, DuckdbType::Boolean));
    }
    let rows = Rows::at(site);
    let test = equal(&rows.element, &value.operand(), element);
    let sql = format!(
        "EXISTS(SELECT 1 FROM UNNEST({}) AS {} WHERE {test})",
        list.sql, rows.element
    );
    Ok(unless_null(
        &[list, value],
        computed(sql, DuckdbType::Boolean, true),
        site,
    ))
}

/// `list_position(list, value)`: the 1-based position of the first element equal to `value`, a NULL `value` finding a NULL element; NULL where none is.
fn position(
    name: &str,
    list: &Emitted,
    value: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let element = list_element(name, list)?;
    equatable(name, common(name, element, value.data_type)?)?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) {
        return Ok(constant(Constant::Null, DuckdbType::INTEGER));
    }
    let rows = Rows::at(site);
    let test = match is_null(value) {
        true => format!("{} IS NULL", rows.element),
        false => format!("{} IS NOT DISTINCT FROM {}", rows.element, value.operand()),
    };
    Ok(computed(
        format!(
            "(SELECT MIN({o}) + 1 {} WHERE {test})",
            rows.from(list),
            o = rows.position
        ),
        DuckdbType::INTEGER,
        true,
    ))
}

/// `list_has_any(left, right)` when `any`, else `list_has_all(left, right)`: whether some, or every, element of `right` but NULL equals one of `left`; NULL where either list is.
fn overlap(
    name: &str,
    (left, right): (&Emitted, &Emitted),
    any: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let element = common(name, list_element(name, left)?, list_element(name, right)?)?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(left) || is_null(right) {
        return Ok(constant(Constant::Null, DuckdbType::Boolean));
    }
    let (e, f) = (site.scope.fresh("e"), site.scope.fresh("f"));
    let found = format!(
        "EXISTS(SELECT 1 FROM UNNEST({}) AS {e} WHERE {})",
        left.sql,
        joined_equal(&e, &f, element)
    );
    let (exists, found) = match any {
        true => ("EXISTS", found),
        false => ("NOT EXISTS", format!("NOT {found}")),
    };
    let sql = format!(
        "{exists}(SELECT 1 FROM UNNEST({}) AS {f} WHERE {f} IS NOT NULL AND {found})",
        right.sql
    );
    Ok(unless_null(
        &[left, right],
        computed(sql, DuckdbType::Boolean, any),
        site,
    ))
}

/// `list_reverse(list)`: its elements in reverse order.
fn reversed(name: &str, list: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    list_element(name, list)?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) {
        return Ok(list.clone());
    }
    let sql = format!("ARRAY_REVERSE({})", list.sql);
    Ok(following(
        computed(sql, list.data_type, true),
        &[list],
        site,
    ))
}

/// The direction and NULL placement a sort's known text arguments name: `(descending, nulls_first)`.
fn sort_order(
    name: &str,
    args: &[&Emitted],
    descending: Option<bool>,
) -> Result<(bool, bool), Refusal> {
    let mut words = Vec::with_capacity(args.len());
    for arg in args {
        let Some(text) = known_text(arg) else {
            return Err(refused_function(
                name,
                format!("no rule converts {name} with an order known only when it runs"),
            ));
        };
        words.push(text.trim().to_ascii_uppercase());
    }
    let mut texts = words.into_iter();
    let descending = match descending {
        Some(descending) => descending,
        None => match texts.next().as_deref() {
            None | Some("ASC") => false,
            Some("DESC") => true,
            Some(other) => return Err(order_word(name, other)),
        },
    };
    let nulls_first = match texts.next().as_deref() {
        None | Some("NULLS LAST") => false,
        Some("NULLS FIRST") => true,
        Some(other) => return Err(order_word(name, other)),
    };
    match texts.next() {
        None => Ok((descending, nulls_first)),
        Some(_) => Err(arity(name, args.len() + 1)),
    }
}

fn order_word(name: &str, word: &str) -> Refusal {
    refused_function(name, format!("DuckDB's {name} takes no order '{word}'"))
}

/// The `ORDER BY` keys sorting elements `e` of `element` as DuckDB sorts them: NaN above every other DOUBLE.
fn sort_keys(e: &str, element: DuckdbType, (descending, nulls_first): (bool, bool)) -> String {
    let direction = match descending {
        true => " DESC",
        false => "",
    };
    let nulls = match nulls_first {
        true => " NULLS FIRST",
        false => " NULLS LAST",
    };
    match element {
        DuckdbType::Double => format!("IS_NAN({e}){direction}{nulls}, {e}{direction}{nulls}"),
        _ => format!("{e}{direction}{nulls}"),
    }
}

/// `list_sort(list[, order[, nulls]])` and `list_reverse_sort(list[, nulls])`: NULLs last unless asked first.
fn sorted(
    name: &str,
    (list, rest): (&Emitted, &[Emitted]),
    reverse: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let element = list_element(name, list)?;
    let order = sort_order(
        name,
        &rest.iter().collect::<Vec<_>>(),
        reverse.then_some(true),
    )?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) {
        return Ok(list.clone());
    }
    let rows = Rows::at(site);
    let sql = format!(
        "ARRAY(SELECT {e} FROM UNNEST({}) AS {e} ORDER BY {})",
        list.sql,
        sort_keys(&rows.element, element, order),
        e = rows.element
    );
    Ok(unless_null(
        &[list],
        never(computed(sql, list.data_type, true)),
        site,
    ))
}

/// `list_grade_up(list[, order[, nulls]])`: the 1-based positions of the elements in sorted order, ties in list order.
fn graded(
    name: &str,
    list: &Emitted,
    rest: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let element = list_element(name, list)?;
    let order = sort_order(name, &rest.iter().collect::<Vec<_>>(), None)?;
    let _rule = site.log.rule(LIST_RULE);
    let data_type = DuckdbType::list_of(DuckdbType::BIGINT);
    if is_null(list) {
        return Ok(constant(Constant::Null, data_type));
    }
    let rows = Rows::at(site);
    let sql = format!(
        "ARRAY(SELECT {o} + 1 {} ORDER BY {}, {o})",
        rows.from(list),
        sort_keys(&rows.element, element, order),
        o = rows.position
    );
    Ok(unless_null(
        &[list],
        never(computed(sql, data_type, true)),
        site,
    ))
}

/// `list_unique(list)`: the number of distinct elements but NULL, a NaN equal to every NaN and -0 to 0.
fn unique(name: &str, list: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    list_element(name, list)?;
    let _rule = site.log.rule(LIST_RULE);
    let data_type = DuckdbType::Unsigned { bits: 64 };
    if is_null(list) {
        return Ok(constant(Constant::Null, data_type));
    }
    let rows = Rows::at(site);
    let sql = format!(
        "(SELECT COUNT(DISTINCT {e}) FROM UNNEST({}) AS {e})",
        list.sql,
        e = rows.element
    );
    Ok(unless_null(&[list], computed(sql, data_type, true), site))
}

/// `list_select(list, indexes)`: the element at each 1-based index, NULL outside the list; DuckDB raises on a NULL index.
fn selected(
    name: &str,
    list: &Emitted,
    indexes: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    list_element(name, list)?;
    if !list_element(name, indexes)?.is_integer() {
        return Err(outside_function(
            name,
            format!(
                "no rule converts {name} with {} indexes",
                indexes.data_type.name()
            ),
        ));
    }
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) || is_null(indexes) {
        return Ok(constant(Constant::Null, list.data_type));
    }
    let rows = Rows::at(site);
    let i = rows.element.clone();
    let pick = format!(
        "IF({i} IS NULL, ERROR({}), {}[SAFE_ORDINAL({i})])",
        string_literal(NULL_MASK_ERROR),
        list.operand()
    );
    Ok(unless_null(
        &[list, indexes],
        rows.array(indexes, &pick, "", list.data_type),
        site,
    ))
}

/// `list_where(list, mask)`: the elements whose mask entry is true, a mask past the list giving NULL; DuckDB raises on a NULL entry.
fn masked(name: &str, list: &Emitted, mask: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    list_element(name, list)?;
    if list_element(name, mask)? != DuckdbType::Boolean {
        return Err(outside_function(
            name,
            format!(
                "no rule converts {name} with a {} mask",
                mask.data_type.name()
            ),
        ));
    }
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) || is_null(mask) {
        return Ok(constant(Constant::Null, list.data_type));
    }
    let rows = Rows::at(site);
    let (m, o) = (&rows.element, &rows.position);
    let pick = format!("{}[SAFE_OFFSET({o})]", list.operand());
    let keep = format!(
        " WHERE IF({m} IS NULL, ERROR({}), {m})",
        string_literal(NULL_MASK_ERROR)
    );
    Ok(unless_null(
        &[list, mask],
        rows.array(mask, &pick, &keep, list.data_type),
        site,
    ))
}

/// `list_resize(list, size[, fill])`: the first `size` elements, `fill` or NULL past the list; a NULL size gives an empty list.
fn resized(
    name: &str,
    list: &Emitted,
    (size, fill): (&Emitted, Option<&Emitted>),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let element = list_element(name, list)?;
    let size = integer(name, size, 64)?;
    if let Some(fill) = fill {
        common(name, element, fill.data_type)?;
    }
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) {
        return Ok(list.clone());
    }
    if is_null(&size) {
        return Ok(emptied(list, site));
    }
    let n = match known_integer(&size) {
        Some(n) if n < 0 => {
            return Err(refused_function(
                name,
                "DuckDB raises on a negative size".to_owned(),
            ));
        }
        Some(0) => return Ok(emptied(list, site)),
        Some(n) => {
            past_generate_limit(n, name, site);
            (n - 1).to_string()
        }
        None => {
            site.log.divergence(LIST_SIZE_DIVERGENCE, name);
            format!(
                "IF({s} < 0, ERROR({}), {s} - 1)",
                string_literal(RESIZE_NEGATIVE_ERROR),
                s = size.operand()
            )
        }
    };
    let o = site.scope.fresh("o");
    let x = list.operand();
    let pick = match fill.filter(|fill| !is_null(fill)) {
        None => format!("{x}[SAFE_OFFSET({o})]"),
        Some(fill) => format!(
            "IF({o} < ARRAY_LENGTH({}), {x}[OFFSET({o})], {})",
            list.sql, fill.sql
        ),
    };
    let sql =
        format!("ARRAY(SELECT {pick} FROM UNNEST(GENERATE_ARRAY(0, {n})) AS {o} ORDER BY {o})");
    Ok(unless_null(
        &[list],
        never(computed(sql, list.data_type, true)),
        site,
    ))
}

/// `repeat(list, count)`: the list `count` times over, empty for a count below 1.
fn repeated(
    name: &str,
    list: &Emitted,
    count: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    list_element(name, list)?;
    let count = integer(name, count, 64)?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) || is_null(&count) {
        return Ok(constant(Constant::Null, list.data_type));
    }
    match known_integer(&count) {
        Some(count) if count < 1 => return Ok(emptied(list, site)),
        Some(1) => return Ok(list.clone()),
        Some(count) if count <= REPEAT_FOLD_LIMIT => {
            let copies = vec![list.sql.as_str(); count as usize].join(", ");
            let sql = format!("ARRAY_CONCAT({copies})");
            return Ok(following(
                computed(sql, list.data_type, true),
                &[list],
                site,
            ));
        }
        Some(count) => past_generate_limit(count, name, site),
        None => site.log.divergence(LIST_SIZE_DIVERGENCE, name),
    }
    let rows = Rows::at(site);
    let r = site.scope.fresh("r");
    let sql = format!(
        "ARRAY(SELECT {e} FROM UNNEST(GENERATE_ARRAY(1, {})) AS {r}, UNNEST({}) AS {e} WITH OFFSET AS {o} ORDER BY {r}, {o})",
        count.sql,
        list.sql,
        e = rows.element,
        o = rows.position
    );
    Ok(unless_null(
        &[list, &count],
        never(computed(sql, list.data_type, true)),
        site,
    ))
}

/// Records that GENERATE_ARRAY raises where its known `count` of elements passes BigQuery's limit.
fn past_generate_limit(count: i128, name: &str, site: Site<'_>) {
    if count > GENERATE_ARRAY_LIMIT {
        site.log.divergence(LIST_SIZE_DIVERGENCE, name);
    }
}

/// `list` where it is never NULL, else `IFNULL(list, ARRAY<T>[])`.
fn or_empty(list: &Emitted, data_type: DuckdbType, site: Site<'_>) -> String {
    match never_null(list, site) {
        true => list.sql.clone(),
        false => format!(
            "IFNULL({}, {})",
            list.sql,
            constant(Constant::List(Vec::new()), data_type).sql
        ),
    }
}

/// `element` where BigQuery compares its values as DuckDB does: not a STRUCT, whose NULL fields DuckDB compares as values.
pub(crate) fn equatable(name: &str, element: DuckdbType) -> Result<DuckdbType, Refusal> {
    match element {
        DuckdbType::Struct => Err(outside_function(
            name,
            "DuckDB compares a STRUCT's NULL fields as values, where BigQuery returns NULL or cannot compare them, so no rule compares STRUCTs".to_owned(),
        )),
        _ => Ok(element),
    }
}

/// `a = b`, or for DOUBLEs `a IS NOT DISTINCT FROM b`, which DuckDB's lists read as equal for NaN.
fn equal(a: &str, b: &str, element: DuckdbType) -> String {
    match element {
        DuckdbType::Double => format!("{a} IS NOT DISTINCT FROM {b}"),
        _ => format!("{a} = {b}"),
    }
}

/// `a = b` as a join of two arrays may test it: for DOUBLEs two equalities that read NaN as equal to NaN and -0 to 0, as DuckDB's lists do, since BigQuery joins two arrays only on an equality.
fn joined_equal(a: &str, b: &str, element: DuckdbType) -> String {
    match element {
        DuckdbType::Double => {
            format!(
                "IS_NAN({a}) = IS_NAN({b}) AND IF(IS_NAN({a}), 0, {a}) = IF(IS_NAN({b}), 0, {b})"
            )
        }
        _ => format!("{a} = {b}"),
    }
}

/// The type a list of `a` and `b` elements takes: one of them, a bare NULL the other's and integers the widest signed.
pub(crate) fn common(name: &str, a: DuckdbType, b: DuckdbType) -> Result<DuckdbType, Refusal> {
    match (a, b) {
        (DuckdbType::Null, other) | (other, DuckdbType::Null) => Ok(other),
        (DuckdbType::Signed { bits }, DuckdbType::Signed { bits: other }) => {
            Ok(DuckdbType::Signed {
                bits: bits.max(other),
            })
        }
        (a, b) if a == b && !matches!(a, DuckdbType::List(_)) => Ok(a),
        (a, b) => Err(outside_function(
            name,
            format!(
                "no rule converts {name} of a {} and a {}",
                a.name(),
                b.name()
            ),
        )),
    }
}

/// `list`'s elements cast to text as DuckDB casts them, in order, NULL elements kept.
pub(crate) fn as_texts(name: &str, list: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let element = list_element(name, list)?;
    let texts = DuckdbType::list_of(DuckdbType::Varchar);
    if element == DuckdbType::Varchar {
        return Ok(list.clone());
    }
    let rows = Rows::at(site);
    let text = converted(
        computed(rows.element.clone(), element, true),
        DuckdbType::Varchar,
        false,
        site,
    )?;
    Ok(rows.array(list, &text.sql, "", texts))
}

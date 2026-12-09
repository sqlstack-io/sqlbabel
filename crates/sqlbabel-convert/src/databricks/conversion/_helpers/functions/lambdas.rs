//! Higher-order functions over arrays: each lambda's body converted with its parameters bound to DuckDB lambda parameters.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::arrays::{captured, element, known};
use crate::databricks::conversion::_helpers::functions::maps::{checked_keys, entry_types};
use crate::databricks::conversion::_helpers::support::scope::{Scope, Site};
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside_function, refused_function, understood,
};
use crate::databricks::conversion::constants::{
    ARRAY_SORT_COMPARATOR_REASON, ARRAY_SORT_KEY_FUNCTIONS, ARRAY_SORT_KEY_TYPES,
    ARRAY_SORT_POSITION_SUFFIX, FUNCTION_KIND, LAMBDA_ELEMENT, LAMBDA_KIND,
    LAMBDA_PARAMETER_PREFIX, LAMBDA_RULE, MAP_ENTRY,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted};

/// A lambda as written: its parameter names and its body.
#[derive(Debug)]
struct Lambda<'a> {
    /// The parameter names, in order.
    parameters: Vec<String>,
    /// The body node.
    body: &'a Value,
}

/// TRANSFORM, FILTER, FORALL, EXISTS, AGGREGATE or REDUCE, ZIP_WITH and ARRAY_SORT with a comparator, NULL for a NULL array as in Databricks.
pub(crate) fn higher_order(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(LAMBDA_RULE);
    match (name, args) {
        ("TRANSFORM", [array, lambda]) => transform(name, array, lambda, site),
        ("FILTER", [array, lambda]) => filter(name, array, lambda, site),
        ("FORALL" | "EXISTS", [array, lambda]) => forall(name, array, lambda, site),
        ("AGGREGATE" | "REDUCE", [_, _, _] | [_, _, _, _]) => aggregate(name, args, site),
        ("ZIP_WITH", [_, _, _]) => zip_with(name, args, site),
        ("MAP_FILTER" | "TRANSFORM_KEYS" | "TRANSFORM_VALUES", [map, lambda]) => {
            map_lambda(name, map, lambda, site)
        }
        ("MAP_ZIP_WITH", [_, _, _]) => map_zip_with(name, args, site),
        ("ARRAY_SORT", [array, lambda]) => array_sort_by(name, array, lambda, site),
        _ => Err(outside(name, "these arguments")),
    }
}

/// `TRANSFORM(a, x -> f)` or `TRANSFORM(a, (x, i) -> f)` with `i` the 0-based INT position.
fn transform(
    name: &str,
    array: &Value,
    lambda: &Value,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (array, element_type) = array_argument(name, array, site)?;
    let (parameters, body) = element_lambda(name, lambda, element_type, site)?;
    let result = Element::of(body.data_type)
        .ok_or_else(|| outside(name, &format!("a lambda of type {}", body.data_type.name())))?;
    Ok(typed(
        format!(
            "list_transform({}, lambda {parameters}: {})",
            array.sql, body.sql
        ),
        DatabricksType::Array(result),
    ))
}

/// `FILTER(a, x -> p)`: the elements for which `p` is TRUE, a NULL test dropping the element.
fn filter(name: &str, array: &Value, lambda: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (array, element_type) = array_argument(name, array, site)?;
    let (parameters, body) = element_lambda(name, lambda, element_type, site)?;
    predicate(name, &body)?;
    Ok(typed(
        format!(
            "list_filter({}, lambda {parameters}: {})",
            array.sql, body.sql
        ),
        array.data_type,
    ))
}

/// `FORALL(a, x -> p)`: FALSE at the first FALSE `p`, else NULL if any is NULL, else TRUE, as Databricks's three-valued AND; `EXISTS(a, x -> p)` the same three-valued OR. Like Databricks, `p` is not evaluated past the deciding element, so a later raise does not happen.
fn forall(name: &str, array: &Value, lambda: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (array, element_type) = array_argument(name, array, site)?;
    let state = format!("{LAMBDA_PARAMETER_PREFIX}{}", site.scope.parameters.len());
    if site.scope.names_column(&state) {
        return Err(outside(name, "a column named like the state it binds"));
    }
    let (parameters, body) = element_lambda(name, lambda, element_type, site)?;
    predicate(name, &body)?;
    let (decisive, passing, otherwise) = match name {
        "EXISTS" => ("TRUE", "FALSE", "FALSE"),
        _ => ("FALSE", "TRUE", "TRUE"),
    };
    let fold = format!(
        "list_reduce({a}, lambda {state}, {parameters}: CASE WHEN {state} = 2 THEN 2 \
         ELSE CASE ({body}) WHEN {decisive} THEN 2 WHEN {passing} THEN {state} ELSE 1 END END, 0)",
        a = array.sql,
        body = body.sql
    );
    Ok(typed(
        format!(
            "CASE WHEN {a} IS NULL THEN NULL \
             ELSE CASE {fold} WHEN 2 THEN {decisive} WHEN 1 THEN NULL ELSE {otherwise} END END",
            a = array.sql
        ),
        DatabricksType::Boolean,
    ))
}

/// `AGGREGATE(a, start, (acc, x) -> merge[, acc -> finish])`, folded left from `start`, where `merge` keeps `start`'s type.
fn aggregate(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (array, initial, merge, finish) = match args {
        [array, initial, merge] => (array, initial, merge, None),
        [array, initial, merge, finish] => (array, initial, merge, Some(finish)),
        _ => return Err(outside(name, "these arguments")),
    };
    let (array, element_type) = array_argument(name, array, site)?;
    let initial = expression(initial, site.without_aggregates())?;
    let accumulator = initial.data_type;
    if accumulator == DatabricksType::Null {
        return Err(outside(name, "a NULL start, whose accumulator has no type"));
    }
    let merge = parse(name, merge)?;
    let [total, item] = merge.parameters.as_slice() else {
        return Err(outside(
            name,
            "a merge lambda with other than two parameters",
        ));
    };
    let bound = bind(name, &[total, item], site)?;
    let body = converted_body(
        &merge,
        &[
            (total, typed(bound[0].clone(), accumulator)),
            (item, typed(bound[1].clone(), element_type.scalar())),
        ],
        site,
    )?;
    if body.data_type != accumulator {
        return Err(outside(
            name,
            &format!(
                "a merge of type {} from a {} start, which Databricks rejects",
                body.data_type.name(),
                accumulator.name()
            ),
        ));
    }
    let folded = typed(
        format!(
            "list_reduce({}, lambda {}, {}: {}, {})",
            array.sql, bound[0], bound[1], body.sql, initial.sql
        ),
        accumulator,
    );
    let result = match finish {
        None => folded,
        Some(finish) => {
            let finish = parse(name, finish)?;
            let [total] = finish.parameters.as_slice() else {
                return Err(outside(
                    name,
                    "a finish lambda with other than one parameter",
                ));
            };
            let folded = Emitted {
                sql: format!("({})", folded.sql),
                ..folded
            };
            converted_body(&finish, &[(total, folded)], site)?
        }
    };
    Ok(typed(
        format!(
            "CASE WHEN {} IS NULL THEN NULL ELSE {} END",
            array.sql, result.sql
        ),
        result.data_type,
    ))
}

/// `ZIP_WITH(a, b, (x, y) -> f)` over the longer array's length, the shorter padded with NULLs.
fn zip_with(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [left, right, lambda] = args else {
        return Err(outside(name, "these arguments"));
    };
    let (left, left_type) = array_argument(name, left, site)?;
    let (right, right_type) = array_argument(name, right, site)?;
    let lambda = parse(name, lambda)?;
    let [first, second] = lambda.parameters.as_slice() else {
        return Err(outside(name, "a lambda with other than two parameters"));
    };
    let position = format!("{LAMBDA_PARAMETER_PREFIX}{}", site.scope.parameters.len());
    if site.scope.names_column(&position) {
        return Err(outside(name, "a column named like the position it binds"));
    }
    bind(name, &[first, second], site)?;
    let at = |array: &Emitted, element: Element| {
        typed(format!("({})[{position} + 1]", array.sql), element.scalar())
    };
    let body = converted_body(
        &lambda,
        &[
            (first, at(&left, left_type)),
            (second, at(&right, right_type)),
        ],
        site,
    )?;
    let result = Element::of(body.data_type)
        .ok_or_else(|| outside(name, &format!("a lambda of type {}", body.data_type.name())))?;
    Ok(typed(
        format!(
            "CASE WHEN {a} IS NULL OR {b} IS NULL THEN NULL \
             ELSE list_transform(range(greatest(len({a}), len({b}))), lambda {position}: {body}) END",
            a = left.sql,
            b = right.sql,
            body = body.sql
        ),
        DatabricksType::Array(result),
    ))
}

/// `MAP_FILTER(m, (k, v) -> p)`, `TRANSFORM_KEYS(m, (k, v) -> f)` or `TRANSFORM_VALUES(m, (k, v) -> f)` over the entries in order, NULL for a NULL map; a new key that is NULL or repeated raises.
fn map_lambda(name: &str, map: &Value, lambda: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let map = expression(map, site.without_aggregates())?;
    let (key, value) = entry_types(&map).ok_or_else(|| {
        outside(
            name,
            &format!("a {} argument, not a map", map.data_type.name()),
        )
    })?;
    let lambda = parse(name, lambda)?;
    let [key_name, value_name] = lambda.parameters.as_slice() else {
        return Err(outside(name, "a lambda with other than two parameters"));
    };
    let entry = entry_parameter(name, site)?;
    let body = converted_body(
        &lambda,
        &[
            (
                key_name,
                typed(format!("struct_extract({entry}, 'key')"), key.scalar()),
            ),
            (
                value_name,
                typed(format!("struct_extract({entry}, 'value')"), value.scalar()),
            ),
        ],
        site,
    )?;
    let entries = format!("map_entries({})", map.sql);
    let (built, data_type) = match name {
        "MAP_FILTER" => {
            predicate(name, &body)?;
            (
                format!(
                    "map_from_entries(list_filter({entries}, lambda {entry}: {}))",
                    body.sql
                ),
                map.data_type,
            )
        }
        "TRANSFORM_VALUES" => {
            let value = Element::of(body.data_type).ok_or_else(|| {
                outside(name, &format!("a lambda of type {}", body.data_type.name()))
            })?;
            (
                format!(
                    "map_from_entries(list_transform({entries}, lambda {entry}: {{'key': struct_extract({entry}, 'key'), 'value': {}}}))",
                    body.sql
                ),
                DatabricksType::Map(key, value),
            )
        }
        _ => {
            let new_key = Element::of(body.data_type)
                .and_then(known)
                .filter(|key| !key.is_uncompared())
                .ok_or_else(|| {
                    outside(name, &format!("a key of type {}", body.data_type.name()))
                })?;
            let data_type = DatabricksType::Map(new_key, value);
            let keys = format!("list_transform({entries}, lambda {entry}: {})", body.sql);
            let built = format!(
                "map_from_entries(list_transform({entries}, lambda {entry}: {{'key': {}, 'value': struct_extract({entry}, 'value')}}))",
                body.sql
            );
            (checked_keys(&keys, &built, data_type), data_type)
        }
    };
    Ok(typed(
        format!("(CASE WHEN {} IS NULL THEN NULL ELSE {built} END)", map.sql),
        data_type,
    ))
}

/// `MAP_ZIP_WITH(a, b, (k, x, y) -> f)` of two maps with one key type: each key of `a`, then each other key of `b`, with its values or NULL; NULL if either map is NULL.
fn map_zip_with(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [left, right, lambda] = args else {
        return Err(outside(name, "these arguments"));
    };
    let left = expression(left, site.without_aggregates())?;
    let right = expression(right, site.without_aggregates())?;
    let ((key, left_value), (right_key, right_value)) = entry_types(&left)
        .zip(entry_types(&right))
        .ok_or_else(|| outside(name, "arguments other than two maps"))?;
    if key != right_key || captured(&left.sql) || captured(&right.sql) {
        return Err(outside(name, "maps of different key types"));
    }
    let lambda = parse(name, lambda)?;
    let [key_name, first, second] = lambda.parameters.as_slice() else {
        return Err(outside(name, "a lambda with other than three parameters"));
    };
    let entry = entry_parameter(name, site)?;
    let at =
        |map: &Emitted, value: Element| typed(format!("({})[{entry}]", map.sql), value.scalar());
    let body = converted_body(
        &lambda,
        &[
            (key_name, typed(entry.clone(), key.scalar())),
            (first, at(&left, left_value)),
            (second, at(&right, right_value)),
        ],
        site,
    )?;
    let value = Element::of(body.data_type)
        .ok_or_else(|| outside(name, &format!("a lambda of type {}", body.data_type.name())))?;
    let (a, b, e) = (&left.sql, &right.sql, LAMBDA_ELEMENT);
    let keys = format!(
        "list_concat(map_keys({a}), list_filter(map_keys({b}), lambda {e}: NOT list_contains(map_keys({a}), {e})))"
    );
    Ok(typed(
        format!(
            "(CASE WHEN {a} IS NULL OR {b} IS NULL THEN NULL              ELSE map({keys}, list_transform({keys}, lambda {entry}: {})) END)",
            body.sql
        ),
        DatabricksType::Map(key, value),
    ))
}

/// How a recognised ARRAY_SORT comparator orders the elements.
struct Ordering<'a> {
    /// The key node over the comparator's first parameter: that parameter, or a length of it.
    key: &'a Value,
    /// Whether a smaller key comes first.
    ascending: bool,
    /// Whether NULL elements come before the others.
    nulls_first: bool,
}

/// `ARRAY_SORT(a, (l, r) -> CASE ... END)` whose comparator orders by a key: 0 for two NULLs, opposite signs for a NULL `l` and a NULL `r`, then opposite signs where the key of `l` is below or above the key of `r`, else 0. Sorted by the NULL placement, then the key, then the element's position, so elements whose keys tie keep their order, as a stable sort leaves them.
fn array_sort_by(
    name: &str,
    array: &Value,
    lambda: &Value,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (array, element_type) = array_argument(name, array, site)?;
    let lambda = parse(name, lambda)?;
    let [left, right] = lambda.parameters.as_slice() else {
        return Err(outside(name, "a comparator of other than two parameters"));
    };
    let ordering = comparator_ordering(lambda.body, (left, right))
        .ok_or_else(|| refused_function(name, ARRAY_SORT_COMPARATOR_REASON.to_owned()))?;
    let bound = bind(name, &[left], site)?;
    let e = &bound[0];
    let index = format!("{e}{ARRAY_SORT_POSITION_SUFFIX}");
    if site.scope.names_column(&index) {
        return Err(outside(name, "a column named like the position it binds"));
    }
    let key = converted_body(
        &Lambda {
            parameters: vec![left.clone()],
            body: ordering.key,
        },
        &[(left, typed(e.clone(), element_type.scalar()))],
        site,
    )?;
    if !ARRAY_SORT_KEY_TYPES.contains(&key.data_type) {
        return Err(refused_function(
            name,
            format!(
                "no rule sorts by a {} key, whose order no recording shows DuckDB repeating",
                key.data_type.name()
            ),
        ));
    }
    let null_test = match ordering.ascending == ordering.nulls_first {
        true => "IS NOT NULL",
        false => "IS NULL",
    };
    let (position, direction) = match ordering.ascending {
        true => (index.clone(), "ASC"),
        false => (format!("-{index}"), "DESC"),
    };
    Ok(typed(
        format!(
            "list_transform(list_sort(list_transform({}, lambda {e}, {index}: \
             {{'n': ({e} {null_test}), 'k': {}, 'i': {position}, 'v': {e}}}), '{direction}', 'NULLS LAST'), \
             lambda {e}: struct_extract({e}, 'v'))",
            array.sql, key.sql
        ),
        array.data_type,
    ))
}

/// The ordering a comparator body states, `None` unless it is exactly the recognised CASE over `left` and `right`.
fn comparator_ordering<'a>(body: &'a Value, (left, right): (&str, &str)) -> Option<Ordering<'a>> {
    let case = unparenthesised(body).get("case")?;
    if !case.get("operand").is_none_or(Value::is_null) || sign(case.get("else_")?)? != 0 {
        return None;
    }
    let [both, first, second, below, above] = case.get("whens")?.as_array()?.as_slice() else {
        return None;
    };
    let arm = |when: &'a Value| -> Option<(&'a Value, i8)> {
        let [condition, result] = when.as_array()?.as_slice() else {
            return None;
        };
        Some((unparenthesised(condition), sign(result)?))
    };
    let named = |parameter: &str| match parameter {
        _ if parameter.eq_ignore_ascii_case(left) => Some(true),
        _ if parameter.eq_ignore_ascii_case(right) => Some(false),
        _ => None,
    };
    let (condition, 0) = arm(both)? else {
        return None;
    };
    let and = condition.get("and")?;
    let pair = [
        named(null_tested(and.get("left")?)?)?,
        named(null_tested(and.get("right")?)?)?,
    ];
    if pair[0] == pair[1] {
        return None;
    }
    let ((first, first_sign), (second, second_sign)) = (arm(first)?, arm(second)?);
    let (first_is_left, second_is_left) =
        (named(null_tested(first)?)?, named(null_tested(second)?)?);
    if first_sign == 0 || second_sign != -first_sign || first_is_left == second_is_left {
        return None;
    }
    let nulls_first = first_is_left == (first_sign < 0);
    let (mut ascending, mut key, mut seen) = (None, None, [false, false]);
    for when in [below, above] {
        let (condition, result) = arm(when)?;
        let (lower, upper) = match node_kind(condition)? {
            ("lt", comparison) => (comparison.get("left")?, comparison.get("right")?),
            ("gt", comparison) => (comparison.get("right")?, comparison.get("left")?),
            _ => return None,
        };
        let (lower_function, lower_parameter) = keyed(lower)?;
        let (upper_function, upper_parameter) = keyed(upper)?;
        let left_below = named(lower_parameter)?;
        if lower_function != upper_function || left_below == named(upper_parameter)? || result == 0
        {
            return None;
        }
        seen[usize::from(left_below)] = true;
        let up = (result < 0) == left_below;
        if ascending.replace(up).is_some_and(|other| other != up) {
            return None;
        }
        key = Some(if left_below { lower } else { upper });
    }
    if seen != [true, true] {
        return None;
    }
    Some(Ordering {
        key: key?,
        ascending: ascending?,
        nulls_first,
    })
}

/// A node without the parentheses around it.
fn unparenthesised(node: &Value) -> &Value {
    match node.get("paren").and_then(|paren| paren.get("this")) {
        Some(inner) => unparenthesised(inner),
        None => node,
    }
}

/// The value of an integer literal -1, 0 or 1, `None` for anything else.
fn sign(node: &Value) -> Option<i8> {
    let node = unparenthesised(node);
    if let Some(negated) = node.get("neg") {
        return match sign(negated.get("this")?)? {
            1 => Some(-1),
            _ => None,
        };
    }
    let literal = node.get("literal")?;
    if literal.get("literal_type")?.as_str()? != "number" {
        return None;
    }
    match literal.get("value")?.as_str()? {
        "0" => Some(0),
        "1" => Some(1),
        "-1" => Some(-1),
        _ => None,
    }
}

/// The name a bare, unqualified column node reads.
fn parameter_read(node: &Value) -> Option<&str> {
    let column = unparenthesised(node).get("column")?;
    if !column.get("table").is_none_or(Value::is_null) {
        return None;
    }
    column.get("name")?.get("name")?.as_str()
}

/// The name `x IS NULL` tests, `None` for `IS NOT NULL` or any other test.
fn null_tested(node: &Value) -> Option<&str> {
    let test = unparenthesised(node).get("is_null")?;
    match test.get("not").and_then(Value::as_bool).unwrap_or(false) {
        true => None,
        false => parameter_read(test.get("this")?),
    }
}

/// A comparator key: the upper-cased key function, `None` for the bare parameter, and the parameter it reads.
fn keyed(node: &Value) -> Option<(Option<String>, &str)> {
    let node = unparenthesised(node);
    if let Some(parameter) = parameter_read(node) {
        return Some((None, parameter));
    }
    let call = node.get(FUNCTION_KIND)?;
    let function = call.get("name")?.as_str()?.to_ascii_uppercase();
    let [argument] = call.get("args")?.as_array()?.as_slice() else {
        return None;
    };
    let plain = |flag: &str| !call.get(flag).and_then(Value::as_bool).unwrap_or(false);
    if !ARRAY_SORT_KEY_FUNCTIONS.contains(&function.as_str())
        || !matches!(
            call.get("set_quantifier").and_then(Value::as_str),
            None | Some("none")
        )
        || !plain("use_bracket_syntax")
        || !plain("no_parens")
    {
        return None;
    }
    Some((Some(function), parameter_read(argument)?))
}

/// The DuckDB name of the parameter a map lambda's entries bind, refused when a column has it.
fn entry_parameter(name: &str, site: Site<'_>) -> Result<String, Refusal> {
    let entry = duckdb_parameter(site.scope.parameters.len(), MAP_ENTRY);
    match site.scope.names_column(&entry) {
        true => Err(outside(name, "a column named like the entry it binds")),
        false => Ok(entry),
    }
}

/// The array argument and its element type.
fn array_argument(
    name: &str,
    array: &Value,
    site: Site<'_>,
) -> Result<(Emitted, Element), Refusal> {
    let array = expression(array, site.without_aggregates())?;
    let element_type = element(&array).ok_or_else(|| {
        outside(
            name,
            &format!("a {} argument, not an array", array.data_type.name()),
        )
    })?;
    Ok((array, element_type))
}

/// A lambda of the element and optionally its 0-based INT position: the DuckDB parameter list and the converted body.
fn element_lambda(
    name: &str,
    lambda: &Value,
    element_type: Element,
    site: Site<'_>,
) -> Result<(String, Emitted), Refusal> {
    let lambda = parse(name, lambda)?;
    let parameters: Vec<&String> = lambda.parameters.iter().collect();
    let bound = bind(name, &parameters, site)?;
    let mut values = vec![(
        parameters[0],
        typed(bound[0].clone(), element_type.scalar()),
    )];
    match parameters.as_slice() {
        [_] => {}
        [_, position] => values.push((
            position,
            typed(
                format!("CAST({} - 1 AS INTEGER)", bound[1]),
                DatabricksType::Int,
            ),
        )),
        _ => {
            return Err(outside(
                name,
                "a lambda with other than one or two parameters",
            ));
        }
    }
    let body = converted_body(&lambda, &values, site)?;
    Ok((bound.join(", "), body))
}

/// A lambda's parameters and body, refusing any other argument.
fn parse<'a>(name: &str, node: &'a Value) -> Result<Lambda<'a>, Refusal> {
    let Some((LAMBDA_KIND, payload)) = node_kind(node) else {
        return Err(outside(
            name,
            "an argument other than a lambda where a lambda goes",
        ));
    };
    let lambda = understood(
        payload,
        LAMBDA_KIND,
        &["parameters", "body", "parameter_types"],
    )?;
    if !list(lambda, "parameter_types").iter().all(Value::is_null) {
        return Err(outside(name, "a lambda whose parameters are typed"));
    }
    let parameters = list(lambda, "parameters")
        .iter()
        .map(identifier)
        .collect::<Result<Vec<String>, Refusal>>()?;
    if parameters.is_empty() {
        return Err(outside(name, "a lambda without parameters"));
    }
    Ok(Lambda {
        parameters,
        body: field(lambda, "body"),
    })
}

/// The DuckDB names of `parameters`, numbered by the parameters around them so no enclosing lambda's name is hidden, refused when two bind alike or one could bind a column of the relation.
fn bind(name: &str, parameters: &[&String], site: Site<'_>) -> Result<Vec<String>, Refusal> {
    let depth = site.scope.parameters.len();
    let bound: Vec<String> = parameters
        .iter()
        .map(|parameter| duckdb_parameter(depth, parameter))
        .collect();
    let repeated = bound
        .iter()
        .enumerate()
        .any(|(index, one)| bound[..index].contains(one));
    let shadowing = bound.iter().any(|one| site.scope.names_column(one));
    match repeated || shadowing {
        true => Err(outside(
            name,
            "lambda parameters whose DuckDB names collide",
        )),
        false => Ok(bound),
    }
}

/// The DuckDB name of a lambda parameter `depth` parameters deep: the prefix, the depth, then its ASCII letters and digits lower-cased.
fn duckdb_parameter(depth: usize, parameter: &str) -> String {
    let spelled: String = parameter.chars().map(spelled_character).collect();
    format!("{LAMBDA_PARAMETER_PREFIX}{depth}_{spelled}")
}

/// A parameter name's character as DuckDB's name spells it.
fn spelled_character(character: char) -> char {
    match character.is_ascii_alphanumeric() {
        true => character.to_ascii_lowercase(),
        false => '_',
    }
}

/// The lambda's body with each parameter reading as its value; aggregates and windows stay outside.
fn converted_body(
    lambda: &Lambda<'_>,
    values: &[(&String, Emitted)],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let mut scope: Scope = site.scope.clone();
    scope.parameters.extend(
        values
            .iter()
            .map(|(name, value)| ((*name).clone(), value.clone())),
    );
    let inner = Site {
        scope: &scope,
        ..site.without_aggregates()
    };
    expression(lambda.body, inner)
}

/// A FILTER, FORALL or EXISTS lambda's body is BOOLEAN or NULL.
fn predicate(name: &str, body: &Emitted) -> Result<(), Refusal> {
    match body.data_type {
        DatabricksType::Boolean | DatabricksType::Null => Ok(()),
        other => Err(outside(
            name,
            &format!("a predicate of type {}", other.name()),
        )),
    }
}

/// A refusal of `name` for arguments outside its rule.
fn outside(name: &str, what: &str) -> Refusal {
    outside_function(name, format!("no rule converts {name} with {what}"))
}

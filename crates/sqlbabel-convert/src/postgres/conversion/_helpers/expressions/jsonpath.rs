//! `jsonpath` in lax mode over the accessors `$`, `.key`, `."key"`, `[*]`, `[n]` and `.*`: a literal read at convert time into a DuckDB list of steps, evaluated at run time by the operators `@?` and `@@` and the `jsonb_path_*` functions. Any other path is refused.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::json::as_jsonb;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::support::tree::{
    outside_function, refused, refused_function,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};
use crate::postgres::text_formats::constants::{
    JSONPATH_ALL, JSONPATH_INDEX, JSONPATH_KEY, JSONPATH_VALUES, SINGLE_BOOLEAN_ERROR,
};

/// The steps of the jsonpath `text` as DuckDB list items: `K` and the key, `A` for `[*]`, `W` for `.*`, `I` and the subscript; `None` for a path outside the accessors in lax mode, or one PostgreSQL rejects, such as a subscript with a leading zero.
pub(crate) fn jsonpath_steps(text: &str) -> Option<Vec<String>> {
    let mut rest = text.trim_start();
    if let Some(after) = rest.strip_prefix("lax")
        && after.starts_with(char::is_whitespace)
    {
        rest = after.trim_start();
    }
    rest = rest.strip_prefix('$')?;
    let mut steps: Vec<String> = Vec::new();
    loop {
        rest = rest.trim_start();
        let Some(next) = rest.chars().next() else {
            return Some(steps);
        };
        match next {
            '.' => {
                rest = rest[1..].trim_start();
                if let Some(after) = rest.strip_prefix('*') {
                    steps.push(JSONPATH_VALUES.to_owned());
                    rest = after;
                } else if let Some(after) = rest.strip_prefix('"') {
                    let end = after.find('"')?;
                    let key = &after[..end];
                    if key.is_empty() || key.contains(['\\', '*']) {
                        return None;
                    }
                    steps.push(format!("{JSONPATH_KEY}{key}"));
                    rest = &after[end + 1..];
                } else {
                    let end = rest
                        .find(|character: char| {
                            !(character.is_ascii_alphanumeric() || character == '_')
                        })
                        .unwrap_or(rest.len());
                    let key = &rest[..end];
                    if !key.starts_with(|character: char| {
                        character.is_ascii_alphabetic() || character == '_'
                    }) || rest[end..].trim_start().starts_with('(')
                    {
                        return None;
                    }
                    steps.push(format!("{JSONPATH_KEY}{key}"));
                    rest = &rest[end..];
                }
            }
            '[' => {
                let (inside, after) = rest[1..].split_once(']')?;
                let inside = inside.trim();
                match inside {
                    "*" => steps.push(JSONPATH_ALL.to_owned()),
                    _ if inside.trim_start_matches(['+', '-']).len() > 1
                        && inside.trim_start_matches(['+', '-']).starts_with('0') =>
                    {
                        return None;
                    }
                    _ => steps.push(format!("{JSONPATH_INDEX}{}", inside.parse::<i32>().ok()?)),
                }
                rest = after;
            }
            _ => return None,
        }
    }
}

/// The jsonpath `value` as its steps in DuckDB: a path, a NULL, or a string read at convert time; `None` for anything else.
fn as_jsonpath(value: &Emitted) -> Option<Result<Emitted, Refusal>> {
    match (&value.literal, value.data_type) {
        (_, PostgresType::JsonPath) => Some(Ok(value.clone())),
        (_, PostgresType::Null) => Some(Ok(typed(
            "CAST(NULL AS VARCHAR[])".to_owned(),
            PostgresType::JsonPath,
        ))),
        (Some(Literal::Text(text)), _) => Some(jsonpath_literal(text).ok_or_else(|| {
            refused(
                "literal",
                "no rule reads a jsonpath other than the accessors $, .key, [*], [n] and .* in lax mode"
                    .to_owned(),
            )
        })),
        _ => None,
    }
}

/// The jsonpath literal `text` as a DuckDB list of its steps; `None` outside the accessors.
pub(crate) fn jsonpath_literal(text: &str) -> Option<Emitted> {
    let steps = jsonpath_steps(text)?;
    let items: Vec<String> = steps.iter().map(|step| quoted_text(step)).collect();
    Some(typed(
        format!("CAST([{}] AS VARCHAR[])", items.join(", ")),
        PostgresType::JsonPath,
    ))
}

/// The items `path` selects from the jsonb `x`, as a DuckDB `JSON[]` in PostgreSQL's order: each step applied to every item, an array unwrapped for a key or `.*`, and a value that is no array read as one for `[*]` and `[n]`, as lax mode reads them.
fn items(x: &str, path: &str) -> String {
    format!(
        "list_reduce({path}, lambda path_items, path_step: flatten(list_transform(path_items, lambda path_item: \
         CASE left(path_step, 1) \
         WHEN '{JSONPATH_KEY}' THEN list_filter(list_transform(CASE WHEN json_type(path_item) = 'ARRAY' THEN json_extract(path_item, '$[*]') ELSE [path_item] END, \
         lambda path_member: json_extract(path_member, '$.\"' || substr(path_step, 2) || '\"')), lambda path_found: path_found IS NOT NULL) \
         WHEN '{JSONPATH_ALL}' THEN CASE WHEN json_type(path_item) = 'ARRAY' THEN json_extract(path_item, '$[*]') ELSE [path_item] END \
         WHEN '{JSONPATH_VALUES}' THEN flatten(list_transform(CASE WHEN json_type(path_item) = 'ARRAY' THEN json_extract(path_item, '$[*]') ELSE [path_item] END, \
         lambda path_member: CASE WHEN json_type(path_member) = 'OBJECT' THEN json_extract(path_member, '$.*') ELSE [] END)) \
         ELSE list_filter([CASE WHEN json_type(path_item) <> 'ARRAY' THEN CASE WHEN substr(path_step, 2) = '0' THEN path_item END \
         WHEN CAST(substr(path_step, 2) AS INTEGER) >= 0 THEN json_extract(path_item, '$[' || substr(path_step, 2) || ']') END], \
         lambda path_found: path_found IS NOT NULL) END)), [CAST({x} AS JSON)])"
    )
}

/// `x` as jsonb and `path` as a jsonpath for `name`, or its refusal: outside the rule when neither operand is of a type PostgreSQL takes, `refuse`d otherwise.
fn operands(
    name: &str,
    (x, path): (&Emitted, &Emitted),
    refuse: impl Fn(String) -> Refusal,
) -> Result<(Emitted, Emitted), Refusal> {
    let wrong = |value: &Emitted| {
        value.data_type != PostgresType::Null && !matches!(value.literal, Some(Literal::Text(_)))
    };
    match (as_jsonb(x), as_jsonpath(path)) {
        (Some(x), Some(path)) => Ok((x?, path?)),
        _ if wrong(x) && wrong(path) => Err(outside_function(
            name,
            format!(
                "PostgreSQL has no {name} of {}, {}",
                x.data_type.name(),
                path.data_type.name()
            ),
        )),
        _ => Err(refuse(format!(
            "no rule converts {name} of these arguments"
        ))),
    }
}

/// `result` where `x` and `path` are not NULL, else NULL.
fn known(x: &Emitted, path: &Emitted, result: &str) -> String {
    format!(
        "(CASE WHEN {} IS NOT NULL AND {} IS NOT NULL THEN {result} END)",
        x.sql, path.sql
    )
}

/// The items `path` selects from the jsonb `x`, as a DuckDB `JSON[]` in PostgreSQL's order, NULL where either is NULL: the rows of `JSON_TABLE`, which `name` calls.
pub(crate) fn path_items(name: &str, (x, path): (&Emitted, &Emitted)) -> Result<String, Refusal> {
    let (x, path) = operands(name, (x, path), |reason| refused("keyword_call", reason))?;
    Ok(known(&x, &path, &items(&x.sql, &path.sql)))
}

/// `jsonb @? jsonpath`, `jsonb @@ jsonpath`, whose left operand is jsonb, as `@@` of text searches, and the `jsonb_path_*` calls of two arguments, each `_tz` form alike, since no accessor reads a time; `None` for other names.
pub(crate) fn jsonpath_call(name: &str, args: &[Emitted]) -> Option<Result<Emitted, Refusal>> {
    use PostgresType as T;
    let base = name.strip_suffix("_tz").unwrap_or(name);
    if !matches!(
        base,
        "@?" | "@@"
            | "jsonb_path_exists"
            | "jsonb_path_match"
            | "jsonb_path_query_array"
            | "jsonb_path_query_first"
    ) || matches!(base, "@?" | "@@") && args.first().is_none_or(|x| x.data_type != T::Jsonb)
    {
        return None;
    }
    let refuse = |reason: String| match name {
        "@?" | "@@" => refused("operator", reason),
        _ => refused_function(name, reason),
    };
    let call = || -> Result<Emitted, Refusal> {
        let [x, path] = args else {
            return Err(refuse(format!(
                "no rule converts {name} with variables or the silent flag"
            )));
        };
        let (x, path) = operands(name, (x, path), refuse)?;
        let found = items(&x.sql, &path.sql);
        let (result, data_type) = match base {
            "@?" | "jsonb_path_exists" => (format!("len({found}) > 0"), T::Boolean),
            "@@" | "jsonb_path_match" => {
                let otherwise = match base {
                    "@@" => "NULL".to_owned(),
                    _ => format!("error({})", rejected(SINGLE_BOOLEAN_ERROR)),
                };
                (
                    format!(
                        "list_transform([{found}], lambda path_found: CASE WHEN len(path_found) = 1 AND json_type(path_found[1]) = 'BOOLEAN' \
                         THEN CAST(path_found[1] AS BOOLEAN) WHEN len(path_found) = 1 AND json_type(path_found[1]) = 'NULL' THEN NULL \
                         ELSE CAST({otherwise} AS BOOLEAN) END)[1]"
                    ),
                    T::Boolean,
                )
            }
            "jsonb_path_query_array" => (format!("to_json({found})"), T::Jsonb),
            _ => (format!("{found}[1]"), T::Jsonb),
        };
        Ok(typed(known(&x, &path, &result), data_type))
    };
    Some(call())
}

/// `JSON_EXISTS`, `JSON_VALUE` and `JSON_QUERY` (`kind`) of a jsonb context and a path, with PostgreSQL's default `NULL ON EMPTY` and `NULL ON ERROR`, `wrapper` the written `JSON_QUERY` wrapper: whether the path selects anything; the one scalar it selects as text, a boolean as `t` or `f`; the one item it selects, or with a wrapper all of them as an array. Lax accessors raise no error, so no other behaviour applies.
pub(crate) fn sql_json_call(
    kind: &str,
    (x, path): (&Emitted, &Emitted),
    wrapper: &str,
) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let name = kind.to_ascii_lowercase();
    let (x, path) = operands(&name, (x, path), |reason| refused("keyword_call", reason))?;
    let found = items(&x.sql, &path.sql);
    let one = |item: &str| {
        format!(
            "list_transform([{found}], lambda path_found: CASE WHEN len(path_found) = 1 THEN {item} END)[1]"
        )
    };
    let (result, data_type) = match (kind, wrapper) {
        ("JSON_EXISTS", _) => (format!("len({found}) > 0"), T::Boolean),
        ("JSON_VALUE", _) => (
            one(
                "CASE json_type(path_found[1]) WHEN 'BOOLEAN' THEN CASE WHEN CAST(path_found[1] AS BOOLEAN) THEN 't' ELSE 'f' END \
                 WHEN 'ARRAY' THEN NULL WHEN 'OBJECT' THEN NULL ELSE json_extract_string(path_found[1], '$') END",
            ),
            T::Text,
        ),
        (_, "NONE") => (one("path_found[1]"), T::Jsonb),
        (_, "UNCONDITIONAL") => (
            format!(
                "list_transform([{found}], lambda path_found: CASE WHEN len(path_found) > 0 THEN to_json(path_found) END)[1]"
            ),
            T::Jsonb,
        ),
        _ => (
            format!(
                "list_transform([{found}], lambda path_found: CASE WHEN len(path_found) = 1 THEN path_found[1] \
                 WHEN len(path_found) > 1 THEN to_json(path_found) END)[1]"
            ),
            T::Jsonb,
        ),
    };
    Ok(typed(known(&x, &path, &result), data_type))
}

/// `jsonb_path_query(x, path)` in a select list: the DuckDB list its rows unnest, the items the path selects; `None` for other names.
pub(crate) fn jsonpath_set(name: &str, args: &[Emitted]) -> Option<Result<String, Refusal>> {
    if !matches!(name, "jsonb_path_query" | "jsonb_path_query_tz") {
        return None;
    }
    let set = || -> Result<String, Refusal> {
        let [x, path] = args else {
            return Err(refused_function(
                name,
                format!("no rule converts {name} with variables or the silent flag"),
            ));
        };
        let (x, path) = operands(name, (x, path), |reason| refused_function(name, reason))?;
        Ok(format!(
            "unnest{}",
            known(&x, &path, &items(&x.sql, &path.sql))
        ))
    };
    Some(set())
}

/// A jsonpath as PostgreSQL writes it: `$`, then each key quoted, `[*]`, `.*` or the subscript.
pub(crate) fn jsonpath_text(sql: &str) -> String {
    format!(
        "'$' || array_to_string(list_transform({sql}, lambda path_step: CASE left(path_step, 1) \
         WHEN '{JSONPATH_KEY}' THEN '.' || CAST(to_json(substr(path_step, 2)) AS VARCHAR) WHEN '{JSONPATH_ALL}' THEN '[*]' \
         WHEN '{JSONPATH_VALUES}' THEN '.*' ELSE '[' || substr(path_step, 2) || ']' END), '')"
    )
}

//! Generators that return rows: EXPLODE and POSEXPLODE of an array or map, INLINE of an array of structs, JSON_TUPLE and STACK in a SELECT list, `LATERAL VIEW` or `FROM`, and `RANGE` in `FROM`.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::JSON_FIDELITY;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{bound, quoted_text};
use crate::databricks::conversion::_helpers::expressions::operators::as_type;
use crate::databricks::conversion::_helpers::functions::jsons::{object_unread, textual};
use crate::databricks::conversion::_helpers::support::scope::{Columns, Site, column_read};
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, outside_function, quoted, refused,
    refused_function, understood,
};
use crate::databricks::conversion::_helpers::support::typing::recorded_rejection;
use crate::databricks::conversion::constants::{
    FUNCTION_KIND, GENERATOR_RULE, LAMBDA_DOCUMENT, LAMBDA_ELEMENT, LAMBDA_INDEX, RANGE_NAME,
    SELECT_GENERATOR_NAME, SELECT_GENERATOR_POSITION, SELECT_GENERATORS, VARIANT_EXPLODE_NAME,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, Literal};
use crate::databricks::text_formats::constants::JSON_KEY_QUOTED;

/// What a generator returns per row: its columns, named by `aliases` or as Databricks names them, and the DuckDB `SELECT` giving them; `outer` for a `_OUTER` spelling.
pub(crate) struct Generated {
    /// The columns, as named in the result.
    pub(crate) columns: Columns,
    /// The DuckDB query returning them, reading the outer row.
    pub(crate) sql: String,
    /// Whether a row whose array or map is empty or NULL still returns one row of NULLs.
    pub(crate) outer: bool,
    /// The DuckDB expression numbering the rows in the order Databricks returns them, beside the columns in `sql`, `None` for a single row or rows already in order.
    pub(crate) ordinal: Option<String>,
}

/// A generator's column names as Databricks gives them, each column's DuckDB SQL and type, and the expression numbering its rows when they need one.
type Parts = (Vec<String>, Vec<(String, DatabricksType)>, Option<String>);

/// The rows the generator call `node` returns for one row of `site`, its columns renamed by `aliases` when given.
pub(crate) fn generated(
    node: &Value,
    aliases: &[Value],
    site: Site<'_>,
) -> Result<Generated, Refusal> {
    let Some((FUNCTION_KIND, call)) = node_kind(node) else {
        return Err(refused(
            "lateral_view",
            "no rule converts a generator that is no function call".to_owned(),
        ));
    };
    let call = understood(call, FUNCTION_KIND, &["name", "args", "set_quantifier"])?;
    let name = call
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_uppercase();
    let _rule = site.log.rule(GENERATOR_RULE);
    let (base, outer) = match name.strip_suffix("_OUTER") {
        Some(base) => (base, true),
        None => (name.as_str(), false),
    };
    let args = list(call, "args");
    let (named, parts, ordinal) = match (base, args) {
        (RANGE_NAME, _) => range(args, site)?,
        ("EXPLODE" | "POSEXPLODE", [value]) => {
            let value = expression(value, site)?;
            exploded(matches!(base, "POSEXPLODE"), &value)?
        }
        ("INLINE", [value]) => inlined(&name, &expression(value, site)?)?,
        ("JSON_TUPLE", [json, keys @ ..]) if !outer && !keys.is_empty() => {
            json_tuple(json, keys, site)?
        }
        ("STACK", [count, values @ ..]) if !outer && !values.is_empty() => {
            stacked(count, values, site)?
        }
        (VARIANT_EXPLODE_NAME, [value]) => variant_exploded(value, outer, site)?,
        _ => {
            return Err(refused_function(
                &name,
                format!("no rule converts the generator {name}"),
            ));
        }
    };
    let outer = outer && base != VARIANT_EXPLODE_NAME;
    let names: Vec<String> = match aliases {
        [] => named,
        aliases if aliases.len() == named.len() => {
            aliases.iter().map(identifier).collect::<Result<_, _>>()?
        }
        _ => {
            return Err(outside(
                "lateral_view",
                format!(
                    "{name} returns {} columns, not the {} named, which Databricks rejects",
                    named.len(),
                    aliases.len()
                ),
            ));
        }
    };
    let items: Vec<String> = parts
        .iter()
        .zip(&names)
        .map(|((sql, _), name)| format!("{sql} AS {}", quoted(name)))
        .collect();
    Ok(Generated {
        columns: names
            .into_iter()
            .zip(parts.iter().map(|(_, data_type)| *data_type))
            .collect(),
        sql: format!("SELECT {}", items.join(", ")),
        outer,
        ordinal,
    })
}

/// EXPLODE or, with `positions`, POSEXPLODE of an array or map: Databricks's column names and each column's DuckDB SQL and type.
fn exploded(positions: bool, value: &Emitted) -> Result<Parts, Refusal> {
    let x = &value.sql;
    let (mut names, mut parts, length, list) = match value.data_type {
        DatabricksType::Array(element) if element != Element::Null => (
            vec!["col".to_owned()],
            vec![(format!("unnest({x})"), element.scalar())],
            format!("len({x})"),
            x.clone(),
        ),
        DatabricksType::Map(key, value) if key != Element::Null && value != Element::Null => (
            vec!["key".to_owned(), "value".to_owned()],
            vec![
                (format!("unnest(map_keys({x}))"), key.scalar()),
                (format!("unnest(map_values({x}))"), value.scalar()),
            ],
            format!("cardinality({x})"),
            format!("map_keys({x})"),
        ),
        other @ (DatabricksType::Array(_)
        | DatabricksType::Map(..)
        | DatabricksType::Struct(_)
        | DatabricksType::StructArray(_)
        | DatabricksType::Variant
        | DatabricksType::Null) => {
            return Err(refused(
                "lateral_view",
                format!("no rule explodes a {}", other.name()),
            ));
        }
        other => {
            return Err(outside(
                "lateral_view",
                format!(
                    "no rule explodes a {}, no array or map, which Databricks rejects",
                    other.name()
                ),
            ));
        }
    };
    if positions {
        names.insert(0, "pos".to_owned());
        parts.insert(
            0,
            (
                format!("CAST(unnest(range({length})) AS INTEGER)"),
                DatabricksType::Int,
            ),
        );
    }
    Ok((
        names,
        parts,
        Some(format!("generate_subscripts({list}, 1)")),
    ))
}

/// INLINE or INLINE_OUTER of an array of structs: a column per field, read from each element, which a NULL element leaves NULL; any other argument Databricks is recorded rejecting is outside it.
fn inlined(name: &str, value: &Emitted) -> Result<Parts, Refusal> {
    let DatabricksType::StructArray(fields) = value.data_type else {
        let argument = value.data_type.name();
        let reason = format!("no rule converts {name}({argument})");
        return Err(match recorded_rejection(name, &argument) {
            true => outside_function(name, reason),
            false => refused_function(name, reason),
        });
    };
    let x = &value.sql;
    let parts: Vec<(String, DatabricksType)> = fields
        .iter()
        .map(|field| {
            (
                format!("struct_extract(unnest({x}), {})", quoted_text(field.name)),
                field.data_type,
            )
        })
        .collect();
    Ok((
        fields.iter().map(|field| field.name.to_owned()).collect(),
        parts,
        Some(format!("generate_subscripts({x}, 1)")),
    ))
}

/// VARIANT_EXPLODE or, with `outer`, VARIANT_EXPLODE_OUTER of a VARIANT: `pos`, `key` and `value` of each element of an array, or of each field of an object in key order; no row for any other value, or with `outer` one row of NULLs, which it returns itself. A key holding a quote or backslash raises, as DuckDB's path cannot name it.
fn variant_exploded(value: &Value, outer: bool, site: Site<'_>) -> Result<Parts, Refusal> {
    let value = expression(value, site)?;
    match value.data_type {
        DatabricksType::Variant => {}
        DatabricksType::Null => {
            return Err(refused_function(
                VARIANT_EXPLODE_NAME,
                "no rule types VARIANT_EXPLODE of a bare NULL".to_owned(),
            ));
        }
        other => {
            return Err(outside_function(
                VARIANT_EXPLODE_NAME,
                format!(
                    "Databricks rejects VARIANT_EXPLODE of {}: it reads only VARIANT",
                    other.name()
                ),
            ));
        }
    }
    let (d, e, i) = (LAMBDA_DOCUMENT, LAMBDA_ELEMENT, LAMBDA_INDEX);
    let row = "STRUCT(pos INTEGER, key VARCHAR, value JSON)";
    let rows = format!(
        "CAST(CASE WHEN json_type({d}) = 'ARRAY' THEN list_transform(json_extract({d}, '$[*]'), \
         lambda {e}, {i}: {{'pos': CAST({i} - 1 AS INTEGER), 'key': CAST(NULL AS VARCHAR), 'value': CAST({e} AS JSON)}}) \
         WHEN json_type({d}) = 'OBJECT' THEN list_transform(list_sort(json_keys({d})), \
         lambda {e}, {i}: {{'pos': CAST({i} - 1 AS INTEGER), 'key': {e}, 'value': CASE WHEN regexp_matches({e}, '{JSON_KEY_QUOTED}') \
         THEN {} ELSE json_extract({d}, '$.\"' || {e} || '\"') END}}) \
         ELSE [] END AS {row}[])",
        raised(&format!(
            "{JSON_FIDELITY}: VARIANT_EXPLODE of an object holding a key with a quote or backslash"
        )),
    );
    let mut list = bound(&value.sql, d, &rows);
    if outer {
        let r = "variant_rows";
        list = bound(
            &list,
            r,
            &format!("CASE WHEN len({r}) = 0 THEN CAST([NULL] AS {row}[]) ELSE {r} END"),
        );
    }
    let column = |name: &str| format!("struct_extract(unnest({list}), '{name}')");
    Ok((
        vec!["pos".to_owned(), "key".to_owned(), "value".to_owned()],
        vec![
            (column("pos"), DatabricksType::Int),
            (column("key"), DatabricksType::String),
            (column("value"), DatabricksType::Variant),
        ],
        Some(format!("generate_subscripts({list}, 1)")),
    ))
}

/// RANGE(end), RANGE(start, end) or RANGE(start, end, step) of integer literals: BIGINT `id` from `start` up to, not including, `end`.
fn range(args: &[Value], site: Site<'_>) -> Result<Parts, Refusal> {
    let mut bounds: Vec<i128> = Vec::new();
    for arg in args {
        let value = expression(arg, site)?;
        let not_literal = || {
            refused(
                "range",
                "no rule converts RANGE of anything but integer literals".to_owned(),
            )
        };
        let parsed = match (&value.literal, value.data_type.is_integral()) {
            (Some(Literal::Number(digits)), true) => digits.parse::<i128>(),
            _ => return Err(not_literal()),
        };
        let Ok(bound) = parsed else {
            return Err(not_literal());
        };
        bounds.push(bound);
    }
    let (start, end, step) = match bounds.as_slice() {
        [end] => (0, *end, 1),
        [start, end] => (*start, *end, 1),
        [start, end, step] if *step != 0 => (*start, *end, *step),
        _ => {
            return Err(refused(
                "range",
                "no rule converts RANGE of other than one to three arguments and a nonzero step"
                    .to_owned(),
            ));
        }
    };
    Ok((
        vec!["id".to_owned()],
        vec![(
            format!("CAST(unnest(range({start}, {end}, {step})) AS BIGINT)"),
            DatabricksType::BigInt,
        )],
        None,
    ))
}

/// JSON_TUPLE(json, key, ...) of text: one row of a STRING `c0`, `c1`... per key, each NULL for NULL or for text whose first token cannot open an object, raising for any other text, which no recording shows.
fn json_tuple(json: &Value, keys: &[Value], site: Site<'_>) -> Result<Parts, Refusal> {
    let json = expression(json, site)?;
    let keys: Vec<Emitted> = keys
        .iter()
        .map(|key| expression(key, site))
        .collect::<Result<_, _>>()?;
    if !textual(&json) || !keys.iter().all(textual) {
        return Err(outside_function(
            "JSON_TUPLE",
            "no rule converts JSON_TUPLE of other than text, which Databricks rejects".to_owned(),
        ));
    }
    let read = object_unread(&json.sql, DatabricksType::String);
    let (names, parts) = (0..keys.len())
        .map(|position| {
            (
                format!("c{position}"),
                (read.clone(), DatabricksType::String),
            )
        })
        .unzip();
    Ok((names, parts, None))
}

/// STACK(n, v...) of an INT constant `n` above 0: `n` rows of columns `col0`, `col1`... filled by the values in order, NULL past the last; the values of a column must share one type.
fn stacked(count: &Value, values: &[Value], site: Site<'_>) -> Result<Parts, Refusal> {
    let count = expression(count, site)?;
    let digits = match (&count.literal, count.data_type) {
        (Some(Literal::Number(digits)), DatabricksType::Int) => digits,
        _ => {
            return Err(outside_function(
                "STACK",
                "no rule converts STACK whose row count is no INT constant, which Databricks rejects"
                    .to_owned(),
            ));
        }
    };
    let rows = match digits.parse::<usize>() {
        Ok(rows) if rows > 0 => rows,
        _ => {
            return Err(refused_function(
                "STACK",
                "no rule converts STACK of fewer than one row".to_owned(),
            ));
        }
    };
    let values: Vec<Emitted> = values
        .iter()
        .map(|value| expression(value, site))
        .collect::<Result<_, _>>()?;
    let columns = values.len().div_ceil(rows);
    let mut names: Vec<String> = Vec::new();
    let mut parts: Vec<(String, DatabricksType)> = Vec::new();
    for column in 0..columns {
        let cells: Vec<Option<&Emitted>> = (0..rows)
            .map(|row| values.get(row * columns + column))
            .collect();
        let Some(data_type) = one_type(&cells) else {
            return Err(refused_function(
                "STACK",
                format!("no rule converts STACK whose column {column} holds values of no one type"),
            ));
        };
        let items: Vec<String> = cells
            .iter()
            .map(|cell| match cell {
                Some(value) => as_type(value, data_type),
                None => format!("CAST(NULL AS {})", data_type.duckdb_name()),
            })
            .collect();
        names.push(format!("col{column}"));
        parts.push((format!("unnest([{}])", items.join(", ")), data_type));
    }
    Ok((names, parts, Some(format!("unnest(range({rows}))"))))
}

/// The one type of a STACK column's values other than bare NULLs, `None` when they have none or several.
fn one_type(cells: &[Option<&Emitted>]) -> Option<DatabricksType> {
    let mut types: Vec<DatabricksType> = cells
        .iter()
        .flatten()
        .map(|value| value.data_type)
        .filter(|data_type| *data_type != DatabricksType::Null)
        .collect();
    types.dedup();
    match types.as_slice() {
        [data_type] => Some(*data_type),
        _ => None,
    }
}

/// A SELECT list generator's FROM clause, result columns and row-order key, as [`selected`] gives them.
pub(crate) type Selected = (String, Vec<(String, Emitted)>, Option<String>);

/// A SELECT list's generator item: its position, its call and the names its `AS` gives.
pub(crate) type SelectGenerator<'a> = (usize, &'a Value, &'a [Value]);

/// The SELECT list's one generator item: its position, its call and the names its `AS` gives; `None` without one.
pub(crate) fn select_generator(items: &[Value]) -> Result<Option<SelectGenerator<'_>>, Refusal> {
    let mut found = None;
    for (position, item) in items.iter().enumerate() {
        let alias = match node_kind(item) {
            Some(("alias", alias)) => alias.as_object(),
            _ => None,
        };
        let (call, aliases): (&Value, &[Value]) = match alias {
            Some(alias) => match list(alias, "column_aliases") {
                [] => (
                    field(alias, "this"),
                    std::slice::from_ref(field(alias, "alias")),
                ),
                named => (field(alias, "this"), named),
            },
            None => (item, &[]),
        };
        let generator = call
            .pointer(&format!("/{FUNCTION_KIND}/name"))
            .and_then(Value::as_str)
            .is_some_and(|name| SELECT_GENERATORS.contains(&name.to_ascii_uppercase().as_str()));
        if !generator {
            continue;
        }
        if found.is_some() {
            return Err(refused(
                "select",
                "no rule converts a SELECT list of more than one generator".to_owned(),
            ));
        }
        found = Some((position, call, aliases));
    }
    Ok(found)
}

/// A SELECT list's generator joined to each row of `source`, or read alone without FROM: the FROM clause, the generator's result columns, which only the SELECT list reads, and the key ordering its rows within one source row as Databricks returns them.
pub(crate) fn selected(
    call: &Value,
    aliases: &[Value],
    source: Option<String>,
    site: Site<'_>,
) -> Result<Selected, Refusal> {
    let generated = generated(call, aliases, site)?;
    let name = quoted(SELECT_GENERATOR_NAME);
    let position = quoted(SELECT_GENERATOR_POSITION);
    let rows = match &generated.ordinal {
        Some(ordinal) => format!("{}, {ordinal} AS {position}", generated.sql),
        None => generated.sql.clone(),
    };
    let from = match (source, generated.outer) {
        (Some(source), true) => format!("{source} LEFT JOIN LATERAL ({rows}) AS {name} ON TRUE"),
        (Some(source), false) => format!("{source} CROSS JOIN LATERAL ({rows}) AS {name}"),
        (None, false) => format!("({rows}) AS {name}"),
        (None, true) => {
            return Err(refused(
                "select",
                "no rule converts an _OUTER generator in a SELECT without FROM".to_owned(),
            ));
        }
    };
    let columns: Vec<(String, Emitted)> = generated
        .columns
        .iter()
        .map(|(column, data_type)| {
            (
                column.clone(),
                column_read(Some(SELECT_GENERATOR_NAME), column, *data_type),
            )
        })
        .collect();
    let tie = generated
        .ordinal
        .as_ref()
        .map(|_| format!("{name}.{position}"));
    Ok((from, columns, tie))
}

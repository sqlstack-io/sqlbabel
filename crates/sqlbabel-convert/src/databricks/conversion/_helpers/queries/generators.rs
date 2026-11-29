//! Generators that return rows: EXPLODE and POSEXPLODE of an array or map in a `LATERAL VIEW` or `FROM`, and `RANGE` in `FROM`.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::support::scope::{Columns, Site};
use crate::databricks::conversion::_helpers::support::tree::{
    identifier, list, node_kind, quoted, refused, refused_function, understood,
};
use crate::databricks::conversion::constants::{FUNCTION_KIND, GENERATOR_RULE, RANGE_NAME};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, Literal};

/// What a generator returns per row: its columns, named by `aliases` or as Databricks names them, and the DuckDB `SELECT` giving them; `outer` for a `_OUTER` spelling.
pub(crate) struct Generated {
    /// The columns, as named in the result.
    pub(crate) columns: Columns,
    /// The DuckDB query returning them, reading the outer row.
    pub(crate) sql: String,
    /// Whether a row whose array or map is empty or NULL still returns one row of NULLs.
    pub(crate) outer: bool,
}

/// A generator's column names as Databricks gives them, and each column's DuckDB SQL and type.
type Parts = (Vec<&'static str>, Vec<(String, DatabricksType)>);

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
    let (named, parts) = match (base, args) {
        (RANGE_NAME, _) => range(args, site)?,
        ("EXPLODE" | "POSEXPLODE", [value]) => {
            let value = expression(value, site)?;
            exploded(matches!(base, "POSEXPLODE"), &value)?
        }
        _ => {
            return Err(refused_function(
                &name,
                format!("no rule converts the generator {name}"),
            ));
        }
    };
    let names: Vec<String> = match aliases {
        [] => named.iter().map(|name| (*name).to_owned()).collect(),
        aliases if aliases.len() == named.len() => {
            aliases.iter().map(identifier).collect::<Result<_, _>>()?
        }
        _ => {
            return Err(refused(
                "lateral_view",
                format!(
                    "{name} returns {} columns, not the {} named",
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
    })
}

/// EXPLODE or, with `positions`, POSEXPLODE of an array or map: Databricks's column names and each column's DuckDB SQL and type.
fn exploded(positions: bool, value: &Emitted) -> Result<Parts, Refusal> {
    let x = &value.sql;
    let (mut names, mut parts, length) = match value.data_type {
        DatabricksType::Array(element) if element != Element::Null => (
            vec!["col"],
            vec![(format!("unnest({x})"), element.scalar())],
            format!("len({x})"),
        ),
        DatabricksType::Map(key, value) if key != Element::Null && value != Element::Null => (
            vec!["key", "value"],
            vec![
                (format!("unnest(map_keys({x}))"), key.scalar()),
                (format!("unnest(map_values({x}))"), value.scalar()),
            ],
            format!("cardinality({x})"),
        ),
        other => {
            return Err(refused(
                "lateral_view",
                format!("no rule explodes a {}", other.name()),
            ));
        }
    };
    if positions {
        names.insert(0, "pos");
        parts.insert(
            0,
            (
                format!("CAST(unnest(range({length})) AS INTEGER)"),
                DatabricksType::Int,
            ),
        );
    }
    Ok((names, parts))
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
        vec!["id"],
        vec![(
            format!("CAST(unnest(range({start}, {end}, {step})) AS BIGINT)"),
            DatabricksType::BigInt,
        )],
    ))
}

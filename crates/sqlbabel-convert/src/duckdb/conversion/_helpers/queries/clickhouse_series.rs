//! DuckDB's constant table functions in `FROM`: range, generate_series and unnest over known arguments, read as the literal rows they return.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::temporal::{instant_literal, naive_instant};
use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    literal, temporal_text, unsupported,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_dates::utc_text;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, understood,
};
use crate::duckdb::conversion::constants::{CLICKHOUSE_SERIES_LIMIT, MICROS_PER_DAY};
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// A table function's call, the names it is read under, and whether it numbers its rows.
struct Call<'a> {
    name: String,
    args: &'a [Value],
    alias: Option<String>,
    columns: Vec<String>,
    ordinality: bool,
}

/// The `(VALUES ...) AS alias(columns)` subquery holding the rows of a constant range, generate_series or unnest in `FROM`; `None` for any other table function.
pub(crate) fn constant_rows(item: &Value, log: &ProvenanceLog) -> Result<Option<Value>, Refusal> {
    let Some(call) = call(item)? else {
        return Ok(None);
    };
    let (cells, column): (Vec<String>, &str) = match call.name.as_str() {
        "range" => (series(call.args, false, log)?, "range"),
        "generate_series" => (series(call.args, true, log)?, "generate_series"),
        "unnest" => (Vec::new(), "unnest"),
        _ => return Ok(None),
    };
    let elements = match call.name.as_str() {
        "unnest" => match call.args {
            [array] if node_kind(array).is_some_and(|(kind, _)| kind == "array") => list(
                understood(&array["array"], "array", &["expressions"])?,
                "expressions",
            )
            .to_vec(),
            _ => return Err(unsupported("unnest")),
        },
        _ => Vec::new(),
    };
    let count = cells.len().max(elements.len());
    if count == 0 || count > CLICKHOUSE_SERIES_LIMIT {
        return Err(unsupported("series size"));
    }
    let mut names = vec![column.to_owned()];
    if call.ordinality {
        names.push("ordinality".to_owned());
    }
    for (name, alias) in names.iter_mut().zip(&call.columns) {
        name.clone_from(alias);
    }
    if call.columns.len() > names.len() {
        return Err(unsupported("column aliases"));
    }
    let rows: Vec<String> = (0..count)
        .map(|i| {
            let cell = cells.get(i).map_or("NULL", String::as_str);
            match call.ordinality {
                true => format!("({cell}, CAST({} AS BIGINT))", i + 1),
                false => format!("({cell})"),
            }
        })
        .collect();
    let relation = call.alias.as_deref().unwrap_or(column);
    let quoted = |name: &str| format!("\"{}\"", name.replace('"', "\"\""));
    let sql = format!(
        "SELECT * FROM (VALUES {}) AS {}({})",
        rows.join(", "),
        quoted(relation),
        names
            .iter()
            .map(|n| quoted(n))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let parsed = sqlbabel_parse::duckdb::parse(&sql).map_err(|_| unsupported("series"))?;
    let [statement] = parsed.statements.as_slice() else {
        return Err(unsupported("series"));
    };
    let tree = serde_json::to_value(statement).map_err(|_| unsupported("series"))?;
    let mut subquery = tree
        .pointer("/select/from/expressions/0")
        .cloned()
        .ok_or_else(|| unsupported("series"))?;
    if !elements.is_empty() {
        let tuples = subquery
            .pointer_mut("/subquery/this/values/expressions")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| unsupported("series"))?;
        for (tuple, element) in tuples.iter_mut().zip(elements) {
            let slot = tuple
                .pointer_mut("/expressions/0")
                .ok_or_else(|| unsupported("series"))?;
            *slot = element;
        }
    }
    Ok(Some(subquery))
}

/// The call in a `FROM` item: bare, under an alias with column names, or numbered `WITH ORDINALITY`.
fn call(item: &Value) -> Result<Option<Call<'_>>, Refusal> {
    let (function, alias, columns, ordinality) = match node_kind(item) {
        Some(("function", function)) => (function, None, Vec::new(), false),
        Some(("alias", aliased)) => {
            let aliased = understood(aliased, "alias", &["alias", "this", "column_aliases"])?;
            let Some(("function", function)) = node_kind(field(aliased, "this")) else {
                return Ok(None);
            };
            let columns = list(aliased, "column_aliases")
                .iter()
                .map(identifier)
                .collect::<Result<_, _>>()?;
            (
                function,
                Some(identifier(field(aliased, "alias"))?),
                columns,
                false,
            )
        }
        Some(("lateral", lateral)) => {
            let lateral = understood(
                lateral,
                "lateral",
                &["alias", "this", "implicit", "ordinality"],
            )?;
            let Some(("function", function)) = node_kind(field(lateral, "this")) else {
                return Ok(None);
            };
            let ordinality =
                field(lateral, "ordinality")["boolean"]["value"].as_bool() == Some(true);
            if !flag(lateral, "implicit") || !ordinality || !field(lateral, "alias").is_null() {
                return Err(unsupported("lateral"));
            }
            (function, None, Vec::new(), true)
        }
        _ => return Ok(None),
    };
    let function = understood(function, "function", &["name", "args", "set_quantifier"])?;
    let name = field(function, "name")
        .as_str()
        .ok_or_else(|| unsupported("table function"))?
        .to_ascii_lowercase();
    if field(function, "set_quantifier").as_str() != Some("none") {
        return Err(unsupported(&name));
    }
    Ok(Some(Call {
        name,
        args: list(function, "args"),
        alias,
        columns,
        ordinality,
    }))
}

/// The DuckDB literals of a range (`inclusive` false) or generate_series over BIGINT, TIMESTAMP or TIMESTAMPTZ constants; a timestamp step must hold no months, which vary in length.
fn series(args: &[Value], inclusive: bool, log: &ProvenanceLog) -> Result<Vec<String>, Refusal> {
    let known = args
        .iter()
        .map(|arg| literal(arg, log))
        .collect::<Result<Vec<_>, _>>()?;
    let stamps = |text: &dyn Fn(i64) -> String, read: &dyn Fn(&str) -> Result<i64, Refusal>| {
        let [start, stop, step] = known.as_slice() else {
            return Err(unsupported("series"));
        };
        let (
            Some(Constant::Temporal(a)),
            Some(Constant::Temporal(b)),
            Some(Constant::Interval(span)),
        ) = (&start.constant, &stop.constant, &step.constant)
        else {
            return Err(unsupported("series"));
        };
        if span.months != 0 {
            return Err(unsupported("series step"));
        }
        let step = i128::from(span.days) * i128::from(MICROS_PER_DAY) + i128::from(span.micros);
        let values = steps(
            (i128::from(read(a)?), i128::from(read(b)?), step),
            inclusive,
        )?;
        values
            .into_iter()
            .map(|v| {
                i64::try_from(v)
                    .map(text)
                    .map_err(|_| unsupported("series"))
            })
            .collect()
    };
    match known.first().map(|first| first.data_type) {
        Some(DuckdbType::Timestamp) => stamps(
            &|micros| {
                let utc = instant_literal(micros);
                utc.replace("+00:00'", "'")
            },
            &|sql| naive_instant(temporal_text(sql)?).ok_or_else(|| unsupported("calendar range")),
        ),
        Some(DuckdbType::TimestampTz) => stamps(
            &|micros| instant_literal(micros).replacen("TIMESTAMP", "TIMESTAMPTZ", 1),
            &|sql| naive_instant(&utc_text(sql)?).ok_or_else(|| unsupported("calendar range")),
        ),
        _ => {
            let integers = known
                .iter()
                .map(|value| match (&value.constant, value.data_type) {
                    (Some(Constant::Int(n)), DuckdbType::Signed { .. }) => Ok(*n),
                    _ => Err(unsupported("series")),
                })
                .collect::<Result<Vec<_>, _>>()?;
            let bounds = match integers.as_slice() {
                [stop] => (0, *stop, 1),
                [start, stop] => (*start, *stop, 1),
                [start, stop, step] => (*start, *stop, *step),
                _ => return Err(unsupported("series")),
            };
            Ok(steps(bounds, inclusive)?
                .into_iter()
                .map(|n| format!("CAST({n} AS BIGINT)"))
                .collect())
        }
    }
}

/// The values from `start` by `step` before `stop`, or through it when `inclusive`; DuckDB raises on a zero step.
fn steps((start, stop, step): (i128, i128, i128), inclusive: bool) -> Result<Vec<i128>, Refusal> {
    if step == 0 {
        return Err(unsupported("series step"));
    }
    let mut values = Vec::new();
    let mut value = start;
    while (step > 0 && (value < stop || inclusive && value == stop))
        || (step < 0 && (value > stop || inclusive && value == stop))
    {
        if values.len() >= CLICKHOUSE_SERIES_LIMIT {
            return Err(unsupported("series size"));
        }
        values.push(value);
        value += step;
    }
    Ok(values)
}

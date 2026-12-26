//! Table functions in `FROM`: `range`, `generate_series`, `unnest`, `repeat` and `repeat_row`, as BigQuery's `UNNEST` of an array.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::expressions::temporal::{
    instant_literal, naive_instant, zoned_instant,
};
use crate::duckdb::conversion::_helpers::support::scope::{Limits, Scope, Site, Source};
use crate::duckdb::conversion::_helpers::support::text::{interval_sql, quoted, string_literal};
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, outside, refused, refused_function,
    understood,
};
use crate::duckdb::conversion::constants::{
    GENERATE_ARRAY_LIMIT, JAVASCRIPT_RULE, JSON_ROOT_PATH, JSON_SYNTAX_RAISE_DIVERGENCE,
    MICROS_PER_DAY, SESSION_ZONE_DIVERGENCE,
};
use crate::duckdb::conversion::models::{Constant, DuckdbOptions, DuckdbType, Emitted, Span};

/// The functions whose one value column bears the function's name, which an alias replaces.
const NAMED_AFTER_ITSELF: &[&str] = &["range", "generate_series", "unnest"];

/// How a table function is written in `FROM`: its call, the alias and column list it gets, and whether `WITH ORDINALITY` numbers its rows.
struct Call<'a> {
    function: &'a Payload,
    name: String,
    alias: Option<String>,
    columns: Vec<String>,
    ordinality: bool,
}

/// The rows a table function returns: BigQuery's text for them in `FROM`, under `alias`, and their columns, each read by SQL.
struct Rows {
    sql: String,
    columns: Vec<(String, DuckdbType, String)>,
}

/// A table function in `FROM`, bare, under an alias, or as an implicit lateral call, as BigQuery's text and the source its columns are read from. Its arguments are known when converting, except `unnest`'s, which may read the relations before it, as BigQuery's `UNNEST` may.
pub(crate) fn table_function(
    node: &Value,
    block: &Scope,
    (log, options): (&ProvenanceLog, DuckdbOptions),
) -> Result<(String, Source), Refusal> {
    let call = call(node)?;
    let site = Site {
        log,
        scope: block,
        outputs: false,
        options,
        aggregates: false,
        limits: Limits::default(),
    };
    let qualifier = call.alias.clone().unwrap_or_else(|| call.name.clone());
    if block
        .columns
        .iter()
        .any(|(column, _)| column.eq_ignore_ascii_case(&qualifier))
    {
        return Err(refused(
            "from",
            format!("`{qualifier}` names both a relation and a column, which BigQuery reads apart"),
        ));
    }
    let rows = match call.name.as_str() {
        "range" => series(&call, &qualifier, site, false)?,
        "generate_series" => series(&call, &qualifier, site, true)?,
        "unnest" => unnested(&call, &qualifier, site)?,
        "repeat" => repeated(&call, &qualifier, site)?,
        "repeat_row" => repeated_row(&call, &qualifier, site)?,
        "json_each" | "json_tree" => json_rows(&call, &qualifier, site)?,
        "json_execute_serialized_sql" => {
            return Err(refused_function(
                &call.name,
                "BigQuery cannot execute a serialized DuckDB SQL syntax tree".to_owned(),
            ));
        }
        name => {
            return Err(refused(
                "function",
                format!("no rule reads the table function {name} in FROM"),
            ));
        }
    };
    named(call, qualifier, rows)
}

/// Keep every member, including duplicates, and number nodes from the original document root.
fn json_rows(call: &Call<'_>, qualifier: &str, site: Site<'_>) -> Result<Rows, Refusal> {
    plain_call(call)?;
    let args = list(call.function, "args")
        .iter()
        .map(|arg| expression(arg, site))
        .collect::<Result<Vec<_>, _>>()?;
    let (doc, path) = match args.as_slice() {
        [doc] => (doc, JSON_ROOT_PATH.to_owned()),
        [doc, path]
            if let Some(Constant::Text(s)) = &path.constant
                && s.strip_prefix("$.").is_some_and(|k| {
                    k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                        && !k.bytes().all(|byte| byte.is_ascii_digit())
                }) =>
        {
            (doc, string_literal(s))
        }
        _ => {
            return Err(refused(
                "function",
                format!(
                    "{} converts at the root or a constant top-level member whose name is not all digits",
                    call.name
                ),
            ));
        }
    };
    if doc.data_type != DuckdbType::Json {
        return Err(refused(
            "function",
            format!(
                "{} requires a typed JSON document for conversion",
                call.name
            ),
        ));
    }
    let _rule = site.log.rule(JAVASCRIPT_RULE);
    site.log
        .divergence(JSON_SYNTAX_RAISE_DIVERGENCE, &call.name);
    let alias = quoted(qualifier);
    let text = DuckdbType::Varchar;
    let id = DuckdbType::Unsigned { bits: 64 };
    Ok(Rows {
        sql: format!(
            "UNNEST(sqlbabel_{}({}, {path})) AS {alias}",
            call.name, doc.sql
        ),
        columns: vec![
            ("key".to_owned(), text, format!("{alias}.k")),
            ("value".to_owned(), DuckdbType::Json, format!("{alias}.val")),
            ("type".to_owned(), text, format!("{alias}.t")),
            ("atom".to_owned(), DuckdbType::Json, format!("{alias}.atom")),
            ("id".to_owned(), id, format!("CAST({alias}.idx AS INT64)")),
            (
                "parent".to_owned(),
                id,
                match call.name.as_str() {
                    "json_tree" => format!("CAST({alias}.parent_id AS INT64)"),
                    _ => "CAST(NULL AS INT64)".to_owned(),
                },
            ),
            ("fullkey".to_owned(), text, format!("{alias}.full_path")),
            ("path".to_owned(), text, format!("{alias}.base_path")),
        ],
    })
}

/// The call a `FROM` item makes, with its alias, column list and ordinality.
fn call(node: &Value) -> Result<Call<'_>, Refusal> {
    match node_kind(node) {
        Some(("function", function)) => Ok(Call {
            function: function_payload(function)?,
            name: function_name(function)?,
            alias: None,
            columns: Vec::new(),
            ordinality: false,
        }),
        Some(("alias", alias)) => {
            let alias = understood(alias, "alias", &["alias", "this", "column_aliases"])?;
            let Some(("function", function)) = node_kind(field(alias, "this")) else {
                return Err(refused(
                    "alias",
                    "no rule reads this aliased relation in FROM".to_owned(),
                ));
            };
            Ok(Call {
                function: function_payload(function)?,
                name: function_name(function)?,
                alias: Some(identifier(field(alias, "alias"))?),
                columns: list(alias, "column_aliases")
                    .iter()
                    .map(identifier)
                    .collect::<Result<_, _>>()?,
                ordinality: false,
            })
        }
        Some(("lateral", lateral)) => {
            let lateral = understood(
                lateral,
                "lateral",
                &["alias", "this", "implicit", "ordinality"],
            )?;
            let Some(("function", function)) = node_kind(field(lateral, "this")) else {
                return Err(refused(
                    "lateral",
                    "no rule reads a LATERAL subquery".to_owned(),
                ));
            };
            let ordinality = field(lateral, "ordinality")
                .get("boolean")
                .and_then(|value| value.get("value"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !flag(lateral, "implicit") || !ordinality {
                return Err(refused(
                    "lateral",
                    "no rule reads a LATERAL call other than WITH ORDINALITY".to_owned(),
                ));
            }
            Ok(Call {
                function: function_payload(function)?,
                name: function_name(function)?,
                alias: field(lateral, "alias").as_str().map(str::to_owned),
                columns: Vec::new(),
                ordinality,
            })
        }
        _ => Err(refused("from", "the relation is no single node".to_owned())),
    }
}

/// A table function call's fields, every one understood.
fn function_payload(function: &Value) -> Result<&Payload, Refusal> {
    understood(function, "function", &["name", "args", "set_quantifier"])
}

/// A table function's name, in lower case as DuckDB matches it.
fn function_name(function: &Value) -> Result<String, Refusal> {
    function
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| refused("function", "the function has no name".to_owned()))
}

/// The source the rows make: their columns renamed as the column list names them, else the value column of a function named after itself named after the alias, readable under its own name too.
fn named(call: Call<'_>, qualifier: String, rows: Rows) -> Result<(String, Source), Refusal> {
    if call.columns.len() > rows.columns.len() {
        return Err(refused(
            "alias",
            format!(
                "the column alias list names {} columns of a table function returning {}",
                call.columns.len(),
                rows.columns.len()
            ),
        ));
    }
    let mut columns = rows.columns;
    let mut hidden: Vec<(String, DuckdbType, String)> = Vec::new();
    match (call.columns.is_empty(), &call.alias) {
        (false, _) => {
            for ((name, _, _), alias) in columns.iter_mut().zip(&call.columns) {
                name.clone_from(alias);
            }
        }
        (true, Some(alias)) if NAMED_AFTER_ITSELF.contains(&call.name.as_str()) => {
            hidden.push(columns[0].clone());
            columns[0].0.clone_from(alias);
        }
        (true, _) => {}
    }
    Ok((
        rows.sql,
        Source {
            name: Some(qualifier),
            columns,
            structs: Vec::new(),
            hidden,
        },
    ))
}

/// `range` and `generate_series` of integers, or of TIMESTAMP or TIMESTAMPTZ values, known when converting, as `UNNEST(GENERATE_ARRAY(...))` or `UNNEST(GENERATE_TIMESTAMP_ARRAY(...))`: `range` stops before its end, `generate_series` at it. The last value is folded, so BigQuery's arrays, which include their end, hold DuckDB's rows. A TIMESTAMP series runs in UTC and is read as BigQuery's DATETIME. A series longer than BigQuery builds refuses.
fn series(
    call: &Call<'_>,
    qualifier: &str,
    site: Site<'_>,
    inclusive: bool,
) -> Result<Rows, Refusal> {
    plain_call(call)?;
    let args: Vec<Emitted> = list(call.function, "args")
        .iter()
        .map(|arg| expression(arg, site))
        .collect::<Result<_, _>>()?;
    let (array, data_type) = match args.first().map(|first| first.data_type) {
        Some(data_type @ (DuckdbType::TimestampTz | DuckdbType::Timestamp)) => {
            (timestamp_series(call, &args, inclusive, site)?, data_type)
        }
        _ => (
            integer_series(&call.name, &args, inclusive)?,
            DuckdbType::BIGINT,
        ),
    };
    let mut rows = unnest_rows(call, qualifier, (array, data_type), site);
    if data_type == DuckdbType::Timestamp {
        rows.columns[0].2 = format!("DATETIME({})", rows.columns[0].2);
    }
    Ok(rows)
}

/// An integer series as BigQuery's array: `GENERATE_ARRAY(first, last[, step])`, or an empty array.
pub(crate) fn integer_series(
    name: &str,
    args: &[Emitted],
    inclusive: bool,
) -> Result<String, Refusal> {
    let values: Vec<i128> = args
        .iter()
        .map(|arg| match (&arg.constant, arg.data_type.integer_range()) {
            (Some(Constant::Int(value)), Some(_))
                if (i128::from(i64::MIN)..=i128::from(i64::MAX)).contains(value) =>
            {
                Ok(*value)
            }
            _ => Err(outside(
                "function",
                format!("no rule converts {name} in FROM over values other than BIGINT constants"),
            )),
        })
        .collect::<Result<_, _>>()?;
    let (start, stop, step) = match values.as_slice() {
        [stop] => (0, *stop, 1),
        [start, stop] => (*start, *stop, 1),
        [start, stop, step] => (*start, *stop, *step),
        _ => {
            return Err(refused(
                "function",
                format!("{name} takes one to three arguments"),
            ));
        }
    };
    let count = series_length(name, (start, stop, step), inclusive)?;
    let last = start + (count - 1).max(0) * step;
    Ok(match (count, step) {
        (0, _) => "ARRAY<INT64>[]".to_owned(),
        (_, 1) => format!("GENERATE_ARRAY({start}, {last})"),
        _ => format!("GENERATE_ARRAY({start}, {last}, {step})"),
    })
}

/// A TIMESTAMPTZ or TIMESTAMP series as `GENERATE_TIMESTAMP_ARRAY(first, last, step)`: its ends TIMESTAMPTZ literals written with their offsets or TIMESTAMP literals read in UTC, its step a whole number of days, which DuckDB adds to a TIMESTAMPTZ in the session's zone, or of one smaller unit, and positive.
fn timestamp_series(
    call: &Call<'_>,
    args: &[Emitted],
    inclusive: bool,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let refusal = || {
        outside(
            "function",
            format!(
                "no rule converts {} in FROM other than over TIMESTAMP literals, or TIMESTAMPTZ literals with their offsets, and a positive step of days or of one smaller unit",
                call.name
            ),
        )
    };
    let [first, _, step] = args else {
        return Err(refusal());
    };
    let zoned = first.data_type == DuckdbType::TimestampTz;
    let read = match zoned {
        true => zoned_instant,
        false => naive_instant,
    };
    let texts: Vec<Option<i64>> = list(call.function, "args")
        .iter()
        .take(2)
        .map(|arg| timestamp_text(arg, zoned).and_then(read))
        .collect();
    let (Some(Some(start)), Some(Some(stop)), Some(Constant::Interval(span))) =
        (texts.first(), texts.get(1), &step.constant)
    else {
        return Err(refusal());
    };
    let micros = match *span {
        Span {
            months: 0,
            days: 0,
            micros,
        } => micros,
        Span {
            months: 0,
            days,
            micros: 0,
        } => {
            if zoned {
                site.log.divergence(SESSION_ZONE_DIVERGENCE, &call.name);
            }
            days * MICROS_PER_DAY
        }
        _ => return Err(refusal()),
    };
    if micros <= 0 {
        return Err(refusal());
    }
    let opening = match zoned {
        true => first.sql.clone(),
        false => instant_literal(*start),
    };
    let (start, stop, micros) = (i128::from(*start), i128::from(*stop), i128::from(micros));
    let count = series_length(&call.name, (start, stop, micros), inclusive)?;
    if count == 0 {
        return Ok("ARRAY<TIMESTAMP>[]".to_owned());
    }
    let last = i64::try_from(start + (count - 1) * micros).map_err(|_| refusal())?;
    Ok(format!(
        "GENERATE_TIMESTAMP_ARRAY({}, {}, {})",
        opening,
        instant_literal(last),
        interval_sql(*span)
    ))
}

/// The text of a TIMESTAMPTZ literal argument where `zoned`, else of a TIMESTAMP one; `None` for any other argument.
fn timestamp_text(arg: &Value, zoned: bool) -> Option<&str> {
    let cast = match node_kind(arg)? {
        ("cast", cast) => cast,
        ("literal", literal)
            if !zoned
                && literal.get("literal_type").and_then(Value::as_str) == Some("timestamp") =>
        {
            return literal.get("value").and_then(Value::as_str);
        }
        _ => return None,
    };
    let to = cast.get("to")?;
    let typed = to.get("data_type").and_then(Value::as_str) == Some("timestamp")
        && to.get("timezone").and_then(Value::as_bool).unwrap_or(false) == zoned;
    let Some(("literal", literal)) = node_kind(cast.get("this")?) else {
        return None;
    };
    typed
        .then(|| literal.get("value").and_then(Value::as_str))
        .flatten()
}

/// How many values a series from `start` by `step` holds before or at `stop`; refused for a zero step, on which DuckDB raises, and past the most BigQuery builds.
fn series_length(
    name: &str,
    (start, stop, step): (i128, i128, i128),
    inclusive: bool,
) -> Result<i128, Refusal> {
    if step == 0 {
        return Err(refused(
            "function",
            format!("DuckDB raises on {name} with a step of 0"),
        ));
    }
    let (span, size) = ((stop - start) * step.signum(), step.abs());
    let count = match (span.signum(), inclusive) {
        (-1, _) | (0, false) => 0,
        (_, true) => span / size + 1,
        (_, false) => (span + size - 1) / size,
    };
    if count > GENERATE_ARRAY_LIMIT {
        return Err(refused(
            "function",
            format!(
                "BigQuery builds no array of {count} values, where DuckDB's {name} returns them"
            ),
        ));
    }
    Ok(count)
}

/// `UNNEST(list)` of a list the relations before it may read, each element a row, as BigQuery's `UNNEST` returns it; a NULL or empty list returns no row in both.
fn unnested(call: &Call<'_>, qualifier: &str, site: Site<'_>) -> Result<Rows, Refusal> {
    let [arg] = list(call.function, "args") else {
        return Err(refused(
            "function",
            "no rule converts unnest in FROM other than of one list".to_owned(),
        ));
    };
    let list_value = expression(arg, site)?;
    let element = match list_value.data_type {
        DuckdbType::List(element) | DuckdbType::Array { element, .. } => element.get(),
        _ => {
            return Err(outside(
                "function",
                "unnest in FROM reads a list".to_owned(),
            ));
        }
    };
    if element == DuckdbType::Null {
        return Err(outside(
            "function",
            "no rule converts unnest of a list of untyped NULLs".to_owned(),
        ));
    }
    Ok(unnest_rows(
        call,
        qualifier,
        (list_value.sql, element),
        site,
    ))
}

/// `UNNEST(array) AS qualifier`, its one column read as `qualifier`; with `WITH ORDINALITY`, also `WITH OFFSET`, whose count from 0 the `ordinality` column adds one to.
fn unnest_rows(
    call: &Call<'_>,
    qualifier: &str,
    (array, data_type): (String, DuckdbType),
    site: Site<'_>,
) -> Rows {
    let mut sql = format!("UNNEST({array}) AS {}", quoted(qualifier));
    let mut columns = vec![(call.name.clone(), data_type, quoted(qualifier))];
    if call.ordinality {
        let offset = site.scope.fresh("n");
        sql.push_str(&format!(" WITH OFFSET AS {}", quoted(&offset)));
        columns.push((
            "ordinality".to_owned(),
            DuckdbType::BIGINT,
            format!("({} + 1)", quoted(&offset)),
        ));
    }
    Rows { sql, columns }
}

/// `repeat(value, n)`: `n` rows of one constant, its column named by the value's text as DuckDB names it.
fn repeated(call: &Call<'_>, qualifier: &str, site: Site<'_>) -> Result<Rows, Refusal> {
    plain_call(call)?;
    let [value, count] = list(call.function, "args") else {
        return Err(refused(
            "function",
            "repeat in FROM takes a value and a count".to_owned(),
        ));
    };
    let value = expression(value, site)?;
    let column = match &value.constant {
        Some(Constant::Text(text)) => text.clone(),
        Some(Constant::Int(number)) => number.to_string(),
        _ => {
            return Err(outside(
                "function",
                "no rule names the column of repeat in FROM of a value other than a text or integer constant".to_owned(),
            ));
        }
    };
    let rows = row_count(expression(count, site)?, "repeat")?;
    Ok(constant_rows(qualifier, &[(column, value)], rows))
}

/// `repeat_row(v0, v1, ..., num_rows := n)`: `n` rows of constants, their columns named `column0`, `column1`, ... as DuckDB names them.
fn repeated_row(call: &Call<'_>, qualifier: &str, site: Site<'_>) -> Result<Rows, Refusal> {
    plain_call(call)?;
    let mut values: Vec<(String, Emitted)> = Vec::new();
    let mut rows: Option<i128> = None;
    for arg in list(call.function, "args") {
        match node_kind(arg) {
            Some(("named_argument", named)) => {
                let named = understood(named, "named_argument", &["name", "value", "separator"])?;
                if !identifier(field(named, "name"))?.eq_ignore_ascii_case("num_rows") {
                    return Err(refused(
                        "function",
                        "repeat_row takes no named argument other than num_rows".to_owned(),
                    ));
                }
                rows = Some(row_count(
                    expression(field(named, "value"), site)?,
                    "repeat_row",
                )?);
            }
            _ => {
                let value = expression(arg, site)?;
                if value.constant.is_none() || value.data_type == DuckdbType::Null {
                    return Err(outside(
                        "function",
                        "no rule converts repeat_row of values other than typed constants"
                            .to_owned(),
                    ));
                }
                values.push((format!("column{}", values.len()), value));
            }
        }
    }
    let Some(rows) = rows.filter(|_| !values.is_empty()) else {
        return Err(refused(
            "function",
            "repeat_row takes values and num_rows".to_owned(),
        ));
    };
    Ok(constant_rows(qualifier, &values, rows))
}

/// A row count known when converting, from 0 to the most BigQuery builds.
fn row_count(count: Emitted, name: &str) -> Result<i128, Refusal> {
    match count.constant {
        Some(Constant::Int(rows)) if (0..=GENERATE_ARRAY_LIMIT).contains(&rows) => Ok(rows),
        _ => Err(refused(
            "function",
            format!(
                "no rule converts {name} in FROM other than for a count of rows known when converting"
            ),
        )),
    }
}

/// `(SELECT v AS c, ... FROM UNNEST(GENERATE_ARRAY(1, rows))) AS qualifier`, each column read under the qualifier.
fn constant_rows(qualifier: &str, values: &[(String, Emitted)], rows: i128) -> Rows {
    let items: Vec<String> = values
        .iter()
        .map(|(name, value)| format!("{} AS {}", value.sql, quoted(name)))
        .collect();
    let sql = format!(
        "(SELECT {} FROM UNNEST(GENERATE_ARRAY(1, {rows}))) AS {}",
        items.join(", "),
        quoted(qualifier)
    );
    let columns: Vec<(String, DuckdbType, String)> = values
        .iter()
        .map(|(name, value)| {
            (
                name.clone(),
                value.data_type,
                format!("{}.{}", quoted(qualifier), quoted(name)),
            )
        })
        .collect();
    Rows { sql, columns }
}

/// Refuses `WITH ORDINALITY` on a call other than `unnest`, and a call with `DISTINCT`.
fn plain_call(call: &Call<'_>) -> Result<(), Refusal> {
    let quantified = !matches!(
        field(call.function, "set_quantifier").as_str(),
        None | Some("none")
    );
    if call.ordinality || quantified {
        return Err(refused(
            "function",
            format!(
                "no rule converts {} in FROM with WITH ORDINALITY or DISTINCT",
                call.name
            ),
        ));
    }
    Ok(())
}

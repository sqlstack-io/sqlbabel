//! `JSON_TABLE` in `FROM`: a row for each item the row path selects, with columns of text as `JSON_VALUE` gives it, of jsonb as `JSON_QUERY` gives it, `EXISTS` columns as `JSON_EXISTS` gives them, and `FOR ORDINALITY`, each with PostgreSQL's default `NULL ON EMPTY` and `NULL ON ERROR`.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::jsonpath::{path_items, sql_json_call};
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::queries::records::RecordSource;
use crate::postgres::conversion::_helpers::support::scope::{Columns, Site};
use crate::postgres::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::postgres::conversion::_helpers::support::typing::{CastTarget, cast_target};
use crate::postgres::conversion::constants::{
    JSON_RULE, JSON_TABLE_KIND, RECORD_ELEMENT, SET_POSITION, TUPLE_NODE,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// A refusal of `JSON_TABLE` for `reason`.
fn unconverted(reason: &str) -> Refusal {
    refused(
        "keyword_call",
        format!("no rule converts JSON_TABLE {reason}"),
    )
}

/// A `JSON_TABLE` in `FROM`, under an alias or not, its arguments read in `site`, which holds the `FROM` items before it; `None` for any other source.
pub(crate) fn json_table_source(
    source: &Value,
    site: Site<'_>,
) -> Option<Result<RecordSource, Refusal>> {
    let (call, alias) = match node_kind(source)? {
        ("keyword_call", call) => (call, None),
        ("alias", aliased) => match node_kind(aliased.get("this")?)? {
            ("keyword_call", call) => {
                if !aliased
                    .get("column_aliases")
                    .and_then(Value::as_array)
                    .is_none_or(Vec::is_empty)
                {
                    return Some(Err(unconverted("with column aliases")));
                }
                (call, aliased.get("alias"))
            }
            _ => return None,
        },
        _ => return None,
    };
    if call.get("kind").and_then(Value::as_str) != Some(JSON_TABLE_KIND) {
        return None;
    }
    let _rule = site.log.rule(JSON_RULE);
    Some(table(call, alias, site))
}

/// The words of a `tuple` option, such as `COLUMNS` and its columns, as its keyword and the rest.
fn clause(node: &Value) -> Option<(&str, &[Value])> {
    let (kind, tuple) = node_kind(node)?;
    if kind != TUPLE_NODE {
        return None;
    }
    let (first, rest) = tuple.get("expressions")?.as_array()?.split_first()?;
    let keyword = first.get("var")?.get("this")?.as_str()?;
    Some((keyword, rest))
}

/// The rows of `JSON_TABLE(context, path COLUMNS (...))` as a DuckDB subquery, the name that qualifies its columns, and its columns; a path name, `PASSING`, `ON ERROR` and `NESTED PATH` are refused.
fn table(call: &Value, alias: Option<&Value>, site: Site<'_>) -> Result<RecordSource, Refusal> {
    let call = understood(call, "keyword_call", &["kind", "operands", "options"])?;
    let [context, path] = list(call, "operands") else {
        return Err(unconverted("without one context and one path"));
    };
    let [columns] = list(call, "options") else {
        return Err(unconverted("with a path name, PASSING or ON ERROR"));
    };
    let Some(("COLUMNS", definitions)) = clause(columns) else {
        return Err(unconverted("without its COLUMNS"));
    };
    let x = expression(context, site)?;
    let path = expression(path, site)?;
    let rows = path_items("json_table", (&x, &path))?;
    let item = typed(format!("r.{}", quoted(RECORD_ELEMENT)), PostgresType::Jsonb);
    let mut output: Columns = Vec::new();
    let mut items: Vec<String> = Vec::new();
    for definition in definitions {
        let (name, column) = column(definition, &item)?;
        if output.iter().any(|(known, _)| *known == name) {
            return Err(unconverted(&format!(
                "naming column {name} twice, which PostgreSQL rejects"
            )));
        }
        let ordinality = |sql: &str| sql.contains(&quoted(SET_POSITION));
        if ordinality(&column.sql) && items.iter().any(|item| ordinality(item)) {
            return Err(outside(
                "keyword_call",
                "PostgreSQL allows only one FOR ORDINALITY column".to_owned(),
            ));
        }
        items.push(format!("{} AS {}", column.sql, quoted(&name)));
        output.push((name, column.data_type));
    }
    let relation = match alias {
        Some(alias) => identifier(alias)?,
        None => "json_table".to_owned(),
    };
    let names: Vec<String> = output.iter().map(|(column, _)| quoted(column)).collect();
    Ok((
        format!(
            "(SELECT {} FROM unnest({rows}) WITH ORDINALITY AS r({}, {})) AS {}({})",
            items.join(", "),
            quoted(RECORD_ELEMENT),
            quoted(SET_POSITION),
            quoted(&relation),
            names.join(", ")
        ),
        relation,
        output,
    ))
}

/// One column of `COLUMNS (...)` over the row's item `item`: its name and its value.
fn column(definition: &Value, item: &Emitted) -> Result<(String, Emitted), Refusal> {
    use PostgresType as T;
    let Some(("keyword_call", call)) = node_kind(definition) else {
        return Err(unconverted("with this column"));
    };
    let call: &Payload = understood(call, "keyword_call", &["kind", "operands", "options"])?;
    let kind = field(call, "kind").as_str().unwrap_or_default();
    let (name, data_type) = match list(call, "operands") {
        [name] => (
            identifier(node_kind(name).map_or(name, |(_, payload)| payload))?,
            None,
        ),
        [name, data_type] => (
            identifier(node_kind(name).map_or(name, |(_, payload)| payload))?,
            Some(cast_target(
                node_kind(data_type).map_or(data_type, |(_, payload)| payload),
            )?),
        ),
        _ => return Err(unconverted(&format!("with this {kind} column"))),
    };
    let path = match list(call, "options") {
        [] if !name.contains('"') => format!("$.\"{name}\""),
        [option] => match clause(option) {
            Some(("PATH", [path])) => match node_kind(path) {
                Some(("literal", literal))
                    if literal.get("literal_type").and_then(Value::as_str) == Some("string") =>
                {
                    literal
                        .get("value")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                }
                _ => return Err(unconverted("with a path other than a string constant")),
            },
            _ => return Err(unconverted("with a column clause other than PATH")),
        },
        _ => return Err(unconverted("with a column clause other than PATH")),
    };
    let path = Emitted {
        literal: Some(Literal::Text(path.clone())),
        ..typed(quoted_text(&path), T::Text)
    };
    let value = match (kind, data_type) {
        ("FOR ORDINALITY", None) => typed(
            format!("CAST(r.{} AS INTEGER)", quoted(SET_POSITION)),
            T::Integer,
        ),
        ("EXISTS", Some(CastTarget::Exact(T::Boolean))) => {
            sql_json_call("JSON_EXISTS", (item, &path), "NONE")?
        }
        ("COLUMN", Some(CastTarget::Exact(T::Text))) => {
            sql_json_call("JSON_VALUE", (item, &path), "NONE")?
        }
        ("COLUMN", Some(CastTarget::Exact(T::Jsonb))) => {
            sql_json_call("JSON_QUERY", (item, &path), "NONE")?
        }
        _ => {
            return Err(unconverted(
                "with a column other than text, jsonb, a boolean EXISTS or FOR ORDINALITY",
            ));
        }
    };
    Ok((name, value))
}

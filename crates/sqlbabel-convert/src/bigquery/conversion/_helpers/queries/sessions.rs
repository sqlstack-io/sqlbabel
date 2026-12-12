//! `RANGE_SESSIONIZE(TABLE t, 'range', ['partition', ...][, 'MEETS' | 'OVERLAPS'])`: each row of `t` with the session its range joins, ranges ordered by start within each partition.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::queries::query::{Context, Source, relation};
use crate::bigquery::conversion::_helpers::support::guards::quoted_text;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside_function, quoted, understood,
};
use crate::bigquery::conversion::constants::{SESSION_UNBOUNDED_ERROR, TEMPORAL_RULE};

/// The function's name.
const SESSIONIZE: &str = "RANGE_SESSIONIZE";
/// The column holding each row's session.
const SESSION_COLUMN: &str = "session_range";
/// The columns the conversion adds, which a table column of the same name would shadow.
const HELPER_COLUMNS: [&str; 5] = [SESSION_COLUMN, "lo#", "hi#", "reach#", "session#"];

/// The relation `RANGE_SESSIONIZE(...) [AS name]` reads; `None` for any other relation.
pub(crate) fn sessionized(node: &Value, cx: Context<'_>) -> Option<Result<Source, Refusal>> {
    let (call, alias) = match node_kind(node)? {
        ("function", call) => (call, None),
        ("alias", aliased) => match node_kind(aliased.get("this")?)? {
            ("function", call) => (call, Some(aliased)),
            _ => return None,
        },
        _ => return None,
    };
    call.get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.eq_ignore_ascii_case(SESSIONIZE))
        .then(|| sessions(call, alias, cx))
}

fn sessions(call: &Value, alias: Option<&Value>, cx: Context<'_>) -> Result<Source, Refusal> {
    let _rule = cx.log.rule(TEMPORAL_RULE);
    let refuse = |reason: &str| Err(outside_function(SESSIONIZE, reason.to_owned()));
    let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
    let (table, range, partitions, option) = match list(call, "args") {
        [table, range, partitions] => (table, range, partitions, None),
        [table, range, partitions, option] => (table, range, partitions, Some(option)),
        _ => {
            return refuse(
                "RANGE_SESSIONIZE takes a table, a range column, partitions and an option",
            );
        }
    };
    let Some(("table_argument", table)) = node_kind(table) else {
        return refuse("no rule sessionizes a relation other than a TABLE argument");
    };
    let table = understood(table, "table_argument", &["prefix", "this"])?;
    let source = relation(&json!({ "expressions": [field(table, "this")] }), cx)?;
    let column = |name: Option<&str>| {
        let name = name?;
        source
            .columns
            .iter()
            .find(|(column, _)| column.eq_ignore_ascii_case(name))
    };
    let Some((range, range_type)) = column(text(range)) else {
        return refuse(
            "no rule sessionizes a range column not named by a string literal of the table's",
        );
    };
    if range_type.range_element().is_none() {
        return refuse("RANGE_SESSIONIZE sessionizes a RANGE column");
    }
    let unpartitioned = || {
        refuse(
            "no rule partitions sessions by other than an array literal of the table's column names",
        )
    };
    let names = match node_kind(partitions) {
        Some(("function", Value::Object(array)))
            if array.get("name").and_then(Value::as_str) == Some("ARRAY") =>
        {
            list(array, "args")
        }
        _ => return unpartitioned(),
    };
    let mut partitions: Vec<String> = Vec::new();
    for name in names {
        let Some((partition, _)) = column(text(name)) else {
            return unpartitioned();
        };
        partitions.push(quoted(partition));
    }
    let joins = match option.map(text) {
        None | Some(Some("MEETS")) => "<=",
        Some(Some("OVERLAPS")) => "<",
        Some(_) => {
            return refuse("no rule sessionizes by an option other than 'MEETS' or 'OVERLAPS'");
        }
    };
    let by = |extra: &str| {
        let mut keys = partitions.clone();
        keys.extend((!extra.is_empty()).then(|| extra.to_owned()));
        match keys.is_empty() {
            true => String::new(),
            false => format!("PARTITION BY {}", keys.join(", ")),
        }
    };
    let ordered = format!(
        "{} ORDER BY \"lo#\" NULLS FIRST, \"hi#\" NULLS FIRST",
        by("")
    )
    .trim_start()
    .to_owned();
    let outputs: Vec<String> = source
        .columns
        .iter()
        .map(|(name, _)| quoted(name))
        .collect();
    for helper in HELPER_COLUMNS {
        if let Some((taken, _)) = column(Some(helper)) {
            return refuse(&format!(
                "no rule sessionizes a table with a column named `{taken}`, which the conversion's own columns would shadow"
            ));
        }
    }
    let session = by("\"session#\"");
    let unbounded = format!(
        "bool_or(\"lo#\" IS NULL OR \"hi#\" IS NULL) OVER ({})",
        by("")
    );
    let r = quoted(range);
    let sql = format!(
        "(SELECT {}, CASE WHEN {unbounded} THEN error({}) \
         ELSE {{'lo': min(\"lo#\") OVER ({session}), 'hi': max(\"hi#\") OVER ({session})}} END AS {} \
         FROM (SELECT *, count(*) FILTER (WHERE NOT \"lo#\" {joins} \"reach#\") OVER ({ordered} ROWS UNBOUNDED PRECEDING) AS \"session#\" \
         FROM (SELECT *, max(\"hi#\") OVER ({ordered} ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) AS \"reach#\" \
         FROM (SELECT *, struct_extract({r}, 'lo') AS \"lo#\", struct_extract({r}, 'hi') AS \"hi#\" FROM {}))))",
        outputs.join(", "),
        quoted_text(SESSION_UNBOUNDED_ERROR),
        quoted(SESSION_COLUMN),
        source.sql,
    );
    let mut columns = source.columns.clone();
    columns.push((SESSION_COLUMN.to_owned(), *range_type));
    let name = match alias {
        Some(alias) => Some(identifier(field(
            understood(alias, "alias", &["this", "alias", "alias_explicit_as"])?,
            "alias",
        ))?),
        None => None,
    };
    Ok(Source {
        sql,
        alias: name.clone(),
        qualifier: name,
        columns,
        ..Source::default()
    })
}

/// A string literal's text; `None` for any other node.
fn text(node: &Value) -> Option<&str> {
    match node_kind(node)? {
        ("literal", literal)
            if literal.get("literal_type").and_then(Value::as_str) == Some("string") =>
        {
            literal.get("value").and_then(Value::as_str)
        }
        _ => None,
    }
}

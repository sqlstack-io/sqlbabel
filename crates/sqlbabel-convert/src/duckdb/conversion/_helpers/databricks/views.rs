//! Bind a view to the case's table, tracking its columns through rename and drop.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert_from, local_table, tree, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, name};
use crate::duckdb::conversion::_helpers::databricks::query::project;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, node_kind, understood};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn definition(
    node: &Value,
    table: &str,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, Input), Refusal> {
    let view = understood(
        node,
        "create_view",
        &[
            "name",
            "columns",
            "query",
            "security_sql_style",
            "or_replace",
        ],
    )?;
    let query = &node["query"]["select"];
    let fields = understood(query, "select", &["expressions", "from", "where_clause"])?;
    let from = understood(&query["from"], "from", &["expressions"])?;
    if !matches!(list(from, "expressions"), [source] if local_table(&source["table"])?.eq_ignore_ascii_case(table))
    {
        return Err(unsupported("a view must read the setup table"));
    }
    let items = list(fields, "expressions");
    if !items.iter().all(|item| item.get("column").is_some()) {
        return Err(unsupported("a view requires plain columns"));
    }
    let (projection, mut output) = project(items, Some(input), log)?;
    let mut aliases: Vec<String> = Vec::new();
    for column in list(view, "columns") {
        understood(column, "column", &["name"])?;
        let key = name(&column["name"])?;
        if aliases.iter().any(|alias| alias.eq_ignore_ascii_case(&key)) {
            return Err(unsupported("view column names must be distinct"));
        }
        aliases.push(key);
    }
    let mut sql = String::new();
    if !aliases.is_empty() {
        if aliases.len() != output.columns.len() {
            return Err(unsupported("view column count differs"));
        }
        sql.push_str(&format!(" (`{}`)", aliases.join("`, `")));
        for ((key, _), alias) in output.columns.iter_mut().zip(aliases) {
            *key = alias;
        }
    }
    sql.push_str(&format!(" AS SELECT {projection} FROM `{table}`"));
    if !query["where_clause"].is_null() {
        let predicate = understood(&query["where_clause"], "where", &["this"])?;
        let (test, ty) = expression(field(predicate, "this"), input, log)?;
        if ty != DuckdbType::Boolean {
            return Err(unsupported("expected a Boolean view predicate"));
        }
        sql.push_str(&format!(" WHERE {test}"));
    }
    Ok((sql, output))
}

pub(super) fn table_projection(
    query: &Value,
    (table, input): (&str, &Input),
    log: &ProvenanceLog,
) -> Result<(String, Input), Refusal> {
    let fields = understood(query, "select", &["expressions", "from", "where_clause"])?;
    let from = understood(&query["from"], "from", &["expressions"])?;
    if !matches!(list(from, "expressions"), [source] if local_table(&source["table"])?.eq_ignore_ascii_case(table))
    {
        return Err(unsupported("the projection must read the setup table"));
    }
    let (projection, output) = project(list(fields, "expressions"), Some(input), log)?;
    let sql = format!("USING DELTA AS SELECT {projection} FROM `{table}`");
    if query["where_clause"].is_null() {
        return Ok((sql, output));
    }
    let predicate = understood(&query["where_clause"], "where", &["this"])?;
    let (test, ty) = expression(field(predicate, "this"), input, log)?;
    if ty != DuckdbType::Boolean {
        return Err(unsupported("expected a Boolean table predicate"));
    }
    Ok((format!("{sql} WHERE {test}"), output))
}

/// Materialise a projection once, either replacing its source or feeding an insert back into it.
pub(crate) fn table_as(
    node: &Value,
    rest: &[Expression],
    (table, input): (&str, &Input),
    log: &ProvenanceLog,
) -> Result<Vec<String>, Refusal> {
    understood(node, "create_table", &["name", "as_select", "or_replace"])?;
    let key = local_table(&node["name"])?;
    let query = &node["as_select"]["select"];
    if query["where_clause"].is_null() {
        return Err(unsupported("expected a filtered projection"));
    }
    let (projection, output) = table_projection(query, (table, input), log)?;
    let body = format!("TABLE `{key}` {projection}");
    match (
        node["or_replace"] == true,
        key.eq_ignore_ascii_case(table),
        rest,
    ) {
        (true, true, []) => Ok(vec![checked(format!("CREATE OR REPLACE {body}"))?]),
        (false, false, [drop, recreate, write]) => {
            let drop = tree(drop)?;
            let fields = understood(&drop["drop_table"], "drop_table", &["names"])?;
            let next = tree(recreate)?;
            let next = &next["create_table"];
            if !matches!(list(fields, "names"), [name] if local_table(name)?.eq_ignore_ascii_case(&key))
                || !local_table(&next["name"])?.eq_ignore_ascii_case(&key)
            {
                return Err(unsupported(
                    "only the new projection may be dropped and recreated",
                ));
            }
            let mut sql = vec![
                checked(format!("CREATE {body}"))?,
                checked(format!("DROP TABLE `{key}`"))?,
            ];
            sql.extend(table_as(
                next,
                std::slice::from_ref(write),
                (table, input),
                log,
            )?);
            Ok(sql)
        }
        (false, false, [write]) => Ok(vec![
            checked(format!("CREATE {body}"))?,
            insert_from(
                &tree(write)?["insert"],
                (table, input),
                (&key, &output),
                log,
            )?,
        ]),
        _ => Err(unsupported("only the setup table may be replaced")),
    }
}

pub(crate) fn view_mutations(
    statements: &[Expression],
    table: &str,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Vec<String>, Refusal> {
    let mut view: Option<(String, Input)> = None;
    let mut result: Vec<String> = Vec::new();
    for item in statements {
        let statement = tree(item)?;
        let (kind, node) =
            node_kind(&statement).ok_or_else(|| unsupported("expected a view operation"))?;
        let sql = match (kind, &view) {
            ("create_view", None) => {
                let key = local_table(&node["name"])?;
                if key.eq_ignore_ascii_case(table) {
                    return Err(unsupported("the view must not replace its input"));
                }
                let (body, columns) = definition(node, table, input, log)?;
                let sql = format!("CREATE VIEW `{key}`{body}");
                view = Some((key, columns));
                checked(sql)?
            }
            ("insert", Some((key, columns))) => {
                insert_from(node, (table, input), (key, columns), log)?
            }
            ("drop_view" | "alter_view", Some((key, columns)))
                if local_table(&node["name"])?.eq_ignore_ascii_case(key) =>
            {
                if matches!(kind, "drop_view") {
                    understood(node, kind, &["name"])?;
                    let sql = format!("DROP VIEW `{key}`");
                    view = None;
                    checked(sql)?
                } else {
                    let fields = understood(node, kind, &["name", "actions"])?;
                    let [action] = list(fields, "actions") else {
                        return Err(unsupported("expected one view rename"));
                    };
                    let next = local_table(&action["Rename"])?;
                    if next.eq_ignore_ascii_case(table) || next.eq_ignore_ascii_case(key) {
                        return Err(unsupported("expected a fresh view name"));
                    }
                    let sql = format!("ALTER VIEW `{key}` RENAME TO `{next}`");
                    view = Some((next, columns.clone()));
                    checked(sql)?
                }
            }
            _ => return Err(unsupported("expected an operation on the case's view")),
        };
        result.push(sql);
    }
    Ok(result)
}

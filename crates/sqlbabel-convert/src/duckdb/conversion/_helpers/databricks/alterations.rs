//! Delta schema changes on tables created by the case.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, column_type, destination, insert, insert_from, local_table, mutation, tree,
    unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::name;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::tree::{list, node_kind, understood};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

pub(crate) fn column_comment(node: &Value, table: &str, input: &Input) -> Result<String, Refusal> {
    understood(node, "comment", &["this", "kind", "expression"])?;
    let column = &node["this"]["column"];
    understood(column, "column", &["name", "table"])?;
    let (key, _) = destination(&column["name"], input)?;
    let text = literal(&node["expression"])?;
    if !matches!(node["kind"].as_str(), Some("COLUMN"))
        || !name(&column["table"])?.eq_ignore_ascii_case(table)
        || text.contains(['\'', '\\', '$', '\0'])
    {
        return Err(unsupported("expected a literal comment on a local column"));
    }
    checked(format!(
        "ALTER TABLE `{table}` ALTER COLUMN `{key}` COMMENT '{text}'"
    ))
}

pub(crate) fn relation_comment(
    node: &Value,
    relation: &str,
    view: bool,
) -> Result<String, Refusal> {
    understood(node, "comment", &["this", "kind", "expression"])?;
    let kind = if view { "VIEW" } else { "TABLE" };
    if node["kind"] != kind || !local_table(&node["this"]["table"])?.eq_ignore_ascii_case(relation)
    {
        return Err(unsupported("comment must target the declared relation"));
    }
    let text = if node["expression"].get("null").is_some() {
        "NULL".to_owned()
    } else {
        let value = literal(&node["expression"])?;
        if value.is_empty() || value.contains(['\'', '\\', '$', '\0']) {
            return Err(unsupported("expected a nonempty plain literal comment"));
        }
        format!("'{value}'")
    };
    checked(format!("COMMENT ON TABLE `{relation}` IS {text}"))
}

pub(crate) fn comment_view(node: &Value, table: &str) -> Result<String, Refusal> {
    understood(
        node,
        "create_view",
        &["name", "query", "security_sql_style"],
    )?;
    let view = local_table(&node["name"])?;
    let query = &node["query"]["select"];
    let fields = understood(query, "select", &["expressions", "from"])?;
    let from = understood(&query["from"], "from", &["expressions"])?;
    let [item] = list(fields, "expressions") else {
        return Err(unsupported("expected a view over all table columns"));
    };
    understood(&item["star"], "star", &[])?;
    if view.eq_ignore_ascii_case(table)
        || !matches!(list(from, "expressions"), [source] if local_table(&source["table"])?.eq_ignore_ascii_case(table))
    {
        return Err(unsupported("expected a fresh view of the declared table"));
    }
    Ok(view)
}

fn action<'a>(statement: &'a Value, table: &str) -> Result<(&'a str, &'a Value), Refusal> {
    let node = &statement["alter_table"];
    let fields = understood(node, "alter_table", &["name", "actions", "if_exists"])?;
    if !local_table(&node["name"])?.eq_ignore_ascii_case(table) {
        return Err(unsupported("ALTER requires the declared table"));
    }
    let [change] = list(fields, "actions") else {
        return Err(unsupported("expected a single ALTER action"));
    };
    node_kind(change).ok_or_else(|| unsupported("unknown ALTER action"))
}

pub(crate) fn rename_source(
    target: (&str, &Input),
    (table, columns): (&str, &Input),
    (rename, write): (&Expression, &Expression),
    log: &ProvenanceLog,
) -> Result<Vec<String>, Refusal> {
    let statement = tree(rename)?;
    let ("RenameTable", payload) = action(&statement, table)? else {
        return Err(unsupported("expected a source table rename"));
    };
    let next = local_table(payload)?;
    if table.eq_ignore_ascii_case(target.0)
        || next.eq_ignore_ascii_case(table)
        || next.eq_ignore_ascii_case(target.0)
    {
        return Err(unsupported("the source table needs a fresh name"));
    }
    Ok(vec![
        checked(format!("ALTER TABLE `{table}` RENAME TO `{next}`"))?,
        insert_from(&tree(write)?["insert"], target, (&next, columns), log)?,
    ])
}

pub(crate) fn alter_columns(
    statements: &[Expression],
    (table, input): (&str, &Input),
    create: &str,
    log: &ProvenanceLog,
) -> Result<(String, Vec<String>), Refusal> {
    let (first, rest) = statements
        .split_first()
        .ok_or_else(|| unsupported("expected ALTER TABLE"))?;
    let statement = tree(first)?;
    let mut output = input.clone();
    let (change, property) = match action(&statement, table)? {
        ("AddColumn", payload) => {
            understood(payload, "add_column", &["column"])?;
            let column = &payload["column"];
            understood(column, "column", &["name", "data_type"])?;
            let key = name(&column["name"])?;
            if !column["nullable"].is_null()
                || input
                    .columns
                    .iter()
                    .any(|(other, _)| key.eq_ignore_ascii_case(other))
            {
                return Err(unsupported("expected a fresh nullable column"));
            }
            let (sql, ty) = column_type(&column["data_type"], true)?;
            output.columns.push((key.clone(), ty));
            let mut writes = vec![checked(format!(
                "ALTER TABLE `{table}` ADD COLUMNS (`{key}` {sql})"
            ))?];
            for item in rest {
                writes.push(mutation(&tree(item)?, table, &output, log)?);
            }
            return Ok((create.to_owned(), writes));
        }
        ("DropColumn", payload) => {
            understood(payload, "drop_column", &["name"])?;
            let (key, _) = destination(&payload["name"], input)?;
            output.columns.retain(|(name, _)| name != &key);
            if output.columns.is_empty() {
                return Err(unsupported("cannot drop the last column"));
            }
            (
                format!("DROP COLUMN `{key}`"),
                "'delta.columnMapping.mode' = 'name'",
            )
        }
        ("RenameColumn", payload) => {
            understood(payload, "rename_column", &["old_name", "new_name"])?;
            let (old, _) = destination(&payload["old_name"], input)?;
            let next = name(&payload["new_name"])?;
            if input
                .columns
                .iter()
                .any(|(key, _)| key.eq_ignore_ascii_case(&next))
            {
                return Err(unsupported("column already exists"));
            }
            for (key, _) in &mut output.columns {
                if key == &old {
                    key.clone_from(&next);
                }
            }
            (
                format!("RENAME COLUMN `{old}` TO `{next}`"),
                "'delta.columnMapping.mode' = 'name'",
            )
        }
        ("AlterColumn", payload) => {
            understood(payload, "alter_column", &["name", "action"])?;
            let (key, ty) = destination(&payload["name"], input)?;
            let change = &payload["action"];
            if !matches!(ty, DuckdbType::Signed { bits: 32 }) {
                return Err(unsupported("expected an integer column"));
            }
            if let Some(value) = change.get("SetDefault") {
                let number = value["literal"]["value"]
                    .as_str()
                    .filter(|_| matches!(value["literal"]["literal_type"].as_str(), Some("number")))
                    .ok_or_else(|| unsupported("expected an integer default"))?
                    .parse::<i32>()
                    .map_err(|_| unsupported("expected a 32-bit integer default"))?;
                (
                    format!("ALTER COLUMN `{key}` SET DEFAULT {number}"),
                    "'delta.feature.allowColumnDefaults' = 'supported'",
                )
            } else {
                let data = &change["SetDataType"];
                understood(data, "set_data_type", &["data_type"])?;
                understood(&data["data_type"], "data_type", &["data_type"])?;
                if !matches!(data["data_type"]["data_type"].as_str(), Some("big_int")) {
                    return Err(unsupported("expected widening to BIGINT"));
                }
                for (column, ty) in &mut output.columns {
                    if column == &key {
                        *ty = DuckdbType::Signed { bits: 64 };
                    }
                }
                (
                    format!("ALTER COLUMN `{key}` TYPE BIGINT"),
                    "'delta.enableTypeWidening' = 'true'",
                )
            }
        }
        _ => return Err(unsupported("unsupported Delta column alteration")),
    };
    let create = checked(format!("{create} TBLPROPERTIES ({property})"))?;
    let mut converted = vec![checked(format!("ALTER TABLE `{table}` {change}"))?];
    for item in rest {
        let statement = tree(item)?;
        let write = statement
            .get("insert")
            .ok_or_else(|| unsupported("only INSERT can follow a column alteration"))?;
        converted.push(insert(write, table, &output, log)?);
    }
    Ok((create, converted))
}

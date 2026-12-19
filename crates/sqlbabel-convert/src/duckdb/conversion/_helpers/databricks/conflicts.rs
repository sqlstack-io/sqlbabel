//! Enforce one primary-key conflict write over a closed, distinct literal seed.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert, local_table, table_definition, tree, unsupported, value,
};
use crate::duckdb::conversion::_helpers::databricks::joined_mutations::{integer_key, unique_key};
use crate::duckdb::conversion::_helpers::support::tree::{list, understood};
use crate::duckdb::conversion::models::{ConvertedEffect, DatabricksInput, DuckdbType};

pub(crate) fn conflict_insert(
    create: &Expression,
    seed: &Expression,
    write: &Value,
    probe: &str,
) -> Result<ConvertedEffect, Refusal> {
    let mut declaration = tree(create)?;
    let table_node = declaration
        .get_mut("create_table")
        .ok_or_else(|| unsupported("expected CREATE TABLE"))?;
    let Some(first) = table_node
        .get_mut("columns")
        .and_then(|columns| columns.get_mut(0))
    else {
        return Err(unsupported("expected a primary key on the first column"));
    };
    if first["primary_key"] != true || first["constraints"] != serde_json::json!(["PrimaryKey"]) {
        return Err(unsupported("expected one primary key"));
    }
    first["primary_key"] = Value::Null;
    first["constraints"] = Value::Null;
    let (table, input, sql) = table_definition(table_node)?;
    let [(key, DuckdbType::Signed { bits: 32 }), (field, ty)] = input.columns.as_slice() else {
        return Err(unsupported("expected an INTEGER key and one value"));
    };
    let log = ProvenanceLog::default();
    let seed = tree(seed)?;
    unique_key(&seed["insert"], &input, key)?;
    let initial = insert(&seed["insert"], &table, &input, &log)?;
    understood(
        write,
        "insert",
        &["table", "query", "conflict_action", "on_conflict"],
    )?;
    if !probe.eq_ignore_ascii_case(&table)
        || !local_table(&write["table"])?.eq_ignore_ascii_case(&table)
    {
        return Err(unsupported(
            "the conflict write must target the probed table",
        ));
    }
    let matched = if matches!(write["conflict_action"].as_str(), Some("REPLACE"))
        && write["on_conflict"].is_null()
    {
        format!("WHEN MATCHED THEN UPDATE SET `{field}` = `s`.`v` ")
    } else {
        let action = &write["on_conflict"]["on_conflict"];
        understood(action, "on_conflict", &["do_nothing"])?;
        if !write["conflict_action"].is_null() || action["do_nothing"] != true {
            return Err(unsupported("expected ON CONFLICT DO NOTHING"));
        }
        String::new()
    };
    let values = understood(&write["query"]["values"], "values", &["expressions"])?;
    let [row] = list(values, "expressions") else {
        return Err(unsupported("expected one conflict row"));
    };
    let row = understood(row, "row", &["expressions"])?;
    let [id, payload] = list(row, "expressions") else {
        return Err(unsupported("expected a full conflict row"));
    };
    let id = integer_key(id)?;
    let payload = value(payload, *ty, &DatabricksInput::default(), &log)?;
    let sql_merge = checked(format!(
        "MERGE INTO `{table}` AS `t` USING (SELECT {id} AS `k`, {payload} AS `v`) AS `s` ON `t`.`{key}` = `s`.`k` {matched}WHEN NOT MATCHED THEN INSERT (`{key}`, `{field}`) VALUES (`s`.`k`, `s`.`v`)"
    ))?;
    Ok(ConvertedEffect {
        setup: vec![sql, initial],
        statements: vec![sql_merge],
        probes: vec![checked(format!("SELECT * FROM `{table}`"))?],
        provenance: log.finish(),
    })
}

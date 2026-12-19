//! Copy the complete inventory of a fresh one-table database without copying its rows.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::checks::created_table_probe;
use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert, simple_table, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::name;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::tree::{list, understood};
use crate::duckdb::conversion::models::ConvertedEffect;

fn destination(attach: &Value, copy: &Value) -> Result<String, Refusal> {
    understood(attach, "attach", &["this"])?;
    let alias = &attach["this"]["alias"];
    understood(alias, "alias", &["alias", "this", "alias_explicit_as"])?;
    let db = name(&alias["alias"])?;
    let fields = understood(copy, "copy", &["this", "files", "params"])?;
    if !matches!(literal(&alias["this"])?, ":memory:")
        || matches!(
            db.to_ascii_lowercase().as_str(),
            "memory" | "main" | "system" | "temp"
        )
        || !name(&copy["this"]["identifier"])?.eq_ignore_ascii_case("memory")
        || !matches!(list(fields, "files"), [file] if name(&file["identifier"])?.eq_ignore_ascii_case(&db))
        || !matches!(list(fields, "params"), [param] if param["name"] == "schema" && understood(param, "parameter", &["name"]).is_ok())
    {
        return Err(unsupported(
            "expected schema-only COPY into a fresh memory database",
        ));
    }
    Ok(db)
}

pub(crate) fn copy_schema(
    (create, seed): (&Value, &Value),
    (attach, copy): (&Value, &Value),
    probe: &str,
) -> Result<ConvertedEffect, Refusal> {
    let db = destination(attach, copy)?;
    let (table, input, sql) = simple_table(create, true)?;
    if !format!("{db}.{table}").eq_ignore_ascii_case(probe) || seed["query"].get("values").is_none()
    {
        return Err(unsupported(
            "expected a literal seed and the copied table as probe",
        ));
    }
    let log = ProvenanceLog::default();
    let rows = insert(seed, &table, &input, &log)?;
    let columns = checked(format!(
        "SELECT column_name, CAST(ordinal_position AS BIGINT) AS pos, CASE data_type WHEN 'INT' THEN 'INTEGER' WHEN 'STRING' THEN 'VARCHAR' ELSE data_type END AS kind, is_nullable FROM information_schema.columns WHERE table_schema = current_schema() AND table_name = '{}'",
        table.to_ascii_lowercase()
    ))?;
    Ok(ConvertedEffect {
        setup: vec![
            sql.clone(),
            rows,
            checked("CREATE SCHEMA `s1`".to_owned())?,
            checked("USE SCHEMA `s1`".to_owned())?,
        ],
        statements: vec![sql],
        probes: vec![created_table_probe(&table)?, columns],
        provenance: log.finish(),
    })
}

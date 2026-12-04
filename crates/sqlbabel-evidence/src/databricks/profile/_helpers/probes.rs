//! An effect case's probes as Databricks queries, with the columns and row order of the DuckDB probes conversion writes.

use serde_json::Value;

use crate::cases::models::{CatalogueKind, StateProbe};
use crate::databricks::profile::_helpers::case_names::parsed_tree;
use crate::databricks::profile::_helpers::effect_scope::executed_statements;
use crate::databricks::profile::constants::{
    CASE_SCHEMA_MARK, CATALOG_QUALIFIED_TABLES_PROBE_SQL, HOME_CATALOG_MARK,
    QUALIFIED_TABLES_PROBE_SQL, SESSION_PROBE_SQL, TABLES_PROBE_SQL, TIME_ZONE_SETTING,
    USE_CATALOG_KIND, USE_NODE,
};

/// The Databricks query reading `probe`: a table's rows ordered by every column, the tables and views of the case's schema, or the time zone; with `qualified`, the table and the schema named by the recorder's mark of the case schema, and with `catalog` too, read from the home catalog by its mark.
pub(crate) fn databricks_probe(
    probe: &StateProbe,
    (qualified, catalog): (bool, bool),
) -> Result<String, String> {
    match (probe.catalogue, probe.table.as_deref(), qualified, catalog) {
        (None, Some(table), false, _) => Ok(format!("SELECT * FROM {table} ORDER BY ALL")),
        (None, Some(table), true, false) => Ok(format!(
            "SELECT * FROM {CASE_SCHEMA_MARK}.{table} ORDER BY ALL"
        )),
        (None, Some(table), true, true) => Ok(format!(
            "SELECT * FROM {HOME_CATALOG_MARK}.{CASE_SCHEMA_MARK}.{table} ORDER BY ALL"
        )),
        (Some(CatalogueKind::Tables), None, false, _) => Ok(TABLES_PROBE_SQL.to_owned()),
        (Some(CatalogueKind::Tables), None, true, false) => {
            Ok(QUALIFIED_TABLES_PROBE_SQL.to_owned())
        }
        (Some(CatalogueKind::Tables), None, true, true) => {
            Ok(CATALOG_QUALIFIED_TABLES_PROBE_SQL.to_owned())
        }
        (Some(CatalogueKind::Session), None, _, _) if probe.names == [TIME_ZONE_SETTING] => {
            Ok(SESSION_PROBE_SQL.to_owned())
        }
        (kind, _, _, _) => Err(format!(
            "no Databricks query reads the {} probe as DuckDB does",
            kind.map_or("table rows", CatalogueKind::name)
        )),
    }
}

/// Whether any of `statements`, or a statement one runs nested, is `USE`, which moves the session to another schema before the probes read it, and whether one moves it to another catalog.
pub(crate) fn moves_schema(statements: &[String]) -> Result<(bool, bool), String> {
    let mut moved = (false, false);
    for statement in statements {
        let Some(tree) = parsed_tree(statement)? else {
            continue;
        };
        for (executed, _) in executed_statements(tree, false)? {
            if let Some(payload) = executed.get(USE_NODE) {
                moved.0 = true;
                moved.1 |= payload.get("kind").and_then(Value::as_str) == Some(USE_CATALOG_KIND);
            }
        }
    }
    Ok(moved)
}

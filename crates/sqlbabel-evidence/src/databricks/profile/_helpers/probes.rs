//! An effect case's probes as Databricks queries, with the columns and row order of the DuckDB probes conversion writes.

use crate::cases::models::{CatalogueKind, StateProbe};
use crate::databricks::profile::constants::{
    SESSION_PROBE_SQL, TABLES_PROBE_SQL, TIME_ZONE_SETTING,
};

/// The Databricks query reading `probe`: a table's rows ordered by every column, the tables and views of the case's schema, or the time zone.
pub(crate) fn databricks_probe(probe: &StateProbe) -> Result<String, String> {
    match (probe.catalogue, probe.table.as_deref()) {
        (None, Some(table)) => Ok(format!("SELECT * FROM {table} ORDER BY ALL")),
        (Some(CatalogueKind::Tables), None) => Ok(TABLES_PROBE_SQL.to_owned()),
        (Some(CatalogueKind::Session), None) if probe.names == [TIME_ZONE_SETTING] => {
            Ok(SESSION_PROBE_SQL.to_owned())
        }
        (kind, _) => Err(format!(
            "no Databricks query reads the {} probe as DuckDB does",
            kind.map_or("table rows", CatalogueKind::name)
        )),
    }
}

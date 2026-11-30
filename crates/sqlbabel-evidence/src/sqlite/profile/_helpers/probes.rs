//! An effect case's probes as SQLite queries, with the columns of the DuckDB probes conversion writes.

use crate::cases::models::{CatalogueKind, StateProbe};
use crate::sqlite::profile::constants::TABLES_PROBE_SQL;

/// The SQLite query reading `probe`: a table's rows ordered by their first column, the case's tables and views, or a table's named indexes. A probe passes only when DuckDB's rows equal these in order, so an order that ties never passes a different state; it can only fail one that matches.
pub(crate) fn sqlite_probe(probe: &StateProbe) -> Result<String, String> {
    match (probe.catalogue, probe.table.as_deref()) {
        (None, Some(table)) => Ok(format!("SELECT * FROM {table} ORDER BY 1")),
        (Some(CatalogueKind::Tables), None) => Ok(TABLES_PROBE_SQL.to_owned()),
        (Some(CatalogueKind::Indexes), Some(table)) => {
            let quoted: Vec<String> = probe.names.iter().map(|name| format!("'{name}'")).collect();
            Ok(format!(
                "SELECT name, \"unique\" AS is_unique FROM pragma_index_list('{table}') \
                 WHERE name IN ({}) ORDER BY 1, 2",
                quoted.join(", ")
            ))
        }
        (kind, _) => Err(format!(
            "no SQLite query reads the {} probe as DuckDB does",
            kind.map_or("table rows", CatalogueKind::name)
        )),
    }
}

//! An effect case's probes as DuckDB queries, with the columns and row order of the SQLite probes the recorder runs.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::support::tree::{quoted, refused};
use crate::sqlite::conversion::constants::{
    INDEXES_PROBE, ROWS_PROBE, TABLES_PROBE, TABLES_PROBE_QUERY,
};
use crate::sqlite::conversion::models::EffectProbe;

/// The DuckDB query reading `probe`: a table's rows, the case's tables and views, or a table's named indexes. SQLite orders a table's rows by their first column alone, so a case whose rows tie on it fails rather than passing on DuckDB's order of the tie.
pub(crate) fn duckdb_probe(probe: &EffectProbe) -> Result<String, Refusal> {
    match (probe.catalogue.as_deref(), probe.table.as_deref()) {
        (None, Some(table)) if plain_name(table) => {
            Ok(format!("SELECT * FROM {} ORDER BY ALL", quoted(table)))
        }
        (Some(TABLES_PROBE), None) => Ok(TABLES_PROBE_QUERY.to_owned()),
        (Some(INDEXES_PROBE), Some(table)) if plain_name(table) => {
            if probe.names.is_empty() || !probe.names.iter().all(|name| plain_name(name)) {
                return Err(refused(
                    "probe",
                    "the indexes probe names no plain index names".to_owned(),
                ));
            }
            let names: Vec<String> = probe.names.iter().map(|name| format!("'{name}'")).collect();
            Ok(format!(
                "SELECT index_name AS name, is_unique::BIGINT AS is_unique FROM duckdb_indexes() \
                 WHERE table_name = '{table}' AND index_name IN ({}) ORDER BY ALL",
                names.join(", ")
            ))
        }
        (kind, _) => Err(refused(
            "probe",
            format!(
                "no rule reads the {} probe on DuckDB",
                kind.unwrap_or(ROWS_PROBE)
            ),
        )),
    }
}

/// Whether `name` is a lower-case identifier, which SQLite and DuckDB both read as written.
fn plain_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

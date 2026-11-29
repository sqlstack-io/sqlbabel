//! An effect case's probes as DuckDB queries, each a fixed function of the state, rows sorted by every column.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::written_name;
use crate::postgres::conversion::_helpers::support::tree::refused;
use crate::postgres::conversion::constants::{
    CATALOGUE_PROBE, INDEXES_PROBE, MAX_NAME_BYTES, SEQUENCES_PROBE, SESSION_PROBE, SESSION_QUERY,
    TABLES_PROBE, TABLES_QUERY, TIME_ZONE_SETTING,
};
use crate::postgres::conversion::models::EffectProbe;

/// The DuckDB query reading `probe`: a table's rows, or the case's tables, named sequences, named indexes or the time zone.
pub(crate) fn duckdb_probe(probe: &EffectProbe) -> Result<String, Refusal> {
    match (probe.catalogue.as_deref(), probe.table.as_deref()) {
        (None, Some(table)) if table.split('.').all(plain_name) => Ok(format!(
            "SELECT * FROM {} ORDER BY ALL",
            written_name(table)
        )),
        (Some(TABLES_PROBE), None) => Ok(TABLES_QUERY.to_owned()),
        (Some(SEQUENCES_PROBE), None) => Ok(format!(
            "SELECT sequence_name AS name, last_value FROM duckdb_sequences() \
             WHERE sequence_name IN ({}) ORDER BY ALL",
            named(probe)?
        )),
        (Some(INDEXES_PROBE), Some(_)) => Ok(format!(
            "SELECT index_name AS name, is_unique FROM duckdb_indexes() \
             WHERE index_name IN ({}) ORDER BY ALL",
            named(probe)?
        )),
        (Some(SESSION_PROBE), None) if probe.names == [TIME_ZONE_SETTING] => {
            Ok(SESSION_QUERY.to_owned())
        }
        (kind, _) => Err(refused(
            "probe",
            format!(
                "no rule reads the {} probe on DuckDB",
                kind.unwrap_or(CATALOGUE_PROBE)
            ),
        )),
    }
}

/// The names a probe reads, as DuckDB string literals.
fn named(probe: &EffectProbe) -> Result<String, Refusal> {
    if probe.names.is_empty() || !probe.names.iter().all(|name| plain_name(name)) {
        return Err(refused(
            "probe",
            "the probe names no plain names".to_owned(),
        ));
    }
    let names: Vec<String> = probe.names.iter().map(|name| format!("'{name}'")).collect();
    Ok(names.join(", "))
}

/// Whether `name` is a lower-case identifier PostgreSQL leaves as written.
fn plain_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= MAX_NAME_BYTES
        && bytes
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

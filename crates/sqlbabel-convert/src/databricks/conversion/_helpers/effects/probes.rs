//! An effect case's probes as DuckDB queries, each reading what the Databricks probe of the same kind reads, rows sorted by every column.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::plain_name;
use crate::databricks::conversion::_helpers::support::tree::{quoted, refused};
use crate::databricks::conversion::constants::{
    HOME_DATABASE, HOME_SCHEMA, HOME_TABLES_QUERY, SESSION_PROBE, SESSION_QUERY, TABLES_PROBE,
    TABLES_QUERY, TIME_ZONE_SETTING,
};
use crate::databricks::conversion::models::EffectProbe;

/// The DuckDB query reading `probe`: a table's or view's rows, the case's tables and views with their comments, or the time zone. With `home`, as after `USE` moved the session, each reads the case's schema by name, as the Databricks probe reads it.
pub(crate) fn duckdb_probe(probe: &EffectProbe, home: bool) -> Result<String, Refusal> {
    let schema = match home {
        true => format!("{}.{}.", quoted(HOME_DATABASE), quoted(HOME_SCHEMA)),
        false => String::new(),
    };
    match (probe.catalogue.as_deref(), probe.table.as_deref()) {
        (None, Some(table)) => Ok(format!(
            "SELECT * FROM {schema}{} ORDER BY ALL",
            quoted(&plain_name(table, "probe")?)
        )),
        (Some(TABLES_PROBE), None) if home => Ok(HOME_TABLES_QUERY.to_owned()),
        (Some(TABLES_PROBE), None) => Ok(TABLES_QUERY.to_owned()),
        (Some(SESSION_PROBE), None) if probe.names == [TIME_ZONE_SETTING] => {
            Ok(SESSION_QUERY.to_owned())
        }
        (kind, _) => Err(refused(
            "probe",
            format!(
                "no rule reads the {} probe on DuckDB",
                kind.unwrap_or("table rows")
            ),
        )),
    }
}

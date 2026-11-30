//! An effect case's probes as PostgreSQL queries, with the columns and row order of the DuckDB probes conversion writes.

use crate::cases::models::{CatalogueKind, StateProbe};
use crate::postgres::profile::constants::{
    PROBE_ROW_ALIAS, SESSION_PROBE_SQL, TABLES_PROBE_SQL, TIME_ZONE_SETTING,
};

/// The PostgreSQL query reading `probe`: a table's rows ordered by the whole row, the case's schemas, tables and views, named sequences, named indexes, named types of the public schema, a relation's comments or the time zone.
pub(crate) fn postgres_probe(probe: &StateProbe) -> Result<String, String> {
    let names = || {
        let quoted: Vec<String> = probe.names.iter().map(|name| format!("'{name}'")).collect();
        quoted.join(", ")
    };
    match (probe.catalogue, probe.table.as_deref()) {
        (None, Some(table)) => Ok(format!(
            "SELECT * FROM {table} AS {PROBE_ROW_ALIAS} ORDER BY {PROBE_ROW_ALIAS}"
        )),
        (Some(CatalogueKind::Tables), None) => Ok(TABLES_PROBE_SQL.to_owned()),
        (Some(CatalogueKind::Sequences), None) => Ok(format!(
            "SELECT sequencename::text AS name, last_value FROM pg_sequences \
             WHERE sequencename IN ({}) ORDER BY 1, 2",
            names()
        )),
        (Some(CatalogueKind::Indexes), Some(_)) => Ok(format!(
            "SELECT c.relname::text AS name, i.indisunique AS is_unique FROM pg_index AS i \
             JOIN pg_class AS c ON c.oid = i.indexrelid WHERE c.relname IN ({}) ORDER BY 1, 2",
            names()
        )),
        (Some(CatalogueKind::Comments), Some(table)) => Ok(format!(
            "SELECT CASE d.objsubid WHEN 0 THEN '' ELSE a.attname::text END AS name, d.description AS comment \
             FROM pg_description AS d LEFT JOIN pg_attribute AS a ON a.attrelid = d.objoid AND a.attnum = d.objsubid \
             WHERE d.classoid = 'pg_class'::regclass AND d.objoid = '{table}'::regclass ORDER BY 1, 2"
        )),
        (Some(CatalogueKind::Types), None) => Ok(format!(
            "SELECT t.typname::text AS name, 'enum'::text AS kind, \
             row_number() OVER (PARTITION BY t.oid ORDER BY e.enumsortorder) AS position, \
             e.enumlabel::text AS label, ''::text AS type FROM pg_type AS t JOIN pg_enum AS e ON e.enumtypid = t.oid \
             WHERE t.typnamespace = 'public'::regnamespace AND t.typname IN ({names}) \
             UNION ALL SELECT t.typname::text, 'composite', \
             row_number() OVER (PARTITION BY t.oid ORDER BY a.attnum), a.attname::text, format_type(a.atttypid, a.atttypmod) \
             FROM pg_type AS t JOIN pg_class AS c ON c.oid = t.typrelid AND c.relkind = 'c' \
             JOIN pg_attribute AS a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped \
             WHERE t.typnamespace = 'public'::regnamespace AND t.typname IN ({names}) ORDER BY 1, 3",
            names = names()
        )),
        (Some(CatalogueKind::Session), None) if probe.names == [TIME_ZONE_SETTING] => {
            Ok(SESSION_PROBE_SQL.to_owned())
        }
        (kind, _) => Err(format!(
            "no PostgreSQL query reads the {} probe as DuckDB does",
            kind.map_or("table rows", CatalogueKind::name)
        )),
    }
}

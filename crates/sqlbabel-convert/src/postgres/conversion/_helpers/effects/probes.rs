//! An effect case's probes as DuckDB queries, each a fixed function of the state, rows sorted by every column.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::written_name;
use crate::postgres::conversion::_helpers::support::tree::refused;
use crate::postgres::conversion::constants::{
    CATALOGUE_PROBE, COMMENTS_PROBE, COMPOSITE_ATTRIBUTES, DEFAULT_SCHEMAS, INDEXES_PROBE, MAX_NAME_BYTES,
    SEQUENCES_PROBE, SESSION_PROBE, SESSION_QUERY, TABLES_PROBE, TABLES_QUERY, TIME_ZONE_SETTING,
    TYPES_PROBE,
};
use crate::postgres::conversion::models::EffectProbe;

/// The DuckDB query reading `probe`: a table's rows, or the case's tables, named sequences, named indexes, named enum and composite types, a relation's comments or the time zone.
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
        (Some(COMMENTS_PROBE), Some(table)) if table.split('.').all(plain_name) => {
            let (schema, name) = table.rsplit_once('.').unwrap_or((DEFAULT_SCHEMAS.0, table));
            let schema = match schema == DEFAULT_SCHEMAS.0 {
                true => DEFAULT_SCHEMAS.1,
                false => schema,
            };
            let owner = |column: &str| {
                format!(
                    "database_name = current_database() AND schema_name = '{schema}' \
                     AND {column} = '{name}' AND comment IS NOT NULL"
                )
            };
            Ok(format!(
                "SELECT '' AS name, comment FROM duckdb_tables() WHERE {} \
                 UNION ALL SELECT '', comment FROM duckdb_views() WHERE {} \
                 UNION ALL SELECT column_name, comment FROM duckdb_columns() WHERE {} ORDER BY ALL",
                owner("table_name"),
                owner("view_name"),
                owner("table_name"),
            ))
        }
        (Some(TYPES_PROBE), None) => Ok(format!(
            "SELECT type_name AS name, 'enum' AS kind, generate_subscripts(labels, 1) AS position, \
             unnest(labels) AS label, '' AS type FROM duckdb_types() \
             WHERE database_name = current_database() AND schema_name = '{}' AND logical_type = 'ENUM' \
             AND type_name IN ({}){} ORDER BY ALL",
            DEFAULT_SCHEMAS.1,
            named(probe)?,
            probe
                .names
                .iter()
                .map(|name| format!(" UNION ALL {}", composite_attributes(name)))
                .collect::<String>()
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

/// The attributes of the struct type `name` in DuckDB's schema `main`, in order, each type as PostgreSQL's `format_type` writes it: read from the plan DuckDB binds for a cast to the type, which is an error object holding no attributes where the type is missing or no struct, so the probe runs before the case creates it.
fn composite_attributes(name: &str) -> String {
    let types: String = COMPOSITE_ATTRIBUTES
        .iter()
        .map(|(_, duckdb, postgres)| format!(" WHEN '{duckdb}' THEN '{postgres}'"))
        .collect();
    format!(
        "SELECT '{name}', 'composite', position, attribute->>'first', \
         CASE attribute->'second'->>'id'{types} \
         WHEN 'DECIMAL' THEN format('numeric({{}},{{}})', attribute->'second'->'type_info'->>'width', attribute->'second'->'type_info'->>'scale') \
         ELSE attribute->'second'->>'id' END \
         FROM (SELECT unnest(attributes) AS attribute, generate_subscripts(attributes, 1) AS position \
         FROM (SELECT CAST(json_serialize_plan('SELECT CAST(NULL AS {}.{}) AS x') \
         -> '$.plans[0].expressions[0].return_type.type_info.child_types' AS JSON[]) AS attributes))",
        DEFAULT_SCHEMAS.1,
        name
    )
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

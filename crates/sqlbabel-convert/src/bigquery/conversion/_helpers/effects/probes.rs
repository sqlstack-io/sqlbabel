//! An effect case's probes as DuckDB queries, with the columns and row order of the BigQuery probes the recorder runs.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::effects::catalog::{Catalog, Name, written};
use crate::bigquery::conversion::_helpers::support::tree::{outside, quoted, refused};
use crate::bigquery::conversion::constants::{
    COMMENTS_PROBE, DEFAULT_DATASET, DUCKDB_TABLES_QUERY, TABLES_PROBE,
};
use crate::bigquery::conversion::models::{BigqueryType, EffectProbe};

/// The DuckDB query reading `probe` once the case's statements ran: a table's or view's rows, the default dataset's tables and views, or a relation's comments.
pub(crate) fn duckdb_probe(probe: &EffectProbe, catalog: &Catalog) -> Result<String, Refusal> {
    match (probe.catalogue.as_deref(), probe.table.as_deref()) {
        (None, Some(table)) => rows(&probed(table), catalog),
        (Some(TABLES_PROBE), None) => Ok(DUCKDB_TABLES_QUERY.to_owned()),
        (Some(COMMENTS_PROBE), Some(table)) => {
            let (dataset, name) = probed(table);
            catalog
                .find(&(dataset.clone(), name.clone()))?
                .ok_or_else(|| unknown(&name))?;
            let filter = |column: &str| {
                format!(
                    "database_name = current_database() AND schema_name = '{}' AND {column} = '{}'",
                    escaped(&dataset),
                    escaped(&name)
                )
            };
            let (tables, views) = (filter("table_name"), filter("view_name"));
            Ok(format!(
                "SELECT '' AS name, comment FROM duckdb_tables() WHERE {tables} AND comment IS NOT NULL \
                 UNION ALL SELECT '', comment FROM duckdb_views() WHERE {views} AND comment IS NOT NULL \
                 UNION ALL SELECT column_name, comment FROM duckdb_columns() WHERE {tables} AND comment IS NOT NULL \
                 ORDER BY name, comment"
            ))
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

/// A table's or view's rows, ordered as the BigQuery probe orders them: by each column's value, NULL last whatever the session's default, then, where a column is FLOAT64, by the row's text, which puts -0.0 before 0.0 as the BigQuery probe's sign keys do. Naming no column, it also reads the table before a statement adds one. A table of a type the BigQuery probe cannot order raises there, so it is refused here.
fn rows(name: &Name, catalog: &Catalog) -> Result<String, Refusal> {
    let relation = catalog.find(name)?.ok_or_else(|| unknown(&name.1))?;
    if let Some(column) = relation
        .columns
        .iter()
        .find(|column| !orderable(column.data_type))
    {
        return Err(outside(
            "probe",
            format!(
                "the probe cannot order `{}` as DuckDB does: `{}` is {}",
                name.1,
                column.name,
                column.data_type.name()
            ),
        ));
    }
    let floats = relation
        .columns
        .iter()
        .any(|column| column.data_type == BigqueryType::Float64);
    let tie = match floats {
        true => format!(", CAST({} AS VARCHAR)", quoted(&name.1)),
        false => String::new(),
    };
    Ok(format!(
        "SELECT * FROM {} ORDER BY COLUMNS(*) ASC NULLS LAST{tie}",
        written(name)
    ))
}

/// Whether the BigQuery probe orders a column of `data_type` as DuckDB does: any scalar type but INTERVAL, RANGE and JSON.
fn orderable(data_type: BigqueryType) -> bool {
    use BigqueryType::{
        Bool, Bytes, Date, Datetime, Float64, Int64, Null, Numeric, String, Time, Timestamp,
    };
    matches!(
        data_type,
        Bool | Int64
            | Float64
            | Numeric
            | String
            | Bytes
            | Date
            | Datetime
            | Time
            | Timestamp
            | Null
    )
}

/// The dataset and name a probe names as `name` or `dataset.name`.
fn probed(table: &str) -> Name {
    match table.split_once('.') {
        Some((dataset, name)) => (dataset.to_owned(), name.to_owned()),
        None => (DEFAULT_DATASET.to_owned(), table.to_owned()),
    }
}

fn escaped(text: &str) -> String {
    text.replace('\'', "''")
}

fn unknown(name: &str) -> Refusal {
    outside(
        "probe",
        format!("`{name}` is no table or view the case left, which BigQuery's probe rejects"),
    )
}

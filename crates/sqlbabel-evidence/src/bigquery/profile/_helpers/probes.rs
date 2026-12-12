//! An effect case's probes as BigQuery queries, with the columns and row order of the DuckDB probes conversion writes.

use crate::bigquery::profile::constants::{
    FLOAT_ORDER_KEY, ORDER_KEY, TABLES_PROBE_SQL, UNORDERABLE_COLUMN, ZERO_SIGN_KEY,
};
use crate::cases::models::{CatalogueKind, StateProbe};

/// The BigQuery query reading `probe`: a table's rows in the order DuckDB's probe gives them, by each column's value and then by the sign of each FLOAT64 zero, the default dataset's tables and views, or a relation's comments. BigQuery has no `ORDER BY ALL`, so the table probe reads the table's columns from `INFORMATION_SCHEMA.COLUMNS` and orders by each in turn, and raises where a column has a type BigQuery cannot order as DuckDB does.
pub(crate) fn bigquery_probe(probe: &StateProbe) -> Result<String, String> {
    match (probe.catalogue, probe.table.as_deref()) {
        (None, Some(table)) => {
            let (schema, name) = information_schema(table);
            Ok(format!(
                "EXECUTE IMMEDIATE (SELECT IF(COUNTIF({UNORDERABLE_COLUMN}) > 0, \
                 ERROR(CONCAT('the probe cannot order table {table} as DuckDB does: ', \
                 STRING_AGG(IF({UNORDERABLE_COLUMN}, CONCAT(column_name, ' is ', data_type), NULL), ', ' ORDER BY ordinal_position))), \
                 CONCAT('SELECT * FROM {table} ORDER BY ', \
                 STRING_AGG(IF(data_type = 'FLOAT64', {FLOAT_ORDER_KEY}, {ORDER_KEY}), ', ' ORDER BY ordinal_position), \
                 IFNULL(CONCAT(', ', STRING_AGG(IF(data_type = 'FLOAT64', {ZERO_SIGN_KEY}, NULL), ', ' ORDER BY ordinal_position)), ''))) \
                 FROM {schema}INFORMATION_SCHEMA.COLUMNS WHERE table_name = '{name}')"
            ))
        }
        (Some(CatalogueKind::Tables), None) => Ok(TABLES_PROBE_SQL.to_owned()),
        (Some(CatalogueKind::Comments), Some(table)) => {
            let (schema, name) = information_schema(table);
            Ok(format!(
                "SELECT '' AS name, JSON_VALUE(option_value) AS comment FROM {schema}INFORMATION_SCHEMA.TABLE_OPTIONS \
                 WHERE table_name = '{name}' AND option_name = 'description' \
                 UNION ALL SELECT column_name, description FROM {schema}INFORMATION_SCHEMA.COLUMN_FIELD_PATHS \
                 WHERE table_name = '{name}' AND field_path = column_name AND description IS NOT NULL \
                 ORDER BY name, comment"
            ))
        }
        (kind, _) => Err(format!(
            "no BigQuery query reads the {} probe as DuckDB does",
            kind.map_or("table rows", CatalogueKind::name)
        )),
    }
}

/// The qualifier of the dataset holding `table` and its own name: none for a table of the default dataset, whose `INFORMATION_SCHEMA` BigQuery reads unqualified.
fn information_schema(table: &str) -> (String, &str) {
    match table.rsplit_once('.') {
        Some((schema, name)) => (format!("{schema}."), name),
        None => (String::new(), table),
    }
}

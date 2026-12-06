//! A table's properties: those that change nothing DuckDB stores or a probe reads, and the Delta features that decide which later statements Databricks accepts.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::Column;
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, refused, refused_syntax, string_literal, understood,
};
use crate::databricks::conversion::constants::{
    CATALOG_MANAGED_PROPERTY, COLUMN_DEFAULTS_PROPERTY, COLUMN_MAPPING_NAME,
    COLUMN_MAPPING_PROPERTY, DELTA_FORMAT, FEATURE_SUPPORTED, RESERVED_PROPERTY_PREFIXES,
};
use crate::databricks::statement_keys::constants::HIVE_FORMAT_KEY;

/// The table features a `CREATE TABLE`'s properties turn on, and its partition and clustering columns.
#[derive(Clone, Debug, Default)]
pub(crate) struct Features {
    pub(crate) defaults: bool,
    pub(crate) catalog_managed: bool,
    pub(crate) column_mapping: bool,
    pub(crate) partitioned: Vec<String>,
    pub(crate) clustered: Vec<String>,
}

impl Features {
    /// The table's partition and clustering columns, refusing a layout Databricks rejects: both kinds at once, or a clustering column the table lacks; then refusing partition columns that are not the last ones.
    pub(crate) fn layout(&self, columns: &[Column]) -> Result<Vec<String>, Refusal> {
        if !self.partitioned.is_empty() && !self.clustered.is_empty() {
            return Err(refused(
                "cluster_by_columns_property",
                "Databricks rejects a table both partitioned and clustered".to_owned(),
            ));
        }
        if let Some(missing) = self
            .clustered
            .iter()
            .find(|named| !has_column(columns, named))
        {
            return Err(refused(
                "cluster_by_columns_property",
                format!("`{missing}` is no column of the table, which Databricks rejects"),
            ));
        }
        self.partitioned_last(columns)?;
        Ok(self
            .partitioned
            .iter()
            .chain(&self.clustered)
            .map(|named| named.to_ascii_lowercase())
            .collect())
    }

    /// Refuses partition columns that are not the table's last columns in order: Databricks may move them last, which changes the column order `SELECT *` reads.
    fn partitioned_last(&self, columns: &[Column]) -> Result<(), Refusal> {
        let tail = columns.len().checked_sub(self.partitioned.len());
        let last = tail.is_some_and(|start| {
            columns[start..]
                .iter()
                .zip(&self.partitioned)
                .all(|(column, named)| column.name.eq_ignore_ascii_case(named))
        });
        match last {
            true => Ok(()),
            false => Err(refused(
                "partitioned_by_property",
                "no rule shows where Databricks puts partition columns that are not the last ones"
                    .to_owned(),
            )),
        }
    }

    /// Records one `key = value` table property, refusing one that is no feature this module knows and no key of the user's own.
    pub(crate) fn property(&mut self, key: &str, value: &str) -> Result<(), Refusal> {
        let feature = |wanted: &str| value.eq_ignore_ascii_case(wanted);
        match key {
            COLUMN_DEFAULTS_PROPERTY if feature(FEATURE_SUPPORTED) => self.defaults = true,
            CATALOG_MANAGED_PROPERTY if feature(FEATURE_SUPPORTED) => self.catalog_managed = true,
            COLUMN_MAPPING_PROPERTY if feature(COLUMN_MAPPING_NAME) => self.column_mapping = true,
            key if own_key(key) => {}
            key => {
                return Err(refused(
                    "properties",
                    format!("no rule shows what the table property `{key}` = `{value}` changes"),
                ));
            }
        }
        Ok(())
    }
}

/// Whether one of `columns` is called `named`, compared without case.
fn has_column(columns: &[Column], named: &str) -> bool {
    columns
        .iter()
        .any(|column| column.name.eq_ignore_ascii_case(named))
}

/// Whether `key` is a property of the user's own, which Databricks stores and nothing reads: lower-case words joined by dots, under no prefix Databricks reserves.
pub(crate) fn own_key(key: &str) -> bool {
    !key.is_empty()
        && key.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'.')
        })
        && !RESERVED_PROPERTY_PREFIXES
            .iter()
            .any(|prefix| key.starts_with(prefix))
}

/// The features and partition columns of a `CREATE TABLE`'s properties: `USING DELTA`, `PARTITIONED BY (columns)`, `CLUSTER BY (columns)`, `TBLPROPERTIES` and `OPTIONS` of the case's own dotted keys, which change nothing either engine stores, unlike a data source option such as `path`.
pub(crate) fn properties(nodes: &[Value]) -> Result<Features, Refusal> {
    let mut features = Features::default();
    for node in nodes {
        match node_kind(node) {
            Some(("file_format_property", format)) => {
                if format.pointer("/hive_format/boolean/value") == Some(&Value::Bool(true)) {
                    return Err(refused_syntax(
                        HIVE_FORMAT_KEY,
                        "no rule converts a table stored in a Hive format".to_owned(),
                    ));
                }
                let format = understood(format, "file_format_property", &["this"])?;
                let named = match node_kind(field(format, "this")) {
                    Some(("identifier", name)) => identifier(name)?,
                    _ => String::new(),
                };
                if !named.eq_ignore_ascii_case(DELTA_FORMAT) {
                    return Err(refused(
                        "file_format_property",
                        "no rule converts a table of a format other than Delta".to_owned(),
                    ));
                }
            }
            Some(("partitioned_by_property", partitioned)) => {
                let partitioned = understood(partitioned, "partitioned_by_property", &["this"])?;
                let Some(("tuple", tuple)) = node_kind(field(partitioned, "this")) else {
                    return Err(refused(
                        "partitioned_by_property",
                        "no rule converts PARTITIONED BY other than a list of columns".to_owned(),
                    ));
                };
                for column in list(understood(tuple, "tuple", &["expressions"])?, "expressions") {
                    let Some(("column", column)) = node_kind(column) else {
                        return Err(refused(
                            "partitioned_by_property",
                            "no rule converts a partition column with a type".to_owned(),
                        ));
                    };
                    let column = understood(column, "column", &["name"])?;
                    features
                        .partitioned
                        .push(identifier(field(column, "name"))?);
                }
            }
            Some(("cluster_by_columns_property", clustered)) => {
                let clustered = understood(clustered, "cluster_by_columns_property", &["columns"])?;
                if list(clustered, "columns").is_empty() {
                    return Err(refused(
                        "cluster_by_columns_property",
                        "no rule converts CLUSTER BY without columns".to_owned(),
                    ));
                }
                for column in list(clustered, "columns") {
                    features.clustered.push(identifier(column)?);
                }
            }
            Some(("properties", listed)) => {
                let listed = understood(listed, "properties", &["expressions"])?;
                for pair in list(listed, "expressions") {
                    let Some(("eq", pair)) = node_kind(pair) else {
                        return Err(refused(
                            "properties",
                            "no rule reads a table property that is no `key = value`".to_owned(),
                        ));
                    };
                    let pair = understood(pair, "eq", &["left", "right"])?;
                    features.property(
                        &property_text(field(pair, "left"))?,
                        &property_text(field(pair, "right"))?,
                    )?;
                }
            }
            Some(("options_property", options)) => {
                let options = understood(
                    options,
                    "options_property",
                    &["entries", "string_keys", "without_equals"],
                )?;
                for entry in list(options, "entries") {
                    let entry = understood(entry, "options_property", &["key", "value"])?;
                    let key = identifier(field(entry, "key"))?;
                    if !(own_key(&key) && key.contains('.')) {
                        return Err(refused(
                            "options_property",
                            format!(
                                "no rule converts the data source option `{key}`, which may change how Databricks stores the table"
                            ),
                        ));
                    }
                    property_text(field(entry, "value"))?;
                }
            }
            Some((kind, _)) => {
                return Err(refused(
                    kind,
                    format!("no rule converts the table property {kind}"),
                ));
            }
            None => {
                return Err(refused(
                    "properties",
                    "the property is no single node".to_owned(),
                ));
            }
        }
    }
    Ok(features)
}

/// A property's key or value as written: a string, a number or a boolean literal.
pub(crate) fn property_text(node: &Value) -> Result<String, Refusal> {
    if let Some(text) = string_literal(node) {
        return Ok(text.to_owned());
    }
    match node_kind(node) {
        Some(("literal", literal)) => literal
            .get("value")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| refused("properties", "the literal has no value".to_owned())),
        Some(("boolean", boolean)) => Ok(boolean
            .get("value")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            .to_string()),
        _ => Err(refused(
            "properties",
            "no rule reads a table property that is no literal".to_owned(),
        )),
    }
}

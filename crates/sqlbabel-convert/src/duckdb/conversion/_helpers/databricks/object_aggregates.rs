//! OBJECT_AGG over a window of closed text keys and whole NUMBER values, collected as Databricks orders a map's entries.

use serde_json::Value;
use sqlbabel_blocks::macros::constants::JSON_CHECKED_V7;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{bound_column, string_literal};
use crate::duckdb::conversion::_helpers::databricks::ip_addresses::{raise_of, untagged, wildcard};
use crate::duckdb::conversion::_helpers::databricks::json_types::site;
use crate::duckdb::conversion::_helpers::databricks::moments::formula;
use crate::duckdb::conversion::_helpers::databricks::spatial::invalid;
use crate::duckdb::conversion::_helpers::databricks::spatial_cells::unify;
use crate::duckdb::conversion::_helpers::databricks::variant_objects::object_agg_formula;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

/// The placeholders the reader's formula is matched against: the key, the value and the partition.
const SLOTS: [&str; 3] = ["agg_key", "agg_value", "agg_partition"];
/// The placeholder for the column the value's JSON check reads.
const CHECKED: &str = "agg_checked";
/// What only the reader's OBJECT_AGG formula raises.
const NULL_VALUE: &str = "OBJECT_AGG of a JSON null value, which no recording shows";
/// What the reader raises for a key two rows give.
const DUPLICATE: &str = ": Duplicate field key";

/// One reader OBJECT_AGG: its key, its value's checked text and its partition, if any.
struct Aggregate {
    key: Value,
    value: Value,
    partition: Option<Value>,
}

/// The reader OBJECT_AGG window formula `node` is, if it is one.
fn aggregate(node: &Value) -> Result<Option<Aggregate>, Refusal> {
    if !node.to_string().contains(NULL_VALUE) {
        return Ok(None);
    }
    let tree = wildcard(node);
    let slots = SLOTS
        .map(formula)
        .into_iter()
        .collect::<Result<Vec<Value>, Refusal>>()?;
    let [key, value, partition] = SLOTS;
    for over in [
        " OVER ()".to_owned(),
        format!(" OVER (PARTITION BY {partition})"),
    ] {
        let sql = object_agg_formula((key, value), &over);
        let sql = untagged(&sql).replace("json_fidelity: ", "json_fidelity#?: ");
        if let Some(bound) = unify((&formula(&sql)?, &tree), &slots, vec![None; slots.len()])
            && let [Some(key), Some(value), partition] = bound.as_slice()
        {
            return Ok(Some(Aggregate {
                key: key.clone(),
                value: value.clone(),
                partition: partition.clone(),
            }));
        }
    }
    Ok(None)
}

/// Whether `node` is a reader OBJECT_AGG window, whose object this writer spells as the VARIANT output wrapper writes it.
pub(super) fn canonical(node: &Value) -> Result<bool, Refusal> {
    Ok(aggregate(node)?.is_some())
}

/// The whole NUMBER column the reader's checked value reads.
fn whole_number(value: &Value, input: &DatabricksInput) -> Result<Option<String>, Refusal> {
    let Some(tag) = site(value) else {
        return Ok(None);
    };
    let template = formula(&format!(
        "sqlbabel.{JSON_CHECKED_V7}('{tag}', CAST(CAST({CHECKED} AS VARCHAR) AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])"
    ))?;
    let Some(bound) = unify((&template, value), &[formula(CHECKED)?], vec![None]) else {
        return Ok(None);
    };
    let Some(column) = bound[0].as_ref().and_then(|node| node.get("column")) else {
        return Ok(None);
    };
    let (name, ty) = bound_column(column, input)?;
    Ok(matches!(ty, DuckdbType::Decimal { scale: 0, .. }).then_some(name))
}

/// Text Databricks and Snowflake both write in a JSON key unescaped.
fn plain_key(text: &str) -> bool {
    text.bytes()
        .all(|b| (b' '..=b'~').contains(&b) && b != b'"' && b != b'\\')
}

/// The closed text column `key` names, when every value it holds is a plain key.
fn closed_key(key: &Value, input: &DatabricksInput) -> Result<Option<String>, Refusal> {
    let Some(column) = key.get("column") else {
        return Ok(None);
    };
    let (name, ty) = bound_column(column, input)?;
    let Some((_, values)) = input.text_values.iter().find(|(k, _)| *k == name) else {
        return Ok(None);
    };
    Ok((ty == DuckdbType::Varchar && values.iter().all(|v| plain_key(v))).then_some(name))
}

/// A reader OBJECT_AGG window over a closed text key and a whole NUMBER value, as Databricks's sorted map of the window's entries.
pub(super) fn object_agg(
    node: &Value,
    input: &DatabricksInput,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(found) = aggregate(node)? else {
        return Ok(None);
    };
    let (Some(key), Some(value)) = (
        closed_key(&found.key, input)?,
        whole_number(&found.value, input)?,
    ) else {
        return Ok(None);
    };
    let over = match &found.partition {
        None => String::new(),
        Some(partition) => {
            let column = partition.get("column").ok_or_else(invalid)?;
            format!("PARTITION BY `{}`", bound_column(column, input)?.0)
        }
    };
    let duplicate = string_literal(&raise_of(node, DUPLICATE).ok_or_else(invalid)?);
    let entries = format!(
        "collect_list(CASE WHEN `{key}` IS NOT NULL AND `{value}` IS NOT NULL THEN named_struct('key', `{key}`, 'value', `{value}`) END) OVER ({over})"
    );
    Ok(Some((
        format!(
            "TRANSFORM(ARRAY({entries}), agg_entries -> CASE WHEN size(array_distinct(TRANSFORM(agg_entries, agg_entry -> agg_entry.key))) <> size(agg_entries) THEN CAST(RAISE_ERROR({duplicate}) AS STRING) ELSE to_json(map_from_entries(array_sort(agg_entries))) END)[0]"
        ),
        DuckdbType::Json,
    )))
}

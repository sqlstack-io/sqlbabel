//! Cast text from a closed set of inline rows. A computed row invalidates the proof.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    cast_type, column, string_literal, typed_text,
};
use crate::duckdb::conversion::_helpers::expressions::casts::{
    decimal_text_value, integer_text, target_type,
};
use crate::duckdb::conversion::_helpers::support::tree::{field, understood};
use crate::duckdb::conversion::constants::CAST_RULE;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

pub(super) fn text_values(node: &Value, index: usize) -> Option<Vec<String>> {
    let mut values: Vec<String> = Vec::new();
    let mut rows = vec![node];
    while let Some(row) = rows.pop() {
        if let Some(union) = row.get("union") {
            rows.extend([&union["right"], &union["left"]]);
            continue;
        }
        let cell = &row["select"]["expressions"][index]["alias"]["this"];
        let value = cell.get("cast").map_or(cell, |cast| &cast["this"]);
        if value.get("null").is_some() {
            continue;
        }
        if !matches!(value["literal"]["literal_type"].as_str(), Some("string")) {
            return None;
        }
        values.push(value["literal"]["value"].as_str()?.to_owned());
    }
    Some(values)
}

pub(super) fn text_projection(
    cast: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(key) = cast["this"].get("column") else {
        return Ok(None);
    };
    let (name, source) = column(key, &input.columns)?;
    if source != DuckdbType::Varchar {
        return Ok(None);
    }
    let Some((_, values)) = input.text_values.iter().find(|(alias, _)| *alias == name) else {
        return Ok(None);
    };
    let fields = understood(cast, "cast", &["this", "to"])?;
    let Ok(target) = target_type(field(fields, "to")) else {
        return Ok(None);
    };
    if target == DuckdbType::Json {
        for value in values {
            if serde_json::from_str::<Value>(value).is_err() {
                return Ok(None);
            }
        }
        let _rule = log.rule(CAST_RULE);
        return Ok(Some((format!("`{name}`"), target)));
    }
    let spelling = match target {
        DuckdbType::Signed { bits: 8 } => "TINYINT".to_owned(),
        DuckdbType::Signed { bits: 16 } => "SMALLINT".to_owned(),
        _ => match cast_type(target, target) {
            Ok(spelling) => spelling,
            Err(_) => return Ok(None),
        },
    };
    let Some(sql) = converted(&name, values, target, &spelling) else {
        return Ok(None);
    };
    let _rule = log.rule(CAST_RULE);
    Ok(Some((sql, target)))
}

fn converted(name: &str, values: &[String], target: DuckdbType, spelling: &str) -> Option<String> {
    use DuckdbType::{Blob, Boolean, Date, Decimal, Double, Signed, Timestamp, TimestampTz};
    let valid = match target {
        Signed { .. } => values
            .iter()
            .all(|s| s.trim_ascii() == s && integer_text(s).is_some()),
        Decimal { precision, scale } => values.iter().all(|s| {
            s.trim_ascii() == s
                && decimal_text_value(s, scale)
                    .is_some_and(|n| n.abs() < 10_i128.pow(precision.into()))
        }),
        Boolean => values.iter().all(|s| {
            matches!(
                s.to_ascii_lowercase().as_str(),
                "true" | "false" | "t" | "f" | "1" | "0"
            )
        }),
        DuckdbType::List(element) if element.get() == DuckdbType::INTEGER => {
            for text in values {
                if serde_json::from_str::<Vec<i32>>(text).is_err() {
                    return None;
                }
            }
            return Some(format!("FROM_JSON(`{name}`, 'ARRAY<INT>')"));
        }
        Blob | Date | Double | Timestamp | TimestampTz => {
            if values.is_empty() {
                return Some(format!("CAST(`{name}` AS {spelling})"));
            }
            let mut sql = format!("CASE `{name}`");
            for text in values {
                let value = typed_text(text, target)?;
                sql.push_str(&format!(" WHEN {} THEN {value}", string_literal(text)));
            }
            return Some(format!("{sql} END"));
        }
        _ => return None,
    };
    valid.then(|| format!("CAST(`{name}` AS {spelling})"))
}

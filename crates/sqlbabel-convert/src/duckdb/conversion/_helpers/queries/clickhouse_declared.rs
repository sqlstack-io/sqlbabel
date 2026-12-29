//! ClickHouse physical bindings and operations on declared DuckDB inputs.

use std::collections::BTreeMap;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::support::tree::{Payload, outside, unresolved_node};
use crate::duckdb::conversion::models::DuckdbType;

pub(super) fn quote(name: &str) -> Result<String, Refusal> {
    if name.is_empty() || name.contains('\\') || name.chars().any(char::is_control) {
        return Err(outside(
            "identifier",
            format!("invalid ClickHouse identifier `{name}`"),
        ));
    }
    Ok(format!("\"{}\"", name.replace('"', "\"\"")))
}

/// Validate all destinations together, including bare physical declarations.
pub(super) fn bindings(tables: &Payload) -> Result<(), Refusal> {
    let mut destinations: BTreeMap<String, &str> = BTreeMap::new();
    let mut sources: BTreeMap<String, &str> = BTreeMap::new();
    for (name, entry) in tables {
        if let Some(other) = sources.insert(name.to_ascii_lowercase(), name) {
            return Err(outside(
                "table",
                format!("ambiguous DuckDB declarations `{other}` and `{name}`"),
            ));
        }
        let parts = name.split('.').collect::<Vec<_>>();
        if !matches!(parts.as_slice(), [_] | [_, _] | [_, _, _])
            || parts
                .iter()
                .any(|s| s.trim().is_empty() || quote(s).is_err())
        {
            return Err(outside(
                "table",
                format!("invalid logical relation `{name}`"),
            ));
        }
        let (target, columns) = binding(name, name, entry)?;
        if !columns.as_array().is_some_and(|cols| {
            !cols.is_empty()
                && cols.iter().all(|v| {
                    matches!(
                        v.as_array().map(Vec::as_slice),
                        Some([Value::String(_), Value::String(_)])
                    )
                })
        }) {
            return Err(outside(
                "table",
                format!("expected ordered column declarations for `{name}`"),
            ));
        }
        if let Some(other) = destinations.insert(target.clone(), name) {
            return Err(outside(
                "table",
                format!("`{other}` and `{name}` both map to {target}"),
            ));
        }
    }
    for (target, name) in &destinations {
        if let Some((_, table)) = target.split_once('.')
            && let Some(other) = destinations.get(table)
        {
            return Err(outside(
                "table",
                format!("`{other}` has an ambiguous default database: `{name}` maps to {target}"),
            ));
        }
    }
    Ok(())
}

pub(super) fn binding<'a>(
    path: &str,
    name: &str,
    entry: &'a Value,
) -> Result<(String, &'a Value), Refusal> {
    if path != name {
        return Err(unresolved_node(
            "table",
            format!("`{path}` does not exactly match `{name}`"),
        ));
    }
    let invalid = || {
        outside(
            "table",
            format!("`{name}` needs an explicit ClickHouse database and table"),
        )
    };
    if entry.is_array() {
        let parts = name.split('.').map(quote).collect::<Result<Vec<_>, _>>()?;
        if !matches!(parts.as_slice(), [_] | [_, _]) {
            return Err(invalid());
        }
        return Ok((parts.join("."), entry));
    }
    let Some([Value::String(db), Value::String(table)]) =
        entry["physical"].as_array().map(Vec::as_slice)
    else {
        return Err(invalid());
    };
    if entry.as_object().is_none_or(|obj| {
        obj.keys()
            .any(|key| !matches!(key.as_str(), "physical" | "columns"))
    }) || [db, table]
        .iter()
        .any(|s| s.trim().is_empty() || s.contains('.'))
    {
        return Err(invalid());
    }
    Ok((
        format!("{}.{}", quote(db)?, quote(table)?),
        &entry["columns"],
    ))
}

/// ClickHouse checks the storage width, which admits some 39-digit coefficients.
pub(super) fn checked_decimal(value: &str, scale: u8) -> String {
    format!(
        "if(throwIf(ifNull(isDecimalOverflow({value},38),0),'DECIMAL overflow'),NULL,\
         accurateCast({value},'Nullable(Decimal(38,{scale}))'))"
    )
}

/// Keep NULL on empty inputs and accumulate in a wider type before checking the DuckDB range.
pub(super) fn sum(value: &str, result: DuckdbType) -> Result<String, Refusal> {
    match result {
        DuckdbType::Hugeint => Ok(format!(
            "accurateCast(sumOrNull(CAST({value} AS Nullable(Int256))), 'Nullable(Int128)')"
        )),
        DuckdbType::Decimal { scale, .. } => Ok(checked_decimal(
            &format!("sumOrNull(CAST({value} AS Nullable(Decimal(76,{scale}))))"),
            scale,
        )),
        _ => Err(outside("sum", "expected exact input".to_owned())),
    }
}

/// DuckDB's scalar AVG rescales the sum before division; grouped AVG scales the count.
pub(super) fn aggregate(
    (op, quantifier, grouped): (&str, Option<&str>, bool),
    (sql, ty): (&str, DuckdbType),
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    match (op, quantifier) {
        ("COUNT", Some("distinct")) => {
            Ok((format!("toInt64(uniqExact({sql}))"), DuckdbType::BIGINT))
        }
        ("COUNT", Some("none")) => Ok((format!("toInt64(count({sql}))"), DuckdbType::BIGINT)),
        ("MAX", Some("none")) => Ok((format!("maxOrNull({sql})"), ty)),
        ("AVG", Some("none")) if matches!(ty, DuckdbType::Decimal { scale: 2, .. }) => {
            let total = sum(
                sql,
                DuckdbType::Decimal {
                    precision: 38,
                    scale: 2,
                },
            )?;
            let cents = format!("toFloat64(toInt256(toDecimal256({total},2) * 100))");
            let count = format!("nullIf(toFloat64(count({sql})),0)");
            let value = if grouped {
                format!("({cents} / ({count} * 100))")
            } else {
                format!("({cents} / 100 / {count})")
            };
            log.divergence("decimal_avg_rounding", "fn:avg");
            Ok((value, DuckdbType::Double))
        }
        _ => Err(outside(
            "aggregate",
            format!("unsupported ClickHouse {op} input"),
        )),
    }
}

pub(super) fn window(
    name: &str,
    (value, ty): (&str, DuckdbType),
    spec: &str,
) -> Result<(String, DuckdbType), Refusal> {
    match name {
        "FIRST_VALUE" => Ok((format!("firstValueRespectNulls({value}) {spec}"), ty)),
        "AVG" if matches!(ty, DuckdbType::Signed { .. }) => Ok((
            format!(
                "(toFloat64(sumOrNull(toInt128({value})) {spec}) / nullIf(count({value}) {spec},0))"
            ),
            DuckdbType::Double,
        )),
        _ => Err(outside(
            "window",
            format!("unsupported ClickHouse window {name}"),
        )),
    }
}

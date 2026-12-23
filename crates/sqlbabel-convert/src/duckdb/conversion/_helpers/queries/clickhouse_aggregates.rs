//! DuckDB aggregates over a ClickHouse input: counts, sums, extremes and the arg_min and arg_max family.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::temporal::naive_instant;
use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, column_of, quoted, temporal_text, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::support::tree::{field, list, node_kind, understood};
use crate::duckdb::conversion::constants::{AGGREGATE_RULE, DOUBLE_ZERO};
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// The DuckDB aggregate names the writer converts.
pub(crate) const AGGREGATES: [&str; 10] = [
    "count",
    "sum",
    "min",
    "max",
    "arg_max",
    "arg_min",
    "arg_max_null",
    "arg_min_null",
    "arg_max_nulls_last",
    "arg_min_nulls_last",
];

pub(crate) fn aggregate(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
    over: &str,
) -> Result<(String, DuckdbType), Refusal> {
    let _rule = log.rule(AGGREGATE_RULE);
    let Some((kind @ ("function" | "aggregate_function"), payload)) = node_kind(node) else {
        return Err(unsupported("aggregate"));
    };
    let call = understood(payload, kind, &["name", "args", "set_quantifier"])?;
    let name = field(call, "name").as_str().unwrap_or_default();
    if !matches!(field(call, "set_quantifier").as_str(), Some("none")) {
        return Err(unsupported(name));
    }
    if let [arg, val] = list(call, "args") {
        let extreme = arg_extreme(&name.to_ascii_lowercase(), (arg, val), input, log)?;
        if !over.is_empty() {
            return Err(unsupported("windowed arg extreme"));
        }
        return Ok(extreme);
    }
    let [arg] = list(call, "args") else {
        return Err(unsupported(name));
    };
    if let Some(star) = arg.get("star")
        && name.eq_ignore_ascii_case("count")
    {
        understood(star, "star", &[])?;
        return Ok((format!("toInt64(count(*){over})"), DuckdbType::BIGINT));
    }
    let (column, ty) = column_of(arg, &input.scope, unsupported)?;
    let sql = format!("`src`.{}", quoted(column)?);
    match name.to_ascii_lowercase().as_str() {
        "count" => Ok((format!("toInt64(count({sql}){over})"), DuckdbType::BIGINT)),
        "min" => Ok((format!("minOrNull({sql}){over}"), *ty)),
        "max" => Ok((format!("maxOrNull({sql}){over}"), *ty)),
        "sum" => match ty {
            DuckdbType::Signed { .. } => Ok((
                format!("sumOrNull(toInt128({sql})){over}"),
                DuckdbType::Hugeint,
            )),
            DuckdbType::Decimal { scale, .. } => Ok((
                format!("sumOrNull(toDecimal128({sql}, {scale})){over}"),
                DuckdbType::Decimal {
                    precision: 38,
                    scale: *scale,
                },
            )),
            _ => Err(unsupported(name)),
        },
        _ => Err(unsupported(name)),
    }
}

/// Which rows an arg_min or arg_max variant reads: rows with both values, rows with a value, or every row with NULL values ranked last.
#[derive(Clone, Copy)]
enum Ties {
    Plain,
    NullArgs,
    NullValues,
}

/// A value's ordering key, equal exactly where DuckDB compares the values equal; `None` for NULL.
fn order_value(value: &Constant) -> Result<Option<String>, Refusal> {
    Ok(Some(match value {
        Constant::Null => return Ok(None),
        Constant::Int(n) | Constant::Decimal(n) => n.to_string(),
        Constant::Double(n) if *n == DOUBLE_ZERO => "0".to_owned(),
        Constant::Double(n) => n.to_string(),
        Constant::Bool(b) => b.to_string(),
        Constant::Text(s) => s.clone(),
        Constant::Temporal(text) => naive_instant(temporal_text(text)?)
            .ok_or_else(|| unsupported("arg value"))?
            .to_string(),
        _ => return Err(unsupported("arg value")),
    }))
}

/// DuckDB's arg_min and arg_max variants, refused when rows the variant reads tie on the value with different arguments, since either engine may pick either row.
fn arg_extreme(
    name: &str,
    (arg, val): (&Value, &Value),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let (func, variant) = match name {
        "arg_max" => ("argMax", Ties::Plain),
        "arg_min" => ("argMin", Ties::Plain),
        "arg_max_null" => ("argMax", Ties::NullArgs),
        "arg_min_null" => ("argMin", Ties::NullArgs),
        "arg_max_nulls_last" => ("argMax", Ties::NullValues),
        "arg_min_nulls_last" => ("argMin", Ties::NullValues),
        _ => return Err(unsupported(name)),
    };
    let (a, a_ty) = column_of(arg, &input.scope, unsupported)?;
    let (v, v_ty) = column_of(val, &input.scope, unsupported)?;
    let scalar = |ty: &DuckdbType| {
        matches!(
            ty,
            DuckdbType::Signed { .. }
                | DuckdbType::Double
                | DuckdbType::Decimal { .. }
                | DuckdbType::Boolean
                | DuckdbType::Varchar
                | DuckdbType::Date
                | DuckdbType::Timestamp
        )
    };
    if !scalar(a_ty) || !scalar(v_ty) {
        return Err(unsupported(name));
    }
    let mut read: Vec<(Constant, Option<String>)> = Vec::new();
    for (a_value, v_value) in input
        .values(arg, log)?
        .into_iter()
        .zip(input.values(val, log)?)
    {
        let key = order_value(&v_value)?;
        let skipped = match variant {
            Ties::Plain => a_value == Constant::Null || key.is_none(),
            Ties::NullArgs => key.is_none(),
            Ties::NullValues => false,
        };
        if skipped {
            continue;
        }
        if read.iter().any(|(seen, k)| *k == key && *seen != a_value) {
            return Err(unsupported("tied arg"));
        }
        read.push((a_value, key));
    }
    let (a, v) = (
        format!("`src`.{}", quoted(a)?),
        format!("`src`.{}", quoted(v)?),
    );
    let sql = match variant {
        Ties::Plain => format!("{func}({a}, {v})"),
        Ties::NullArgs => {
            format!("if(count({v}) = 0, NULL, tupleElement({func}(tuple({a}), {v}), 1))")
        }
        Ties::NullValues => {
            let rank = if name.starts_with("arg_max") {
                "IS NOT NULL"
            } else {
                "IS NULL"
            };
            format!(
                "if(count() = 0, NULL, tupleElement({func}(tuple({a}), tuple({v} {rank}, {v})), 1))"
            )
        }
    };
    Ok((typed(&sql, *a_ty)?, *a_ty))
}

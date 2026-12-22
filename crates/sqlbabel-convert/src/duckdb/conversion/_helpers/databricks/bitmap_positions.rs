//! Signed bitmap arithmetic over a bounded column, before any binary state is exposed.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::bitmap_arrays::bitmap_arrays;
use crate::duckdb::conversion::_helpers::databricks::expressions::{bound_column, name};
use crate::duckdb::conversion::_helpers::databricks::fixtures::positional_rows;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::query::{bind_input, order_and_limit};
use crate::duckdb::conversion::_helpers::databricks::variant_documents::invalid;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, understood};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

pub(super) fn bucket_sql(x: &str, precision: u8) -> String {
    format!(
        "CAST(list_transform([{x}], lambda n: CASE WHEN n > 0 THEN (n-1) // 32768 + 1 ELSE n // 32768 END)[1] AS DECIMAL({precision},0))"
    )
}

pub(super) fn position_sql(x: &str) -> String {
    format!(
        "CAST(list_transform([{x}], lambda n: CASE WHEN n > 0 THEN (n-1) % 32768 ELSE (-n) % 32768 END)[1] AS DECIMAL(5,0))"
    )
}

pub(super) fn bucket_target(n: &str, precision: u8) -> String {
    format!(
        "CAST(CASE WHEN {n} > 0 THEN (({n} - 1) DIV 32768) + 1 ELSE {n} DIV 32768 END AS DECIMAL({precision},0))"
    )
}

pub(super) fn position_target(n: &str) -> String {
    format!("(CASE WHEN {n} > 0 THEN {n} - 1 ELSE -{n} END % 32768)")
}

fn operand(node: &Value, input: &Input) -> Result<(String, String), Refusal> {
    let arg = &node["cast"]["this"];
    if arg.get("null").is_some() {
        return Ok(("NULL".to_owned(), "CAST(NULL AS BIGINT)".to_owned()));
    }
    let col = &arg["column"];
    let (key, ty) = bound_column(col, input)?;
    let value = match ty {
        DuckdbType::Decimal { scale: 0, .. } if input.int_decimals.contains(&key) => {
            format!("CAST(`{key}` AS BIGINT)")
        }
        DuckdbType::Decimal {
            precision: 10,
            scale: 1,
        } => format!("CAST(ROUND(`{key}`, 0) AS BIGINT)"),
        _ => return Err(invalid()),
    };
    Ok((qualified(col)?, value))
}

fn first(node: &Value) -> &Value {
    &node["cast"]["this"]["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0]
}

fn coordinate(expr: &Value, input: &Input, precision: u8) -> Result<String, Refusal> {
    let arg = first(expr);
    if let Some(row) = arg.get("function") {
        if !matches!(precision, 23 | 38) {
            return Err(invalid());
        }
        let args = &row["args"];
        let (b, p, target) = if first(&args[0]["cast"]["this"]).is_object() {
            let (source, n) = operand(first(&args[0]["cast"]["this"]), input)?;
            let x = format!("CAST({source} AS HUGEINT)");
            (bucket_sql(&x, 38), position_sql(&x), n)
        } else {
            let (b, left) = operand(&args[0], input)?;
            let (p, right) = operand(&args[1], input)?;
            (
                b,
                p,
                format!(
                    "CASE WHEN {left} > 0 THEN ({left} - 1) * 32768 + {right} + 1 ELSE {left} * 32768 - {right} END"
                ),
            )
        };
        let expected = format!(
            "CAST(list_transform([row(CAST({b} AS HUGEINT), CAST({p} AS HUGEINT))], lambda v: CASE WHEN v[1] > 0 THEN (v[1]-1) * 32768 + v[2] + 1 ELSE v[1] * 32768 - v[2] END)[1] AS DECIMAL({precision},0))"
        );
        return matches_formula(expr, &expected)?
            .then(|| format!("CAST({target} AS DECIMAL({precision},0))"))
            .ok_or_else(invalid);
    }
    let (source, n) = operand(arg, input)?;
    let x = format!("CAST({source} AS HUGEINT)");
    match precision {
        5 if matches_formula(expr, &position_sql(&x))? => {
            Ok(format!("CAST({} AS DECIMAL(5,0))", position_target(&n)))
        }
        9 | 38 if matches_formula(expr, &bucket_sql(&x, precision))? => {
            Ok(bucket_target(&n, precision))
        }
        _ => Err(invalid()),
    }
}

pub(super) fn bitmap_positions(
    node: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let select = &node["select"];
    let item = &select["expressions"][0]["alias"];
    let expr = &item["this"];
    if !first(expr).is_object() {
        if expr["subscript"]["this"]["function"]["args"][1]["lambda"]["body"]["case"].is_object()
            || select["from"]["expressions"][0]["subquery"]["column_aliases"]
                .as_array()
                .is_some_and(|keys| !keys.is_empty())
        {
            let last = select["expressions"]
                .as_array()
                .and_then(|items| items.last())
                .ok_or_else(invalid)?;
            return bitmap_arrays(node, &name(&last["alias"]["alias"])?, true, log);
        }
        return Err(invalid());
    }
    let mut fields = understood(
        select,
        "select",
        &["with", "expressions", "from", "order_by"],
    )?
    .clone();
    if list(&fields, "expressions").len() != 1 {
        return Err(invalid());
    }
    let alias = understood(item, "alias", &["this", "alias"])?;
    let out = name(field(alias, "alias"))?;
    let with = fields.get_mut("with").ok_or_else(invalid)?;
    let [cte] = list(understood(with, "with", &["ctes"])?, "ctes") else {
        return Err(invalid());
    };
    if let Some(rows) = positional_rows(&cte["this"])? {
        with["ctes"][0]["this"] = rows;
    }
    let (prefix, from, input) = bind_input(&fields, log)?;
    let precision = u8::try_from(
        expr["cast"]["to"]["precision"]
            .as_u64()
            .ok_or_else(invalid)?,
    )
    .map_err(|_| invalid())?;
    let sql = coordinate(expr, &input, precision)?;
    let columns = vec![(
        out.clone(),
        DuckdbType::Decimal {
            precision,
            scale: 0,
        },
    )];
    let order = order_and_limit(&fields, &input, &columns, log)?;
    Ok((
        format!("{prefix}SELECT {sql} AS `{out}`{from}{order}"),
        columns,
    ))
}

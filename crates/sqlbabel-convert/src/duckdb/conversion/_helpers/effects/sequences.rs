//! A private sequence read exactly once per unconditional single-row insert.

use crate::analysis::main::conversion_depth::conversion_depth;
use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::bigquery::parse_strict;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::effects::catalog::{Catalog, Table};
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{identifier, list, refused, understood};
use crate::duckdb::conversion::constants::{DEFAULT_DATASET, MAX_TREE_DEPTH};
use crate::duckdb::conversion::models::{ConvertedEffect, DuckdbType};

fn unsupported(reason: &str) -> Refusal {
    refused("create_sequence", reason.to_owned())
}

fn tree(item: &Expression) -> Result<Value, Refusal> {
    if conversion_depth(item)? > MAX_TREE_DEPTH {
        return Err(unsupported("statement exceeds the conversion depth limit"));
    }
    serde_json::to_value(item).map_err(|error| unsupported(&error.to_string()))
}

fn local_table(node: &Value) -> Result<String, Refusal> {
    understood(node, "table", &["name"])?;
    let key = identifier(&node["name"])?;
    if node["name"]["quoted"] == true
        || key.is_empty()
        || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(unsupported("expected a simple local name"));
    }
    Ok(key)
}

fn literal(node: &Value) -> Result<&str, Refusal> {
    let value = &node["literal"];
    value["value"]
        .as_str()
        .filter(|s| {
            matches!(value["literal_type"].as_str(), Some("string"))
                && !s.contains(['\'', '\\', '$', '\n', '\r', '\0'])
        })
        .ok_or_else(|| unsupported("expected a plain string literal"))
}

fn definition(node: &Value, table: &str, last_index: usize) -> Result<(String, String), Refusal> {
    understood(
        node,
        "create_sequence",
        &["name", "increment", "start", "property_order"],
    )?;
    let key = local_table(&node["name"])?;
    let positive = |v: &Value| {
        if v.is_null() {
            Ok(1)
        } else {
            v.as_i64()
                .filter(|n| *n > 0 && *n <= i64::from(i32::MAX))
                .ok_or_else(|| unsupported("expected positive integer sequence parameters"))
        }
    };
    let start = positive(&node["start"])?;
    let step = positive(&node["increment"])?;
    if last_index > ((i64::from(i32::MAX) - start) / step) as usize {
        return Err(unsupported("sequence exceeds the integer destination"));
    }
    if table.eq_ignore_ascii_case(&format!("sqb_{key}")) {
        return Err(unsupported(
            "sequence lookup conflicts with the destination",
        ));
    }
    let sql = format!("SELECT {start} AS `initial`, {step} AS `stride`");
    Ok((key, sql))
}

fn write<'a>(node: &'a Value, table: &str, key: &str) -> Result<&'a str, Refusal> {
    understood(node, "insert", &["table", "query"])?;
    let values = understood(&node["query"]["values"], "values", &["expressions"])?;
    let [row] = list(values, "expressions") else {
        return Err(unsupported("expected one sequence row"));
    };
    let fields = understood(row, "row", &["expressions"])?;
    let [call, text] = list(fields, "expressions") else {
        return Err(unsupported("expected a sequence and a label"));
    };
    let function = &call["function"];
    let args = understood(function, "function", &["name", "args", "set_quantifier"])?;
    let [arg] = list(args, "args") else {
        return Err(unsupported("expected a single sequence name"));
    };
    if !local_table(&node["table"])?.eq_ignore_ascii_case(table)
        || !matches!(function["set_quantifier"].as_str(), None | Some("none"))
        || !function["name"]
            .as_str()
            .is_some_and(|op| op.eq_ignore_ascii_case("nextval"))
        || !literal(arg)?.eq_ignore_ascii_case(key)
    {
        return Err(unsupported("expected one read of the local sequence"));
    }
    literal(text)
}

pub(crate) fn sequence_writes<F>(
    (previous, statements): (&[Expression], &[Expression]),
    (table, columns): (&str, &Columns),
    (mut setup, log): (Vec<String>, ProvenanceLog),
    (prefix, checked): (&str, F),
) -> Result<ConvertedEffect, Refusal>
where
    F: Fn(String) -> Result<String, Refusal>,
{
    let [first, inserts @ ..] = statements else {
        return Err(unsupported("expected a sequence declaration"));
    };
    if inserts.is_empty()
        || !matches!(
            columns.as_slice(),
            [(_, DuckdbType::INTEGER), (_, DuckdbType::Varchar)]
        )
    {
        return Err(unsupported(
            "expected inserts into an integer and text table",
        ));
    }
    let first = tree(first)?;
    let node = &first["create_sequence"];
    let last_index = inserts.len() - 1;
    let (key, body) = match previous {
        [] => definition(node, table, last_index)?,
        [original] => {
            understood(node, "create_sequence", &["name", "if_not_exists"])?;
            let (key, create) = definition(&tree(original)?["create_sequence"], table, last_index)?;
            if node["if_not_exists"] != true
                || !local_table(&node["name"])?.eq_ignore_ascii_case(&key)
            {
                return Err(unsupported(
                    "expected guarded creation of the same sequence",
                ));
            }
            setup.push(checked(format!(
                "CREATE VIEW {prefix}`sqb_{key}` AS {create}"
            ))?);
            (key, "SELECT 1 AS `initial`, 1 AS `stride`".to_owned())
        }
        _ => return Err(unsupported("expected only one local sequence")),
    };
    let guard = if previous.is_empty() {
        ""
    } else {
        "IF NOT EXISTS "
    };
    let view = format!("{prefix}`sqb_{key}`");
    let mut writes = vec![checked(format!("CREATE VIEW {guard}{view} AS {body}"))?];
    for (index, item) in inserts.iter().enumerate() {
        let row = tree(item)?;
        let label = write(&row["insert"], table, &key)?;
        writes.push(checked(format!("INSERT INTO {prefix}`{table}` SELECT `initial` + {index} * `stride`, '{label}' FROM {view}"))?);
    }
    Ok(ConvertedEffect {
        setup,
        statements: writes,
        probes: vec![checked(format!("SELECT * FROM {prefix}`{table}`"))?],
        provenance: log.finish(),
    })
}

/// A CLI script includes the setup inline; replay supplies it separately.
pub(crate) fn sequence_parts<'a>(
    setup: &'a [Expression],
    statements: &'a [Expression],
) -> Option<(&'a [Expression], &'a [Expression], &'a [Expression])> {
    let (seed, writes) = if setup.is_empty() {
        let index = statements
            .iter()
            .rposition(|item| matches!(item, Expression::CreateSequence(_)))?;
        statements.split_at(index)
    } else {
        (setup, statements)
    };
    match (seed, writes) {
        (
            [
                Expression::CreateTable(_),
                Expression::Insert(_),
                previous @ ..,
            ],
            [Expression::CreateSequence(_), ..],
        ) => Some((&seed[..seed.len() - previous.len()], previous, writes)),
        _ => None,
    }
}

pub(crate) fn sequence_destination<'a>(
    catalog: &'a Catalog,
    probes: &[String],
) -> Result<&'a Table, Refusal> {
    let [table] = catalog.tables.as_slice() else {
        return Err(unsupported("expected one table"));
    };
    if table.dataset != DEFAULT_DATASET
        || !(probes.is_empty() || matches!(probes, [probe] if probe == &table.name))
        || !table
            .name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(unsupported("expected the local sequence destination"));
    }
    Ok(table)
}

pub(crate) fn checked_sequence(sql: String) -> Result<String, Refusal> {
    match parse_strict(&sql) {
        Ok(parsed) if parsed.gaps.is_empty() && parsed.statements.len() == 1 => Ok(sql),
        _ => Err(refused(
            "create_sequence",
            "expected one complete BigQuery statement".to_owned(),
        )),
    }
}

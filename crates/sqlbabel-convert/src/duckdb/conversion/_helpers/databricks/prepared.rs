//! Materialize the argument rows of a closed PREPARE/EXECUTE script in a fixture view.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, local_table, tree, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, name};
use crate::duckdb::conversion::_helpers::effects::catalog::Parameter;
use crate::duckdb::conversion::_helpers::effects::prepared::bind;
use crate::duckdb::conversion::_helpers::effects::session::is_literal;
use crate::duckdb::conversion::_helpers::support::tree::{list, understood};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn arguments<'a>(node: &'a Value, key: &str) -> Result<Vec<(String, &'a Value)>, Refusal> {
    let fields = understood(node, "execute", &["this", "arguments", "prepared"])?;
    if !name(&node["this"]["identifier"])?.eq_ignore_ascii_case(key) {
        return Err(unsupported("EXECUTE must name the prepared insert"));
    }
    let mut values: Vec<(String, &Value)> = Vec::new();
    for (index, arg) in list(fields, "arguments").iter().enumerate() {
        let (key, value) = if let Some(named) = arg.get("named_argument") {
            understood(named, "named_argument", &["name", "value", "separator"])?;
            (name(&named["name"])?.to_ascii_lowercase(), &named["value"])
        } else {
            ((index + 1).to_string(), arg)
        };
        if !is_literal(value) || values.iter().any(|(other, _)| other == &key) {
            return Err(unsupported("expected one literal per prepared parameter"));
        }
        values.push((key, value));
    }
    Ok(values)
}

pub(crate) fn prepared_inserts(
    prepare: &Expression,
    calls: &[Expression],
    (table, input): (&str, &Input),
    log: &ProvenanceLog,
) -> Result<(String, Vec<String>), Refusal> {
    let node = tree(prepare)?;
    let template = &node["prepare"];
    understood(template, "prepare", &["name", "statement"])?;
    let key = name(&template["name"])?;
    let insert = &template["statement"]["insert"];
    understood(insert, "insert", &["table", "query"])?;
    if !local_table(&insert["table"])?.eq_ignore_ascii_case(table) || calls.is_empty() {
        return Err(unsupported(
            "expected executions inserting into the setup table",
        ));
    }
    let values = understood(&insert["query"]["values"], "values", &["expressions"])?;
    let [row] = list(values, "expressions") else {
        return Err(unsupported("expected one prepared row"));
    };
    let items = list(understood(row, "row", &["expressions"])?, "expressions");
    if items.len() != input.columns.len() {
        return Err(unsupported("prepared row width differs from the table"));
    }
    let mut bound: Vec<Parameter> = Vec::new();
    let mut slots: Vec<Option<String>> = Vec::new();
    for (item, (column, ty)) in items.iter().zip(&input.columns) {
        if let Some(parameter) = item.get("parameter") {
            let (_, new) = bind(parameter, (column, *ty), &bound)?;
            let parameter =
                new.ok_or_else(|| unsupported("expected distinct prepared parameters"))?;
            slots.push(Some(parameter.key.clone()));
            bound.push(parameter);
        } else if is_literal(item) {
            slots.push(None);
        } else {
            return Err(unsupported("expected a prepared parameter or literal"));
        }
    }
    let view = format!("{table}_prepared");
    let columns = (0..items.len())
        .map(|i| format!("`c{i}`"))
        .collect::<Vec<_>>();
    let mut rows: Vec<String> = Vec::new();
    let mut writes: Vec<String> = Vec::new();
    for (index, call) in calls.iter().enumerate() {
        let call = tree(call)?;
        let args = arguments(&call["execute"], &key)?;
        if args.len() != bound.len() || bound.is_empty() {
            return Err(unsupported("EXECUTE argument count differs from PREPARE"));
        }
        let mut fields = vec![format!("{index} AS `call_id`")];
        for (i, slot) in slots.iter().enumerate() {
            let literal = match slot {
                None => &items[i],
                Some(key) => args
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, value)| *value)
                    .ok_or_else(|| unsupported("missing prepared argument"))?,
            };
            let (sql, ty) = expression(literal, &Input::default(), log)?;
            let expected = input.columns[i].1;
            let sql = match ty {
                DuckdbType::Null if expected == DuckdbType::Varchar => {
                    "CAST(NULL AS STRING)".to_owned()
                }
                DuckdbType::Null => "CAST(NULL AS INT)".to_owned(),
                actual if actual == expected => sql,
                _ => {
                    return Err(unsupported(
                        "prepared insert requires an implicit conversion",
                    ));
                }
            };
            fields.push(format!("{sql} AS {}", columns[i]));
        }
        rows.push(format!("SELECT {}", fields.join(", ")));
        writes.push(checked(format!(
            "INSERT INTO `{table}` SELECT {} FROM `{view}` WHERE `call_id` = {index}",
            columns.join(", ")
        ))?);
    }
    Ok((
        checked(format!(
            "CREATE VIEW `{view}` AS {}",
            rows.join(" UNION ALL ")
        ))?,
        writes,
    ))
}

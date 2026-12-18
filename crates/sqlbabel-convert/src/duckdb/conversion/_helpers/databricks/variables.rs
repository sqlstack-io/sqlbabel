//! Carry a literal variable across independent warehouse statements in a single-row fixture view.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, local_table, tree, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, name};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::support::tree::{list, understood};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn assignment(node: &Value, log: &ProvenanceLog) -> Result<(String, String, DuckdbType), Refusal> {
    let fields = understood(node, "set_statement", &["items"])?;
    let [item] = list(fields, "items") else {
        return Err(unsupported("expected one variable assignment"));
    };
    understood(item, "assignment", &["kind", "name", "value"])?;
    if !matches!(item["kind"].as_str(), Some("VARIABLE")) || item["value"].get("literal").is_none()
    {
        return Err(unsupported("expected SET VARIABLE with a literal"));
    }
    let key = name(&item["name"]["identifier"])?;
    let (sql, ty) = expression(&item["value"], &Input::default(), log)?;
    Ok((key, sql, ty))
}

pub(crate) fn variable_insert(
    statements: &[Expression],
    table: &str,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Vec<String>, Refusal> {
    let [first, changes @ .., write] = statements else {
        return Err(unsupported("expected an INSERT after SET VARIABLE"));
    };
    let (key, initial, mut ty) = assignment(&tree(first)?["set_statement"], log)?;
    let view = format!("{table}_variable");
    let mut result = vec![checked(format!(
        "CREATE VIEW `{view}` AS SELECT {initial} AS `value`"
    ))?];
    for change in changes {
        let node = tree(change)?;
        let (other, sql, next) = if let Some(reset) = node.get("reset_statement") {
            understood(reset, "reset_statement", &["scope", "name"])?;
            if !matches!(reset["scope"].as_str(), Some("VARIABLE")) {
                return Err(unsupported("expected RESET VARIABLE"));
            }
            let sql = match ty {
                DuckdbType::Signed { bits: 32 } => "CAST(NULL AS INT)",
                DuckdbType::Varchar => "CAST(NULL AS STRING)",
                _ => return Err(unsupported("expected an integer or string reset")),
            };
            (name(&reset["name"]["identifier"])?, sql.to_owned(), ty)
        } else {
            assignment(&node["set_statement"], log)?
        };
        if !key.eq_ignore_ascii_case(&other) {
            return Err(unsupported("only one variable can feed the insert"));
        }
        ty = next;
        result.push(checked(format!(
            "ALTER VIEW `{view}` AS SELECT {sql} AS `value`"
        ))?);
    }
    let statement = tree(write)?;
    let insert = &statement["insert"];
    understood(insert, "insert", &["table", "query"])?;
    if !local_table(&insert["table"])?.eq_ignore_ascii_case(table) {
        return Err(unsupported("INSERT must target the setup table"));
    }
    let values = understood(&insert["query"]["values"], "values", &["expressions"])?;
    let [row] = list(values, "expressions") else {
        return Err(unsupported("expected a single row reading the variable"));
    };
    let fields = understood(row, "row", &["expressions"])?;
    let items = list(fields, "expressions");
    if items.len() != input.columns.len() {
        return Err(unsupported("variable insert width differs from the table"));
    }
    let mut reads = false;
    let mut projection: Vec<String> = Vec::new();
    for (item, (_, expected)) in items.iter().zip(&input.columns) {
        let (sql, actual) = if let Some(function) = item.get("function") {
            let (op, args) = scalar(function)?;
            if !matches!((op.as_str(), args), ("getvariable", [arg])
                if matches!(arg["literal"]["literal_type"].as_str(), Some("string"))
                && arg["literal"]["value"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(&key)))
            {
                return Err(unsupported("expected a read of the assigned variable"));
            }
            reads = true;
            ("`value`".to_owned(), ty)
        } else {
            expression(item, &Input::default(), log)?
        };
        if actual != *expected && actual != DuckdbType::Null {
            return Err(unsupported(
                "variable insert requires an implicit conversion",
            ));
        }
        projection.push(sql);
    }
    if !reads {
        return Err(unsupported("the insert must read the variable"));
    }
    result.push(checked(format!(
        "INSERT INTO `{table}` SELECT {} FROM `{view}`",
        projection.join(", ")
    ))?);
    Ok(result)
}

//! A Delta MERGE for a mutation joined to a closed, unique source.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, destination, local_table, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::name;
use crate::duckdb::conversion::_helpers::support::tree::{list, node_kind, understood};
use crate::duckdb::conversion::constants::MERGE_SOURCE_NOT_UNIQUE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

type Relation<'a> = (&'a str, &'a Input);

fn column(node: &Value, (table, input): Relation<'_>) -> Result<(String, DuckdbType), Refusal> {
    let field = &node["column"];
    understood(field, "column", &["table", "name"])?;
    if !name(&field["table"])?.eq_ignore_ascii_case(table) {
        return Err(unsupported(
            "expected a column qualified by its fixture table",
        ));
    }
    destination(&field["name"], input)
}

pub(super) fn integer_key(node: &Value) -> Result<i32, Refusal> {
    let value = &node["literal"];
    let (Some("number"), Some(text)) = (value["literal_type"].as_str(), value["value"].as_str())
    else {
        return Err(unsupported("the source key must be a literal integer"));
    };
    text.parse::<i32>()
        .map_err(|_| unsupported("expected a 32-bit source key"))
}

/// Duplicate source matches can update one row in DuckDB but raise in Delta.
pub(super) fn unique_key(seed: &Value, input: &Input, key: &str) -> Result<(), Refusal> {
    let fields = understood(seed, "insert", &["table", "query"])?;
    let values = understood(&fields["query"]["values"], "values", &["expressions"])?;
    let index = input
        .columns
        .iter()
        .position(|(name, _)| name == key)
        .ok_or_else(|| unsupported("unknown source key"))?;
    let mut seen: BTreeSet<i32> = BTreeSet::new();
    for row in list(values, "expressions") {
        let number = integer_key(&row["expressions"][index])?;
        if !seen.insert(number) {
            return Err(unsupported("the source key must contain distinct integers"));
        }
    }
    Ok(())
}

fn assignment(set: &[Value], target: &Input, source: Relation<'_>) -> Result<String, Refusal> {
    let [pair] = set else {
        return Err(unsupported("expected one joined assignment"));
    };
    let lhs = pair[0].get("identifier").unwrap_or(&pair[0]);
    let (key, ty) = destination(lhs, target)?;
    let (other, actual) = column(&pair[1], source)?;
    if actual != ty {
        return Err(unsupported("joined assignment changes type"));
    }
    Ok(format!(
        "WHEN MATCHED THEN UPDATE SET `{key}` = `{}`.`{other}`",
        source.0
    ))
}

fn clauses(node: &Value, target: &Input, source: Relation<'_>) -> Result<String, Refusal> {
    let fields = understood(&node["whens"], "whens", &["expressions"])?;
    let mut result: Vec<String> = Vec::new();
    for clause in list(fields, "expressions") {
        let when = &clause["when"];
        understood(when, "when", &["matched", "then"])?;
        let action = &when["then"]["merge_action"];
        let matched = when["matched"]["boolean"]["value"].as_bool();
        let sql = match (matched, action["kind"].as_str()) {
            (Some(true), Some("DELETE")) => {
                understood(action, "merge_action", &["kind"])?;
                "WHEN MATCHED THEN DELETE".to_owned()
            }
            (Some(true), Some("UPDATE")) => {
                let fields = understood(action, "merge_action", &["kind", "set"])?;
                assignment(list(fields, "set"), target, source)?
            }
            (Some(false), Some("INSERT")) => {
                let fields = understood(action, "merge_action", &["kind", "values"])?;
                let values = list(fields, "values");
                if values.len() != target.columns.len() {
                    return Err(unsupported("MERGE insert width differs"));
                }
                let mut projected: Vec<String> = Vec::new();
                for (item, (_, ty)) in values.iter().zip(&target.columns) {
                    let (key, actual) = column(item, source)?;
                    if actual != *ty {
                        return Err(unsupported("MERGE insert changes type"));
                    }
                    projected.push(format!("`{}`.`{key}`", source.0));
                }
                let names: Vec<String> = target
                    .columns
                    .iter()
                    .map(|(name, _)| format!("`{name}`"))
                    .collect();
                format!(
                    "WHEN NOT MATCHED THEN INSERT ({}) VALUES ({})",
                    names.join(", "),
                    projected.join(", ")
                )
            }
            _ => return Err(unsupported("unsupported MERGE action")),
        };
        result.push(sql);
    }
    Ok(result.join(" "))
}

pub(crate) fn joined_mutation(
    target: Relation<'_>,
    source: Relation<'_>,
    seed: &Value,
    statement: &Value,
) -> Result<String, Refusal> {
    let (kind, node) =
        node_kind(statement).ok_or_else(|| unsupported("expected a joined mutation"))?;
    let (left, right, predicate, actions) = match kind {
        "merge" => {
            understood(node, kind, &["this", "using", "on", "using_cond", "whens"])?;
            (
                &node["this"]["table"],
                &node["using"]["table"],
                &node["on"],
                clauses(&node["whens"], target.1, source)?,
            )
        }
        "delete" | "update" => {
            let (other, actions) = if matches!(kind, "delete") {
                let fields = understood(node, kind, &["table", "using", "where_clause"])?;
                let [other] = list(fields, "using") else {
                    return Err(unsupported("expected one DELETE source"));
                };
                (other, "WHEN MATCHED THEN DELETE".to_owned())
            } else {
                let fields =
                    understood(node, kind, &["table", "set", "from_clause", "where_clause"])?;
                let from = understood(&node["from_clause"], "from", &["expressions"])?;
                let [other] = list(from, "expressions") else {
                    return Err(unsupported("expected one UPDATE source"));
                };
                (
                    &other["table"],
                    assignment(list(fields, "set"), target.1, source)?,
                )
            };
            understood(&node["where_clause"], "where", &["this"])?;
            (
                &node["table"],
                other,
                &node["where_clause"]["this"],
                actions,
            )
        }
        _ => return Err(unsupported("expected MERGE, UPDATE FROM or DELETE USING")),
    };
    if target.0.eq_ignore_ascii_case(source.0)
        || !local_table(left)?.eq_ignore_ascii_case(target.0)
        || !local_table(right)?.eq_ignore_ascii_case(source.0)
    {
        return Err(unsupported(
            "expected two distinct fixture tables in the join",
        ));
    }
    let ((lhs, ty), (rhs, other)) = if predicate.is_null() && matches!(kind, "merge") {
        let tuple = understood(&node["using_cond"]["tuple"], "tuple", &["expressions"])?;
        let [key] = list(tuple, "expressions") else {
            return Err(unsupported("expected one USING key"));
        };
        understood(&key["column"], "column", &["name"])?;
        let id = &key["column"]["name"];
        (destination(id, target.1)?, destination(id, source.1)?)
    } else {
        if !node["using_cond"].is_null() {
            return Err(unsupported("expected one join predicate"));
        }
        let eq = &predicate["eq"];
        understood(eq, "eq", &["left", "right"])?;
        (column(&eq["left"], target)?, column(&eq["right"], source)?)
    };
    if ty != other || ty != (DuckdbType::Signed { bits: 32 }) {
        return Err(unsupported("expected INTEGER join keys"));
    }
    unique_key(seed, source.1, &rhs).map_err(|refusal| match kind {
        "merge" => unsupported(MERGE_SOURCE_NOT_UNIQUE),
        _ => refusal,
    })?;
    let (t, s) = (target.0, source.0);
    checked(format!(
        "MERGE INTO `{t}` USING `{s}` ON `{t}`.`{lhs}` = `{s}`.`{rhs}` {actions}"
    ))
}

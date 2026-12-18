//! Closed two-statement updates using a local integer macro or ordered enum.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, destination, local_table, tree, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::{column, expression, name};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::support::tree::{list, understood};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn macro_sql(
    node: &Value,
    call: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, String), Refusal> {
    let fields = understood(
        node,
        "create_function",
        &["name", "parameters", "body", "has_parens"],
    )?;
    let key = local_table(&node["name"])?;
    let [param] = list(fields, "parameters") else {
        return Err(unsupported("expected one macro argument"));
    };
    understood(param, "parameter", &["name", "data_type"])?;
    understood(&param["data_type"], "type", &["data_type"])?;
    let arg = name(&param["name"])?;
    let (called, args) = scalar(&call["function"])?;
    let [actual] = args else {
        return Err(unsupported("expected one macro input"));
    };
    let (source, ty) = column(&actual["column"], &input.columns)?;
    if !key.eq_ignore_ascii_case(&called)
        || ty != DuckdbType::INTEGER
        || !matches!(param["data_type"]["data_type"].as_str(), Some("int"))
    {
        return Err(unsupported("expected a call to the declared integer macro"));
    }
    let scope = Input {
        columns: vec![(arg.clone(), ty)],
        ..Input::default()
    };
    let body = &node["body"]["Expression"];
    let product = &body["mul"];
    column(&product["left"]["column"], &scope.columns)?;
    if !matches!(
        product["right"]["literal"]["literal_type"].as_str(),
        Some("number")
    ) {
        return Err(unsupported("expected a literal multiplier"));
    }
    let (sql, result) = expression(body, &scope, log)?;
    if result != ty {
        return Err(unsupported("macro result must remain an integer"));
    }
    let function = format!("sqb_{key}");
    Ok((
        checked(format!(
            "CREATE FUNCTION `{function}`(`{arg}` INT) RETURNS INT RETURN {sql}"
        ))?,
        format!("`{function}`(`{source}`)"),
    ))
}

pub(super) fn enum_operand<'a>(cast: &'a Value, key: &str) -> Result<&'a Value, Refusal> {
    understood(cast, "cast", &["this", "to"])?;
    let ty = &cast["to"];
    understood(ty, "type", &["data_type", "name"])?;
    if !matches!(ty["data_type"].as_str(), Some("custom"))
        || !ty["name"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(key))
    {
        return Err(unsupported("expected a cast to the declared enum"));
    }
    Ok(&cast["this"])
}

pub(super) fn labels(node: &Value) -> Result<Vec<&str>, Refusal> {
    let mut labels: Vec<&str> = Vec::new();
    for item in node["definition"]["Enum"]
        .as_array()
        .ok_or_else(|| unsupported("expected an explicit enum list"))?
    {
        let Some(label) = item.as_str() else {
            return Err(unsupported("expected a string enum label"));
        };
        if label.is_empty()
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || labels.contains(&label)
        {
            return Err(unsupported("expected distinct simple enum labels"));
        }
        labels.push(label);
    }
    Ok(labels)
}

/// A join would silently skip an invalid enum cast. Check every input row before emitting it.
fn validate_labels(
    seed: &[Expression],
    input: &Input,
    key: &str,
    labels: &[&str],
) -> Result<(), Refusal> {
    let Some(index) = input.columns.iter().position(|(k, _)| k == key) else {
        return Err(unsupported("unknown enum column"));
    };
    for statement in seed {
        let node = tree(statement)?;
        let insert = &node["insert"];
        understood(insert, "insert", &["table", "query"])?;
        let values = understood(&insert["query"]["values"], "values", &["expressions"])?;
        for row in list(values, "expressions") {
            let cell = &row["expressions"][index];
            if cell.get("null").is_none()
                && !(matches!(cell["literal"]["literal_type"].as_str(), Some("string"))
                    && cell["literal"]["value"]
                        .as_str()
                        .is_some_and(|s| labels.contains(&s)))
            {
                return Err(unsupported(
                    "every non-null input must be a declared enum label",
                ));
            }
        }
    }
    Ok(())
}

fn enum_sql(
    node: &Value,
    predicate: &Value,
    seed: &[Expression],
    (table, input): (&str, &Input),
) -> Result<(String, String), Refusal> {
    understood(node, "create_type", &["name", "definition"])?;
    let key = local_table(&node["name"])?;
    let view = format!("sqb_{key}");
    if view.eq_ignore_ascii_case(table) {
        return Err(unsupported(
            "enum lookup view conflicts with the setup table",
        ));
    }
    let labels = labels(node)?;
    understood(predicate, "where", &["this"])?;
    let lt = &predicate["this"]["lt"];
    understood(lt, "lt", &["left", "right"])?;
    let lhs = enum_operand(&lt["left"]["cast"], &key)?;
    let rhs = enum_operand(&lt["right"]["cast"], &key)?;
    let (field, ty) = column(&lhs["column"], &input.columns)?;
    if ty != DuckdbType::Varchar
        || !matches!(rhs["literal"]["literal_type"].as_str(), Some("string"))
    {
        return Err(unsupported("expected a label column and bound"));
    }
    let rank = labels
        .iter()
        .position(|s| rhs["literal"]["value"] == *s)
        .ok_or_else(|| unsupported("unknown enum bound"))?;
    validate_labels(seed, input, &field, &labels)?;
    let rows = enum_rows(&labels);
    Ok((
        checked(format!("CREATE VIEW `{view}` AS {rows}"))?,
        format!(
            "USING `{view}` AS `e` ON `t`.`{field}` = `e`.`enum_label` WHEN MATCHED AND `e`.`enum_rank` < {rank} THEN UPDATE"
        ),
    ))
}

pub(super) fn enum_rows(labels: &[&str]) -> String {
    labels
        .iter()
        .enumerate()
        .map(|(i, s)| format!("SELECT '{s}' AS `enum_label`, {i} AS `enum_rank`"))
        .collect::<Vec<_>>()
        .join(" UNION ALL ")
}

pub(crate) fn typed_update(
    (seed, statements): (&[Expression], &[Expression]),
    (table, input): (&str, &Input),
    log: &ProvenanceLog,
) -> Result<Vec<String>, Refusal> {
    let [definition, write] = statements else {
        return Err(unsupported("expected a definition and one update"));
    };
    let node = tree(definition)?;
    let write = tree(write)?;
    let update = &write["update"];
    let fields = understood(update, "update", &["table", "set", "where_clause"])?;
    let [pair] = list(fields, "set") else {
        return Err(unsupported("expected one assignment"));
    };
    let (key, ty) = destination(&pair[0], input)?;
    if !local_table(&update["table"])?.eq_ignore_ascii_case(table) || ty != DuckdbType::INTEGER {
        return Err(unsupported("expected an integer update on the setup table"));
    }
    if let Some(function) = node.get("create_function") {
        if !update["where_clause"].is_null() {
            return Err(unsupported("expected an unconditional macro update"));
        }
        let (create, rhs) = macro_sql(function, &pair[1], input, log)?;
        return Ok(vec![
            create,
            checked(format!("UPDATE `{table}` SET `{key}` = {rhs}"))?,
        ]);
    }
    let (create, join) = enum_sql(
        &node["create_type"],
        &update["where_clause"],
        seed,
        (table, input),
    )?;
    let add = &pair[1]["add"];
    let (source, actual) = column(&add["left"]["column"], &input.columns)?;
    let (increment, delta) = expression(&add["right"], &Input::default(), log)?;
    if actual != ty || delta != ty || add["right"].get("literal").is_none() {
        return Err(unsupported("expected an integer increment"));
    }
    Ok(vec![
        create,
        checked(format!(
            "MERGE INTO `{table}` AS `t` {join} SET `{key}` = `t`.`{source}` + {increment}"
        ))?,
    ])
}

//! Row mutations on a single unconstrained table created by the case.

use crate::analysis::main::conversion_depth::conversion_depth;
use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::databricks::parse_strict;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::expressions::{cast_type, expression, name};
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, list, node_kind, refused, understood,
};
use crate::duckdb::conversion::constants::MAX_TREE_DEPTH;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

pub(crate) fn setup_table(first: &Expression) -> Result<(String, Input, String), Refusal> {
    let create = tree(first)?;
    let Some(table_node) = create.get("create_table") else {
        return Err(unsupported("the setup must start with CREATE TABLE"));
    };
    table_definition(table_node)
}

pub(super) fn table_definition(table_node: &Value) -> Result<(String, Input, String), Refusal> {
    simple_table(table_node, false)
}

pub(super) fn simple_table(
    table_node: &Value,
    allow_required: bool,
) -> Result<(String, Input, String), Refusal> {
    define_table(table_node, allow_required, false)
}

pub(crate) fn mutation_table(
    first: &Expression,
    seed: &[Expression],
    statements: &[Expression],
) -> Result<(String, Input, String), Refusal> {
    if matches!(first, Expression::CreateTable(_))
        && seed
            .iter()
            .all(|item| matches!(item, Expression::Insert(_)))
        && matches!(
            statements.first(),
            Some(
                Expression::Insert(_)
                    | Expression::AlterTable(_)
                    | Expression::Comment(_)
                    | Expression::Update(_)
                    | Expression::Delete(_)
                    | Expression::Truncate(_)
                    | Expression::Transaction(_)
            )
        )
    {
        define_table(&tree(first)?["create_table"], false, true)
    } else {
        setup_table(first)
    }
}

fn define_table(
    table_node: &Value,
    allow_required: bool,
    allow_decimal: bool,
) -> Result<(String, Input, String), Refusal> {
    let fields = understood(table_node, "create_table", &["name", "columns"])?;
    let table = local_table(field(fields, "name"))?;
    let mut input = Input::default();
    let mut definitions: Vec<String> = Vec::new();
    for column in list(fields, "columns") {
        let required = allow_required
            && column["nullable"] == false
            && matches!(column["constraints"].as_array().map(Vec::as_slice), Some([constraint]) if constraint == "NotNull");
        if required {
            understood(
                column,
                "column",
                &["name", "data_type", "nullable", "constraints"],
            )?;
        } else {
            understood(column, "column", &["name", "data_type"])?;
        }
        let key = name(&column["name"])?;
        if (!required && !column["nullable"].is_null())
            || input
                .columns
                .iter()
                .any(|(other, _)| key.eq_ignore_ascii_case(other))
        {
            return Err(unsupported(
                "expected distinct nullable columns without constraints",
            ));
        }
        let ty = &column["data_type"];
        let (sql, kind) = column_type(ty, allow_decimal)?;
        let constraint = if required { " NOT NULL" } else { "" };
        definitions.push(format!("`{key}` {sql}{constraint}"));
        input.columns.push((key, kind));
    }
    let sql = checked(format!(
        "CREATE TABLE `{table}` ({}) USING DELTA",
        definitions.join(", ")
    ))?;
    Ok((table, input, sql))
}

pub(super) fn column_type(
    ty: &Value,
    allow_decimal: bool,
) -> Result<(String, DuckdbType), Refusal> {
    if allow_decimal && matches!(ty["data_type"].as_str(), Some("decimal")) {
        understood(ty, "type", &["data_type", "precision", "scale"])?;
        let kind = target_type(ty)?;
        return Ok((cast_type(kind, kind)?, kind));
    }
    understood(ty, "type", &["data_type"])?;
    match ty["data_type"].as_str() {
        Some("int") => Ok(("INT".to_owned(), DuckdbType::INTEGER)),
        Some("var_char") => Ok(("STRING".to_owned(), DuckdbType::Varchar)),
        _ => Err(unsupported("the table requires INTEGER or VARCHAR columns")),
    }
}

pub(crate) fn unsupported(reason: &str) -> Refusal {
    refused("statement", reason.to_owned())
}

pub(crate) fn tree(item: &Expression) -> Result<Value, Refusal> {
    if conversion_depth(item)? > MAX_TREE_DEPTH {
        return Err(unsupported("statement exceeds the conversion depth limit"));
    }
    serde_json::to_value(item).map_err(|error| unsupported(&error.to_string()))
}

pub(crate) fn checked(sql: String) -> Result<String, Refusal> {
    match parse_strict(&sql) {
        Ok(parsed) if parsed.gaps.is_empty() && parsed.statements.len() == 1 => Ok(sql),
        _ => Err(unsupported(
            "Databricks must read one complete effect statement",
        )),
    }
}

pub(super) fn local_table(node: &Value) -> Result<String, Refusal> {
    understood(node, "table", &["name"])?;
    let table = name(&node["name"])?;
    if table.contains(' ') {
        return Err(unsupported("expected a simple local table"));
    }
    Ok(table)
}

pub(super) fn destination(node: &Value, input: &Input) -> Result<(String, DuckdbType), Refusal> {
    let key = name(node)?;
    input
        .columns
        .iter()
        .find(|(other, _)| key.eq_ignore_ascii_case(other))
        .cloned()
        .ok_or_else(|| unsupported("unknown destination column"))
}

pub(super) fn value(
    node: &Value,
    ty: DuckdbType,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let (sql, actual) = expression(node, input, log)?;
    if matches!(ty, DuckdbType::Decimal { .. }) && matches!(actual, DuckdbType::Signed { .. }) {
        return Ok(format!("CAST({sql} AS {})", cast_type(actual, ty)?));
    }
    if actual != ty && actual != DuckdbType::Null {
        return Err(unsupported(
            "an assignment requires an implicit type conversion",
        ));
    }
    Ok(sql)
}

pub(crate) fn seed_rows(
    seed: &[Expression],
    (table, input): (&str, &Input),
    mut setup: Vec<String>,
    log: &ProvenanceLog,
) -> Result<Vec<String>, Refusal> {
    for item in seed {
        let node = tree(item)?;
        let Some(seed_insert) = node.get("insert") else {
            return Err(unsupported(
                "after CREATE TABLE the setup can only insert rows into that table",
            ));
        };
        setup.push(insert(seed_insert, table, input, log)?);
    }
    Ok(setup)
}

pub(crate) fn insert(
    node: &Value,
    table: &str,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    insert_from(node, (table, input), (table, input), log)
}

pub(super) fn insert_from(
    node: &Value,
    (table, input): (&str, &Input),
    (reader, columns_input): (&str, &Input),
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let fields = understood(node, "insert", &["table", "columns", "query", "by_name"])?;
    if !local_table(&node["table"])?.eq_ignore_ascii_case(table) {
        return Err(unsupported("INSERT must target the setup table"));
    }
    if node["by_name"] == true {
        if !list(fields, "columns").is_empty() {
            return Err(unsupported("BY NAME cannot specify destination columns"));
        }
        return named_insert(&node["query"]["select"], table, input, log);
    }
    let mut columns: Vec<(String, DuckdbType)> = Vec::new();
    for column in list(fields, "columns") {
        let pair = destination(column, input)?;
        if columns.contains(&pair) {
            return Err(unsupported("duplicate INSERT column"));
        }
        columns.push(pair);
    }
    if columns.is_empty() {
        columns.clone_from(&input.columns);
    }
    let keys = columns
        .iter()
        .map(|(key, _)| format!("`{key}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let project = |items: &[Value], source: &Input| -> Result<String, Refusal> {
        if items.len() != columns.len() {
            return Err(unsupported("INSERT row width differs from the destination"));
        }
        Ok(items
            .iter()
            .zip(&columns)
            .map(|(item, (_, ty))| value(item, *ty, source, log))
            .collect::<Result<Vec<_>, _>>()?
            .join(", "))
    };
    let query = &node["query"];
    let sql = if let Some(select) = query.get("select") {
        let fields = understood(select, "select", &["expressions", "from"])?;
        let from = understood(&select["from"], "from", &["expressions"])?;
        if !matches!(list(from,"expressions"), [source] if local_table(&source["table"])?.eq_ignore_ascii_case(reader))
        {
            return Err(unsupported(
                "INSERT SELECT requires the setup table or its declared source",
            ));
        }
        let items = list(fields, "expressions");
        if let [item] = items
            && let Some(star) = item.get("star")
            && columns_input.columns == columns
        {
            understood(star, "star", &[])?;
            format!("SELECT * FROM `{reader}`")
        } else {
            format!("SELECT {} FROM `{reader}`", project(items, columns_input)?)
        }
    } else {
        let fields = understood(&query["values"], "values", &["expressions"])?;
        let mut rows: Vec<String> = Vec::new();
        for row in list(fields, "expressions") {
            let row = understood(row, "row", &["expressions"])?;
            rows.push(format!(
                "({})",
                project(list(row, "expressions"), &Input::default())?
            ));
        }
        format!("VALUES {}", rows.join(", "))
    };
    checked(format!("INSERT INTO `{table}` ({keys}) {sql}"))
}

/// Spell out the target order for an aliased constant projection.
fn named_insert(
    select: &Value,
    table: &str,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let select = understood(select, "select", &["expressions"])?;
    let mut keys: Vec<String> = Vec::new();
    let mut values: Vec<String> = Vec::new();
    for item in list(select, "expressions") {
        let alias = understood(&item["alias"], "alias", &["this", "alias"])?;
        let (key, ty) = destination(field(alias, "alias"), input)?;
        let quoted = format!("`{key}`");
        if keys.contains(&quoted) {
            return Err(unsupported("duplicate BY NAME alias"));
        }
        keys.push(quoted);
        values.push(value(field(alias, "this"), ty, &Input::default(), log)?);
    }
    checked(format!(
        "INSERT INTO `{table}` ({}) VALUES ({})",
        keys.join(", "),
        values.join(", ")
    ))
}

/// Use DELETE for TRUNCATE to preserve the affected-row count on a table without constraints.
pub(super) fn mutation(
    node: &Value,
    table: &str,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let (kind, payload) = node_kind(node).ok_or_else(|| unsupported("expected one mutation"))?;
    let allowed: &[&str] = match kind {
        "insert" => return insert(payload, table, input, log),
        "update" => &["table", "set", "where_clause"],
        "delete" => &["table", "where_clause"],
        "truncate" if matches!(payload["target"].as_str(), Some("Table")) => &["table", "target"],
        _ => {
            return Err(refused(
                kind,
                format!("{kind} is outside single-table row mutations"),
            ));
        }
    };
    let fields = understood(payload, kind, allowed)?;
    if !local_table(&payload["table"])?.eq_ignore_ascii_case(table) {
        return Err(unsupported("the mutation must target the setup table"));
    }
    let mut sql = if matches!(kind, "update") {
        let [assignment] = list(fields, "set") else {
            return Err(unsupported("expected one assignment"));
        };
        let (key, ty) = destination(&assignment[0], input)?;
        let rhs = value(&assignment[1], ty, input, log)?;
        format!("UPDATE `{table}` SET `{key}` = {rhs}")
    } else {
        format!("DELETE FROM `{table}`")
    };
    if !payload["where_clause"].is_null() {
        let predicate = understood(&payload["where_clause"], "where", &["this"])?;
        let (test, ty) = expression(field(predicate, "this"), input, log)?;
        if ty != DuckdbType::Boolean {
            return Err(unsupported("expected a Boolean predicate"));
        }
        sql.push_str(&format!(" WHERE {test}"));
    }
    checked(sql)
}

pub(crate) fn mutations(
    begin: Option<&Value>,
    statements: &[Expression],
    (table, input): (&str, &Input),
    log: &ProvenanceLog,
) -> Result<Vec<String>, Refusal> {
    let mut writes: Vec<String> = Vec::new();
    let mut start = None;
    for item in statements {
        let node = tree(item)?;
        let sql = match item {
            Expression::Transaction(_) if begin.is_some() && start.is_none() => {
                let marker = &node["transaction"];
                understood(marker, "transaction", &["mark"])?;
                if !matches!(marker["mark"]["var"]["this"].as_str(), Some("BEGIN")) {
                    return Err(unsupported("expected BEGIN followed by a mutation"));
                }
                start = Some(writes.len() + 1);
                checked("BEGIN TRANSACTION".to_owned())?
            }
            Expression::Commit(_) | Expression::Rollback(_) => {
                if start.take().is_none_or(|offset| offset >= writes.len()) {
                    return Err(unsupported("expected a nonempty transaction"));
                }
                let (kind, payload) =
                    node_kind(&node).ok_or_else(|| unsupported("expected transaction end"))?;
                understood(payload, kind, &[])?;
                checked(kind.to_ascii_uppercase())?
            }
            Expression::Truncate(_) if start.is_some() => {
                return Err(unsupported("TRUNCATE is outside transactional DML"));
            }
            _ => mutation(&node, table, input, log)?,
        };
        writes.push(sql);
    }
    if start.is_some() {
        return Err(unsupported("expected a complete transaction"));
    }
    Ok(writes)
}

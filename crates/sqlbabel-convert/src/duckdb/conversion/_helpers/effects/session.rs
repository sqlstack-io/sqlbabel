//! Transactions and variables, which BigQuery runs only within one script: the statements under test run as one, the setup does not.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::effects::catalog::{Catalog, Variable};
use crate::duckdb::conversion::_helpers::effects::statements::{Context, value};
use crate::duckdb::conversion::_helpers::support::scope::Scope;
use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, refused, understood,
};
use crate::duckdb::conversion::constants::{
    FUNCTION_KIND, GETVARIABLE_FUNCTION, STRING_LITERAL_TYPE,
};
use crate::duckdb::conversion::models::DuckdbType;

/// `BEGIN [TRANSACTION]` or `START TRANSACTION`, with no mode, as `BEGIN TRANSACTION`.
pub(crate) fn begin(payload: &Value, catalog: &Catalog) -> Result<(String, Catalog), Refusal> {
    let node = understood(payload, "transaction", &["mark"])?;
    if !matches!(
        node_kind(field(node, "mark")),
        Some(("var", mark)) if matches!(mark["this"].as_str(), Some("BEGIN" | "START"))
    ) {
        return Err(refused(
            "transaction",
            "the statement opens no plain transaction".to_owned(),
        ));
    }
    let next = scripted(catalog, "transaction")?;
    if next.transaction {
        return Err(refused(
            "transaction",
            "a transaction is already open".to_owned(),
        ));
    }
    Ok((
        "BEGIN TRANSACTION".to_owned(),
        Catalog {
            transaction: true,
            ..next
        },
    ))
}

/// `COMMIT` or `END` as `COMMIT TRANSACTION`, and `ROLLBACK` or `ABORT` as `ROLLBACK TRANSACTION`, each closing the open transaction. The catalog needs no undoing: no statement in a transaction changes a table's columns.
pub(crate) fn finish(
    (kind, payload): (&str, &Value),
    catalog: &Catalog,
) -> Result<(String, Catalog), Refusal> {
    understood(payload, kind, &[])?;
    let next = scripted(catalog, "transaction")?;
    if !next.transaction {
        return Err(refused(
            "transaction",
            "no transaction is open to end".to_owned(),
        ));
    }
    let sql = match kind {
        "commit" => "COMMIT TRANSACTION",
        _ => "ROLLBACK TRANSACTION",
    };
    Ok((
        sql.to_owned(),
        Catalog {
            transaction: false,
            ..next
        },
    ))
}

/// `SET VARIABLE v = literal`: `DECLARE v DEFAULT literal` the first time, before any other statement as BigQuery requires, and `SET v = literal` after, keeping the type the declaration gave.
pub(crate) fn set_variable(
    payload: &Value,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<(String, Catalog), Refusal> {
    let node = understood(payload, "set_statement", &["items"])?;
    let [item] = list(node, "items") else {
        return Err(refused(
            "set_statement",
            "the statement sets more than one name".to_owned(),
        ));
    };
    let item = understood(item, "set_statement", &["kind", "name", "value"])?;
    if field(item, "kind").as_str() != Some("VARIABLE") {
        return Err(refused(
            "set_statement",
            "a setting changes how DuckDB runs, which no BigQuery statement does the same way"
                .to_owned(),
        ));
    }
    let name = variable_name(field(item, "name"))?;
    let literal = field(item, "value");
    if !is_literal(literal) {
        return Err(refused(
            "set_statement",
            format!("the variable `{name}` is set to something other than one literal"),
        ));
    }
    let written = value(literal, &Scope::default(), context)?;
    let mut next = catalog.clone();
    let sql = match catalog.variable(&name) {
        None if written.data_type == DuckdbType::Null => {
            return Err(refused(
                "set_statement",
                format!("BigQuery declares no type for `{name}` from NULL alone"),
            ));
        }
        None if catalog.prepared(&name).is_some() => {
            return Err(refused(
                "set_statement",
                format!(
                    "the script prepared a statement named `{name}`, which BigQuery holds in a variable of that name"
                ),
            ));
        }
        None if catalog.begun => {
            return Err(refused(
                "set_statement",
                format!(
                    "BigQuery declares the variable `{name}` only at the start of the script, and other statements come before it"
                ),
            ));
        }
        None => {
            next.variables.push(Variable {
                name: name.clone(),
                value: literal.clone(),
                data_type: written.data_type,
            });
            scripted(catalog, "set_statement")?;
            return Ok((
                format!("DECLARE {} DEFAULT {}", quoted(&name), written.sql),
                next,
            ));
        }
        Some(declared)
            if written.data_type != declared.data_type && written.data_type != DuckdbType::Null =>
        {
            return Err(refused(
                "set_statement",
                format!(
                    "the variable `{name}` changes type from {} to {}, where a BigQuery variable keeps the type it was declared with",
                    declared.data_type.name(),
                    written.data_type.name()
                ),
            ));
        }
        Some(_) => {
            next.set(&name, literal.clone());
            format!("SET {} = {}", quoted(&name), written.sql)
        }
    };
    Ok((sql, scripted(&next, "set_statement")?))
}

/// `RESET VARIABLE v`, after which `getvariable('v')` reads NULL, as `SET v = NULL`.
pub(crate) fn reset_variable(
    payload: &Value,
    catalog: &Catalog,
) -> Result<(String, Catalog), Refusal> {
    let node = understood(payload, "reset_statement", &["name", "scope"])?;
    if field(node, "scope").as_str() != Some("VARIABLE") {
        return Err(refused(
            "reset_statement",
            "a setting changes how DuckDB runs, which no BigQuery statement does the same way"
                .to_owned(),
        ));
    }
    let name = variable_name(field(node, "name"))?;
    if catalog.variable(&name).is_none() {
        return Err(refused(
            "reset_statement",
            format!("no earlier statement of the script declared the variable `{name}`"),
        ));
    }
    let mut next = scripted(catalog, "reset_statement")?;
    next.set(&name, json!({ "null": {} }));
    Ok((format!("SET {} = NULL", quoted(&name)), next))
}

/// `tree` with each `getvariable('v')` replaced by the literal `v` holds. DuckDB binds `getvariable` to that literal before typing the statement, so the literal reads the same everywhere; a variable no earlier statement of the script set is refused.
pub(crate) fn with_variables(tree: &Value, catalog: &Catalog) -> Result<Value, Refusal> {
    if let Some(("function", payload)) = node_kind(tree)
        && payload["name"]
            .as_str()
            .is_some_and(|name| name.eq_ignore_ascii_case(GETVARIABLE_FUNCTION))
    {
        let node = understood(payload, "getvariable", &["name", "args", "set_quantifier"])?;
        let name = match (list(node, "args"), field(node, "set_quantifier").as_str()) {
            ([argument], Some("none")) => match node_kind(argument) {
                Some(("literal", literal)) if literal["literal_type"] == STRING_LITERAL_TYPE => {
                    literal["value"].as_str().unwrap_or_default()
                }
                _ => "",
            },
            _ => "",
        };
        return match catalog.variable(name) {
            Some(variable) => Ok(variable.value.clone()),
            None => Err(refused(
                "getvariable",
                "getvariable reads no variable an earlier statement of the script set".to_owned(),
            )),
        };
    }
    Ok(match tree {
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(key, child)| Ok((key.clone(), with_variables(child, catalog)?)))
                .collect::<Result<_, Refusal>>()?,
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|child| with_variables(child, catalog))
                .collect::<Result<_, Refusal>>()?,
        ),
        other => other.clone(),
    })
}

/// Whether `tree` reads a variable.
pub(crate) fn reads_variable(tree: &Value) -> bool {
    match tree {
        Value::Object(object) => object.iter().any(|(key, child)| {
            (key == FUNCTION_KIND
                && child["name"]
                    .as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case(GETVARIABLE_FUNCTION)))
                || reads_variable(child)
        }),
        Value::Array(items) => items.iter().any(reads_variable),
        _ => false,
    }
}

/// The catalog after a statement of the script other than `DECLARE`, past which BigQuery declares no variable; a refusal where the statements do not run as one script.
pub(crate) fn scripted(catalog: &Catalog, kind: &str) -> Result<Catalog, Refusal> {
    match catalog.scripted {
        true => Ok(Catalog {
            begun: true,
            ..catalog.clone()
        }),
        false => Err(refused(
            kind,
            "BigQuery runs transactions and variables only within one script, and the setup's statements run one by one".to_owned(),
        )),
    }
}

/// A variable's name, lowercase: DuckDB and BigQuery both match variable names without case.
fn variable_name(node: &Value) -> Result<String, Refusal> {
    match node_kind(node) {
        Some(("identifier", payload)) => Ok(identifier(payload)?.to_ascii_lowercase()),
        _ => Err(refused(
            "variable",
            "the variable's name is no identifier".to_owned(),
        )),
    }
}

/// Whether `node` is one literal: a number, possibly negated, a string, a boolean or NULL.
pub(crate) fn is_literal(node: &Value) -> bool {
    match node_kind(node) {
        Some(("literal" | "boolean" | "null", _)) => true,
        Some(("neg", payload)) => matches!(
            node_kind(&payload["this"]),
            Some(("literal", literal)) if literal["literal_type"] == "number"
        ),
        _ => false,
    }
}

//! `PREPARE` of an `INSERT ... VALUES` as a script variable holding the BigQuery INSERT with named parameters, and `EXECUTE` of it as `EXECUTE IMMEDIATE` binding each one.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::effects::catalog::{Catalog, Parameter, Prepared};
use crate::duckdb::conversion::_helpers::effects::rows::prepared_insert;
use crate::duckdb::conversion::_helpers::effects::session::{is_literal, scripted};
use crate::duckdb::conversion::_helpers::effects::statements::{Context, stored_value, value};
use crate::duckdb::conversion::_helpers::support::scope::Scope;
use crate::duckdb::conversion::_helpers::support::text::{quoted, string_literal};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, refused, understood,
};
use crate::duckdb::conversion::models::DuckdbType;

/// `PREPARE name AS INSERT ... VALUES ...` as `DECLARE name STRING DEFAULT 'INSERT ...'`, before any other statement of the script as BigQuery requires.
pub(crate) fn prepare(
    payload: &Value,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<(String, Catalog), Refusal> {
    let node = understood(
        payload,
        "prepare",
        &["name", "parameter_types", "statement"],
    )?;
    let name = identifier(field(node, "name"))?.to_ascii_lowercase();
    if !list(node, "parameter_types").is_empty() {
        return Err(refused(
            "prepare",
            "no rule converts PREPARE with declared parameter types".to_owned(),
        ));
    }
    let Some(("insert", insert)) = node_kind(field(node, "statement")) else {
        return Err(refused(
            "prepare",
            "no rule converts PREPARE of a statement other than INSERT".to_owned(),
        ));
    };
    if catalog.variable(&name).is_some() || catalog.prepared(&name).is_some() {
        return Err(refused(
            "prepare",
            format!("an earlier statement of the script already named `{name}`"),
        ));
    }
    if catalog.begun {
        return Err(refused(
            "prepare",
            format!(
                "BigQuery declares the variable `{name}` holding the statement only at the start of the script, and other statements come before it"
            ),
        ));
    }
    let (sql, parameters, table) = prepared_insert(insert, catalog, context)?;
    scripted(catalog, "prepare")?;
    let mut next = catalog.clone();
    next.prepared.push(Prepared {
        name: name.clone(),
        parameters,
        table: table.clone(),
    });
    Ok((
        format!(
            "DECLARE {} STRING DEFAULT {}",
            quoted(&name),
            string_literal(&sql)
        ),
        next,
    ))
}

/// `EXECUTE name(values)` of a prepared statement as `EXECUTE IMMEDIATE name USING value AS parameter, ...`, each value a literal stored as the column its parameter fills holds it, as DuckDB casts it to the parameter's type.
pub(crate) fn execute(
    payload: &Value,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<(String, Catalog), Refusal> {
    let node = understood(
        payload,
        "execute",
        &["this", "parameters", "arguments", "prepared"],
    )?;
    let name = match node_kind(field(node, "this")) {
        Some(("identifier", name)) if list(node, "parameters").is_empty() => {
            identifier(name)?.to_ascii_lowercase()
        }
        _ => {
            return Err(refused(
                "execute",
                "no rule converts EXECUTE of anything but a prepared statement's name".to_owned(),
            ));
        }
    };
    let Some(prepared) = catalog.prepared(&name) else {
        return Err(refused(
            "execute",
            format!("no earlier statement of the script prepared `{name}`"),
        ));
    };
    let table = &prepared.table;
    let unchanged = catalog
        .find((&table.dataset, &table.name))
        .is_some_and(|current| current.defined_as(table));
    if !unchanged {
        return Err(refused(
            "execute",
            format!(
                "a statement after PREPARE changed the table `{}` it inserts into, and DuckDB binds the statement to it again",
                table.name
            ),
        ));
    }
    let arguments = list(node, "arguments");
    if arguments.len() != prepared.parameters.len() {
        return Err(refused(
            "execute",
            format!(
                "the prepared statement takes {} parameters and EXECUTE passes {}",
                prepared.parameters.len(),
                arguments.len()
            ),
        ));
    }
    let mut bound: Vec<&str> = Vec::new();
    let mut using: Vec<String> = Vec::new();
    for (position, argument) in arguments.iter().enumerate() {
        let (key, literal) = match node_kind(argument) {
            Some(("named_argument", named)) => {
                let named = understood(named, "named_argument", &["name", "value", "separator"])?;
                (
                    identifier(field(named, "name"))?.to_ascii_lowercase(),
                    field(named, "value"),
                )
            }
            _ => ((position + 1).to_string(), argument),
        };
        let Some(parameter) = prepared.parameters.iter().find(|p| p.key == key) else {
            return Err(refused(
                "execute",
                format!("EXECUTE binds `{key}`, which the prepared statement has no parameter for"),
            ));
        };
        if bound.contains(&parameter.key.as_str()) {
            return Err(refused("execute", format!("EXECUTE binds `{key}` twice")));
        }
        bound.push(&parameter.key);
        if !is_literal(literal) {
            return Err(refused(
                "execute",
                format!("EXECUTE binds `{key}` to something other than one literal"),
            ));
        }
        let (column, data_type) = (&parameter.column.0, parameter.column.1);
        let written = value(literal, &Scope::default(), context)?;
        let stored = stored_value(&written, (column, data_type))?;
        let typed = match written.data_type == data_type {
            true => stored,
            false => format!("CAST({stored} AS {})", data_type.bigquery_name()),
        };
        using.push(format!("{typed} AS {}", parameter.name));
    }
    let sql = match using.is_empty() {
        true => format!("EXECUTE IMMEDIATE {}", quoted(&name)),
        false => format!(
            "EXECUTE IMMEDIATE {} USING {}",
            quoted(&name),
            using.join(", ")
        ),
    };
    Ok((sql, scripted(catalog, "execute")?))
}

/// The parameter `payload`, a whole value of a VALUES row filling `column`, as the BigQuery named parameter `@pN` for DuckDB's `?`, `?N` or `$N`, or `@name` for `$name`, with the parameter to add to `bound` when it is new, typed as the column. A bare `?` takes the number after the highest bound so far, as DuckDB numbers it. A refusal where one key fills columns of two types; DuckDB's parser already rejects a statement mixing named and numbered parameters.
pub(crate) fn bind(
    payload: &Value,
    (column, data_type): (&str, DuckdbType),
    bound: &[Parameter],
) -> Result<(String, Option<Parameter>), Refusal> {
    let (key, number) = match (
        payload["name"].as_str(),
        payload["index"].as_u64(),
        payload["style"].as_str(),
    ) {
        (None, None, Some("Question")) => {
            let highest = bound.iter().filter_map(|parameter| parameter.number).max();
            let number = highest.unwrap_or(0) + 1;
            (number.to_string(), Some(number))
        }
        (None, Some(index), Some("Question" | "Dollar")) => (index.to_string(), Some(index)),
        (Some(name), None, Some("Dollar")) if plain(name) && payload["quoted"] != true => {
            (name.to_owned(), None)
        }
        _ => {
            return Err(refused(
                "parameter",
                "no rule converts this parameter's spelling to a BigQuery parameter".to_owned(),
            ));
        }
    };
    let name = match number {
        Some(number) => format!("p{number}"),
        None => key.clone(),
    };
    let new = match bound.iter().find(|parameter| parameter.key == key) {
        Some(parameter) if parameter.column.1 != data_type => {
            return Err(refused(
                "parameter",
                format!(
                    "the parameter `{key}` fills columns of two types, which DuckDB types it from one of"
                ),
            ));
        }
        Some(_) => None,
        None => Some(Parameter {
            key,
            number,
            name: name.clone(),
            column: (column.to_owned(), data_type),
        }),
    };
    Ok((format!("@{name}"), new))
}

/// Whether `name` is a lowercase identifier BigQuery writes as a parameter name unquoted.
fn plain(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

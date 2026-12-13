//! One statement of an effect case as BigQuery DDL or DML, with the catalog it leaves; and what the DDL and DML rules share.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::effects::catalog::{Catalog, Table, path, qualified};
use crate::duckdb::conversion::_helpers::effects::prepared::{execute, prepare};
use crate::duckdb::conversion::_helpers::effects::rows::{delete, insert, merge, truncate, update};
use crate::duckdb::conversion::_helpers::effects::session::{
    begin, finish, reads_variable, reset_variable, set_variable, with_variables,
};
use crate::duckdb::conversion::_helpers::effects::tables::{
    alter_table, create_schema, create_table, create_view, drop_object,
};
use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::queries::relations::{add_source, sourced};
use crate::duckdb::conversion::_helpers::support::scope::{Scope, Site};
use crate::duckdb::conversion::_helpers::support::text::{constant_sql, quoted};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::constants::EFFECT_RULE;
use crate::duckdb::conversion::models::{Constant, DuckdbOptions, DuckdbType, Emitted};

/// Where an effect statement is converted: the rules' record and what the caller allows.
pub(crate) type Context<'a> = (&'a ProvenanceLog, DuckdbOptions);

/// The largest integer a DOUBLE holds exactly, beyond which an integer literal is refused for a DOUBLE column.
const EXACT_DOUBLE_INTEGER: i128 = 1 << 53;

/// The BigQuery statement for `tree`, and the catalog after it.
pub(crate) fn effect_statement(
    tree: &Value,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<(String, Catalog), Refusal> {
    let _rule = context.0.rule(EFFECT_RULE);
    match node_kind(tree) {
        Some(("transaction", payload)) => return begin(payload, catalog),
        Some((kind @ ("commit" | "rollback"), payload)) => {
            return finish((kind, payload), catalog);
        }
        Some(("set_statement", payload)) => return set_variable(payload, catalog, context),
        Some(("reset_statement", payload)) => return reset_variable(payload, catalog),
        Some(("alter_view", _)) => {
            return Err(refused(
                "alter_view",
                "BigQuery renames a table, a clone or a snapshot but not a view, and no one statement makes the view again under the new name".to_owned(),
            ));
        }
        Some(("prepare", payload)) => return prepare(payload, catalog, context),
        Some(("execute", payload)) => return execute(payload, catalog, context),
        Some((
            kind @ ("create_table" | "create_view" | "create_schema" | "alter_table" | "drop_table"
            | "drop_view"),
            _,
        )) if catalog.transaction => {
            return Err(refused(
                kind,
                "BigQuery runs no DDL on a lasting table or dataset inside a transaction"
                    .to_owned(),
            ));
        }
        Some(("insert", payload)) if payload["by_name"] == true && reads_variable(tree) => {
            return Err(refused(
                "insert",
                "BY NAME matches the name DuckDB gives a getvariable column, which the variable's literal does not have".to_owned(),
            ));
        }
        _ => {}
    }
    let read = match node_kind(tree) {
        Some(("insert" | "update" | "delete" | "merge", _)) if reads_variable(tree) => {
            with_variables(tree, catalog)?
        }
        _ => tree.clone(),
    };
    let (sql, next) = statement(&read, catalog, context)?;
    Ok((
        sql,
        Catalog {
            begun: true,
            ..next
        },
    ))
}

/// The BigQuery statement for a DDL or DML `tree`, and the catalog after it.
fn statement(
    tree: &Value,
    catalog: &Catalog,
    context: Context<'_>,
) -> Result<(String, Catalog), Refusal> {
    match node_kind(tree) {
        Some(("create_table", payload)) => create_table(payload, catalog, context),
        Some(("create_view", payload)) => create_view(payload, catalog, context),
        Some(("create_schema", payload)) => create_schema(payload, catalog),
        Some(("alter_table", payload)) => alter_table(payload, catalog, context),
        Some((kind @ ("drop_table" | "drop_view"), payload)) => drop_object(kind, payload, catalog),
        Some(("insert", payload)) => {
            insert(payload, catalog, context).map(|sql| (sql, catalog.clone()))
        }
        Some(("update", payload)) => {
            update(payload, catalog, context).map(|sql| (sql, catalog.clone()))
        }
        Some(("delete", payload)) => {
            delete(payload, catalog, context).map(|sql| (sql, catalog.clone()))
        }
        Some(("truncate", payload)) => truncate(payload, catalog).map(|sql| (sql, catalog.clone())),
        Some(("merge", payload)) => {
            merge(payload, catalog, context).map(|sql| (sql, catalog.clone()))
        }
        Some((kind, _)) => Err(refused(
            kind,
            format!("no rule converts a {kind} statement in an effect case"),
        )),
        None => Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        )),
    }
}

/// `node` as a value of the scope `scope` reads, outside any aggregate.
pub(crate) fn value(
    node: &Value,
    scope: &Scope,
    (log, options): Context<'_>,
) -> Result<Emitted, Refusal> {
    expression(
        node,
        Site {
            log,
            scope,
            outputs: false,
            options,
            aggregates: false,
        },
    )
}

/// `value` as BigQuery SQL storing in a column of type `column`, which holds it as DuckDB does: the same type, NULL, a narrower integer, an integer literal within the column's range, or a DECIMAL literal a DOUBLE holds exactly; else a refusal naming the column.
pub(crate) fn stored_value(
    value: &Emitted,
    (name, column): (&str, DuckdbType),
) -> Result<String, Refusal> {
    if let (
        Some(Constant::Decimal(unscaled)),
        DuckdbType::Decimal { scale, .. },
        DuckdbType::Double,
    ) = (&value.constant, value.data_type, column)
        && let Some(exact) = exact_double(*unscaled, scale)
    {
        return Ok(constant_sql(&Constant::Double(exact), DuckdbType::Double));
    }
    let fits = match (value.data_type, column) {
        (DuckdbType::Null, _) => true,
        (found, wanted) if found == wanted => true,
        (DuckdbType::Signed { bits }, DuckdbType::Signed { bits: wanted }) if bits <= wanted => {
            true
        }
        _ => match (&value.constant, column.integer_range(), column) {
            (Some(Constant::Int(number)), Some((least, most)), _) => {
                (least..=most).contains(number)
            }
            (Some(Constant::Int(number)), None, DuckdbType::Double) => {
                number.abs() <= EXACT_DOUBLE_INTEGER
            }
            _ => false,
        },
    };
    match fits {
        true => Ok(value.sql.clone()),
        false => Err(outside(
            "column",
            format!(
                "no rule stores a {} value in the {} column `{name}`, which DuckDB casts and BigQuery does not",
                value.data_type.name(),
                column.name()
            ),
        )),
    }
}

/// The DECIMAL `unscaled` / 10^`scale` as a DOUBLE when a DOUBLE holds it exactly, so every cast gives it: five to the scale divides the digits and the quotient fits in 53 bits.
fn exact_double(unscaled: i128, scale: u8) -> Option<f64> {
    let fives = 5_i128.checked_pow(u32::from(scale))?;
    if unscaled % fives != 0 {
        return None;
    }
    let mantissa = unscaled / fives;
    if mantissa.abs() > EXACT_DOUBLE_INTEGER {
        return None;
    }
    Some(mantissa as f64 / 2_f64.powi(i32::from(scale)))
}

/// A statement's condition as BigQuery SQL: its `WHERE`, else `TRUE`, as BigQuery's UPDATE and DELETE need one.
pub(crate) fn condition(
    where_clause: &Value,
    scope: &Scope,
    context: Context<'_>,
) -> Result<String, Refusal> {
    match where_clause {
        Value::Null => Ok("TRUE".to_owned()),
        node => {
            let clause = understood(node, "where", &["this"])?;
            let test = value(field(clause, "this"), scope, context)?;
            match test.data_type {
                DuckdbType::Boolean | DuckdbType::Null => Ok(test.sql),
                other => Err(outside(
                    "where",
                    format!(
                        "the condition is a {}, which BigQuery does not read as a test",
                        other.name()
                    ),
                )),
            }
        }
    }
}

/// A relation a DML statement reads beside its target: a table or view the case made, by name.
pub(crate) fn read_relation<'a>(node: &Value, catalog: &'a Catalog) -> Result<&'a Table, Refusal> {
    let Some(("table", table)) = node_kind(node) else {
        return Err(refused(
            "from",
            "a DML statement reads only tables and views the case made".to_owned(),
        ));
    };
    named(table, catalog)
}

/// The table or view a name node names, which the case made.
pub(crate) fn named<'a>(name: &Value, catalog: &'a Catalog) -> Result<&'a Table, Refusal> {
    let name = qualified(name)?;
    catalog.find((&name.0, &name.1)).ok_or_else(|| {
        refused(
            "table",
            format!(
                "no statement before this one made {}",
                path((&name.0, &name.1))
            ),
        )
    })
}

/// The scope reading `tables` together, each under its own name, and the `path AS name` text of each.
pub(crate) fn joined(tables: &[&Table]) -> Result<(Scope, Vec<String>), Refusal> {
    let mut scope = Scope::default();
    let mut items: Vec<String> = Vec::new();
    for table in tables {
        scope = add_source(
            scope,
            sourced(Some(table.name.clone()), &table.columns, Vec::new()),
        )?;
        items.push(format!(
            "{} AS {}",
            path((&table.dataset, &table.name)),
            quoted(&table.name)
        ));
    }
    Ok((scope, items))
}

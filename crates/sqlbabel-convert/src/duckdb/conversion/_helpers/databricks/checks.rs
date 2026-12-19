//! A private Delta fixture can acquire a constraint before the first write.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::conflicts::conflict_insert;
use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert, setup_table, table_definition, tree, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::{column, name};
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::support::tree::understood;
use crate::duckdb::conversion::models::{ConvertedEffect, DuckdbType};

/// DuckDB accepts UNKNOWN in CHECK, so a nullable integer needs an explicit null arm on Delta.
fn checked_inserts(
    mut create: Value,
    writes: &[Expression],
    probe: &str,
) -> Result<ConvertedEffect, Refusal> {
    let constraints = create["constraints"].take();
    let Some([constraint]) = constraints.as_array().map(Vec::as_slice) else {
        return Err(unsupported("expected a single named CHECK"));
    };
    let check = &constraint["Check"];
    understood(check, "check", &["name", "expression", "modifiers"])?;
    understood(&check["modifiers"], "modifiers", &[])?;
    let rule = name(&check["name"])?;
    let (table, input, sql) = table_definition(&create)?;
    if !table.eq_ignore_ascii_case(probe) {
        return Err(unsupported("the probe must read the constrained table"));
    }
    let comparison = &check["expression"]["gt"];
    understood(comparison, "gt", &["left", "right"])?;
    let (key, kind) = column(&comparison["left"]["column"], &input.columns)?;
    let Some(bound) =
        integer(&comparison["right"]).filter(|_| matches!(kind, DuckdbType::Signed { .. }))
    else {
        return Err(unsupported(
            "CHECK requires an integer column and an integer bound",
        ));
    };
    let alter = checked(format!(
        "ALTER TABLE `{table}` ADD CONSTRAINT `{rule}` CHECK (`{key}` IS NULL OR `{key}` > {bound})"
    ))?;
    let log = ProvenanceLog::default();
    let statements = writes
        .iter()
        .map(|write| insert(&tree(write)?["insert"], &table, &input, &log))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ConvertedEffect {
        setup: vec![sql, alter],
        statements,
        probes: vec![checked(format!("SELECT * FROM `{table}`"))?],
        provenance: log.finish(),
    })
}

/// Observe absence before creation and all rows after creation.
pub(super) fn created_table_probe(table: &str) -> Result<String, Refusal> {
    let key = table.to_ascii_lowercase();
    let lookup = format!(
        "FROM information_schema.tables WHERE table_schema = current_schema() AND table_name = '{key}'"
    );
    checked(format!(
        "BEGIN IF EXISTS (SELECT 1 {lookup}) THEN SELECT * FROM `{key}`; ELSE SELECT count(*) AS table_count {lookup}; END IF; END"
    ))
}

/// Dispatch writes that require constraints before binding the base table.
pub(crate) fn constrained(
    first: &Expression,
    seed: &[Expression],
    statements: &[Expression],
    probes: &[String],
) -> Result<Option<ConvertedEffect>, Refusal> {
    if let ([initial], [definition, write @ Expression::Insert(_)], [probe]) =
        (seed, statements, probes)
        && let Some(create) = tree(definition)?.get("create_table")
        && create["constraints"][0].get("Check").is_some()
    {
        let (base, input, setup) = setup_table(first)?;
        if base.eq_ignore_ascii_case(probe) {
            return Err(unsupported("the constrained table must be new"));
        }
        let mut effect = checked_inserts(create.clone(), std::slice::from_ref(write), probe)?;
        let log = ProvenanceLog::default();
        let seed = insert(&tree(initial)?["insert"], &base, &input, &log)?;
        let block = checked(format!("BEGIN {}; END", effect.setup.join("; ")))?;
        effect.setup = vec![setup, seed];
        effect.statements.insert(0, block);
        effect.probes = vec![created_table_probe(probe)?];
        return Ok(Some(effect));
    }
    if let ([initial], [write], [probe]) = (seed, statements, probes)
        && let Some(node) = tree(write)?.get("insert")
        && (!node["conflict_action"].is_null() || !node["on_conflict"].is_null())
    {
        return conflict_insert(first, initial, node, probe).map(Some);
    }
    if let ([], [Expression::Insert(_), ..], [probe]) = (seed, statements, probes)
        && let Some(create) = tree(first)?.get("create_table")
        && create["constraints"][0].get("Check").is_some()
    {
        return checked_inserts(create.clone(), statements, probe).map(Some);
    }
    Ok(None)
}

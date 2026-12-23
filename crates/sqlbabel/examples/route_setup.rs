//! Check the same closed temporary inputs as the Databricks evidence writer.

use std::error::Error;
use std::io::{self, BufRead, Write};

use serde_json::{Value, json};
use sqlbabel_blocks::checking::constants::LOAD_H3;
use sqlbabel_blocks::macros::constants::CREATE_HELPER_SCHEMA;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_convert::duckdb::analysis::main::analyze_catalogue_effect::analyze_catalogue_effect;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_effect::analyze_databricks_effect;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_setup::analyze_databricks_setup;

fn effect_link(row: &Value) -> Option<Value> {
    let source = &row["conversion"];
    let mut probes = Vec::new();
    let names;
    let mut state = row["effect"]["state"].as_array()?.as_slice();
    if let [probe, rest @ ..] = state
        && let Some(kind @ ("sequences" | "stages")) = probe["catalogue"].as_str()
    {
        let pair: [String; 2] = serde_json::from_value(probe["names"].clone()).ok()?;
        if *probe != json!({"catalogue":kind,"names":pair}) {
            return None;
        }
        names = pair.join(",");
        probes.push((kind, names.as_str()));
        state = rest;
    }
    for probe in state {
        if *probe == json!({"catalogue":"tables"}) {
            probes.push(("tables", ""));
            continue;
        }
        let table = probe["table"].as_str()?;
        if *probe == json!({"table":table}) {
            probes.push(("table", table));
        } else if *probe == json!({"table":table,"catalogue":"comments"}) {
            probes.push(("comments", table));
        } else if *probe == json!({"table":table,"catalogue":"stage_rows"}) {
            probes.push(("stage_rows", table));
        } else {
            return None;
        }
    }
    if !source["python"].is_null() || row["overrides"] != json!([]) {
        return None;
    }
    let setup: Vec<String> = serde_json::from_value(source["setup"].clone()).ok()?;
    let statements: Vec<String> = serde_json::from_value(source["statements"].clone()).ok()?;
    let program = match probes.as_slice() {
        &[("table", table)] => {
            analyze_databricks_effect((&setup, &statements), &[table.to_owned()])
                .or_else(|_| analyze_catalogue_effect((&setup, &statements), &probes))
        }
        _ => analyze_catalogue_effect((&setup, &statements), &probes),
    }
    .ok()?;
    Some(json!({
        "mode": row["mode"], "ref": row["ref"], "profile": "dbx-default-v1",
        "setup": program.setup, "statements": program.statements,
        "probes": program.probes, "provenance": program.provenance,
    }))
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let row: Value = serde_json::from_str(&line?)?;
        let source = &row["conversion"];
        if !row["effect"].is_null() {
            if let Some(link) = effect_link(&row) {
                writeln!(out, "{link}")?;
            }
            continue;
        }
        let (Some(sql), Some(setup)) = (source["sql"].as_str(), source["setup"].as_array()) else {
            continue;
        };
        if setup.is_empty() {
            continue;
        }
        if !source["python"].is_null() || row["overrides"] != json!([]) {
            continue;
        }
        let input = setup
            .iter()
            .map(|value| value.as_str().ok_or("invalid setup"))
            .collect::<Result<Vec<_>, _>>()?
            .join(";\n");
        // The reader's H3 extension may precede the helper schema it registers.
        let registered =
            setup.iter().any(|s| s == CREATE_HELPER_SCHEMA) && *setup == helper_statements(&[sql]);
        // Loading the reader's H3 extension changes no state the query reads.
        let converted = if *setup == [LOAD_H3] {
            analyze_databricks(sql)
        } else if registered {
            analyze_databricks(&format!("{input};\n{sql}"))
        } else {
            analyze_databricks_setup(&input, sql)
        };
        let Ok(program) = converted else {
            continue;
        };
        if !program.setup.is_empty() || program.warning.is_some() {
            continue;
        }
        let mut link = json!({
            "mode": row["mode"], "ref": row["ref"], "sql": program.sql,
            "setup": program.setup, "provenance": program.provenance,
            "profile": "dbx-default-v1",
        });
        if registered {
            link["registered_setup"] = source["setup"].clone();
        } else {
            link["closed_setup"] = source["setup"].clone();
        }
        writeln!(out, "{link}")?;
    }
    out.flush()?;
    Ok(())
}

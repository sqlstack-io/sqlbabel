//! Emit stepped programs for Databricks, ClickHouse and BigQuery, and closed setups for Databricks and ClickHouse. With `--open-input`, writers read nothing of those closed inputs.

use std::error::Error;
use std::io::{self, BufRead, Write};

use serde_json::{Value, json};
use sqlbabel_blocks::checking::constants::LOAD_H3;
use sqlbabel_blocks::macros::constants::CREATE_HELPER_SCHEMA;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_convert::duckdb::analysis::main::analyze_catalogue_effect::analyze_catalogue_effect;
use sqlbabel_convert::duckdb::analysis::main::analyze_clickhouse::analyze_clickhouse;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_effect::analyze_databricks_effect;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_setup::analyze_databricks_setup;
use sqlbabel_convert::duckdb::analysis::main::analyze_project::analyze_project;
use sqlbabel_convert::duckdb::analysis::main::closed_query::closed_query;
use sqlbabel_convert::duckdb::conversion::main::open_input::open_input;
use sqlbabel_convert::duckdb::conversion::models::{Converted, DuckdbOptions};
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::tokens::models::Dialect;

fn effect_link(row: &Value) -> Option<Value> {
    let source = &row["conversion"];
    let mut probes = Vec::new();
    let names;
    let mut state = row["effect"]["state"].as_array()?.as_slice();
    if let [probe, rest @ ..] = state
        && let Some(kind @ ("sequences" | "stages" | "file_formats")) = probe["catalogue"].as_str()
    {
        let pair: Vec<String> = serde_json::from_value(probe["names"].clone()).ok()?;
        if !(1..=2).contains(&pair.len()) || *probe != json!({"catalogue":kind,"names":pair}) {
            return None;
        }
        names = pair.join(",");
        probes.push((kind, names.as_str()));
        state = rest;
    } else if let [probe, rest @ ..] = state
        && probe["catalogue"] == "constraints"
    {
        let [key]: [String; 1] = serde_json::from_value(probe["names"].clone()).ok()?;
        let table = probe["table"].as_str()?;
        if *probe != json!({"catalogue":"constraints","names":[key],"table":table}) {
            return None;
        }
        names = format!("{table},{key}");
        probes.push(("constraints", names.as_str()));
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

/// The Databricks conversion of `sql`, lowering the step calls a reader's site table placed; a fixture query declares no tables.
fn stepped(sql: &str) -> Result<Converted, Refusal> {
    let options = DuckdbOptions {
        steps: true,
        ..DuckdbOptions::default()
    };
    analyze_project(sql, &serde_json::Map::new(), (Dialect::Databricks, options))
}

/// The `target` program of a case whose reader placed step calls the target lowers, when its setup is at most the helpers its SQL calls, which the lowered calls replace.
fn target_link(row: &Value, (target, dialect, profile): (&str, Dialect, &str)) -> Option<Value> {
    let source = &row["conversion"];
    if !row["effect"].is_null() || !source["python"].is_null() || row["overrides"] != json!([]) {
        return None;
    }
    let sql = source["step_sql"][target].as_str()?;
    let setup = source["setup"].as_array()?;
    let registered = setup.iter().any(|s| s == CREATE_HELPER_SCHEMA)
        && *setup == helper_statements(&[source["sql"].as_str()?]);
    if !(setup.is_empty() || registered) {
        return None;
    }
    let options = DuckdbOptions {
        steps: true,
        ..DuckdbOptions::default()
    };
    let program = analyze_project(sql, &serde_json::Map::new(), (dialect, options)).ok()?;
    if !program.setup.is_empty() || program.warning.is_some() {
        return None;
    }
    let mut link = json!({
        "mode": row["mode"], "ref": row["ref"], "sql": program.sql,
        "setup": program.setup, "provenance": program.provenance,
        "profile": profile,
    });
    if registered {
        link["registered_setup"] = source["setup"].clone();
    }
    Some(link)
}

/// The ClickHouse program of a case whose setup only builds a closed input its query reads: a snapshot or a catalogue.
fn clickhouse_closed(row: &Value) -> Option<Value> {
    let source = &row["conversion"];
    if !row["effect"].is_null() || !source["python"].is_null() || row["overrides"] != json!([]) {
        return None;
    }
    let setup: Vec<&str> = source["setup"]
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<_>>()?;
    if setup.is_empty() {
        return None;
    }
    let sql = source["sql"].as_str()?;
    let query = closed_query(&setup.join(";\n"), sql)?;
    let program = analyze_clickhouse(&query).ok()?;
    if !program.setup.is_empty() || program.warning.is_some() {
        return None;
    }
    Some(json!({
        "mode": row["mode"], "ref": row["ref"], "sql": program.sql,
        "setup": program.setup, "provenance": program.provenance,
        "profile": "clickhouse-utc-v1", "closed_setup": source["setup"],
    }))
}

/// The Databricks program of a case whose reader placed step calls Databricks lowers, when its setup is at most the reader's H3 extension or the helpers its SQL calls.
fn step_link(row: &Value) -> Option<Value> {
    let source = &row["conversion"];
    let sql = source["step_sql"]["databricks"].as_str()?;
    let setup = source["setup"].as_array()?;
    let registered = setup.iter().any(|s| s == CREATE_HELPER_SCHEMA)
        && *setup == helper_statements(&[source["sql"].as_str()?]);
    if !(setup.is_empty() || *setup == [LOAD_H3] || registered) {
        return None;
    }
    let program = if registered {
        let input: Vec<&str> = setup.iter().map(Value::as_str).collect::<Option<_>>()?;
        stepped(&format!("{};\n{sql}", input.join(";\n"))).or_else(|refusal| {
            let remaining = helper_statements(&[sql]);
            if remaining.is_empty() {
                stepped(sql)
            } else if remaining == input {
                Err(refusal)
            } else {
                stepped(&format!("{};\n{sql}", remaining.join(";\n")))
            }
        })
    } else {
        stepped(sql)
    }
    .ok()?;
    if !program.setup.is_empty() || program.warning.is_some() {
        return None;
    }
    let mut link = json!({
        "mode": row["mode"], "ref": row["ref"], "sql": program.sql,
        "setup": program.setup, "provenance": program.provenance,
        "profile": "dbx-default-v1",
    });
    if !setup.is_empty() {
        let key = if registered {
            "registered_setup"
        } else {
            "closed_setup"
        };
        link[key] = source["setup"].clone();
    }
    Some(link)
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let target = arguments
        .iter()
        .find(|arg| *arg != "--open-input")
        .map(String::as_str);
    match arguments.iter().any(|argument| argument == "--open-input") {
        true => open_input(|| programs(target)),
        false => programs(target),
    }
}

/// Writes each reader row's program for the requested writer, defaulting to Databricks.
fn programs(target: Option<&str>) -> Result<(), Box<dyn Error>> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let row: Value = serde_json::from_str(&line?)?;
        let link = match target {
            Some("clickhouse") => target_link(
                &row,
                ("clickhouse", Dialect::ClickHouse, "clickhouse-utc-v1"),
            )
            .or_else(|| clickhouse_closed(&row)),
            Some("bigquery") => {
                target_link(&row, ("bigquery", Dialect::BigQuery, "bigquery-default-v1"))
            }
            _ => None,
        };
        if target.is_some() {
            if let Some(link) = link {
                writeln!(out, "{link}")?;
            }
            continue;
        }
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
        if !source["python"].is_null() || row["overrides"] != json!([]) {
            continue;
        }
        if let Some(link) = step_link(&row) {
            writeln!(out, "{link}")?;
            continue;
        }
        if setup.is_empty() {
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

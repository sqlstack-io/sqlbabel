//! Emit stepped programs and closed setups for Databricks, ClickHouse and BigQuery. With `--open-input`, writers read nothing of those closed inputs.

use std::error::Error;
use std::io::{self, BufRead, Write};

use clap::Parser;
use serde_json::{Value, json};
use sqlbabel::analysis::models::PipelineConverter;
use sqlbabel::cli::main::convert_report::convert_report;
use sqlbabel::cli::models::{Cli, Command, ConvertArguments};
use sqlbabel_blocks::checking::constants::LOAD_H3;
use sqlbabel_blocks::macros::constants::CREATE_HELPER_SCHEMA;
use sqlbabel_blocks::macros::main::helper_statements::helper_statements;
use sqlbabel_convert::duckdb::analysis::main::analyze_catalogue_effect::analyze_catalogue_effect;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_effect::analyze_databricks_effect;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_setup::analyze_databricks_setup;
use sqlbabel_convert::duckdb::analysis::main::closed_query::closed_query;
use sqlbabel_convert::duckdb::analysis::models::ClosedQuery;
use sqlbabel_convert::duckdb::conversion::main::open_input::open_input;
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

fn bind_metric(row: &Value, writer: &str, link: &mut Value) {
    if let Some(binding) = PipelineConverter::metric_binding(row, writer)
        && binding["setup"] == link["closed_setup"]
        && binding["read"] == row["conversion"]["sql"]
        && binding["profile"] == link["profile"]
        && binding["writer"] == link["sql"]
    {
        link["metric"] = binding;
    }
}

/// Bind a temporary input to a read, retaining the setup for isolated replay.
fn closed_link(row: &Value, writer: &str) -> Option<Value> {
    let source = &row["conversion"];
    let (target, profile) = match writer {
        "clickhouse" => (Dialect::ClickHouse, "clickhouse-utc-v1"),
        "bigquery" => (Dialect::BigQuery, "bigquery-default-v1"),
        _ => return None,
    };
    let setup: Vec<&str> = source["setup"]
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<_>>()?;
    if setup.is_empty() {
        return None;
    }
    let sql = source["sql"].as_str()?;
    let input = setup.join(";\n");
    let program = closed_query(&input, sql, (target, Default::default()))?.ok()?;
    if !program.setup.is_empty() || program.warning.is_some() {
        return None;
    }
    let mut link = json!({
        "mode": row["mode"], "ref": row["ref"], "sql": program.sql,
        "setup": program.setup, "provenance": program.provenance,
        "profile": profile, "closed_setup": source["setup"],
    });
    if target == Dialect::ClickHouse
        && let Some(id) = ClosedQuery::bind(&input, sql).and_then(|bound| bound.step)
    {
        link["catalogue_step"] = json!(id);
    } else if target == Dialect::BigQuery {
        bind_metric(row, writer, &mut link);
    }
    Some(link)
}

/// Apply the writer's conversion policy to calls placed by the reader, retaining the exact program for replay.
fn step_link(
    row: &Value,
    target: &str,
    arguments: &ConvertArguments,
) -> Result<Option<Value>, String> {
    let source = &row["conversion"];
    let Some(sql) = source["step_sql"][target].as_str() else {
        return Ok(None);
    };
    let setup: Vec<String> =
        serde_json::from_value(source["setup"].clone()).map_err(|e| e.to_string())?;
    let registered = setup.iter().any(|s| s == CREATE_HELPER_SCHEMA)
        && setup == helper_statements(&[source["sql"].as_str().ok_or("missing reader SQL")?]);
    if !(setup.is_empty() || (target == "databricks" && setup == [LOAD_H3]) || registered) {
        return Ok(None);
    }
    let convert = |helpers: &[String]| {
        let input = helpers
            .iter()
            .map(String::as_str)
            .chain([sql])
            .collect::<Vec<_>>()
            .join(";\n");
        convert_report(arguments, &input)
    };
    let mut program = convert(if registered { &setup } else { &[] })?;
    if !program.converted && registered {
        let remaining = helper_statements(&[sql]);
        if remaining != setup {
            program = convert(&remaining)?;
        }
    }
    if !program.converted {
        return Ok(None);
    }
    let mut link = json!({
        "mode": row["mode"], "ref": row["ref"], "sql": program.sql,
        "setup": program.setup, "provenance": program.writer_provenance,
        "profile": program.profile, "policy_report": program,
    });
    if !setup.is_empty() {
        let key = if registered {
            "registered_setup"
        } else {
            "closed_setup"
        };
        link[key] = source["setup"].clone();
    }
    Ok(Some(link))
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
    let writer = target.unwrap_or("databricks");
    let Command::Convert(mut default) = Cli::try_parse_from([
        "sqlbabel",
        "convert",
        "--dialect",
        "duckdb",
        "--target",
        writer,
        "--no-config",
    ])?
    .command
    else {
        unreachable!()
    };
    default.placed_steps = true;
    let mut allowed = default.clone();
    allowed.conversion.allow.insert("all".to_owned(), true);
    for line in io::stdin().lock().lines() {
        let row: Value = serde_json::from_str(&line?)?;
        let source = &row["conversion"];
        if !row["effect"].is_null() {
            if target.is_none()
                && let Some(link) = effect_link(&row)
            {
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
        let arguments = if row["mode"] == "allowed" {
            &allowed
        } else {
            &default
        };
        if let Some(link) = step_link(&row, writer, arguments)? {
            writeln!(out, "{link}")?;
            continue;
        }
        if target.is_some() {
            if let Some(link) = closed_link(&row, writer) {
                writeln!(out, "{link}")?;
            }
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
            if let Some(id) = ClosedQuery::bind(&input, sql).and_then(|bound| bound.step) {
                link["catalogue_step"] = json!(id);
            } else {
                bind_metric(&row, writer, &mut link);
            }
        }
        writeln!(out, "{link}")?;
    }
    out.flush()?;
    Ok(())
}

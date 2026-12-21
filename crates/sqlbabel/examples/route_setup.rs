//! Check the same closed temporary inputs as the Databricks evidence writer.

use std::error::Error;
use std::io::{self, BufRead, Write};

use serde_json::{Value, json};
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_setup::analyze_databricks_setup;

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let row: Value = serde_json::from_str(&line?)?;
        let source = &row["conversion"];
        let (Some(sql), Some(setup)) = (source["sql"].as_str(), source["setup"].as_array()) else {
            continue;
        };
        if setup.is_empty()
            || (setup.len() > 1 && !setup[0].as_str().is_some_and(|s| s.starts_with("ATTACH ")))
        {
            continue;
        }
        if !source["python"].is_null() || !row["effect"].is_null() || row["overrides"] != json!([])
        {
            continue;
        }
        let input = setup
            .iter()
            .map(|value| value.as_str().ok_or("invalid setup"))
            .collect::<Result<Vec<_>, _>>()?
            .join(";");
        let Ok(program) = analyze_databricks_setup(&input, sql) else {
            continue;
        };
        if !program.setup.is_empty() || program.warning.is_some() {
            continue;
        }
        let link = json!({
            "mode": row["mode"], "ref": row["ref"], "sql": program.sql,
            "setup": program.setup, "provenance": program.provenance,
        });
        writeln!(out, "{link}")?;
    }
    out.flush()?;
    Ok(())
}

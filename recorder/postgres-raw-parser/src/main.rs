//! Reads one JSON string of SQL per line and prints whether PostgreSQL's raw parser refuses it.
//!
//! The first output line names the oracle: `{"oracle": "pg_query 18.1.0 / libpg_query PostgreSQL 18.6"}`,
//! the PostgreSQL version read from a parse. Each later line is `{"refused": bool, "message": ...}`.
//! Statements are parsed with the server's defaults, standard_conforming_strings among them.

use std::io::{BufRead, Write};

use pg_query::ParserOptions;

/// The pg_query crate this oracle pins in Cargo.toml.
const PG_QUERY: &str = "pg_query 18.1.0";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let version: i32 = pg_query::parse("SELECT 1", ParserOptions::DEFAULT)?.protobuf.version;
    let oracle: String = format!(
        "{PG_QUERY} / libpg_query PostgreSQL {}.{}",
        version / 10000,
        version % 100
    );
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    writeln!(out, "{}", serde_json::json!({ "oracle": oracle }))?;
    out.flush()?;
    for line in std::io::stdin().lock().lines() {
        let sql: String = serde_json::from_str(&line?)?;
        let verdict = match pg_query::parse(&sql, ParserOptions::DEFAULT) {
            Ok(_) => serde_json::json!({ "refused": false, "message": null }),
            Err(error) => serde_json::json!({ "refused": true, "message": error.to_string() }),
        };
        writeln!(out, "{verdict}")?;
        out.flush()?;
    }
    Ok(())
}

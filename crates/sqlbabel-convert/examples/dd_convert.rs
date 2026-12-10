//! Scratch: convert DuckDB SQL from stdin to BigQuery, as `sqlbabel convert --dialect duckdb --target bigquery` (not committed).
use std::io::Read;
fn main() {
    let mut sql = String::new();
    std::io::stdin().read_to_string(&mut sql).expect("stdin");
    match sqlbabel_convert::duckdb::analysis::main::analyze::analyze(&sql, Default::default()) {
        Ok(converted) => println!("{}", converted.sql),
        Err(refusal) => {
            eprintln!("  = note: {}", refusal.reason);
            std::process::exit(1);
        }
    }
}

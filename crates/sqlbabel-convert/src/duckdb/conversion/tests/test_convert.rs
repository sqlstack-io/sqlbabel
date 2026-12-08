use crate::duckdb::analysis::main::analyze::analyze;

#[test]
fn probe() {
    for sql in std::env::var("PROBE_SQL").unwrap_or_default().split(";;") {
        match analyze(sql.trim()) {
            Ok(converted) => println!("OK {}", converted.sql),
            Err(refusal) => println!("REFUSED {}", refusal.reason),
        }
    }
}

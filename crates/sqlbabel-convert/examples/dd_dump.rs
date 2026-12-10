//! Scratch: print DuckDB parse trees as JSON, one statement per argument (not committed).
fn strip(v: serde_json::Value) -> serde_json::Value {
    match v {
        serde_json::Value::Object(m) => serde_json::Value::Object(
            m.into_iter()
                .filter(|(k, x)| {
                    !x.is_null()
                        && x != &serde_json::Value::Bool(false)
                        && !matches!(
                            k.as_str(),
                            "span" | "comments" | "trailing_comments" | "inferred_type"
                        )
                })
                .filter(|(_, x)| !matches!(x, serde_json::Value::Array(a) if a.is_empty()))
                .map(|(k, x)| (k, strip(x)))
                .collect(),
        ),
        serde_json::Value::Array(a) => serde_json::Value::Array(a.into_iter().map(strip).collect()),
        x => x,
    }
}
fn main() {
    for sql in std::env::args().skip(1) {
        let parsed = sqlbabel_parse::duckdb::parse(&sql).expect("parses");
        for s in parsed.statements {
            println!("## {sql}\n{}", strip(serde_json::to_value(&s).unwrap()));
        }
    }
}

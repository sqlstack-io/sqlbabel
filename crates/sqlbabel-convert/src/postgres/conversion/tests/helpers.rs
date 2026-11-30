use crate::postgres::analysis::main::analyze::analyze;

/// The function calls `sql`'s conversion records, each written `NAME(FAMILY, ...)`, sorted.
pub(crate) fn recorded_calls(sql: &str) -> Vec<String> {
    let converted = analyze(sql).unwrap_or_else(|refusal| panic!("{sql}: {}", refusal.reason));
    let mut calls: Vec<String> = converted
        .provenance
        .shapes
        .into_values()
        .flatten()
        .filter_map(|shape| {
            let name = shape.construct.strip_prefix("fn:")?.to_owned();
            Some(format!("{name}({})", families(&shape.arguments).join(", ")))
        })
        .collect();
    calls.sort();
    calls.dedup();
    calls
}

/// The type family of each argument, in order.
fn families(arguments: &[sqlbabel_diagnostics::provenance::models::ShapeArgument]) -> Vec<String> {
    arguments
        .iter()
        .map(|argument| argument.family.clone())
        .collect()
}

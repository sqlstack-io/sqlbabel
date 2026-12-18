//! Assemble the BigQuery recording script.

/// The script BigQuery records for a query conversion: its setup statements, such as temporary function definitions, then the query, joined by `;` and a line break; the query alone, keyed as before, when there is no setup.
pub(crate) fn recorded_script(setup: &[String], sql: &str) -> String {
    match setup.is_empty() {
        true => sql.to_owned(),
        false => format!("{};\n{sql}", setup.join(";\n")),
    }
}

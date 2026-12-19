//! Only a closed, single-table inventory makes database-wide ANALYZE bounded.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::OPTIMIZER_STATISTICS;

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, destination, local_table, unsupported,
};
use crate::duckdb::conversion::_helpers::support::tree::{list, understood};
use crate::duckdb::conversion::models::DatabricksInput;

fn vacuum_columns(
    operand: &Value,
    table: &str,
    input: &DatabricksInput,
) -> Result<String, Refusal> {
    let (relation, columns) = if let Some(tuple) = operand.get("tuple") {
        let [relation, names] = list(understood(tuple, "tuple", &["expressions"])?, "expressions")
        else {
            return Err(unsupported("expected a table and column list"));
        };
        let fields = understood(&names["tuple"], "tuple", &["expressions"])?;
        let mut columns: Vec<String> = Vec::new();
        for item in list(fields, "expressions") {
            let (key, _) = destination(&item["identifier"], input)?;
            if columns.contains(&key) {
                return Err(unsupported("duplicate statistics column"));
            }
            columns.push(key);
        }
        (relation, format!("COLUMNS `{}`", columns.join("`, `")))
    } else {
        (operand, "ALL COLUMNS".to_owned())
    };
    if !local_table(&relation["table"])?.eq_ignore_ascii_case(table) {
        return Err(unsupported("expected the setup table"));
    }
    Ok(columns)
}

pub(crate) fn statistics(
    node: &Value,
    (table, input): (&str, &DatabricksInput),
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let fields = understood(node, "utility_statement", &["kind", "operands", "options"])?;
    let options = list(fields, "options");
    let columns = match (node["kind"].as_str(), list(fields, "operands")) {
        (Some("ANALYZE"), []) if options.is_empty() => "ALL COLUMNS".to_owned(),
        (Some("VACUUM"), [operand])
            if options.is_empty()
                || matches!(options, [option] if option["var"]["this"] == "analyze") =>
        {
            vacuum_columns(operand, table, input)?
        }
        _ => {
            return Err(unsupported(
                "expected ANALYZE or table statistics without storage options",
            ));
        }
    };
    log.divergence(OPTIMIZER_STATISTICS, "node:utility_statement");
    checked(format!(
        "ANALYZE TABLE `{table}` COMPUTE STATISTICS FOR {columns}"
    ))
}

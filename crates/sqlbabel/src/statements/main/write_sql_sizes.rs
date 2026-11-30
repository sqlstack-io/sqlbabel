//! `write_sql_sizes`: the bytes of DuckDB SQL each converted case emits, as a JSON file.

use std::collections::BTreeMap;
use std::path::Path;

use rayon::iter::{IntoParallelRefIterator, ParallelIterator};
use serde_json::json;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::verify::models::Conversion;
use sqlbabel_evidence::verify::types::CaseConverter;

use crate::analysis::_helpers::sqlite_conversion::bound_execution;
use crate::analysis::models::PipelineConverter;
use crate::statements::constants::SQL_SIZES_FORMAT;

/// Writes each converted case's SQL size in bytes to `path`, a bound case's being the statement it prepares,, and how many, or why it could not.
pub fn write_sql_sizes(
    path: &Path,
    cases: &[LoadedCase],
    converter: &PipelineConverter,
) -> Result<usize, String> {
    let sizes: BTreeMap<&str, usize> = cases
        .par_iter()
        .filter_map(|case| match converter.convert(case) {
            Conversion::Converted { sql, setup, .. } => Some((
                case.reference.as_str(),
                match bound_execution(&sql) {
                    true => setup.iter().map(String::len).sum(),
                    false => sql.len(),
                },
            )),
            Conversion::Refused { .. } => None,
        })
        .collect();
    let count = sizes.len();
    let file = json!({ "format": SQL_SIZES_FORMAT, "cases": sizes });
    let text = serde_json::to_string_pretty(&file).map_err(|error| error.to_string())? + "\n";
    std::fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(count)
}

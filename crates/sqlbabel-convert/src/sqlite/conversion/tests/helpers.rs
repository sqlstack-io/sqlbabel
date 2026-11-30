use crate::sqlite::analysis::main::analyze_bound::analyze_bound;
use crate::sqlite::conversion::models::StorageClass;

/// `sql` converted with `bindings` as its DuckDB SQL, each `$n`'s literal and its columns' classes, or the refusal's reason.
pub(crate) fn bound_conversion(
    sql: &str,
    bindings: &[(&str, &str)],
) -> Result<(String, Vec<String>, Vec<StorageClass>), String> {
    let bindings: Vec<(String, String)> = bindings
        .iter()
        .map(|(marker, value)| ((*marker).to_owned(), (*value).to_owned()))
        .collect();
    let converted = analyze_bound(sql, &bindings).map_err(|refusal| refusal.reason)?;
    let classes = converted.columns.iter().map(|(_, class)| *class).collect();
    Ok((converted.sql, converted.parameters, classes))
}

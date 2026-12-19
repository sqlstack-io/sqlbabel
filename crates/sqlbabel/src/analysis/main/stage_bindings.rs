//! Local Parquet projections. Never read a stage URL or infer membership from its name.

use crate::analysis::_helpers::snowflake_conversion::stage_key;
use std::collections::BTreeMap;

/// Resolve names like Snowflake unquoted identifiers, independently for each binding source.
pub(crate) fn stage_bindings(
    config: &BTreeMap<String, String>,
    flags: &[String],
) -> Result<BTreeMap<String, String>, String> {
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    for (name, path) in config {
        let key = stage_key(name).ok_or("[bind] requires an unquoted @stage name")?;
        if files.insert(key, path.clone()).is_some() {
            return Err(format!("duplicate [bind] stage: {name}"));
        }
    }
    for flag in flags {
        let (name, path) = flag.split_once('=').ok_or("--bind requires @stage=file")?;
        let key = stage_key(name).ok_or("--bind requires an unquoted @stage name")?;
        files.insert(key, path.to_owned());
    }
    for (stage, path) in &files {
        if path.trim().is_empty() || path.chars().any(char::is_control) || path.contains("://") {
            return Err(format!("--bind needs a local file or glob for {stage}"));
        }
    }
    Ok(files)
}

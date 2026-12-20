//! Local Parquet projections. Never read a stage URL or infer membership from its name.

use crate::analysis::_helpers::snowflake::conversion::{
    external_projection, infer_fields, namespace_name, script_words, stage_key, staged_integer,
};
use crate::analysis::_helpers::snowflake::objects::{
    add_external_column, parquet_query, partition_add, registered_file,
};
use crate::analysis::models::ExternalView;
use std::collections::BTreeMap;

pub(crate) fn external_view(
    sql: &str,
    options: (&BTreeMap<String, String>, &[String]),
) -> Result<Option<ExternalView>, String> {
    let bindings = stage_bindings(options.0, options.1)?;
    if !bindings.is_empty()
        && let Some((query, note)) =
            infer_fields(sql, &bindings).or_else(|| staged_integer(sql, &bindings))
    {
        return Ok(Some(ExternalView::BoundFile(query, note)));
    }
    let Some(words) = script_words(sql) else {
        return Ok(None);
    };
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let words = words.strip_suffix(&[";"]).unwrap_or(&words);
    let Some(rest) = words.strip_prefix(&["CREATE", "EXTERNAL", "TABLE"]) else {
        return Ok(None);
    };
    if !rest.contains(&";")
        && rest.windows(3).any(|p| p == ["TABLE_FORMAT", "=", "DELTA"])
        && rest
            .windows(3)
            .any(|p| p == ["PARTITION_TYPE", "=", "USER_SPECIFIED"])
    {
        return Ok(Some(ExternalView::DeltaManualPartition));
    }
    Ok(Some(match projection(rest, &bindings) {
        Some((view, warning)) => ExternalView::BoundFile(view, warning),
        None => ExternalView::Unresolved,
    }))
}

/// Resolve names like Snowflake unquoted identifiers, independently for each binding source.
fn stage_bindings(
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

/// A manual partition's value comes only from a matching ADD in the same input.
fn projection(rest: &[&str], bindings: &BTreeMap<String, String>) -> Option<(String, String)> {
    let start = rest.iter().position(|s| matches!(*s, "(" | "USING"))?;
    let (table, rest) = rest.split_at(start);
    let target = match table {
        [t] => namespace_name(t)?,
        [s, ".", t] => format!("{}.{}", namespace_name(s)?, namespace_name(t)?),
        [d, ".", s, ".", t] => format!(
            "{}.{}.{}",
            namespace_name(d)?,
            namespace_name(s)?,
            namespace_name(t)?
        ),
        _ => return None,
    };
    let location = rest.windows(2).position(|p| p == ["LOCATION", "="])?;
    let definition = &rest[..location];
    let rest = &rest[location + 2..];
    let (stage, mut options) = match rest {
        [a, ".", b, ".", c, tail @ ..] => (stage_key(&format!("{a}.{b}.{c}"))?, tail),
        [a, ".", b, tail @ ..] => (stage_key(&format!("{a}.{b}"))?, tail),
        [a, tail @ ..] => (stage_key(a)?, tail),
        _ => return None,
    };
    let path = bindings.get(&stage)?;
    let manual = options.starts_with(&[
        "REFRESH_ON_CREATE",
        "=",
        "FALSE",
        "AUTO_REFRESH",
        "=",
        "FALSE",
    ]);
    if matches!(definition, [.., "PARTITION", "BY", "(", _, ")"]) {
        options = options.strip_prefix(&["PARTITION_TYPE", "=", "USER_SPECIFIED"])?;
    } else if definition.first() == Some(&"(") {
        options = options
            .strip_prefix(&["REFRESH_ON_CREATE", "=", "FALSE"])
            .unwrap_or(options);
        options = options
            .strip_prefix(&["AUTO_REFRESH", "=", "FALSE"])
            .unwrap_or(options);
    }
    let tail = options.strip_prefix(&["FILE_FORMAT", "=", "(", "TYPE", "=", "PARQUET", ")"])?;
    let expanded;
    let (definition, tail) = if manual && tail.starts_with(&[";", "ALTER", "TABLE"]) {
        expanded = add_external_column(definition, table, tail)?;
        (expanded.0.as_slice(), expanded.1)
    } else {
        (definition, tail)
    };
    let partition = definition.contains(&"PARTITION") && tail.contains(&"DROP");
    let lifecycle = (manual || partition) && tail.starts_with(&[";"]);
    let add;
    let projection_tail = if partition {
        add = partition_add(tail)?;
        add.as_slice()
    } else if lifecycle {
        &[]
    } else {
        tail
    };
    let select = external_projection(definition, &stage, table, projection_tail)?;
    let query = parquet_query(path, definition, &select);
    if lifecycle {
        let script = registered_file((table, &target), (path, &query), definition, tail)?;
        return Some((
            script,
            format!(
                "{stage} contains only {path}. Run the entire transaction in a fresh database. File registration and refresh use this fixed local Parquet snapshot."
            ),
        ));
    }
    Some((
        format!("CREATE VIEW {target} AS {query}"),
        format!(
            "{stage} reads {path} directly; the file selection replaces Snowflake registration and refresh"
        ),
    ))
}

//! Closed SQL routines and data metrics. Never execute handler text or resolve pre-existing overloads.

use crate::analysis::_helpers::snowflake::conversion::{
    custom_metric, metric_projection, metric_table, routine_calls, routine_definition,
    routine_name, script_comment, script_identifier, script_integer, script_words,
};
use crate::analysis::_helpers::snowflake::objects::{
    inline_addition, semantic_script, snapshot_script, tag_alias,
};
use crate::analysis::constants::{
    MACRO_KIND, NUMBER_SIGNATURE, TERMINATOR, TEXT_SIGNATURE, TYPE_KIND,
};
use crate::analysis::types::MetricTables;
use std::collections::BTreeSet;

/// Match complete token sequences, keeping string bodies and comments case sensitive.
pub(crate) fn routine_script(sql: &str, count: usize, ignore_case: bool) -> Option<Vec<String>> {
    let words = script_words(sql)?;
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    if words.starts_with(&["CREATE", "TRANSIENT", "ICEBERG", "TABLE"]) {
        return snapshot_script(&words, count);
    }
    if words.starts_with(&["CREATE", "TRANSIENT", "TABLE"]) {
        return metric_script(&words, count).or_else(|| semantic_script(&words, count));
    }
    if words.starts_with(&["CREATE", "TABLE"]) {
        return crate::analysis::_helpers::snowflake::calls::stored_calls(&words, count)
            .or_else(|| semantic_script(&words, count));
    }
    if !ignore_case && words.contains(&"->>") {
        let words = words.strip_suffix(&[TERMINATOR]).unwrap_or(&words);
        let split = words.iter().rposition(|word| *word == TERMINATOR)?;
        let setup = &words[..split];
        let mut output = single_definition(setup, count.checked_sub(1)?)?;
        output.push(
            crate::analysis::_helpers::snowflake::calls::routine_metadata(
                setup,
                &words[split + 1..],
            )?,
        );
        return Some(output);
    }
    single_definition(&words, count)
}

fn single_definition(words: &[&str], count: usize) -> Option<Vec<String>> {
    let mut statements = words
        .strip_suffix(&[";"])
        .unwrap_or(words)
        .split(|word| *word == TERMINATOR);
    let first = statements.next()?;
    let (signature, definition, column) =
        routine_definition(first).or_else(|| inline_addition(first))?;
    let mut name = routine_name(first.get(2)?, signature)?;
    let kind = match (signature, column) {
        ("", _) => TYPE_KIND,
        (_, Some(_)) => "MACRO TABLE",
        _ => MACRO_KIND,
    };
    let create = |id: &str| {
        format!(
            "CREATE {} \"{id}\"{definition}",
            if column.is_some() { "MACRO" } else { kind }
        )
    };
    let mut output = vec![create(name)];
    let mut comment = None;
    let mut tag = None;
    let mut assigned = false;
    let mut read_tag = false;
    for statement in statements {
        let next = match statement {
            ["CREATE", "TAG", label]
                if signature == NUMBER_SIGNATURE && kind == MACRO_KIND && tag.is_none() =>
            {
                tag = Some(script_identifier(label)?);
                format!("CREATE TEMP TABLE \"tag_{label}\" (tag_value VARCHAR)")
            }
            [
                "ALTER",
                "FUNCTION",
                id,
                "(",
                ty,
                ")",
                verb,
                "TAG",
                label,
                tail @ ..,
            ] if *id == name && *ty == signature && tag == Some(*label) => match (*verb, tail) {
                ("SET", ["=", value]) if !assigned && script_comment(value) => {
                    assigned = true;
                    format!("INSERT INTO \"tag_{label}\" VALUES ({value})")
                }
                ("UNSET", []) if assigned => {
                    assigned = false;
                    format!("DELETE FROM \"tag_{label}\"")
                }
                _ => return None,
            },
            [
                "SELECT",
                "SYSTEM$GET_TAG",
                "(",
                key,
                ",",
                object,
                ",",
                "'FUNCTION'",
                ")",
                tail @ ..,
            ] => {
                let label = tag?;
                if *key != format!("'{label}'") || *object != format!("'{name}({signature})'") {
                    return None;
                }
                read_tag = true;
                format!(
                    "SELECT (SELECT tag_value FROM \"tag_{label}\"){}",
                    tag_alias(tail)?
                )
            }
            [
                "SELECT",
                col,
                "FROM",
                "TABLE",
                "(",
                func,
                "(",
                value,
                "::",
                "DOUBLE",
                ")",
                ")",
                "ORDER",
                "BY",
                order,
            ] if Some(*col) == column
                && col == order
                && *func == name
                && matches!(signature, "DOUBLE") =>
            {
                format!(
                    "SELECT \"{col}\" FROM \"{name}\"({}::DOUBLE) ORDER BY \"{col}\"",
                    script_integer(value)?
                )
            }
            [
                "SELECT",
                col,
                "FROM",
                "TABLE",
                "(",
                func,
                "(",
                value,
                ")",
                ")",
                "ORDER",
                "BY",
                order,
            ] if Some(*col) == column
                && col == order
                && *func == name
                && !matches!(signature, "DOUBLE") =>
            {
                format!(
                    "SELECT \"{col}\" FROM \"{name}\"({}) ORDER BY \"{col}\"",
                    script_integer(value)?
                )
            }
            ["SELECT", args @ ..] if kind == MACRO_KIND => routine_calls(args, name, signature)?,
            ["DROP", "TYPE", id]
                if *id == name && kind == TYPE_KIND && output.len() + 1 == count =>
            {
                format!("DROP TYPE \"{name}\"")
            }
            ["DROP", "FUNCTION", id, "(", ty, ")"]
                if *id == name && *ty == signature && output.len() + 1 == count =>
            {
                format!("DROP {kind} \"{name}\"")
            }
            ["ALTER", "FUNCTION", id, "(", ty, ")", "RENAME", "TO", new]
                if *id == name && *ty == signature && *new != name =>
            {
                let old = name;
                name = routine_name(new, signature)?;
                let mut rename = create(name);
                if let Some(text) = comment {
                    rename.push_str(&format!("; COMMENT ON {kind} \"{name}\" IS {text}"));
                }
                format!("{rename}; DROP {kind} \"{old}\"")
            }
            _ => {
                let action = match statement {
                    ["ALTER", "TYPE", id, tail @ ..] if *id == name && kind == TYPE_KIND => tail,
                    ["ALTER", "FUNCTION", id, "(", ty, ")", tail @ ..]
                        if *id == name && *ty == signature && kind == MACRO_KIND =>
                    {
                        tail
                    }
                    _ => return None,
                };
                comment = match action {
                    ["SET", "COMMENT", "=", text] if script_comment(text) => Some(*text),
                    ["UNSET", "COMMENT"] => None,
                    _ => return None,
                };
                format!(
                    "COMMENT ON {kind} \"{name}\" IS {}",
                    comment.unwrap_or("NULL")
                )
            }
        };
        output.push(next);
    }
    (output.len() == count && (tag.is_none() || read_tag)).then_some(output)
}

fn metric_script(words: &[&str], count: usize) -> Option<Vec<String>> {
    let ["CREATE", "TRANSIENT", "TABLE", db, ".", schema, ".", ..] = words else {
        return None;
    };
    let scope = [script_identifier(db)?, ".", script_identifier(schema)?, "."];
    let mut statements = words
        .strip_suffix(&[";"])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR)
        .peekable();
    let mut tables = MetricTables::new();
    let mut output: Vec<String> = Vec::new();
    while statements
        .peek()?
        .starts_with(&["CREATE", "TRANSIENT", "TABLE"])
    {
        let (id, columns, create) = metric_table(statements.next()?, &scope)?;
        if tables.insert(id, columns).is_some() {
            return None;
        }
        output.push(create);
    }
    let mut functions: BTreeSet<&str> = BTreeSet::new();
    while let Some(statement) = statements.next() {
        if let [
            "SELECT",
            "SNOWFLAKE",
            ".",
            "CORE",
            ".",
            "NULL_COUNT",
            "(",
            query @ ..,
            ")",
        ] = statement
        {
            let t = metric_projection(query, &scope, &tables, (TEXT_SIGNATURE, false))?;
            output.push(format!("SELECT count(*) FROM {t} t(x) WHERE x IS NULL"));
            continue;
        }
        let [id, def @ ..] = statement
            .strip_prefix(&["CREATE", "DATA", "METRIC", "FUNCTION"])?
            .strip_prefix(&scope)?
        else {
            return None;
        };
        if !functions.insert(script_identifier(id)?) {
            return None;
        }
        let args = statements
            .next()?
            .strip_prefix(&["SELECT"])?
            .strip_prefix(&scope)?
            .strip_prefix(&[*id, "("])?
            .strip_suffix(&[")"])?;
        output.push(custom_metric(def, args, &scope, &tables)?);
    }
    (output.len() + functions.len() == count).then_some(output)
}

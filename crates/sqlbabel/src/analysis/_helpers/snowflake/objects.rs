//! Closed semantic views and directory-backed stage models.
use sqlbabel_evidence::snowflake::profile::models::SnowflakeEvidence;

use crate::analysis::_helpers::snowflake::conversion::{
    create_or_drop_namespace, create_stage, literal_rows, script_comment, script_identifier,
    script_integer, script_words, stage_name, stage_preflight, stage_rows, stage_transfer,
};
use crate::analysis::constants::{
    BACKUP_UUID_LENGTH, MASKED_READ_STEPS, NUMBER_SIGNATURE, PUBLIC_SCHEMA, STAGE_SCHEMA,
    TERMINATOR, TEXT_SIGNATURE,
};
use crate::analysis::models::{SemanticView, StageCatalog, StageFile};

pub(crate) fn filtered_read(sql: &str, count: usize) -> Option<(Vec<String>, Vec<String>)> {
    let steps = sql
        .trim()
        .trim_end_matches(';')
        .split(';')
        .map(str::trim)
        .collect::<Vec<_>>();
    if steps.len() != count {
        return None;
    }
    let (query, setup) = steps.split_last()?;
    let (id, mask, rows) = SnowflakeEvidence::policy_read(setup, query)?;
    let read = format!(
        "SELECT {id}::DECIMAL(38,0) AS ID, {mask}::DECIMAL(38,0) AS UNITS FROM range({rows})"
    );
    Some((vec![read], vec!["Only the final filtered and masked rows are returned. DuckDB creates no table and enforces no policies.".to_owned()]))
}

/// Emit only the visible result. Never copy the protected input into the target SQL.
pub(crate) fn masked_read(words: &[&str], count: usize) -> Option<(Vec<String>, Vec<String>)> {
    let mut steps = words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let [
        db,
        ".",
        schema,
        ".",
        policy,
        "AS",
        "(",
        arg,
        "NUMBER",
        ")",
        "RETURNS",
        "NUMBER",
        "->",
        mask,
    ] = steps
        .next()?
        .strip_prefix(&["CREATE", "MASKING", "POLICY"])?
    else {
        return None;
    };
    let path = [script_identifier(db)?, ".", script_identifier(schema)?, "."];
    script_identifier(arg)?;
    let mask = script_integer(mask)?;
    let [
        table,
        "(",
        key,
        "INT",
        ",",
        value,
        "NUMBER",
        "MASKING",
        "POLICY",
        binding @ ..,
    ] = steps
        .next()?
        .strip_prefix(&["CREATE", "TRANSIENT", "TABLE"])?
        .strip_prefix(&path)?
    else {
        return None;
    };
    if binding.strip_prefix(&path)? != [script_identifier(policy)?, ")"] || key == value {
        return None;
    }
    let table = script_identifier(table)?;
    let (key, value) = (script_identifier(key)?, script_identifier(value)?);
    let ["(", id, ",", protected, ")"] = steps
        .next()?
        .strip_prefix(&["INSERT", "INTO"])?
        .strip_prefix(&path)?
        .strip_prefix(&[table, "VALUES"])?
    else {
        return None;
    };
    let id = script_integer(id)?;
    script_integer(protected)?;
    let read = steps
        .next()?
        .strip_prefix(&["SELECT", key, ",", value, "FROM"])?
        .strip_prefix(&path)?;
    if read != [table] || steps.next().is_some() || count != MASKED_READ_STEPS {
        return None;
    }
    let sql =
        format!("SELECT {id}::DECIMAL(38,0) AS \"{key}\", {mask}::DECIMAL(38,0) AS \"{value}\"");
    let notice =
        "Only the final masked read is returned. No table or masking policy is created in DuckDB.";
    Some((vec![sql], vec![notice.to_owned()]))
}

/// Recognize a single addition, never load a handler or pass its text to DuckDB.
pub(crate) fn inline_addition<'a>(
    first: &[&'a str],
) -> Option<(&'static str, String, Option<&'a str>)> {
    let [
        "CREATE",
        "FUNCTION",
        _,
        "(",
        arg,
        ty,
        ")",
        "RETURNS",
        returns @ ..,
    ] = first
    else {
        return None;
    };
    let arg = script_identifier(arg)?;
    let (column, language) = match returns {
        ["TABLE", "(", col, result, ")", "LANGUAGE", rest @ ..] if result == ty => {
            (Some(script_identifier(col)?), rest)
        }
        [result, "LANGUAGE", rest @ ..] if result == ty => (None, rest),
        _ => return None,
    };
    let (signature, target, offset) = match (*ty, column, language) {
        ("DOUBLE", Some(col), ["JAVASCRIPT", "AS", body]) => {
            let start = format!(
                "'({{processRow: function(row, writer, context) {{writer.writeRow({{{col}: row.{arg} + "
            );
            (
                "DOUBLE",
                "DOUBLE",
                body.strip_prefix(&start)?.strip_suffix("});}})'")?,
            )
        }
        (
            "INT",
            Some(_),
            [
                "PYTHON",
                "RUNTIME_VERSION",
                "=",
                "'3.11'",
                "HANDLER",
                "=",
                "'Rows'",
                "AS",
                body,
            ],
        ) => {
            let method = body.strip_prefix("$$class Rows:")?.trim_start_matches(' ');
            (
                "INT",
                "DECIMAL(38,0)",
                method
                    .strip_prefix("\n    def process(self, n): yield (n + ")?
                    .strip_suffix(",)$$")?,
            )
        }
        ("INT", Some(col), ["JAVA", "HANDLER", "=", "'Rows'", "AS", body]) => {
            let start = format!(
                "$$class Rows {{public static class Output {{public int {col}; public Output(int n) {{{col}=n;}}}} public static Class getOutputClass() {{return Output.class;}} public java.util.stream.Stream<Output> process(int n) {{return java.util.stream.Stream.of(new Output(n+"
            );
            (
                "INT",
                "DECIMAL(38,0)",
                body.strip_prefix(&start)?.strip_suffix("));}}$$")?,
            )
        }
        (
            "INT",
            None,
            [
                "SCALA",
                "RUNTIME_VERSION",
                "=",
                "'2.12'",
                "HANDLER",
                "=",
                "'Units.add'",
                "AS",
                body,
            ],
        ) => (
            "INT",
            "DECIMAL(38,0)",
            body.strip_prefix("$$object Units {def add(n: Int): Int = n + ")?
                .strip_suffix("}$$")?,
        ),
        _ => return None,
    };
    let offset = script_integer(offset)?;
    if offset.starts_with('0') {
        return None;
    }
    let expression = format!("(x + {offset})::{target}");
    let result = match column {
        Some(col) => format!("TABLE SELECT {expression} AS \"{col}\""),
        None => expression,
    };
    Some((signature, format!("(x {target}) AS {result}"), column))
}

/// Each base is immutable, so a direct projection stays current without a scheduler.
pub(crate) fn projection_snapshots(
    words: &[&str],
    count: usize,
) -> Option<(Vec<String>, Vec<String>)> {
    let mut steps = words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    if steps.clone().count() != count {
        return None;
    }
    let mut bases: std::collections::BTreeSet<&str> = Default::default();
    let mut leaves: std::collections::BTreeMap<&str, &str> = Default::default();
    let mut ice: std::collections::BTreeSet<&str> = Default::default();
    let mut output: Vec<String> = Vec::new();
    let mut columns = None;
    let mut read = false;
    while let Some(step) = steps.next() {
        if let [
            "CREATE",
            "TRANSIENT",
            "TABLE",
            id,
            "AS",
            "SELECT",
            "COLUMN1",
            "::",
            "NUMBER",
            "AS",
            k,
            ",",
            "COLUMN2",
            "::",
            "NUMBER",
            "AS",
            v,
            "FROM",
            "VALUES",
            rows @ ..,
        ] = step
        {
            let pair = (script_identifier(k)?, script_identifier(v)?);
            if k == v
                || !leaves.is_empty()
                || columns.is_some_and(|old| old != pair)
                || !bases.insert(script_identifier(id)?)
            {
                return None;
            }
            columns = Some(pair);
            let values = literal_rows(rows, &[NUMBER_SIGNATURE, NUMBER_SIGNATURE])?;
            output.push(format!("CREATE TABLE \"{id}\" (\"{k}\" DECIMAL(38,0), \"{v}\" DECIMAL(38,0)); INSERT INTO \"{id}\" VALUES {values}"));
            continue;
        }
        let (key, value) = columns?;
        let sql = match step {
            [
                "CREATE",
                "DYNAMIC",
                "ICEBERG",
                "TABLE",
                id,
                "CLONE",
                source,
                "TARGET_LAG",
                "=",
                "DOWNSTREAM",
                "WAREHOUSE",
                "=",
                warehouse,
            ] if ice.contains(source) => {
                script_identifier(warehouse)?;
                let id = script_identifier(id)?;
                if bases.contains(id) || leaves.insert(id, *leaves.get(source)?).is_some() {
                    return None;
                }
                ice.insert(id);
                format!("CREATE TABLE \"{id}\" AS SELECT * FROM \"{source}\"")
            }
            ["CREATE", "TRANSIENT" | "OR" | "DYNAMIC", ..] => {
                let reconcile = step.starts_with(&["CREATE", "OR", "ALTER"]);
                let (id, source, iceberg) = projection_source(step, key, value)?;
                if !bases.contains(source) || bases.contains(id) {
                    return None;
                }
                if let Some(old) = leaves.insert(id, source) {
                    if !reconcile || old != source || ice.contains(id) {
                        return None;
                    }
                    continue;
                }
                if reconcile {
                    return None;
                }
                if iceberg {
                    ice.insert(id);
                }
                format!("CREATE TABLE \"{id}\" AS SELECT * FROM \"{source}\"")
            }
            ["ALTER", "DYNAMIC", "TABLE", a, "SWAP", "WITH", b]
                if a != b && !ice.contains(a) && !ice.contains(b) =>
            {
                let (left, right) = (*leaves.get(a)?, *leaves.get(b)?);
                if bases.contains("_SQLBABEL_SWAP") || leaves.contains_key("_SQLBABEL_SWAP") {
                    return None;
                }
                leaves.insert(a, right);
                leaves.insert(b, left);
                format!(
                    "BEGIN TRANSACTION; ALTER TABLE \"{a}\" RENAME TO _sqlbabel_swap; ALTER TABLE \"{b}\" RENAME TO \"{a}\"; ALTER TABLE _sqlbabel_swap RENAME TO \"{b}\"; COMMIT"
                )
            }
            [
                "ALTER",
                "DYNAMIC",
                "TABLE",
                id,
                "SET",
                "DATA_RETENTION_TIME_IN_DAYS",
                "=",
                "1",
            ] if leaves.contains_key(id) && !ice.contains(id) => {
                if steps.next()? != ["DROP", "DYNAMIC", "TABLE", *id]
                    || steps.next()? != ["UNDROP", "DYNAMIC", "TABLE", *id]
                    || steps.next()? != ["SELECT", key, ",", value, "FROM", *id, "ORDER", "BY", key]
                    || steps.next().is_some()
                {
                    return None;
                }
                read = true;
                format!("SELECT * FROM \"{id}\" ORDER BY \"{key}\"")
            }
            ["CREATE", "TAG", tag] => {
                let tag = script_identifier(tag)?;
                let [
                    "ALTER",
                    "DYNAMIC",
                    "TABLE",
                    id,
                    "SET",
                    "TAG",
                    label,
                    "=",
                    text,
                ] = steps.next()?
                else {
                    return None;
                };
                if !leaves.contains_key(id)
                    || ice.contains(id)
                    || *label != tag
                    || !script_comment(text)
                    || steps.next()?
                        != [
                            "SELECT",
                            "SYSTEM$GET_TAG",
                            "(",
                            &format!("'{tag}'"),
                            ",",
                            &format!("'{id}'"),
                            ",",
                            "'TABLE'",
                            ")",
                        ]
                    || steps.clone().any(|s| matches!(s, ["CREATE", "TAG", ..]))
                {
                    return None;
                }
                read = true;
                format!("SELECT {text} AS tag_value")
            }
            ["SELECT", k, ",", v, "FROM", id, "ORDER", "BY", order]
                if *k == key && *v == value && k == order && leaves.contains_key(id) =>
            {
                read = true;
                format!("SELECT * FROM \"{id}\" ORDER BY \"{key}\"")
            }
            _ => return None,
        };
        output.push(sql);
    }
    let note = "Use a fresh database. DuckDB copies immutable rows without Iceberg storage or scheduling. Direct tag reads return the assigned value only. Immediate drop and restore keep the rows in place without retention.";
    read.then_some((output, vec![note.to_owned()]))
}

fn projection_source<'a>(
    step: &[&'a str],
    key: &'a str,
    value: &'a str,
) -> Option<(&'a str, &'a str, bool)> {
    let (id, rest, iceberg) = match step {
        ["CREATE", "TRANSIENT", "DYNAMIC", "TABLE", id, rest @ ..] => (id, rest, false),
        [
            "CREATE",
            "OR",
            "ALTER",
            "TRANSIENT",
            "DYNAMIC",
            "TABLE",
            id,
            rest @ ..,
        ] => (id, rest, false),
        ["CREATE", "DYNAMIC", "ICEBERG", "TABLE", id, rest @ ..] => (id, rest, true),
        _ => return None,
    };
    let [
        "TARGET_LAG",
        "=",
        "DOWNSTREAM",
        "WAREHOUSE",
        "=",
        warehouse,
        options @ ..,
    ] = rest
    else {
        return None;
    };
    script_identifier(warehouse)?;
    let query = if iceberg {
        options.strip_prefix(&[
            "EXTERNAL_VOLUME",
            "=",
            "'SNOWFLAKE_MANAGED'",
            "CATALOG",
            "=",
            "'SNOWFLAKE'",
        ])?
    } else {
        options.strip_prefix(&["REFRESH_MODE", "=", "FULL", "INITIALIZE", "=", "ON_CREATE"])?
    };
    let [source] = query.strip_prefix(&["AS", "SELECT", key, ",", value, "FROM"])? else {
        return None;
    };
    Some((script_identifier(id)?, source, iceberg))
}

/// Keep tag values on the new stage only. No inherited or pre-existing tags participate.
pub(crate) fn stage_tags(sql: &str) -> Option<Vec<String>> {
    let tokens = script_words(sql.trim().trim_end_matches(';'))?;
    let words = tokens.iter().map(String::as_str).collect::<Vec<_>>();
    let mut steps = words.split(|word| *word == TERMINATOR);
    let ["CREATE", "STAGE", raw] = steps.next()? else {
        return None;
    };
    let ["CREATE", "TAG", label] = steps.next()? else {
        return None;
    };
    let name = stage_name(raw)?;
    let tag = script_identifier(label)?;
    let table = format!("{STAGE_SCHEMA}.tag_{tag}");
    let mut output = vec![
        format!(
            "{}; {}",
            stage_preflight(&StageCatalog::default()),
            create_stage(&name, false, None)
        ),
        format!("CREATE TABLE {table} (object_name VARCHAR PRIMARY KEY, tag_value VARCHAR)"),
    ];
    let mut set = false;
    let mut read = false;
    for step in steps {
        output.push(match step {
            ["ALTER", "STAGE", stage, "SET", "TAG", key, "=", value]
                if stage == raw && key == label && !set && script_comment(value) =>
            {
                set = true;
                format!("INSERT INTO {table} VALUES ('{name}', {value})")
            }
            ["ALTER", "STAGE", stage, "UNSET", "TAG", key]
                if stage == raw && key == label && set =>
            {
                set = false;
                format!("DELETE FROM {table} WHERE object_name = '{name}'")
            }
            [
                "SELECT",
                "SYSTEM$GET_TAG",
                "(",
                key,
                ",",
                stage,
                ",",
                "'STAGE'",
                ")",
                tail @ ..,
            ] if *key == format!("'{tag}'") && *stage == format!("'{raw}'") => {
                let alias = tag_alias(tail)?;
                read = true;
                format!(
                    "SELECT (SELECT tag_value FROM {table} WHERE object_name = '{name}'){alias}"
                )
            }
            _ => return None,
        });
    }
    read.then_some(output)
}

/// Before registration, a new virtual column only changes the initial projection.
pub(crate) fn add_external_column<'a>(
    definition: &[&'a str],
    table: &[&'a str],
    tail: &'a [&'a str],
) -> Option<(Vec<&'a str>, &'a [&'a str])> {
    let initial = definition.strip_suffix(&[")"])?;
    let rest = tail
        .strip_prefix(&[TERMINATOR, "ALTER", "TABLE"])?
        .strip_prefix(table)?
        .strip_prefix(&["ADD"])?;
    let end = rest.iter().position(|word| *word == TERMINATOR)?;
    if initial.contains(&",") || rest[..end].contains(&",") || !initial.starts_with(&["("]) {
        return None;
    }
    Some((
        [initial, &[","], &rest[..end], &[")"]].concat(),
        &rest[end..],
    ))
}

/// A fixed projection can supply just one partition value for the entire script.
pub(crate) fn partition_add<'a>(tail: &[&'a str]) -> Option<Vec<&'a str>> {
    let mut additions = tail
        .split(|word| *word == TERMINATOR)
        .filter(|step| step.starts_with(&["ALTER"]) && step.contains(&"ADD"));
    let mut add = vec![TERMINATOR];
    add.extend_from_slice(additions.next()?);
    additions.next().is_none().then_some(add)
}

/// A single fixed file can be registered or absent. Never expand a SQL path into a local read.
pub(crate) fn registered_file(
    (table, target): (&[&str], &str),
    (path, query): (&str, &str),
    definition: &[&str],
    tail: &[&str],
) -> Option<String> {
    if path.contains(['*', '?', '['])
        || !path.ends_with(".parquet")
        || !matches!(table, [_, ".", _, ".", _])
    {
        return None;
    }
    let ["(", first, ..] = definition else {
        return None;
    };
    let mut fields = definition.split(|w| matches!(*w, ","));
    fields.next()?;
    let second = fields.next()?.first()?;
    if fields.next().is_some() {
        return None;
    }
    let partition = definition.contains(&"PARTITION");
    let order = if partition { second } else { first };
    let mut location = None;
    let mut output = vec![format!(
        "BEGIN TRANSACTION; CREATE TABLE {target} AS {query} LIMIT 0"
    )];
    let mut present = false;
    let mut steps = tail
        .strip_prefix(&[TERMINATOR])?
        .split(|w| *w == TERMINATOR)
        .peekable();
    while let Some(step) = steps.next() {
        if let Some(rest) = step.strip_prefix(&["SELECT", first, ",", second, "FROM"]) {
            if rest.strip_prefix(table)? != ["ORDER", "BY", order] {
                return None;
            }
            output.push(format!(
                "SELECT \"{first}\", \"{second}\" FROM {target} ORDER BY \"{order}\""
            ));
            continue;
        }
        if let Some(name) = step.strip_prefix(&["DROP", "EXTERNAL", "TABLE"]) {
            if name != table || steps.peek().is_some() {
                return None;
            }
            output.push(format!("DROP TABLE {target}"));
            continue;
        }
        let operation = step
            .strip_prefix(&["ALTER", "EXTERNAL", "TABLE"])?
            .strip_prefix(table)?;
        match operation {
            ["ADD", "PARTITION", .., "LOCATION", folder] if partition && !present => {
                let dir = folder.strip_prefix('\'')?.strip_suffix('\'')?;
                if dir.is_empty()
                    || std::path::Path::new(path).parent()?.file_name()?.to_str()? != dir
                {
                    return None;
                }
                location = Some(folder);
                present = true;
            }
            ["DROP", "PARTITION", "LOCATION", folder] if present && location == Some(folder) => {
                present = false
            }
            [action @ ("ADD" | "REMOVE"), "FILES", "(", file, ")"] if !partition => {
                let relative = file.strip_prefix('\'')?.strip_suffix('\'')?;
                let (folder, name) = relative.split_once('/')?;
                if script_identifier(folder).is_none()
                    || script_identifier(name.strip_suffix(".parquet")?).is_none()
                    || !path.ends_with(&format!("/{relative}"))
                    || present == matches!(*action, "ADD")
                {
                    return None;
                }
                present = !present;
            }
            ["REFRESH"] if !partition && !present => present = true,
            _ => return None,
        }
        output.push(if present {
            format!("INSERT INTO {target} {query}")
        } else {
            format!("DELETE FROM {target}")
        });
    }
    output.push("COMMIT".to_owned());
    Some(output.join(";\n"))
}

/// ADD BACKUP takes no ID, so require the recorded UUID independently of the restore.
fn backup_id(sql: &str) -> Option<&str> {
    let (before, rest) = sql.split_once("/* sqlbabel:backup_id=")?;
    let (id, after) = rest.split_once(" */")?;
    if !before
        .trim_end()
        .to_ascii_uppercase()
        .ends_with(" ADD BACKUP")
        || !after.trim_start().starts_with(';')
        || before.contains("/*")
        || after.contains("/*")
        || sql.contains("--")
        || sql.contains("//")
        || id.len() != BACKUP_UUID_LENGTH
        || !id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return None;
    }
    Some(id)
}

/// A local backup owns one integer table. Never read a pre-existing database or backup set.
pub(crate) fn populated_restore(sql: &str) -> Option<Vec<String>> {
    let id = backup_id(sql)?;
    let tokens = script_words(sql.trim().strip_suffix(';').unwrap_or(sql.trim()))?;
    let words = tokens.iter().map(String::as_str).collect::<Vec<_>>();
    let mut steps = words.split(|w| *w == TERMINATOR).peekable();
    let database = |step: &[&str]| match step {
        [
            "CREATE",
            "DATABASE",
            db,
            "DATA_RETENTION_TIME_IN_DAYS",
            "=",
            "0",
        ] => Some(script_identifier(db)?.to_owned()),
        _ => None,
    };
    let archive = database(steps.next()?)?;
    let db = database(steps.next()?)?;
    let ["CREATE", "SCHEMA", parent, ".", schema] = steps.next()? else {
        return None;
    };
    if archive == db || *parent != db || *schema == PUBLIC_SCHEMA {
        return None;
    }
    script_identifier(schema)?;
    let [table, "(", field, "INT", ")"] = steps
        .next()?
        .strip_prefix(&["CREATE", "TABLE", &db, ".", schema, "."])?
    else {
        return None;
    };
    script_identifier(table)?;
    script_identifier(field)?;
    let source = format!("\"{db}\".\"{schema}\".\"{table}\"");
    let insert = |step: &[&str]| {
        let rows = literal_rows(
            step.strip_prefix(&["INSERT", "INTO", &db, ".", schema, ".", table, "VALUES"])?,
            &[NUMBER_SIGNATURE],
        )?;
        Some(format!("INSERT INTO {source} VALUES {rows}"))
    };
    let attach = |name: &str| {
        format!("ATTACH ':memory:' AS \"{name}\"; CREATE SCHEMA \"{name}\".\"PUBLIC\"")
    };
    let mut output = vec![
        attach(&archive),
        attach(&db),
        format!("CREATE SCHEMA \"{db}\".\"{schema}\""),
        format!("CREATE TABLE {source} (\"{field}\" DECIMAL(38,0))"),
        insert(steps.next()?)?,
    ];
    while steps.peek()?.starts_with(&["INSERT"]) {
        output.push(insert(steps.next()?)?);
    }
    let mut subject = *table;
    if steps.peek()?.starts_with(&["CREATE", "DYNAMIC"]) {
        let [
            leaf,
            "TARGET_LAG",
            "=",
            "DOWNSTREAM",
            "WAREHOUSE",
            "=",
            warehouse,
            "REFRESH_MODE",
            "=",
            "FULL",
            "INITIALIZE",
            "=",
            "ON_CREATE",
        ] = steps
            .next()?
            .strip_prefix(&["CREATE", "DYNAMIC", "TABLE", &db, ".", schema, "."])?
            .strip_suffix(&["AS", "SELECT", field, "FROM", &db, ".", schema, ".", table])?
        else {
            return None;
        };
        script_identifier(warehouse)?;
        subject = script_identifier(leaf)?;
        if subject == *table {
            return None;
        }
        output.push(format!(
            "CREATE TABLE \"{db}\".\"{schema}\".\"{subject}\" AS SELECT * FROM {source}"
        ));
    }
    let dynamic = subject != *table;
    let origin = format!("\"{db}\".\"{schema}\".\"{subject}\"");
    let [set, "FOR", scope @ ..] = steps
        .next()?
        .strip_prefix(&["CREATE", "BACKUP", "SET", &archive, ".", "PUBLIC", "."])?
    else {
        return None;
    };
    script_identifier(set)?;
    if steps.next()?
        != [
            "ALTER", "BACKUP", "SET", &archive, ".", "PUBLIC", ".", set, "ADD", "BACKUP",
        ]
    {
        return None;
    }
    let frozen = format!("\"{archive}\".\"PUBLIC\".\"{set}\"");
    output.push(format!(
        "CREATE TABLE {frozen} (backup_id UUID, item DECIMAL(38,0))"
    ));
    output.push(format!(
        "INSERT INTO {frozen} SELECT '{id}'::UUID, \"{field}\" FROM {origin}"
    ));
    while steps.peek()?.starts_with(&["INSERT"]) {
        output.push(insert(steps.next()?)?);
    }
    if dynamic {
        if steps.next()?
            != [
                "ALTER", "DYNAMIC", "TABLE", &db, ".", schema, ".", subject, "REFRESH",
            ]
        {
            return None;
        }
        output.push(format!(
            "DELETE FROM {origin}; INSERT INTO {origin} SELECT * FROM {source}"
        ));
        if steps.next()?
            != [
                "SELECT", field, "FROM", &db, ".", schema, ".", subject, "ORDER", "BY", field,
            ]
        {
            return None;
        }
        output.push(format!("SELECT \"{field}\" FROM {origin} ORDER BY 1"));
    }
    let identifier = format!("'{id}'");
    let restore = steps.next()?.strip_suffix(&[
        "FROM",
        "BACKUP",
        "SET",
        &archive,
        ".",
        "PUBLIC",
        ".",
        set,
        "IDENTIFIER",
        &identifier,
    ])?;
    let (destination, area, restored_name, setup) = match (scope, restore) {
        (["TABLE", a, ".", b, ".", t], ["CREATE", "TABLE", c, ".", "PUBLIC", ".", target])
            if !dynamic
                && *a == db
                && b == schema
                && *t == subject
                && *c == archive
                && target != set =>
        {
            (
                archive.as_str(),
                PUBLIC_SCHEMA,
                script_identifier(target)?,
                String::new(),
            )
        }
        (
            ["DYNAMIC", "TABLE", a, ".", b, ".", t],
            ["CREATE", "DYNAMIC", "TABLE", c, ".", "PUBLIC", ".", target],
        ) if dynamic
            && *a == db
            && b == schema
            && *t == subject
            && *c == archive
            && target != set =>
        {
            (
                archive.as_str(),
                PUBLIC_SCHEMA,
                script_identifier(target)?,
                String::new(),
            )
        }
        (["SCHEMA", a, ".", b], ["CREATE", "SCHEMA", c, ".", target])
            if !dynamic && *a == db && b == schema && *c == archive && *target != PUBLIC_SCHEMA =>
        {
            (
                archive.as_str(),
                script_identifier(target)?,
                *table,
                format!("CREATE SCHEMA \"{archive}\".\"{target}\"; "),
            )
        }
        (["DATABASE", a], ["CREATE", "DATABASE", target])
            if !dynamic && *a == db && *target != db && *target != archive =>
        {
            (
                script_identifier(target)?,
                *schema,
                *table,
                format!(
                    "{}; CREATE SCHEMA \"{target}\".\"{schema}\"; ",
                    attach(target)
                ),
            )
        }
        _ => return None,
    };
    let restored = format!("\"{destination}\".\"{area}\".\"{restored_name}\"");
    output.push(format!("{setup}CREATE TABLE {restored} AS SELECT item AS \"{field}\" FROM {frozen} WHERE backup_id = '{id}'::UUID"));
    for step in steps {
        if let [
            "SELECT",
            key,
            "FROM",
            d,
            ".",
            s,
            ".",
            t,
            "ORDER",
            "BY",
            order,
        ] = step
        {
            if key != field
                || key != order
                || !((*d == db && s == schema && *t == subject)
                    || (*d == destination && *s == area && *t == restored_name))
            {
                return None;
            }
            output.push(format!(
                "SELECT \"{field}\" FROM \"{d}\".\"{s}\".\"{t}\" ORDER BY 1"
            ));
        } else if dynamic {
            return None;
        } else {
            output.push(insert(step)?);
        }
    }
    Some(output)
}

/// A tag created here has no inherited values. Restrict reads to the database and its new schemas.
pub(crate) fn namespace_tags(sql: &str) -> Option<Vec<String>> {
    let tokens = script_words(sql.trim().trim_end_matches(';'))?;
    let words: Vec<_> = tokens.iter().map(String::as_str).collect();
    let mut statements = words.split(|word| *word == TERMINATOR);
    let first = statements.next()?;
    let ["CREATE", "TRANSIENT", "DATABASE", db, ..] = first else {
        return None;
    };
    let (mut databases, mut output) =
        create_or_drop_namespace(Default::default(), Vec::new(), first)?;
    let tag = loop {
        match statements.next()? {
            ["CREATE", "TAG", parent, ".", "PUBLIC", ".", tag] if parent == db => {
                break script_identifier(tag)?;
            }
            schema @ ["CREATE", "TRANSIENT", "SCHEMA", ..] => {
                (databases, output) = create_or_drop_namespace(databases, output, schema)?;
            }
            _ => return None,
        }
    };
    let table = format!("\"{db}\".\"PUBLIC\".\"{tag}\"");
    output.push(format!(
        "CREATE TABLE {table} (object_name VARCHAR PRIMARY KEY, tag_value VARCHAR)"
    ));
    let mut assigned: std::collections::BTreeSet<String> = Default::default();
    let mut read = false;
    for statement in statements {
        if let [
            "SELECT",
            "SYSTEM$GET_TAG",
            "(",
            label,
            ",",
            object,
            ",",
            kind,
            ")",
            tail @ ..,
        ] = statement
        {
            if *label != format!("'{db}.PUBLIC.{tag}'") {
                return None;
            }
            let target = object.strip_prefix('\'')?.strip_suffix('\'')?;
            match *kind {
                "'DATABASE'" if target == *db => (),
                "'SCHEMA'"
                    if !assigned.contains(*db)
                        && databases
                            .get(db)?
                            .contains_key(target.strip_prefix(&format!("{db}."))?) => {}
                _ => return None,
            }
            let alias = tag_alias(tail)?;
            output.push(format!(
                "SELECT (SELECT tag_value FROM {table} WHERE object_name = {object}){alias}"
            ));
            read = true;
            continue;
        }
        let (target, action) = match statement {
            ["ALTER", "DATABASE", parent, tail @ ..] if parent == db => (db.to_string(), tail),
            ["ALTER", "SCHEMA", parent, ".", schema, tail @ ..]
                if parent == db && databases.get(db)?.contains_key(schema) =>
            {
                (format!("{db}.{schema}"), tail)
            }
            _ => return None,
        };
        let [verb, "TAG", parent, ".", "PUBLIC", ".", label, tail @ ..] = action else {
            return None;
        };
        if parent != db || *label != tag {
            return None;
        }
        output.push(match (*verb, tail) {
            ("SET", ["=", value]) if script_comment(value) && assigned.insert(target.clone()) => {
                format!("INSERT INTO {table} VALUES ('{target}', {value})")
            }
            ("UNSET", []) if assigned.remove(&target) => {
                format!("DELETE FROM {table} WHERE object_name = '{target}'")
            }
            _ => return None,
        });
    }
    read.then_some(output)
}

/// Freeze the rows at the tag, never infer a snapshot ID from the order of writes.
pub(crate) fn snapshot_script(words: &[&str], count: usize) -> Option<Vec<String>> {
    let mut statements = words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let [
        db,
        ".",
        schema,
        ".",
        table,
        "(",
        field,
        "INT",
        ")",
        "EXTERNAL_VOLUME",
        "=",
        "'SNOWFLAKE_MANAGED'",
        "CATALOG",
        "=",
        "'SNOWFLAKE'",
        "COMMENT",
        "=",
        comment,
    ] = statements
        .next()?
        .strip_prefix(&["CREATE", "TRANSIENT", "ICEBERG", "TABLE"])?
    else {
        return None;
    };
    let name = [
        script_identifier(db)?,
        ".",
        script_identifier(schema)?,
        ".",
        script_identifier(table)?,
    ];
    let column = script_identifier(field)?;
    if !script_comment(comment) {
        return None;
    }
    let insert = |statement: &[&str]| {
        literal_rows(
            statement
                .strip_prefix(&["INSERT", "INTO"])?
                .strip_prefix(&name)?
                .strip_prefix(&["VALUES"])?,
            &[NUMBER_SIGNATURE],
        )
    };
    let frozen = insert(statements.next()?)?;
    let ["CREATE", "VERSION_TAG", quoted] = statements
        .next()?
        .strip_prefix(&["ALTER", "ICEBERG", "TABLE"])?
        .strip_prefix(&name)?
    else {
        return None;
    };
    let tag = script_identifier(quoted.strip_prefix('"')?.strip_suffix('"')?)?;
    let later = insert(statements.next()?)?;
    let mut output = vec![
        format!(
            "CREATE TABLE \"{table}\" (\"{column}\" DECIMAL(38,0)); COMMENT ON TABLE \"{table}\" IS {comment}"
        ),
        format!("INSERT INTO \"{table}\" VALUES {frozen}"),
        format!("INSERT INTO \"{table}\" VALUES {later}"),
    ];
    let mut read_tag = false;
    for statement in statements {
        let tail = statement
            .strip_prefix(&["SELECT", column, "FROM"])?
            .strip_prefix(&name)?;
        output.push(match tail {
            ["ORDER", "BY", "1"] => format!("SELECT \"{column}\" FROM \"{table}\" ORDER BY 1"),
            ["AT", "(", "VERSION_TAG" | "VERSION_REF", "=>", value, ")"] if *value == format!("'{tag}'") => {
                read_tag = true;
                format!("SELECT CAST(v AS DECIMAL(38,0)) AS \"{column}\" FROM (VALUES {frozen}) AS snapshot(v)")
            }
            _ => return None,
        });
    }
    (read_tag && output.len() + 1 == count).then_some(output)
}

pub(crate) fn semantic_script(words: &[&str], count: usize) -> Option<Vec<String>> {
    let mut statements = words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let [
        prefix @ ..,
        table,
        "(",
        key,
        "INT",
        ",",
        label,
        "VARCHAR",
        ",",
        amount,
        "INT",
        ")",
        "COMMENT",
        "=",
        comment,
    ] = statements.next()?
    else {
        return None;
    };
    let scope: &[&str] = match prefix {
        ["CREATE", "TABLE"] => &[],
        ["CREATE", "TRANSIENT", "TABLE", db, ".", schema, "."] => {
            &[script_identifier(db)?, ".", script_identifier(schema)?, "."]
        }
        _ => return None,
    };
    let columns = [
        script_identifier(key)?,
        script_identifier(label)?,
        script_identifier(amount)?,
    ];
    if !script_comment(comment) || key == label || key == amount || label == amount {
        return None;
    }
    let table = script_identifier(table)?;
    let values = statements
        .next()?
        .strip_prefix(&["INSERT", "INTO"])?
        .strip_prefix(scope)?
        .strip_prefix(&[table, "VALUES"])?;
    let rows = literal_rows(
        values,
        &[NUMBER_SIGNATURE, TEXT_SIGNATURE, NUMBER_SIGNATURE],
    )?;
    let (view, definition) = semantic_definition(statements.next()?, scope, table, columns)?;
    let mut output = vec![
        format!(
            "CREATE TABLE \"{table}\" (\"{key}\" DECIMAL(38,0), \"{label}\" VARCHAR, \"{amount}\" DECIMAL(38,0)); COMMENT ON TABLE \"{table}\" IS {comment}"
        ),
        format!("INSERT INTO \"{table}\" VALUES {rows}"),
        definition,
    ];
    let setup = output.len();
    for statement in statements {
        let query = statement
            .strip_prefix(&["SELECT", "*", "FROM", "SEMANTIC_VIEW", "("])?
            .strip_prefix(scope)?
            .strip_prefix(&[view.name])?;
        output.push(semantic_read(query, &view)?);
    }
    (count > setup && count == output.len()).then_some(output)
}

fn semantic_definition<'a>(
    statement: &[&'a str],
    scope: &[&'a str],
    table: &'a str,
    [key, label, amount]: [&'a str; 3],
) -> Option<(SemanticView<'a>, String)> {
    let [view, "TABLES", "(", alias, "AS", source @ ..] = statement
        .strip_prefix(&["CREATE", "SEMANTIC", "VIEW"])?
        .strip_prefix(scope)?
    else {
        return None;
    };
    let [
        fact,
        "AS",
        value,
        ")",
        "DIMENSIONS",
        "(",
        d,
        ".",
        dimension,
        "AS",
        field,
        ")",
        "METRICS",
        "(",
        m,
        ".",
        metric,
        "AS",
        "SUM",
        "(",
        input,
        ")",
        ")",
        "COMMENT",
        "=",
        comment,
    ] = source.strip_prefix(scope)?.strip_prefix(&[
        table, "PRIMARY", "KEY", "(", key, ")", ")", "FACTS", "(", alias, ".",
    ])?
    else {
        return None;
    };
    if d != alias
        || m != alias
        || *value != amount
        || input != value
        || *field != label
        || *view == table
        || fact == dimension
        || fact == metric
        || dimension == metric
        || !script_comment(comment)
    {
        return None;
    }
    let model = SemanticView {
        name: script_identifier(view)?,
        alias: script_identifier(alias)?,
        fact: script_identifier(fact)?,
        dimension: script_identifier(dimension)?,
        metric: script_identifier(metric)?,
    };
    Some((
        model,
        format!(
            "CREATE VIEW \"{view}\" AS SELECT \"{amount}\" AS \"{fact}\", \"{label}\" AS \"{dimension}\" FROM \"{table}\"; COMMENT ON VIEW \"{view}\" IS {comment}"
        ),
    ))
}

/// The order of the clauses determines the order of result columns.
fn semantic_read(query: &[&str], view: &SemanticView<'_>) -> Option<String> {
    let SemanticView {
        name,
        alias,
        fact,
        dimension,
        metric,
    } = *view;
    let sum = format!("sum(\"{fact}\") AS \"{metric}\"");
    let group = format!("\"{dimension}\"");
    let source = format!("\"{name}\"");
    match query {
        ["METRICS", a, ".", n, ")"] if *a == alias && *n == metric => {
            Some(format!("SELECT {sum} FROM {source}"))
        }
        ["DIMENSIONS", a, ".", n, ")", "ORDER", "BY", "1"] if *a == alias && *n == dimension => {
            Some(format!(
                "SELECT DISTINCT {group} FROM {source} ORDER BY 1 NULLS LAST"
            ))
        }
        ["FACTS", a, ".", n, ")", "ORDER", "BY", "1"] if *a == alias && *n == fact => {
            Some(format!("SELECT \"{fact}\" FROM {source} ORDER BY 1"))
        }
        [
            "DIMENSIONS",
            a,
            ".",
            n,
            "METRICS",
            b,
            ".",
            k,
            ")",
            "ORDER",
            "BY",
            "1",
        ] if *a == alias && a == b && *n == dimension && *k == metric => Some(format!(
            "SELECT {group}, {sum} FROM {source} GROUP BY 1 ORDER BY 1 NULLS LAST"
        )),
        [
            "METRICS",
            a,
            ".",
            k,
            "DIMENSIONS",
            b,
            ".",
            n,
            "WHERE",
            c,
            ".",
            field,
            "=",
            text,
            ")",
        ] if *a == alias
            && a == b
            && b == c
            && *n == dimension
            && n == field
            && *k == metric
            && script_comment(text) =>
        {
            Some(format!(
                "SELECT {sum}, {group} FROM {source} WHERE {group} = {text} GROUP BY 2"
            ))
        }
        _ => None,
    }
}

fn csv_path(source: &str) -> Option<(String, &str)> {
    let (stage, path) = source.strip_prefix('@')?.split_once('/')?;
    let stem = path.strip_suffix(".csv")?;
    if stem.is_empty() || !stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    Some((stage_name(&stage.to_ascii_uppercase())?, path))
}

/// Keep the original spelling of each path, even when the SQL keywords are folded.
fn named_csv(
    statement: &str,
    words: &[&str],
    mut catalog: StageCatalog,
) -> Option<(StageCatalog, String)> {
    let original = statement.split_ascii_whitespace().collect::<Vec<_>>();
    let target = match words {
        [
            "COPY",
            "INTO",
            _,
            "FROM",
            "(SELECT",
            left,
            right,
            "FILE_FORMAT",
            "=",
            "(TYPE",
            "=",
            "CSV",
            "COMPRESSION",
            "=",
            "NONE)",
            "SINGLE",
            "=",
            "TRUE",
        ] => {
            let (name, path) = csv_path(original[2])?;
            let (Ok(a), Ok(b)) = (
                left.strip_suffix(',')?.parse::<i64>(),
                right.strip_suffix(')')?.parse::<i64>(),
            ) else {
                return None;
            };
            let file = catalog.stages.get_mut(&name)?;
            if *file == StageFile::Empty {
                *file = StageFile::Named(Default::default());
            }
            let StageFile::Named(paths) = file else {
                return None;
            };
            if catalog.refreshed.contains(&name) || !paths.insert(path.to_owned()) {
                return None;
            }
            format!(
                "BEGIN TRANSACTION; INSERT INTO {STAGE_SCHEMA}.{name} (path, content) VALUES ('{path}', encode('{a},{b}' || chr(10))); COMMIT"
            )
        }
        ["SELECT", "$1::INT,", "$2::INT", "FROM", _] | ["REMOVE", _] => {
            let (name, path) = csv_path(original.last()?)?;
            let StageFile::Named(paths) = catalog.stages.get_mut(&name)? else {
                return None;
            };
            if !paths.contains(path) {
                return None;
            }
            if matches!(words, ["REMOVE", _]) {
                paths.remove(path);
                format!("DELETE FROM {STAGE_SCHEMA}.{name} WHERE path = '{path}'")
            } else {
                stage_rows(&format!("{name} WHERE path = '{path}'"), false)
            }
        }
        [
            "SELECT",
            "$1::INT,",
            "$2::INT",
            "FROM",
            source,
            "ORDER",
            "BY",
            "1,",
            "2",
        ] => {
            let name = stage_name(source.strip_prefix('@')?)?;
            let StageFile::Named(_) = catalog.stages.get(&name)? else {
                return None;
            };
            format!("{} ORDER BY 1, 2", stage_rows(&name, false))
        }
        _ => return None,
    };
    Some((catalog, target))
}

/// The directory owns one file. Its bytes move under the requested case-sensitive name.
pub(crate) fn directory_copy(
    head: &str,
    rest: &str,
    mut catalog: StageCatalog,
) -> Option<(StageCatalog, String)> {
    let head = head.to_ascii_uppercase();
    let words = head.split_ascii_whitespace().collect::<Vec<_>>();
    let [
        "COPY",
        "FILES",
        "INTO",
        target,
        "FROM",
        "(SELECT",
        "FILE_URL,",
    ] = words.as_slice()
    else {
        return None;
    };
    let (path, tail) = rest.split_once('\'')?;
    let stem = path.strip_suffix(".csv")?;
    if stem.is_empty() || !stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let tail = tail.to_ascii_uppercase();
    let from = stage_name(tail.strip_prefix(" FROM DIRECTORY(@")?.strip_suffix("))")?)?;
    let to = stage_name(target.strip_prefix('@')?)?;
    let single = match catalog.stages.get(&from)? {
        StageFile::Written => true,
        StageFile::Named(paths) => catalog.refreshed.contains(&from) && paths.len() == 1,
        _ => false,
    };
    if !catalog.directories.contains(&from)
        || !single
        || catalog.stages.get(&to)? != &StageFile::Empty
    {
        return None;
    }
    catalog
        .stages
        .insert(to.clone(), StageFile::Named([path.to_owned()].into()));
    let copy = format!(
        "BEGIN TRANSACTION; INSERT INTO {STAGE_SCHEMA}.{to} (path, content) SELECT '{path}', content FROM {STAGE_SCHEMA}.{from}; COMMIT"
    );
    Some((catalog, copy))
}
pub(crate) fn file_step(
    statement: &str,
    words: &[&str],
    mut catalog: StageCatalog,
) -> Option<(StageCatalog, String)> {
    let target = match words {
        [
            "ALTER",
            "STAGE",
            raw,
            "SET",
            "STAGE_UNDROP_RETENTION_TIME_IN_DAYS",
            "=",
            "1",
        ] => {
            let name = stage_name(raw)?;
            catalog.stages.get(&name)?;
            if !catalog.retained.insert(name.clone()) {
                return None;
            }
            format!("ALTER TABLE {STAGE_SCHEMA}.{name} ADD COLUMN retention_days INTEGER DEFAULT 1")
        }
        [
            "ALTER",
            "STAGE",
            raw,
            "UNSET",
            "STAGE_UNDROP_RETENTION_TIME_IN_DAYS",
        ] => {
            let name = stage_name(raw)?;
            if !catalog.retained.remove(&name) {
                return None;
            }
            format!("ALTER TABLE {STAGE_SCHEMA}.{name} DROP COLUMN retention_days")
        }
        [
            "ALTER",
            "STAGE",
            name,
            "SET",
            "DIRECTORY",
            "=",
            "(ENABLE",
            "=",
            "TRUE)",
        ] => {
            let name = stage_name(name)?;
            if catalog.stages.get(&name)? != &StageFile::Empty
                || !catalog.directories.insert(name.clone())
            {
                return None;
            }
            format!(
                "ALTER TABLE {STAGE_SCHEMA}.{name} ADD COLUMN directory_enabled BOOLEAN DEFAULT TRUE"
            )
        }
        ["ALTER", "STAGE", name, "REFRESH"] => {
            let name = stage_name(name)?;
            let StageFile::Named(paths) = catalog.stages.get(&name)? else {
                return None;
            };
            if paths.is_empty()
                || !catalog.directories.contains(&name)
                || !catalog.refreshed.insert(name.clone())
            {
                return None;
            }
            format!(
                "BEGIN TRANSACTION; ALTER TABLE {STAGE_SCHEMA}.{name} ADD COLUMN relative_path VARCHAR; UPDATE {STAGE_SCHEMA}.{name} SET relative_path = path; COMMIT"
            )
        }
        ["LIST", ..] => {
            let stage = SnowflakeEvidence::listed_stage(statement)?.to_ascii_lowercase();
            let name = stage_name(&stage)?;
            let StageFile::Named(_) = catalog.stages.get(&name)? else {
                return None;
            };
            format!("SELECT '{stage}/' || path AS FILE_NAME FROM {STAGE_SCHEMA}.{name} ORDER BY 1")
        }
        ["SELECT", "RELATIVE_PATH", "FROM", source, tail @ ..] => {
            let name = stage_name(source.strip_prefix("DIRECTORY(@")?.strip_suffix(')')?)?;
            let StageFile::Named(paths) = catalog.stages.get(&name)? else {
                return None;
            };
            if !catalog.refreshed.contains(&name)
                || !(tail == ["ORDER", "BY", "1"] || tail.is_empty() && paths.len() == 1)
            {
                return None;
            }
            format!("SELECT relative_path AS RELATIVE_PATH FROM {STAGE_SCHEMA}.{name} ORDER BY 1")
        }
        ["SELECT", "$1::INT,", ..]
        | [
            "COPY",
            "INTO",
            _,
            "FROM",
            "(SELECT",
            _,
            _,
            "FILE_FORMAT",
            ..,
        ] => return named_csv(statement, words, catalog),
        ["REMOVE", path] if path.ends_with(".CSV") => return named_csv(statement, words, catalog),
        _ => return stage_transfer(statement, words, catalog),
    };
    Some((catalog, target))
}
pub(crate) fn parquet_query(path: &str, definition: &[&str], select: &str) -> String {
    let literal = path.replace('\'', "''");
    let keys = definition
        .windows(3)
        .filter(|parts| parts[..2] == ["VALUE", ":"])
        .map(|parts| format!("'{}'", parts[2]))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "SELECT {select} FROM read_parquet('{literal}', hive_partitioning = false) \
             WHERE IF(EXISTS (SELECT 1 FROM parquet_schema('{literal}') WHERE column_id > 0 GROUP BY file_name \
             HAVING count(num_children) > 0 OR count(*) <> count(DISTINCT lower(name)) \
             OR NOT list_has_all(list(name), [{keys}])), error('Expected flat Parquet files with unique, exact field names'), true)"
    )
}
/// Read the actual file stores and their comments, including absence after a rename or drop.
pub(crate) fn stage_probe(names: &[String]) -> String {
    let stores = names
        .iter()
        .map(|name| format!("'stage_{}'", name.to_ascii_lowercase().replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "SELECT substr(table_name, 7) AS name, 'Internal Named' AS stage_type, comment FROM duckdb_tables() WHERE database_name = current_database() AND schema_name = '{STAGE_SCHEMA}' AND table_name IN ({stores}) ORDER BY 1"
    )
}

pub(crate) fn tag_alias(tail: &[&str]) -> Option<String> {
    match tail {
        [] => Some(String::new()),
        ["AS", column] => Some(format!(" AS \"{}\"", script_identifier(column)?)),
        _ => None,
    }
}

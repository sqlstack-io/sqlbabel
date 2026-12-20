//! Closed semantic views and directory-backed stage models.
use crate::analysis::_helpers::snowflake_conversion::{
    create_or_drop_namespace, create_stage, literal_rows, script_comment, script_identifier,
    script_integer, script_words, stage_name, stage_preflight, stage_rows, stage_transfer,
};
use crate::analysis::constants::{
    BACKUP_UUID_LENGTH, MASKED_READ_STEPS, NUMBER_SIGNATURE, PUBLIC_SCHEMA, STAGE_SCHEMA,
    TERMINATOR, TEXT_SIGNATURE,
};
use crate::analysis::models::{SemanticView, StageCatalog, StageFile};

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
                let alias = match tail {
                    [] => String::new(),
                    ["AS", column] => format!(" AS \"{}\"", script_identifier(column)?),
                    _ => return None,
                };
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
            output.push(format!(
                "SELECT (SELECT tag_value FROM {table} WHERE object_name = {object})"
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
        "CREATE",
        "TRANSIENT",
        "TABLE",
        db,
        ".",
        schema,
        ".",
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
    let scope = [script_identifier(db)?, ".", script_identifier(schema)?, "."];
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
        .strip_prefix(&scope)?
        .strip_prefix(&[table, "VALUES"])?;
    let rows = literal_rows(
        values,
        &[NUMBER_SIGNATURE, TEXT_SIGNATURE, NUMBER_SIGNATURE],
    )?;
    let (view, definition) = semantic_definition(statements.next()?, &scope, table, columns)?;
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
            .strip_prefix(&scope)?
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
                "INSERT INTO {STAGE_SCHEMA}.{name} (path, content) VALUES ('{path}', encode('{a},{b}' || chr(10)))"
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
        "INSERT INTO {STAGE_SCHEMA}.{to} (path, content) SELECT '{path}', content FROM {STAGE_SCHEMA}.{from}"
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

fn describe_numbers(id: &str, pipe: &[&str]) -> Option<String> {
    if pipe
        != [
            "->>",
            "SELECT",
            "\"name\"",
            ",",
            "\"type\"",
            ",",
            "\"comment\"",
            "FROM",
            "$1",
            "ORDER",
            "BY",
            "\"name\"",
        ]
    {
        return None;
    }
    Some(format!(
        "SELECT column_name AS \"name\", 'NUMBER(38,0)' AS \"type\", comment AS \"comment\" FROM duckdb_columns() WHERE database_name = current_database() AND schema_name = current_schema() AND table_name = '{id}' ORDER BY column_name"
    ))
}

fn relation_metadata(step: &[&str], table: &str, view: &str, key: &str) -> Option<String> {
    Some(match step {
        ["DESC", "TABLE", id, pipe @ ..] if *id == table => describe_numbers(table, pipe)?,
        ["DESC", "VIEW", id, pipe @ ..] if *id == view => describe_numbers(view, pipe)?,
        [
            "SHOW",
            "COLUMNS",
            "IN",
            "TABLE",
            id,
            "->>",
            "SELECT",
            "\"table_name\"",
            ",",
            "\"column_name\"",
            ",",
            "\"comment\"",
            "FROM",
            "$1",
            "ORDER",
            "BY",
            "\"column_name\"",
        ] if *id == table => {
            format!(
                "SELECT table_name, column_name, coalesce(comment, '') AS \"comment\" FROM duckdb_columns() WHERE database_name = current_database() AND schema_name = current_schema() AND table_name = '{table}' ORDER BY column_name"
            )
        }
        [
            "SHOW",
            "PRIMARY",
            "KEYS",
            "IN",
            "TABLE",
            id,
            "->>",
            "SELECT",
            "\"table_name\"",
            ",",
            "\"column_name\"",
            "FROM",
            "$1",
        ] if *id == table => {
            format!("SELECT '{table}' AS table_name, '{key}' AS column_name")
        }
        [
            "SHOW",
            "OBJECTS",
            "->>",
            "SELECT",
            "\"name\"",
            ",",
            "\"kind\"",
            "FROM",
            "$1",
            "WHERE",
            "\"name\"",
            "IN",
            "(",
            a,
            ",",
            b,
            ")",
            "ORDER",
            "BY",
            "\"name\"",
        ] if *a == format!("'{table}'") && *b == format!("'{view}'") => {
            format!(
                "SELECT * FROM (VALUES ('{table}', 'TABLE'), ('{view}', 'VIEW')) AS objects(\"name\", \"kind\") ORDER BY \"name\""
            )
        }
        [
            "SHOW",
            "TABLES",
            "->>",
            "SELECT",
            "\"name\"",
            ",",
            "\"kind\"",
            ",",
            "\"rows\"",
            "FROM",
            "$1",
            "WHERE",
            "\"name\"",
            "=",
            id,
        ] if *id == format!("'{table}'") => {
            format!(
                "SELECT '{table}' AS \"name\", 'TRANSIENT' AS \"kind\", count(*) AS \"rows\" FROM \"{table}\""
            )
        }
        [
            "SHOW",
            "VIEWS",
            "->>",
            "SELECT",
            "\"name\"",
            ",",
            "\"is_secure\"",
            ",",
            "\"is_materialized\"",
            "FROM",
            "$1",
            "WHERE",
            "\"name\"",
            "=",
            id,
        ] if *id == format!("'{view}'") => {
            format!(
                "SELECT '{view}' AS \"name\", 'false' AS \"is_secure\", 'false' AS \"is_materialized\""
            )
        }
        _ => return None,
    })
}

/// Only directly assigned tags on new objects are visible. Never infer an inherited value.
pub(crate) fn relation_script(words: &[&str], count: usize) -> Option<(Vec<String>, Vec<String>)> {
    let mut steps = words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let [
        "CREATE",
        "TRANSIENT",
        "TABLE",
        table,
        "(",
        key,
        "INT",
        "NOT",
        "NULL",
        "PRIMARY",
        "KEY",
        ",",
        value,
        "INT",
        "COMMENT",
        comment,
        ")",
    ] = steps.next()?
    else {
        return None;
    };
    let [
        "INSERT",
        "INTO",
        target,
        "VALUES",
        "(",
        a,
        ",",
        b,
        ")",
        ",",
        "(",
        c,
        ",",
        d,
        ")",
    ] = steps.next()?
    else {
        return None;
    };
    let [
        "CREATE",
        "VIEW",
        view,
        "AS",
        "SELECT",
        first,
        ",",
        second,
        "FROM",
        source,
    ] = steps.next()?
    else {
        return None;
    };
    if key == value
        || table == view
        || table != target
        || source != table
        || first != key
        || second != value
        || !script_comment(comment)
    {
        return None;
    }
    for id in [table, view, key, value] {
        script_identifier(id)?;
    }
    for n in [a, b, c, d] {
        script_integer(n)?;
    }
    if a.trim_start_matches('0') == c.trim_start_matches('0') {
        return None;
    }
    let columns = format!("\"{key}\", \"{value}\"");
    let mut output = vec![
        format!(
            "CREATE TABLE \"{table}\" (\"{key}\" DECIMAL(38,0) NOT NULL, \"{value}\" DECIMAL(38,0)); COMMENT ON COLUMN \"{table}\".\"{value}\" IS {comment}"
        ),
        format!("INSERT INTO \"{table}\" VALUES ({a}, {b}), ({c}, {d})"),
        format!("CREATE VIEW \"{view}\" AS SELECT {columns} FROM \"{table}\""),
    ];
    let mut step = steps.next()?;
    if step == ["SELECT", key, ",", value, "FROM", view, "ORDER", "BY", key] {
        output.push(format!(
            "SELECT {columns} FROM \"{view}\" ORDER BY \"{key}\""
        ));
        step = steps.next()?;
    }
    if step.contains(&"->>") {
        for read in std::iter::once(step).chain(steps) {
            output.push(relation_metadata(read, table, view, key)?);
        }
        let notice = "Use one fresh database. Metadata describes only this script's source definitions. The informational primary key is omitted; NOT NULL is enforced.";
        return (output.len() == count).then_some((output, vec![notice.to_owned()]));
    }
    let ["CREATE", "TAG", tag] = step else {
        return None;
    };
    let storage = format!("_sqlbabel_tag_{}", script_identifier(tag)?);
    if [table, view]
        .iter()
        .any(|id| id.eq_ignore_ascii_case(&storage))
    {
        return None;
    }
    output.push(format!(
        "CREATE TEMP TABLE {storage} (object_name VARCHAR PRIMARY KEY, tag_value VARCHAR)"
    ));
    let mut assigned: std::collections::BTreeSet<String> = Default::default();
    let mut read = false;
    for step in steps {
        let (object, tail) = match step {
            ["ALTER", "TABLE", id, "MODIFY", "COLUMN", col, tail @ ..]
                if id == table && [key, value].contains(&col) =>
            {
                (format!("{table}.{col}"), tail)
            }
            ["ALTER", "TABLE", id, tail @ ..] if id == table => (table.to_string(), tail),
            ["ALTER", "VIEW", id, tail @ ..] if id == view => (view.to_string(), tail),
            [
                "SELECT",
                "SYSTEM$GET_TAG",
                "(",
                label,
                ",",
                target,
                ",",
                kind,
                ")",
            ] if *label == format!("'{tag}'") => {
                let id = target.strip_prefix('\'')?.strip_suffix('\'')?;
                let expected = if id.contains('.') {
                    "'COLUMN'"
                } else {
                    "'TABLE'"
                };
                if !assigned.contains(id) || *kind != expected {
                    return None;
                }
                output.push(format!(
                    "SELECT tag_value FROM {storage} WHERE object_name = {target}"
                ));
                read = true;
                continue;
            }
            _ => return None,
        };
        let ["SET", "TAG", label, "=", text] = tail else {
            return None;
        };
        if label != tag || !script_comment(text) || !assigned.insert(object.clone()) {
            return None;
        }
        output.push(format!("INSERT INTO {storage} VALUES ('{object}', {text})"));
    }
    let notice = "Run the whole script in one fresh DuckDB session. Direct tags use a temporary table. The informational primary key is omitted; NOT NULL is enforced.";
    (read && output.len() == count).then_some((output, vec![notice.to_owned()]))
}
pub(crate) fn insert_pairs(base: &str, mut rest: &[&str]) -> Option<String> {
    let mut values: Vec<String> = Vec::new();
    loop {
        let ["(", a, ",", b, ")", tail @ ..] = rest else {
            return None;
        };
        values.push(format!("({}, {})", script_integer(a)?, script_integer(b)?));
        if tail.is_empty() {
            break;
        }
        rest = tail.strip_prefix(&[","])?;
    }
    Some(format!(
        "INSERT INTO \"{base}\" VALUES {}",
        values.join(", ")
    ))
}

/// Hybrid keys are enforced. LIKE copies an empty constrained schema, unlike CTAS.
pub(crate) fn hybrid_script(words: &[&str], count: usize) -> Option<(Vec<String>, Vec<String>)> {
    let mut steps = words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let [
        "CREATE",
        "HYBRID",
        "TABLE",
        base,
        "(",
        key,
        "INT",
        "PRIMARY",
        "KEY",
        ",",
        value,
        "INT",
        ")",
    ] = steps.next()?
    else {
        return None;
    };
    let (base, key, value) = (
        script_identifier(base)?,
        script_identifier(key)?,
        script_identifier(value)?,
    );
    if key == value {
        return None;
    }
    let schema = format!("(\"{key}\" DECIMAL(38,0) PRIMARY KEY, \"{value}\" DECIMAL(38,0))");
    let mut output = vec![format!("CREATE TABLE \"{base}\" {schema}")];
    let mut tables = std::collections::BTreeSet::from([base]);
    let mut index = None;
    let mut read = false;
    for step in steps {
        let sql = match step {
            ["INSERT", "INTO", id, "VALUES", rows @ ..] if tables.contains(id) => {
                insert_pairs(id, rows)?
            }
            ["CREATE", "HYBRID", "TABLE", id, "LIKE", source]
                if *source == base && index.is_none() && tables.insert(script_identifier(id)?) =>
            {
                format!("CREATE TABLE \"{id}\" {schema}")
            }
            ["CREATE", "HYBRID", "TABLE", id, columns @ ..]
                if columns
                    == [
                        "(", key, "INT", "PRIMARY", "KEY", ",", value, "INT", ")", "AS", "SELECT",
                        key, ",", value, "FROM", base,
                    ]
                    && tables.insert(script_identifier(id)?) =>
            {
                format!(
                    "BEGIN TRANSACTION; CREATE TABLE \"{id}\" {schema}; INSERT INTO \"{id}\" SELECT \"{key}\", \"{value}\" FROM \"{base}\"; COMMIT"
                )
            }
            ["CREATE", "INDEX", name, "ON", id, "(", col, ")"]
                if *id == base && *col == value && index.is_none() =>
            {
                index = Some(script_identifier(name)?);
                format!("CREATE INDEX \"{name}\" ON \"{base}\" (\"{value}\")")
            }
            ["DROP", "INDEX", id, ".", name] if *id == base && index == Some(*name) => {
                index = None;
                format!("DROP INDEX \"{name}\"")
            }
            ["SELECT", k, ",", v, "FROM", id, "ORDER", "BY", order]
                if *k == key && *v == value && k == order && tables.contains(id) =>
            {
                read = true;
                format!("SELECT \"{key}\", \"{value}\" FROM \"{id}\" ORDER BY \"{key}\"")
            }
            _ => return None,
        };
        output.push(sql);
    }
    let notice = "Run in a fresh database with one writer. DuckDB enforces the primary key and builds indexes locally. Hybrid storage, row locking and background index builds are not reproduced.";
    (read && output.len() == count).then_some((output, vec![notice.to_owned()]))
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

/// The pipe exposes just the recorded fields of the named, downstream-only leaf.
fn downstream_status(step: &[&str], leaf: &str, suspended: bool) -> Option<String> {
    let [
        "SHOW",
        "DYNAMIC",
        "TABLES",
        "->>",
        "SELECT",
        "\"name\"",
        ",",
        "\"target_lag\"",
        ",",
        "\"refresh_mode\"",
        ",",
        "\"scheduling_state\"",
        "FROM",
        "$1",
        "WHERE",
        "\"name\"",
        "=",
        target,
    ] = step
    else {
        return None;
    };
    if *target != format!("'{leaf}'") {
        return None;
    }
    let state = if suspended { "SUSPENDED" } else { "ACTIVE" };
    Some(format!(
        "SELECT {target} AS \"name\", 'DOWNSTREAM' AS \"target_lag\", 'FULL' AS \"refresh_mode\", '{state}' AS \"scheduling_state\""
    ))
}

/// A constant false policy on an empty table can only change its references.
pub(crate) fn lifecycle_script(words: &[&str], count: usize) -> Option<(Vec<String>, Vec<String>)> {
    let mut steps = words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let [
        "CREATE",
        "TRANSIENT",
        "TABLE",
        db,
        ".",
        schema,
        ".",
        base,
        "(",
        key,
        "INT",
        ")",
        "COMMENT",
        "=",
        comment,
    ] = steps.next()?
    else {
        return None;
    };
    let path = [script_identifier(db)?, ".", script_identifier(schema)?, "."];
    let (base, key) = (script_identifier(base)?, script_identifier(key)?);
    if !script_comment(comment) {
        return None;
    }
    let mut output = vec![format!(
        "CREATE TABLE \"{base}\" (\"{key}\" DECIMAL(38,0)); COMMENT ON TABLE \"{base}\" IS {comment}"
    )];
    let mut definition = steps.next()?;
    if let Some(source) = definition.strip_prefix(&["SELECT", "COUNT", "(", "*", ")", "FROM"]) {
        if source.strip_prefix(&path)? != [base] {
            return None;
        }
        output.push(format!("SELECT COUNT(*) FROM \"{base}\""));
        definition = steps.next()?;
    }
    let [
        policy,
        "AS",
        "(",
        arg,
        "INT",
        ")",
        "RETURNS",
        "BOOLEAN",
        "->",
        "FALSE",
        "COMMENT",
        "=",
        description,
    ] = definition
        .strip_prefix(&["CREATE", "STORAGE", "LIFECYCLE", "POLICY"])?
        .strip_prefix(&path)?
    else {
        return None;
    };
    let policy = script_identifier(policy)?;
    if policy == base || script_identifier(arg)? != key || !script_comment(description) {
        return None;
    }
    output.push(format!(
        "CREATE TEMP TABLE \"{policy}\" (\"REF_ENTITY_NAME\" VARCHAR, \"POLICY_NAME\" VARCHAR)"
    ));
    let (mut leaf, mut bound, mut observed) = (None, None, false);
    for step in steps {
        let next = match step {
            ["CREATE", "TRANSIENT", "DYNAMIC", "TABLE", rest @ ..] if leaf.is_none() => {
                let [
                    id,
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
                    "COMMENT",
                    "=",
                    text,
                    "AS",
                    "SELECT",
                    column,
                    "FROM",
                    source @ ..,
                ] = rest.strip_prefix(&path)?
                else {
                    return None;
                };
                script_identifier(warehouse)?;
                let id = script_identifier(id)?;
                if [base, policy].contains(&id)
                    || !script_comment(text)
                    || *column != key
                    || source.strip_prefix(&path)? != [base]
                {
                    return None;
                }
                leaf = Some(id);
                format!(
                    "CREATE TABLE \"{id}\" AS SELECT \"{key}\" FROM \"{base}\"; COMMENT ON TABLE \"{id}\" IS {text}"
                )
            }
            [
                "SELECT",
                "REF_ENTITY_NAME",
                ",",
                "POLICY_NAME",
                "FROM",
                "TABLE",
                "(",
                catalog,
                ".",
                "INFORMATION_SCHEMA",
                ".",
                "POLICY_REFERENCES",
                "(",
                "POLICY_NAME",
                "=>",
                requested,
                ")",
                ")",
            ] if catalog == db && *requested == format!("'{db}.{schema}.{policy}'") => {
                observed |= bound.is_some();
                format!("SELECT \"REF_ENTITY_NAME\", \"POLICY_NAME\" FROM \"{policy}\"")
            }
            _ => {
                let (target, rest) = match step {
                    ["ALTER", "TABLE", rest @ ..] => (base, rest),
                    ["ALTER", "DYNAMIC", "TABLE", rest @ ..] => (leaf?, rest),
                    _ => return None,
                };
                match rest.strip_prefix(&path)?.strip_prefix(&[target])? {
                    ["ADD", "STORAGE", "LIFECYCLE", "POLICY", tail @ ..]
                        if bound.is_none()
                            && tail.strip_prefix(&path)? == [policy, "ON", "(", key, ")"] =>
                    {
                        bound = Some(target);
                        format!("INSERT INTO \"{policy}\" VALUES ('{target}', '{policy}')")
                    }
                    ["DROP", "STORAGE", "LIFECYCLE", "POLICY"] if bound == Some(target) => {
                        bound = None;
                        format!("DELETE FROM \"{policy}\"")
                    }
                    _ => return None,
                }
            }
        };
        output.push(next);
    }
    if !observed || output.len() != count {
        return None;
    }
    let notice = format!(
        "Run in a fresh DuckDB session. The {db}.{schema} objects use local names. \
         The temporary table {policy} tracks references only; no rows expire or refresh automatically."
    );
    Some((output, vec![notice]))
}

fn base_columns<'a>(statement: &[&'a str]) -> Option<(&'a str, &'a str, &'a str)> {
    let [
        "CREATE",
        "TRANSIENT",
        "TABLE",
        base,
        "(",
        key,
        "INT",
        ",",
        value,
        "INT",
        ")",
    ] = statement
    else {
        return None;
    };
    (key != value).then_some((
        script_identifier(base)?,
        script_identifier(key)?,
        script_identifier(value)?,
    ))
}

pub(crate) fn dynamic_script(words: &[&str], count: usize) -> Option<Vec<String>> {
    let mut statements = words
        .strip_suffix(&[";"])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let (base, key, value) = base_columns(statements.next()?)?;
    let mut output = vec![format!(
        "CREATE TABLE \"{base}\" (\"{key}\" DECIMAL(38,0), \"{value}\" DECIMAL(38,0))"
    )];
    let (mut query, mut leaf, mut copy) = (None, None, None);
    let (mut commented, mut column_comment) = (false, false);
    if statements.clone().count() + 1 != count {
        return None;
    }
    while let Some(statement) = statements.next() {
        let next = match statement {
            ["CREATE", "TAG", tag] => {
                let tag = script_identifier(tag)?;
                let id = leaf?;
                let [text] = statements
                    .next()?
                    .strip_prefix(&["ALTER", "DYNAMIC", "TABLE", id, "SET", "TAG", tag, "="])?
                else {
                    return None;
                };
                let [
                    "SELECT",
                    "SYSTEM$GET_TAG",
                    "(",
                    label,
                    ",",
                    target,
                    ",",
                    "'TABLE'",
                    ")",
                ] = statements.next()?
                else {
                    return None;
                };
                if !script_comment(text)
                    || *label != format!("'{tag}'")
                    || *target != format!("'{id}'")
                    || statements.next().is_some()
                {
                    return None;
                }
                format!("SELECT {text} AS tag_value")
            }
            ["SHOW", ..] => downstream_status(statement, leaf?, false)?,
            ["DESC", "DYNAMIC", "TABLE", id, pipe @ ..] if Some(*id) == leaf => {
                describe_numbers(id, pipe)?
            }
            ["INSERT", "INTO", table, "VALUES", rows @ ..] if *table == base => {
                insert_pairs(base, rows)?
            }
            [
                "CREATE",
                "TRANSIENT",
                "DYNAMIC",
                "TABLE",
                id,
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
                "AS",
                "SELECT",
                k,
                ",",
                v,
                "+",
                offset,
                "AS",
                alias,
                "FROM",
                table,
            ] if query.is_none()
                && *id != base
                && *k == key
                && *v == value
                && v == alias
                && *table == base =>
            {
                script_identifier(warehouse)?;
                leaf = Some(script_identifier(id)?);
                let select = format!(
                    "SELECT \"{key}\", \"{value}\" + {} AS \"{value}\" FROM \"{base}\"",
                    script_integer(offset)?
                );
                let create = format!("CREATE TABLE \"{id}\" AS {select}");
                query = Some(select);
                create
            }
            ["SELECT", k, ",", v, "FROM", id, "ORDER", "BY", order]
                if *k == key && *v == value && k == order && [leaf, copy].contains(&Some(*id)) =>
            {
                format!("SELECT \"{key}\", \"{value}\" FROM \"{id}\" ORDER BY \"{key}\"")
            }
            [
                "CREATE",
                "TRANSIENT",
                "DYNAMIC",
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
            ] if !commented
                && !column_comment
                && copy.is_none()
                && Some(*source) == leaf
                && source != id
                && *id != base =>
            {
                script_identifier(warehouse)?;
                copy = Some(script_identifier(id)?);
                format!("CREATE TABLE \"{id}\" AS SELECT * FROM \"{source}\"")
            }
            ["ALTER", "DYNAMIC", "TABLE", id, action @ ..] if Some(*id) == leaf => match action {
                ["SWAP", "WITH", other]
                    if copy == Some(*other) && ![base, *id, *other].contains(&"_SQLBABEL_SWAP") =>
                {
                    std::mem::swap(&mut leaf, &mut copy);
                    format!(
                        "BEGIN TRANSACTION; ALTER TABLE \"{id}\" RENAME TO _sqlbabel_swap; ALTER TABLE \"{other}\" RENAME TO \"{id}\"; ALTER TABLE _sqlbabel_swap RENAME TO \"{other}\"; COMMIT"
                    )
                }
                ["SUSPEND"] => {
                    output.push(downstream_status(statements.next()?, id, true)?);
                    if statements.next()? != ["ALTER", "DYNAMIC", "TABLE", *id, "RESUME"] {
                        return None;
                    }
                    downstream_status(statements.next()?, id, false)?
                }
                ["SET", "TARGET_LAG", "=", "DOWNSTREAM"] => {
                    downstream_status(statements.next()?, id, false)?
                }
                ["REFRESH"] => format!(
                    "BEGIN TRANSACTION; DELETE FROM \"{id}\"; INSERT INTO \"{id}\" {}; COMMIT",
                    query.as_ref()?
                ),
                ["RENAME", "TO", new] if new != id && *new != base && copy != Some(*new) => {
                    leaf = Some(script_identifier(new)?);
                    format!("ALTER TABLE \"{id}\" RENAME TO \"{new}\"")
                }
                ["SET", "COMMENT", "=", text] if script_comment(text) => {
                    commented = true;
                    format!("COMMENT ON TABLE \"{id}\" IS {text}")
                }
                ["UNSET", "COMMENT"] => {
                    commented = false;
                    format!("COMMENT ON TABLE \"{id}\" IS NULL")
                }
                ["ALTER", "COLUMN", col, "COMMENT", text]
                    if [key, value].contains(col) && script_comment(text) =>
                {
                    column_comment = true;
                    format!("COMMENT ON COLUMN \"{id}\".\"{col}\" IS {text}")
                }
                _ => return None,
            },
            ["DROP", "DYNAMIC", "TABLE", id] => {
                if Some(*id) == copy {
                    copy = None;
                } else if Some(*id) == leaf {
                    leaf = None;
                } else {
                    return None;
                }
                format!("DROP TABLE \"{id}\"")
            }
            _ => return None,
        };
        output.push(next);
    }
    query.map(|_| output)
}

//! Closed semantic views and directory-backed stage models.
use crate::analysis::_helpers::snowflake_conversion::{
    create_or_drop_namespace, literal_rows, script_comment, script_identifier, script_words,
    stage_name, stage_rows,
};
use crate::analysis::constants::{NUMBER_SIGNATURE, STAGE_SCHEMA, TERMINATOR, TEXT_SIGNATURE};
use crate::analysis::models::{SemanticView, StageCatalog, StageFile};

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
                            .contains_key(target.strip_prefix(&format!("{db}."))?) =>
                {
                    ()
                }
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
pub(crate) fn named_rows(catalog: &StageCatalog, source: &str, statement: &str) -> Option<String> {
    let (stage, relative) = source.strip_prefix('@')?.split_once('/')?;
    let name = stage_name(stage)?;
    let StageFile::Named(path) = catalog.stages.get(&name)? else {
        return None;
    };
    if relative.contains('/') || !statement.ends_with(&format!("/{path}")) {
        return None;
    }
    Some(stage_rows(&name, false))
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
    if !catalog.directories.contains(&from)
        || catalog.stages.get(&from)? != &StageFile::Written
        || catalog.stages.get(&to)? != &StageFile::Empty
    {
        return None;
    }
    catalog
        .stages
        .insert(to.clone(), StageFile::Named(path.to_owned()));
    let copy = format!(
        "INSERT INTO {STAGE_SCHEMA}.{to} (path, content) SELECT '{path}', content FROM {STAGE_SCHEMA}.{from}"
    );
    Some((catalog, copy))
}

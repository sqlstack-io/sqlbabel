//! Bind an ordered read to a closed, single-column in-memory catalogue.

use std::collections::BTreeMap;

type Table<'a> = (&'a str, &'a str, Vec<i32>);
type Schemas<'a> = BTreeMap<&'a str, Option<Table<'a>>>;
type Databases<'a> = BTreeMap<&'a str, Schemas<'a>>;

fn identifier(text: &str) -> Option<&str> {
    let name = text.strip_prefix('"')?.strip_suffix('"')?;
    (!name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_'))
    .then_some(text)
}

fn schema<'a>(mut dbs: Databases<'a>, step: &'a str) -> Option<Databases<'a>> {
    if let Some(db) = step.strip_prefix("ATTACH ':memory:' AS ") {
        if matches!(db, "\"MAIN\"" | "\"SYSTEM\"" | "\"TEMP\"" | "\"MEMORY\"") {
            return None;
        }
        return dbs
            .insert(identifier(db)?, Schemas::new())
            .is_none()
            .then_some(dbs);
    }
    if let Some(db) = step.strip_prefix("DETACH ") {
        dbs.remove(db)?;
    } else if let Some(copy) = step.strip_prefix("COPY FROM DATABASE ") {
        let (src, dst) = copy.split_once(" TO ")?;
        if src == dst || !dbs.get(dst)?.is_empty() {
            return None;
        }
        let snapshot = dbs.get(src)?.clone();
        *dbs.get_mut(dst)? = snapshot;
    } else if let Some(path) = step.strip_prefix("CREATE SCHEMA ") {
        let (db, name) = path.split_once('.')?;
        if matches!(
            name,
            "\"MAIN\"" | "\"INFORMATION_SCHEMA\"" | "\"PG_CATALOG\""
        ) || dbs.get_mut(db)?.insert(identifier(name)?, None).is_some()
        {
            return None;
        }
    } else {
        let path = step
            .strip_prefix("DROP SCHEMA ")?
            .strip_suffix(" CASCADE")?;
        let (db, name) = path.split_once('.')?;
        dbs.get_mut(db)?.remove(name)?;
    }
    Some(dbs)
}

fn table<'a>(mut dbs: Databases<'a>, step: &'a str) -> Option<Databases<'a>> {
    if let Some(insert) = step.strip_prefix("INSERT INTO ") {
        let (path, values) = insert.split_once(" VALUES ")?;
        let (parent, leaf) = path.rsplit_once('.')?;
        let (db, schema) = parent.split_once('.')?;
        let (name, _, rows) = dbs.get_mut(db)?.get_mut(schema)?.as_mut()?;
        if *name != leaf {
            return None;
        }
        for row in values.split(", ") {
            let text = row.strip_prefix('(')?.strip_suffix(')')?;
            let Ok(n) = text.parse::<i32>() else {
                return None;
            };
            if n.to_string() != text {
                return None;
            }
            rows.push(n);
        }
        return Some(dbs);
    }
    let (path, body) = step.strip_prefix("CREATE TABLE ")?.split_once(' ')?;
    let (parent, name) = path.rsplit_once('.')?;
    identifier(name)?;
    let (db, schema) = parent.split_once('.')?;
    let (column, rows) = if let Some(source) = body.strip_prefix("AS SELECT * FROM ") {
        let (parent, leaf) = source.rsplit_once('.')?;
        let (src_db, src_schema) = parent.split_once('.')?;
        let (name, column, rows) = dbs.get(src_db)?.get(src_schema)?.as_ref()?;
        if *name != leaf {
            return None;
        }
        (*column, rows.clone())
    } else {
        let column = body.strip_prefix('(')?.strip_suffix(" DECIMAL(38,0))")?;
        (identifier(column)?, Vec::new())
    };
    dbs.get_mut(db)?
        .get_mut(schema)?
        .replace((name, column, rows))
        .is_none()
        .then_some(dbs)
}

/// Only setup statements may create objects. The consumer reads the final snapshot.
pub(crate) fn snapshot_query(setup: &str, sql: &str) -> Option<String> {
    const MAX_STEPS: usize = 32;
    const MAX_ROWS: usize = 128;
    const MAX_BYTES: usize = 16384;
    if setup.len() > MAX_BYTES {
        return None;
    }
    let mut dbs = Databases::new();
    for (index, step) in setup.split(';').enumerate() {
        if index >= MAX_STEPS {
            return None;
        }
        let step = step.trim();
        dbs = if step.starts_with("CREATE TABLE ") || step.starts_with("INSERT INTO ") {
            table(dbs, step)?
        } else {
            schema(dbs, step)?
        };
    }
    let (_, rest) = sql.split_once(" FROM ")?;
    let (path, _) = rest.split_once(" ORDER BY ")?;
    let (db, schema) = path.rsplit_once('.')?.0.split_once('.')?;
    let (name, column, rows) = dbs.get(db)?.get(schema)?.as_ref()?;
    if sql != format!("SELECT {column} FROM {db}.{schema}.{name} ORDER BY {column}")
        || rows.is_empty()
        || rows.len() > MAX_ROWS
    {
        return None;
    }
    let input = rows
        .iter()
        .map(|n| format!("SELECT {n}::DECIMAL(38,0) AS {column}"))
        .collect::<Vec<_>>()
        .join(" UNION ALL ");
    Some(format!(
        "WITH snapshot_rows AS ({input}) SELECT {column} FROM snapshot_rows ORDER BY {column}"
    ))
}

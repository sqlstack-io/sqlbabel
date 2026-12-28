//! Resolve a closed catalogue read without executing any setup SQL.

use std::collections::BTreeSet;

use regex::Regex;
use sqlbabel_blocks::steps::constants::{
    CATALOGUE_DATABASE, CATALOGUE_MACRO, CATALOGUE_SEQUENCE, CATALOGUE_STAGE, CATALOGUE_TABLE,
    CATALOGUE_TYPE, CATALOGUE_VARIABLE,
};

use crate::duckdb::analysis::_helpers::relations::relation_query;

pub(in crate::duckdb::analysis) const LOCAL: &str =
    "database_name = current_database() AND schema_name = current_schema()";
pub(super) const STAGE_GUARD: &str = "SELECT error('Stage scripts require a fresh database') WHERE EXISTS (SELECT 1 FROM duckdb_databases() WHERE lower(database_name) = '_sqlbabel')";
const TAG_COLUMNS: &str = "(object_name VARCHAR PRIMARY KEY, tag_value VARCHAR)";
const NULL_TEXT: &str = "NULL::VARCHAR";
const SCHEMA_READ: &str = r#"SELECT CURRENT_SCHEMA() AS "CURRENT_SCHEMA()""#;

pub(super) fn fields<'a, const N: usize>(text: &'a str, pattern: &str) -> Option<[&'a str; N]> {
    let Ok(re) = Regex::new(&format!(r"\A{pattern}\z")) else {
        return None;
    };
    let captures = re.captures(text)?;
    let mut values = [""; N];
    for (i, value) in values.iter_mut().enumerate() {
        *value = captures.get(i + 1)?.as_str();
    }
    Some(values)
}

pub(super) fn constant(sql: &str) -> Option<String> {
    let literal = r#"'[A-Za-z0-9_ ,()+.-]*'"#;
    let alias = r#"(?:"[a-zA-Z_]+"|[a-zA-Z_]+)"#;
    let item = format!("{literal} AS {alias}");
    let pair = format!(r"\({literal}, {literal}\)");
    fields::<0>(
        sql,
        &format!(
            r"SELECT (?:{item}(?:, {item})*|\* FROM \(VALUES {pair}(?:, {pair})*\) AS [a-z]+\({alias}, {alias}\) ORDER BY (?:1|{alias}))"
        ),
    )?;
    Some(sql.to_owned())
}

pub(super) fn comment<'a>(steps: &[&'a str], object: &str) -> Option<Option<&'a str>> {
    let mut value = None;
    for step in steps {
        let text = step.strip_prefix(&format!("COMMENT ON {object} IS "))?;
        value = match text {
            "NULL" => None,
            _ => Some(fields::<1>(text, "('[A-Za-z0-9_ .-]*')")?[0]),
        };
    }
    Some(value)
}

pub(super) fn tag(steps: &[&str], table: &str, sql: &str) -> Option<String> {
    let [create, insert, rest @ ..] = steps else {
        return None;
    };
    let (kind, scalar) = if table.starts_with("_sqlbabel_tag_") {
        ("TEMP ", false)
    } else {
        ("", true)
    };
    if *create != format!("CREATE {kind}TABLE {table} {TAG_COLUMNS}") {
        return None;
    }
    let values = insert.strip_prefix(&format!("INSERT INTO {table} VALUES "))?;
    let [object, value] = fields(values, r"\(('[A-Za-z0-9_.]+'), ('[A-Za-z0-9_ .-]+')\)")?;
    let filter = format!("FROM {table} WHERE object_name = {object}");
    let projection = if scalar {
        format!("(SELECT tag_value {filter}) AS \"TAG_VALUE\"")
    } else {
        format!("tag_value AS \"TAG_VALUE\" {filter}")
    };
    if sql != format!("SELECT {projection}") {
        return None;
    }
    let result = match rest {
        [] => value,
        [delete] if scalar && *delete == format!("DELETE {filter}") => NULL_TEXT,
        _ => return None,
    };
    Some(format!("SELECT {result} AS \"TAG_VALUE\""))
}

fn database(steps: &[&str], sql: &str) -> Option<String> {
    let [attach, schema, rest @ ..] = steps else {
        return None;
    };
    let [db] = fields(attach, r#"ATTACH ':memory:' AS ("[A-Z_]+")"#)?;
    let [name] = fields(
        schema.strip_prefix(&format!("CREATE SCHEMA {db}."))?,
        r#"("[A-Z_]+")"#,
    )?;
    if matches!(db, "\"MAIN\"" | "\"SYSTEM\"" | "\"MEMORY\"" | "\"TEMP\"")
        || matches!(
            name,
            "\"MAIN\"" | "\"PG_CATALOG\"" | "\"INFORMATION_SCHEMA\""
        )
    {
        return None;
    }
    let (rest, second) = if let [extra, tail @ ..] = rest
        && let Some(other) = extra.strip_prefix(&format!("CREATE SCHEMA {db}."))
    {
        fields::<0>(other, r#""[A-Z_]+""#)?;
        if other == name
            || matches!(
                other,
                "\"MAIN\"" | "\"PG_CATALOG\"" | "\"INFORMATION_SCHEMA\""
            )
        {
            return None;
        }
        (tail, Some(other))
    } else {
        (rest, None)
    };
    if sql == SCHEMA_READ {
        let mut current = None;
        for step in rest {
            let selected = step.strip_prefix(&format!("USE {db}."))?;
            if selected != name && Some(selected) != second {
                return None;
            }
            current = Some(selected.trim_matches('"'));
        }
        return Some(format!(r#"SELECT '{}' AS "CURRENT_SCHEMA()""#, current?));
    }
    let path = rest
        .first()?
        .strip_prefix("CREATE TABLE ")?
        .split_once(' ')?
        .0;
    fields::<0>(path.strip_prefix(&format!("{db}.{name}."))?, r#""[A-Z_]+""#)?;
    tag(rest, path, sql)
}

fn variable_read(steps: &[&str], sql: &str) -> Option<String> {
    let mut names: BTreeSet<&str> = BTreeSet::new();
    for step in steps {
        if let Some(name) = step.strip_prefix("RESET VARIABLE ") {
            if !names.remove(name) {
                return None;
            }
            continue;
        }
        let (name, value) = step.strip_prefix("SET VARIABLE ")?.split_once(" = ")?;
        fields::<0>(name, r#""[A-Z_]+""#)?;
        names.insert(name);
        if let Some(text) = value.strip_prefix("'SELECT ") {
            fields::<0>(text, r"[0-9]{1,8}'")?;
        } else {
            let [magnitude, digits] = fields(value, r"CAST\(-?([0-9]+) AS DECIMAL\(([1-9]),0\)\)")?;
            if magnitude.len() > usize::from(digits.as_bytes()[0] - b'0') {
                return None;
            }
        }
    }
    let item = r#"(?:\(-CAST\([0-9]+ AS DECIMAL\([1-9],0\)\)\)|CAST\((?:NULL AS VARCHAR|[0-9]+ AS DECIMAL\([1-9],0\))\)) AS "[A-Z_0-9]+""#;
    fields::<0>(sql, &format!("SELECT {item}(?:, {item})*"))?;
    Some(sql.to_owned())
}

fn function(create: &str, steps: &[&str], sql: &str) -> Option<String> {
    let [name] = fields(
        create,
        r#"CREATE MACRO "([A-Z_]+)"\(x (?:DECIMAL\(38,0\)\) AS \(x \+ [0-9]{1,8}\)::DECIMAL\(38,0\)|DOUBLE\) AS x \* [0-9]{1,8})"#,
    )?;
    if let [table, insert, rest @ ..] = steps
        && table.starts_with("CREATE TEMP TABLE ")
    {
        let [path] = fields(
            table,
            r#"CREATE TEMP TABLE ("tag_[A-Z_]+") \(tag_value VARCHAR\)"#,
        )?;
        let [value] = fields(
            insert.strip_prefix(&format!("INSERT INTO {path} VALUES "))?,
            r"\(('[A-Za-z0-9_ .-]+')\)",
        )?;
        if sql != format!("SELECT (SELECT tag_value FROM {path}) AS \"TAG_VALUE\"") {
            return None;
        }
        let result = match rest {
            [] => value,
            [delete] if *delete == format!("DELETE FROM {path}") => NULL_TEXT,
            _ => return None,
        };
        return Some(format!("SELECT {result} AS \"TAG_VALUE\""));
    }
    if matches!(name, "CURRENT_DATABASE" | "CURRENT_SCHEMA") {
        return None;
    }
    let note = comment(steps, &format!("MACRO \"{name}\""))?.unwrap_or("'user-defined function'");
    for language in ["SQL", "JAVASCRIPT"] {
        let suffix = format!("'{language}' AS \"language\"");
        if sql
            == format!(
                "SELECT function_name AS \"name\", coalesce(comment, 'user-defined function') AS \"description\", {suffix} FROM duckdb_functions() WHERE {LOCAL} AND function_type = 'macro' AND function_name = '{name}'"
            )
        {
            return Some(format!(
                "SELECT '{name}' AS \"name\", {note} AS \"description\", {suffix}"
            ));
        }
    }
    constant(sql)
}

fn stage(steps: &[&str], sql: &str) -> Option<String> {
    let ["CREATE SCHEMA _sqlbabel", body @ ..] = steps else {
        return None;
    };
    if let [
        "CREATE TABLE _sqlbabel.file_formats (file_format_name VARCHAR PRIMARY KEY, file_format_type VARCHAR, field_delimiter VARCHAR, skip_header DECIMAL(38,0), comment VARCHAR)",
        "BEGIN TRANSACTION",
        insert,
        "COMMIT",
    ] = body
    {
        let [name, kind, delimiter] = fields(
            insert,
            r"INSERT INTO _sqlbabel\.file_formats VALUES \(('[A-Z_]+'), ('[A-Z]+'), (NULL|'[,|]'), (?:0|NULL), NULL\)",
        )?;
        let filter = format!("FROM _sqlbabel.file_formats WHERE file_format_name = {name}");
        if sql
            == format!("SELECT file_format_name AS \"name\", file_format_type AS \"type\" {filter}")
        {
            return Some(format!("SELECT {name} AS \"name\", {kind} AS \"type\""));
        }
        if sql
            == format!(
                "SELECT 'FIELD_DELIMITER' AS \"property\", field_delimiter AS \"property_value\" {filter} UNION ALL SELECT 'TYPE', file_format_type {filter} ORDER BY 1"
            )
        {
            return Some(format!(
                "SELECT * FROM (VALUES ('FIELD_DELIMITER', {delimiter}::VARCHAR), ('TYPE', {kind})) AS details(\"property\", \"property_value\") ORDER BY 1"
            ));
        }
        return None;
    }
    let (create, tail) = match body {
        ["BEGIN TRANSACTION", create, first, "COMMIT", rest @ ..] => {
            (*create, [&[*first][..], rest].concat())
        }
        [create, rest @ ..] => (*create, rest.to_vec()),
        _ => return None,
    };
    let [name] = fields(
        create,
        r"CREATE TABLE _sqlbabel\.stage_([a-z_]+) \(path VARCHAR PRIMARY KEY, content BLOB NOT NULL, written_at TIMESTAMPTZ DEFAULT current_timestamp\)",
    )?;
    if sql
        == format!("SELECT '{name}/' || path AS FILE_NAME FROM _sqlbabel.stage_{name} ORDER BY 1")
    {
        let mut paths: BTreeSet<String> = BTreeSet::new();
        for transaction in tail.chunks(3) {
            let ["BEGIN TRANSACTION", insert, "COMMIT"] = transaction else {
                return None;
            };
            let [path] = fields(
                insert.strip_prefix(&format!("INSERT INTO _sqlbabel.stage_{name} "))?,
                r"\(path, content\) VALUES \('([a-zA-Z0-9_.-]+)', encode\('[0-9,-]+' \|\| chr\(10\)\)\)",
            )?;
            if !paths.insert(format!("('{name}/{path}')")) {
                return None;
            }
        }
        if !paths.is_empty() {
            let rows = paths.into_iter().collect::<Vec<_>>().join(", ");
            return Some(format!(
                "SELECT * FROM (VALUES {rows}) AS files(FILE_NAME) ORDER BY FILE_NAME"
            ));
        }
    }
    if let Some(table) = tail.first().and_then(|s| s.strip_prefix("CREATE TABLE ")) {
        let [path] = fields(table, r"(_sqlbabel\.tag_[A-Z_]+) .+")?;
        return tag(&tail, path, sql);
    }
    let note = comment(&tail, &format!("TABLE _sqlbabel.stage_{name}"))?.unwrap_or("''");
    if sql
        == format!(
            "SELECT upper(substr(table_name, 7)) AS \"name\", 'INTERNAL' AS \"type\", coalesce(comment, '') AS \"comment\" FROM duckdb_tables() WHERE database_name = current_database() AND schema_name = '_sqlbabel' AND table_name = 'stage_{name}'"
        )
    {
        return Some(format!(
            "SELECT '{}' AS \"name\", 'INTERNAL' AS \"type\", {note} AS \"comment\"",
            name.to_ascii_uppercase()
        ));
    }
    constant(sql)
}

pub(crate) fn catalogue_query(setup: &str, sql: &str) -> Option<(&'static str, String)> {
    const MAX_BYTES: usize = 16384;
    if setup.len() > MAX_BYTES || sql.len() > MAX_BYTES || !sql.starts_with("SELECT ") {
        return None;
    }
    let steps = setup.split(';').map(str::trim_ascii).collect::<Vec<_>>();
    const MAX_STEPS: usize = 32;
    if steps.len() > MAX_STEPS {
        return None;
    }
    let (first, rest) = steps.split_first()?;
    if first.starts_with("CREATE TABLE ") {
        return Some((CATALOGUE_TABLE, relation_query(&steps, sql)?));
    }
    if first.starts_with("CREATE MACRO ") {
        return Some((CATALOGUE_MACRO, function(first, rest, sql)?));
    }
    if first.starts_with("ATTACH ") {
        return Some((CATALOGUE_DATABASE, database(&steps, sql)?));
    }
    if first.starts_with("SET VARIABLE ") {
        return Some((CATALOGUE_VARIABLE, variable_read(&steps, sql)?));
    }
    if *first == STAGE_GUARD {
        return Some((CATALOGUE_STAGE, stage(rest, sql)?));
    }
    if first.starts_with("CREATE TYPE ") {
        let [name] = fields(first, r#"CREATE TYPE "([A-Z_]+_TYPE)" AS DECIMAL\(10,0\)"#)?;
        if sql
            != format!(
                "SELECT count(*)::DECIMAL(18,0) AS N, max(comment) AS NOTE FROM duckdb_types() WHERE {LOCAL} AND NOT internal AND type_name = '{name}'"
            )
        {
            return None;
        }
        let (count, note) = match rest {
            [drop] if *drop == format!("DROP TYPE \"{name}\"") => (0, NULL_TEXT),
            _ => (
                1,
                comment(rest, &format!("TYPE \"{name}\""))?.unwrap_or(NULL_TEXT),
            ),
        };
        return Some((
            CATALOGUE_TYPE,
            format!("SELECT {count}::DECIMAL(18,0) AS N, {note} AS NOTE"),
        ));
    }
    if rest.is_empty() && first.starts_with("CREATE SEQUENCE ") {
        let [name, start, increment] = fields(
            first,
            r#"CREATE SEQUENCE "([A-Z_]+)" START ([1-9][0-9]{0,7}) INCREMENT ([1-9][0-9]{0,7})"#,
        )?;
        if sql
            == format!(
                "SELECT sequence_name AS \"name\", start_value::DECIMAL(38,0) AS \"next_value\", increment_by::DECIMAL(38,0) AS \"interval\", 'Y' AS \"ordered\" FROM duckdb_sequences() WHERE {LOCAL} AND sequence_name = '{name}'"
            )
        {
            return Some((
                CATALOGUE_SEQUENCE,
                format!(
                    "SELECT '{name}' AS \"name\", {start}::DECIMAL(38,0) AS \"next_value\", {increment}::DECIMAL(38,0) AS \"interval\", 'Y' AS \"ordered\""
                ),
            ));
        }
    }
    None
}

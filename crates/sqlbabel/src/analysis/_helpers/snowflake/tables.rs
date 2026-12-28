//! Local table state, metadata and downstream snapshots in closed scripts.
use crate::analysis::_helpers::snowflake::constraints::declared_keys_setup;
use crate::analysis::_helpers::snowflake::conversion::{
    literal_rows, script_comment, script_identifier, script_integer,
};
use crate::analysis::_helpers::snowflake::objects::tag_alias;
use crate::analysis::constants::{NUMBER_SIGNATURE, STAGE_SCHEMA, TERMINATOR};
use crate::analysis::models::TemplateColumn;
use sqlbabel_convert::duckdb::analysis::models::RelationRead;

/// A supplied template defines columns, never initial rows or a file binding.
pub(crate) fn template_script(words: &[&str]) -> Option<Vec<String>> {
    let mut steps = words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let ["CREATE", "TABLE", table, "USING", "TEMPLATE", literal] = steps.next()? else {
        return None;
    };
    let table = script_identifier(table)?;
    let json = literal.strip_prefix('\'')?.strip_suffix('\'')?;
    if json.contains(['\\', '\'']) || json.matches('[').count() != 1 {
        return None;
    }
    let Ok(columns) = serde_json::from_str::<[TemplateColumn; 2]>(json) else {
        return None;
    };
    let [first, second] = &columns;
    let key = first.column_name.as_str();
    let value = second.column_name.as_str();
    if key == value
        || columns.iter().any(|c| {
            !matches!(c.data_type.as_str(), "NUMBER(38, 0)" | "NUMBER(38,0)")
                || c.column_name != c.column_name.to_ascii_uppercase()
                || script_identifier(&c.column_name).is_none()
        })
    {
        return None;
    }
    let rows = steps
        .next()?
        .strip_prefix(&["INSERT", "INTO", table, "VALUES"])?;
    let values = literal_rows(rows, &[NUMBER_SIGNATURE, NUMBER_SIGNATURE])?;
    if steps.next()?
        != [
            "SELECT", key, ",", value, "FROM", table, "ORDER", "BY", key, ",", value,
        ]
        || steps.next().is_some()
    {
        return None;
    }
    let fields = columns
        .iter()
        .map(|c| {
            format!(
                "\"{}\" DECIMAL(38,0){}",
                c.column_name,
                if c.nullable { "" } else { " NOT NULL" }
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(vec![
        format!("CREATE TABLE \"{table}\" ({fields})"),
        format!("INSERT INTO \"{table}\" VALUES {values}"),
        format!("SELECT \"{key}\", \"{value}\" FROM \"{table}\" ORDER BY 1, 2"),
    ])
}

fn snapshot_metadata(step: &[&str], name: &str) -> Option<String> {
    let fields =
        step.strip_prefix(&["SHOW", "DYNAMIC", "TABLES", "IN", "SCHEMA", "->>", "SELECT"])?;
    let [columns @ .., "FROM", "$1", "WHERE", "\"name\"", "=", target] = fields else {
        return None;
    };
    if *target != format!("'{name}'") {
        return None;
    }
    let projection = match columns {
        ["\"name\"", ",", "\"comment\""] => "table_name AS \"name\", comment AS \"comment\"",
        ["COUNT", "(", "*", ")", "AS", "N"] => "count(*)::DECIMAL(18,0) AS N",
        _ => return None,
    };
    Some(format!(
        "SELECT {projection} FROM duckdb_tables() WHERE database_name = current_database() AND schema_name = current_schema() AND table_name = {target}"
    ))
}

/// The pipe exposes just the recorded fields of the named, downstream-only leaf.
fn downstream_status(step: &[&str], leaf: &str) -> Option<String> {
    let rest = step.strip_prefix(&["SHOW", "DYNAMIC", "TABLES"])?;
    let [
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
    ] = rest.strip_prefix(&["IN", "SCHEMA"]).unwrap_or(rest)
    else {
        return None;
    };
    if *target != format!("'{leaf}'") {
        return None;
    }
    Some(format!(
        "SELECT t.table_name AS \"name\", d.target_lag, d.refresh_mode, d.scheduling_state FROM duckdb_tables() AS t JOIN {STAGE_SCHEMA}.dynamic_tables AS d ON t.table_name = d.name WHERE t.database_name = current_database() AND t.schema_name = current_schema() AND t.table_name = {target}"
    ))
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

fn downstream_definition<'a>(
    step: &[&'a str],
    base: &str,
    key: &str,
    value: &str,
) -> Option<(&'a str, String, bool)> {
    let (id, options) = match step {
        ["CREATE", "TRANSIENT", "DYNAMIC", "TABLE", id, options @ ..] => (id, options),
        [
            "CREATE",
            "OR",
            "ALTER",
            "TRANSIENT",
            "DYNAMIC",
            "TABLE",
            id,
            rest @ ..,
        ] => (
            id,
            rest.strip_prefix(&["(", key, "INT", ",", value, "INT", ")"])?,
        ),
        _ => return None,
    };
    let [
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
        rest @ ..,
    ] = options
    else {
        return None;
    };
    script_identifier(warehouse)?;
    let retained = rest.strip_prefix(&["DATA_RETENTION_TIME_IN_DAYS", "=", "1"]);
    let select = local_projection(retained.unwrap_or(rest), id, base, (key, value))?;
    Some((script_identifier(id)?, select, retained.is_some()))
}

fn local_projection(
    words: &[&str],
    id: &str,
    base: &str,
    (key, value): (&str, &str),
) -> Option<String> {
    let [offset, "AS", alias, "FROM", table] =
        words.strip_prefix(&["AS", "SELECT", key, ",", value, "+"])?
    else {
        return None;
    };
    if id == base || *table != base || *alias != value {
        return None;
    }
    Some(format!(
        "SELECT \"{key}\", \"{value}\" + {} AS \"{value}\" FROM \"{base}\"",
        script_integer(offset)?
    ))
}

/// A local warehouse binding only supplies the execution resource, never a data value.
fn bind_warehouse<'a>(words: &[&'a str]) -> Option<Vec<&'a str>> {
    let mut bound: Vec<&str> = Vec::new();
    let mut warehouse = None;
    let mut used = false;
    for step in words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR)
    {
        if let ["SET", variable, "=", "CURRENT_WAREHOUSE", "(", ")"] = step {
            if warehouse.is_some() || bound.is_empty() {
                return None;
            }
            warehouse = Some(script_identifier(variable)?);
            continue;
        }
        if step.starts_with(&["CREATE", "TRANSIENT", "DYNAMIC", "TABLE"])
            || step.starts_with(&["CREATE", "OR", "ALTER", "TRANSIENT", "DYNAMIC", "TABLE"])
        {
            let variable = warehouse?;
            let pos = step
                .windows(4)
                .position(|w| w == ["WAREHOUSE", "=", "$", variable])?;
            bound.extend_from_slice(&step[..pos + 2]);
            bound.extend_from_slice(&step[pos + 3..]);
            used = true;
        } else {
            bound.extend_from_slice(step);
        }
        bound.push(TERMINATOR);
    }
    used.then_some(bound)
}

fn downstream_create(id: &str, select: &str, status: bool) -> String {
    let mut create = format!("CREATE TABLE \"{id}\" AS {select}");
    if status {
        create.push_str(&format!(
            "; CREATE SCHEMA {STAGE_SCHEMA}; CREATE TABLE {STAGE_SCHEMA}.dynamic_tables (name VARCHAR PRIMARY KEY, target_lag VARCHAR, refresh_mode VARCHAR, scheduling_state VARCHAR); INSERT INTO {STAGE_SCHEMA}.dynamic_tables VALUES ('{id}', 'DOWNSTREAM', 'FULL', 'ACTIVE')"
        ));
    }
    create
}

fn downstream_suspend<'a>(
    id: &str,
    mut statements: impl Iterator<Item = &'a [&'a str]>,
) -> Option<Vec<String>> {
    let mut output: Vec<String> = Vec::new();
    output.push(format!("UPDATE {STAGE_SCHEMA}.dynamic_tables SET scheduling_state = 'SUSPENDED' WHERE name = '{id}'"));
    output.push(downstream_status(statements.next()?, id)?);
    if let Some(resume) = statements.next() {
        if resume != ["ALTER", "DYNAMIC", "TABLE", id, "RESUME"] {
            return None;
        }
        output.push(format!("UPDATE {STAGE_SCHEMA}.dynamic_tables SET scheduling_state = 'ACTIVE' WHERE name = '{id}'"));
        output.push(downstream_status(statements.next()?, id)?);
    }
    Some(output)
}

pub(crate) fn dynamic_script(words: &[&str], count: usize) -> Option<Vec<String>> {
    let bound;
    let (words, count) = if words.contains(&"CURRENT_WAREHOUSE") {
        bound = bind_warehouse(words)?;
        (bound.as_slice(), count.checked_sub(1)?)
    } else {
        (words, count)
    };
    let mut statements = words
        .strip_suffix(&[";"])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let (base, key, value) = base_columns(statements.next()?)?;
    let status = words.contains(&"\"scheduling_state\"");
    let mut output = vec![format!(
        "CREATE TABLE \"{base}\" (\"{key}\" DECIMAL(38,0), \"{value}\" DECIMAL(38,0))"
    )];
    let (mut query, mut leaf, mut copy) = (None, None, None);
    let mut retained = false;
    let (mut commented, mut column_comment) = (false, false);
    if statements.clone().count() + 1 != count {
        return None;
    }
    while let Some(statement) = statements.next() {
        let next = match statement {
            ["CREATE", "TAG", tag] => snapshot_tag(leaf?, tag, &mut statements)?,
            ["SHOW", ..] => downstream_status(statement, leaf?)
                .or_else(|| snapshot_metadata(statement, leaf?))?,
            ["DESC", "DYNAMIC", "TABLE", id, pipe @ ..] if Some(*id) == leaf => {
                describe_numbers(id, pipe)?
            }
            ["INSERT", "INTO", table, "VALUES", rows @ ..] if *table == base => {
                insert_pairs(base, rows)?
            }
            ["CREATE", "MATERIALIZED", "VIEW", view, projection @ ..] if query.is_none() => {
                let view = script_identifier(view)?;
                let select = local_projection(projection, view, base, (key, value))?;
                if statements.next()?
                    != ["SELECT", key, ",", value, "FROM", view, "ORDER", "BY", key]
                    || statements.next().is_some()
                {
                    return None;
                }
                output.push(format!("CREATE VIEW \"{view}\" AS {select}"));
                output.push(format!(
                    "SELECT \"{key}\", \"{value}\" FROM \"{view}\" ORDER BY \"{key}\""
                ));
                return Some(output);
            }
            ["CREATE", ..] if query.is_none() => {
                let (id, select, retention) = downstream_definition(statement, base, key, value)?;
                leaf = Some(id);
                retained = retention;
                let create = downstream_create(id, &select, status);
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
                    if !status
                        && copy == Some(*other)
                        && ![base, *id, *other].contains(&"_SQLBABEL_SWAP") =>
                {
                    std::mem::swap(&mut leaf, &mut copy);
                    format!(
                        "BEGIN TRANSACTION; ALTER TABLE \"{id}\" RENAME TO _sqlbabel_swap; ALTER TABLE \"{other}\" RENAME TO \"{id}\"; ALTER TABLE _sqlbabel_swap RENAME TO \"{other}\"; COMMIT"
                    )
                }
                ["SUSPEND"] => {
                    output.extend(downstream_suspend(id, statements.by_ref())?);
                    continue;
                }
                ["SET", "TARGET_LAG", "=", "DOWNSTREAM"] => {
                    output.push(format!("UPDATE {STAGE_SCHEMA}.dynamic_tables SET target_lag = 'DOWNSTREAM' WHERE name = '{id}'"));
                    downstream_status(statements.next()?, id)?
                }
                ["REFRESH"] | ["UNSET", "INITIALIZATION_WAREHOUSE"] => {
                    if matches!(action, ["UNSET", _])
                        && statements.next()? != ["ALTER", "DYNAMIC", "TABLE", *id, "REFRESH"]
                    {
                        return None;
                    }
                    format!(
                        "BEGIN TRANSACTION; DELETE FROM \"{id}\"; INSERT INTO \"{id}\" {}; COMMIT",
                        query.as_ref()?
                    )
                }
                ["RENAME", "TO", new] if new != id && *new != base && copy != Some(*new) => {
                    leaf = Some(script_identifier(new)?);
                    let mut rename = format!("ALTER TABLE \"{id}\" RENAME TO \"{new}\"");
                    if status {
                        rename.push_str(&format!("; UPDATE {STAGE_SCHEMA}.dynamic_tables SET name = '{new}' WHERE name = '{id}'"));
                    }
                    rename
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
            ["DROP", "DYNAMIC", "TABLE", id]
                if retained
                    && Some(*id) == leaf
                    && statements.clone().next()
                        == Some(&["UNDROP", "DYNAMIC", "TABLE", *id][..]) =>
            {
                statements.next()?;
                if statements.next()?
                    != ["SELECT", key, ",", value, "FROM", *id, "ORDER", "BY", key]
                    || statements.next().is_some()
                {
                    return None;
                }
                format!("SELECT \"{key}\", \"{value}\" FROM \"{id}\" ORDER BY \"{key}\"")
            }
            ["DROP", "DYNAMIC", "TABLE", id] => {
                if Some(*id) == copy {
                    copy = None;
                } else if Some(*id) == leaf {
                    leaf = None;
                } else {
                    return None;
                }
                if let Some(read) = statements
                    .clone()
                    .next()
                    .and_then(|s| snapshot_metadata(s, id))
                {
                    statements.next()?;
                    output.push(format!("DROP TABLE \"{id}\""));
                    read
                } else {
                    format!("DROP TABLE \"{id}\"")
                }
            }
            _ => return None,
        };
        output.push(next);
    }
    query.map(|_| output)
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

fn relation_metadata(step: &[&str], table: &str, view: &str) -> Option<String> {
    Some(match step {
        [
            "SHOW",
            "TABLES",
            "IN",
            "SCHEMA",
            "->>",
            "SELECT",
            "\"name\"",
            ",",
            "\"rows\"",
            "FROM",
            "$1",
            "WHERE",
            "\"name\"",
            "=",
            id,
        ] if *id == format!("'{table}'") => RelationRead::Tables.duckdb(table, view),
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
        ] if *id == table => RelationRead::Columns.duckdb(table, view),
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
        ] if *id == table => RelationRead::PrimaryKeys.duckdb(table, view),
        [
            "SHOW",
            kind @ ("OBJECTS" | "VIEWS"),
            "IN",
            "SCHEMA",
            rest @ ..,
        ] if rest.starts_with(&["->>"]) => {
            relation_metadata(&[&["SHOW", *kind][..], rest].concat(), table, view)?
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
            RelationRead::Objects.duckdb(table, view)
        }
        [
            "SHOW",
            "VIEWS",
            "->>",
            "SELECT",
            "\"name\"",
            "FROM",
            "$1",
            "WHERE",
            "\"name\"",
            "=",
            id,
        ] if *id == format!("'{view}'") => RelationRead::Views.duckdb(table, view),
        _ => return None,
    })
}

/// Bind metadata and direct tags to the new table and its view in this script.
pub(crate) fn relation_script(words: &[&str], count: usize) -> Option<(Vec<String>, Vec<String>)> {
    let mut steps = words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let definition = steps.next()?.strip_prefix(&["CREATE"])?;
    let transient = definition.strip_prefix(&["TRANSIENT"]);
    let [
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
    ] = transient.unwrap_or(definition)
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
    if transient.is_none()
        && (count != output.len() + 1
            || !step.contains(&"->>")
            || step.starts_with(&["SHOW", "TABLES", "->>"]))
    {
        return None;
    }
    if step == ["SELECT", key, ",", value, "FROM", view, "ORDER", "BY", key] {
        output.push(format!(
            "SELECT {columns} FROM \"{view}\" ORDER BY \"{key}\""
        ));
        step = steps.next()?;
    }
    if step == ["ALTER", "TABLE", table, "UNSET", "DATA_METRIC_SCHEDULE"] {
        if steps.next()? != ["ALTER", "VIEW", view, "UNSET", "DATA_METRIC_SCHEDULE"]
            || steps.next()? != ["SELECT", key, ",", value, "FROM", view, "ORDER", "BY", key]
            || steps.next().is_some()
            || output.len() + 3 != count
        {
            return None;
        }
        output.push(format!(
            "SELECT {columns} FROM \"{view}\" ORDER BY \"{key}\""
        ));
        let notice = "No metrics are attached to these new objects. Only the row read is reproduced. DuckDB omits the two schedule resets and the informational primary key.";
        return Some((output, vec![notice.to_owned()]));
    }
    if step.contains(&"->>") {
        for read in std::iter::once(step).chain(steps) {
            if read == ["SELECT", key, ",", value, "FROM", view, "ORDER", "BY", key] {
                output.push(format!(
                    "SELECT {columns} FROM \"{view}\" ORDER BY \"{key}\""
                ));
            } else {
                output.push(relation_metadata(read, table, view)?);
            }
        }
        let notice = if words.windows(3).any(|w| w == ["SHOW", "PRIMARY", "KEYS"]) {
            output[0].push_str(&format!(
                "; {}; INSERT INTO {STAGE_SCHEMA}.declared_keys VALUES ('{table}', NULL, '{key}', 'PRIMARY KEY', 'NO')", declared_keys_setup()
            ));
            "Use one fresh database. The informational primary key is recorded in _sqlbabel.declared_keys. DuckDB enforces NOT NULL only."
        } else {
            "Use one fresh database. The informational primary key is omitted; NOT NULL is enforced."
        };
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
                tail @ ..,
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
                let alias = tag_alias(tail)?;
                output.push(format!(
                    "SELECT tag_value{alias} FROM {storage} WHERE object_name = {target}"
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
fn insert_pairs(base: &str, mut rest: &[&str]) -> Option<String> {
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
fn snapshot_tag<'a>(
    id: &str,
    tag: &str,
    mut statements: impl Iterator<Item = &'a [&'a str]>,
) -> Option<String> {
    let tag = script_identifier(tag)?;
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
        tail @ ..,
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
    let alias = if tail.is_empty() {
        " AS tag_value".to_owned()
    } else {
        tag_alias(tail)?
    };
    Some(format!("SELECT {text}{alias}"))
}

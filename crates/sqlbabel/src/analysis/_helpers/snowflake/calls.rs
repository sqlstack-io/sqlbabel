//! Integer results of local routine calls.
use crate::analysis::_helpers::snowflake::conversion::{
    routine_definition, routine_name, script_identifier, script_integer, stage_table,
};
use crate::analysis::_helpers::snowflake::objects::inline_addition;
use crate::analysis::constants::{NUMBER_SIGNATURE, TERMINATOR};
use crate::analysis::models::StoredRoutine;

/// Materialize calls only into a fresh pair of integer columns. Handler text never runs.
pub(crate) fn stored_calls(words: &[&str], count: usize) -> Option<Vec<String>> {
    let mut steps = words
        .strip_suffix(&[TERMINATOR])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR);
    let ["CREATE", "TABLE", table, "(", a, "INT", ",", b, "INT", ")"] = steps.next()? else {
        return None;
    };
    let (target, create_table) = stage_table(&format!(
        "CREATE TABLE {} ({} INT, {} INT)",
        script_identifier(table)?,
        script_identifier(a)?,
        script_identifier(b)?
    ))?;
    let mut result = vec![create_table];
    let mut active = None;
    for step in steps {
        let sql = match step {
            ["CREATE", "FUNCTION", ..] | ["CREATE", "OR", "ALTER", "FUNCTION", ..]
                if active.is_none() =>
            {
                let routine = stored_definition(step)?;
                let sql = format!("CREATE MACRO \"{}\"{}", routine.name, routine.body);
                active = Some(routine);
                sql
            }
            ["DROP", "FUNCTION", id, "(", ty, ")"] => {
                let StoredRoutine {
                    name,
                    signature,
                    column,
                    ..
                } = active.take()?;
                if *id != name || *ty != signature || column.is_some() {
                    return None;
                }
                format!("DROP MACRO \"{name}\"")
            }
            ["ALTER", "FUNCTION", id, "(", ty, ")", "RENAME", "TO", new] => {
                let StoredRoutine {
                    name,
                    signature,
                    body,
                    column,
                } = active.take()?;
                if *id != name || *ty != signature || column.is_none() || id == new {
                    return None;
                }
                let new = routine_name(new, signature)?;
                let sql = format!(
                    "BEGIN TRANSACTION; CREATE MACRO \"{new}\"{body}; DROP MACRO TABLE \"{name}\"; COMMIT"
                );
                active = Some(StoredRoutine {
                    name: new,
                    signature,
                    body,
                    column,
                });
                sql
            }
            ["INSERT", "INTO", dest, "SELECT", key, ",", call @ ..] if dest == table => {
                let StoredRoutine {
                    name,
                    signature,
                    column,
                    ..
                } = active.as_ref()?;
                let query = match call {
                    [id, "(", value, ")"]
                        if id == name
                            && column.is_none()
                            && matches!(*signature, "INT" | "NUMBER") =>
                    {
                        format!(
                            "{}, \"{name}\"({})",
                            script_integer(key)?,
                            script_integer(value)?
                        )
                    }
                    [
                        col,
                        "FROM",
                        "TABLE",
                        "(",
                        id,
                        "(",
                        value,
                        cast @ ..,
                        ")",
                        ")",
                    ] if id == name && Some(*col) == *column => {
                        if !matches!(
                            (*signature, cast),
                            ("DOUBLE", ["::", "DOUBLE"]) | ("INT" | "NUMBER", [])
                        ) {
                            return None;
                        }
                        let key = if key == col {
                            format!("\"{col}\"")
                        } else {
                            script_integer(key)?.to_owned()
                        };
                        format!(
                            "{key}, \"{col}\" FROM \"{name}\"({})",
                            script_integer(value)?
                        )
                    }
                    _ => return None,
                };
                format!("INSERT INTO {target} SELECT {query}")
            }
            _ => return None,
        };
        result.push(sql);
    }
    (result.len() == count && active.is_some()).then_some(result)
}

fn stored_definition<'a>(step: &[&'a str]) -> Option<StoredRoutine<'a>> {
    let mut definition = step.to_vec();
    if definition.starts_with(&["CREATE", "OR", "ALTER"]) {
        definition.drain(1..3);
    }
    let (signature, body, column) =
        routine_definition(&definition).or_else(|| inline_addition(&definition))?;
    let name = routine_name(definition.get(2)?, signature)?;
    Some(StoredRoutine {
        name,
        signature,
        body,
        column,
    })
}

/// Read a single local type or scalar function after the validated setup.
pub(crate) fn routine_metadata(setup: &[&str], read: &[&str]) -> Option<String> {
    let mut steps = setup.split(|word| *word == TERMINATOR);
    let first = steps.next()?;
    if let ["CREATE", "TYPE", name, ..] = first {
        let [
            "SHOW",
            "TYPES",
            "IN",
            "SCHEMA",
            "->>",
            "SELECT",
            "COUNT",
            "(",
            "*",
            ")",
            "AS",
            "N",
            ",",
            "MAX",
            "(",
            "\"comment\"",
            ")",
            "AS",
            "NOTE",
            "FROM",
            "$1",
            "WHERE",
            "\"name\"",
            "=",
            id,
        ] = read
        else {
            return None;
        };
        if *id != format!("'{name}'") {
            return None;
        }
        return Some(format!(
            "SELECT count(*)::DECIMAL(18,0) AS N, max(comment) AS NOTE FROM duckdb_types() WHERE database_name = current_database() AND schema_name = current_schema() AND NOT internal AND type_name = {id}"
        ));
    }
    let [
        "CREATE",
        "FUNCTION",
        name,
        "(",
        "N",
        ty,
        ")",
        "RETURNS",
        result,
        "LANGUAGE",
        language,
        "AS",
        body,
    ] = first
    else {
        return None;
    };
    if ty != result
        || !matches!(
            (*ty, *language),
            ("NUMBER", "SQL") | ("DOUBLE", "JAVASCRIPT")
        )
    {
        return None;
    }
    for step in steps {
        if !matches!(
            step,
            [
                "ALTER",
                "FUNCTION",
                _,
                "(",
                _,
                ")",
                "SET" | "UNSET",
                "COMMENT",
                ..
            ]
        ) {
            return None;
        }
    }
    let query = match read {
        [
            "DESC",
            "FUNCTION",
            id,
            "(",
            "NUMBER",
            ")",
            "->>",
            "SELECT",
            "\"property\"",
            ",",
            "\"value\"",
            "FROM",
            "$1",
            "ORDER",
            "BY",
            "\"property\"",
        ] if id == name && *ty == NUMBER_SIGNATURE && first.len() == setup.len() => {
            format!(
                "SELECT * FROM (VALUES ('body', {body}), ('language', 'SQL'), ('returns', 'NUMBER(38,0)'), ('signature', '(N NUMBER)')) AS details(\"property\", \"value\") ORDER BY 1"
            )
        }
        ["SHOW", tail @ ..] => {
            let [
                "FUNCTIONS",
                "IN",
                "SCHEMA",
                "->>",
                "SELECT",
                "\"name\"",
                ",",
                "\"description\"",
                ",",
                "\"language\"",
                "FROM",
                "$1",
                "WHERE",
                "\"name\"",
                "=",
                id,
            ] = tail.strip_prefix(&["USER"]).unwrap_or(tail)
            else {
                return None;
            };
            if *id != format!("'{name}'") {
                return None;
            }
            format!(
                "SELECT function_name AS \"name\", coalesce(comment, 'user-defined function') AS \"description\", '{language}' AS \"language\" FROM duckdb_functions() WHERE database_name = current_database() AND schema_name = current_schema() AND function_type = 'macro' AND function_name = {id}"
            )
        }
        _ => return None,
    };
    Some(query)
}

//! The scope of a PostgreSQL effect case: every statement it runs is one the allow-list names, touches only objects the case creates, and calls only functions the allow-list names.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::cases::models::CaseDefinition;
use crate::postgres::profile::constants::{
    BUILT_IN_SCHEMAS, CALL_NODES, CATALOGUE_TABLE_START, COLUMN_KIND, EFFECT_FUNCTIONS,
    EFFECT_OBJECTS, EFFECT_SETTINGS, EFFECT_STATEMENTS, EFFECT_UTILITIES, OUTSIDE_ALTERATIONS,
    SCHEMA_KIND, SEQUENCE_FUNCTIONS, SETTING_VERBS, UTILITY_NODE,
};

/// Why `case`'s setup or statements could reach outside the database it runs in, each statement read with the PostgreSQL parser.
pub(crate) fn effect_scope_problems(label: &str, case: &CaseDefinition) -> Vec<String> {
    let Some(effect) = &case.effect else {
        return Vec::new();
    };
    let mut trees: Vec<(&String, Value)> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    for statement in case.setup.iter().chain(&effect.statements) {
        match sqlbabel_syntax_postgres::parse_strict(statement) {
            Ok(parsed) if parsed.statements.len() == 1 => {
                trees.push((
                    statement,
                    serde_json::to_value(&parsed.statements[0]).unwrap_or_default(),
                ));
            }
            Ok(_) => problems.push(format!("{label}: `{statement}` is not one statement")),
            Err(error) => problems.push(format!(
                "{label}: the PostgreSQL parser cannot read `{statement}`: {error:?}"
            )),
        }
    }
    let schemas: BTreeSet<String> = trees
        .iter()
        .filter_map(|(_, tree)| created_schema(tree))
        .collect();
    for (statement, tree) in &trees {
        let unknown_drop = dropped_schemas(tree)
            .into_iter()
            .find(|schema| !schemas.contains(schema))
            .map(|schema| format!("drops schema `{schema}`, which the case does not create"));
        if let Some(reason) = statement_problem(tree)
            .or(unknown_drop)
            .or_else(|| comment_problem(tree, &schemas))
            .or_else(|| reach_problem(tree, &schemas))
        {
            problems.push(format!("{label}: `{statement}` {reason}"));
        }
    }
    for table in effect
        .state
        .iter()
        .filter_map(|probe| probe.table.as_deref())
    {
        if let Some(reason) = name_problem(table, &schemas) {
            problems.push(format!("{label}: the probe of `{table}` {reason}"));
        }
    }
    problems
}

/// Why a name written in a string, `schema.name` or `name`, could reach outside the case: a schema it does not create, or a table of the system catalogue.
fn name_problem(name: &str, schemas: &BTreeSet<String>) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    let (schema, object) = match lower.split_once('.') {
        Some((schema, object)) => (Some(schema), object),
        None => (None, lower.as_str()),
    };
    if let Some(schema) = schema.filter(|schema| !schemas.contains(*schema)) {
        return Some(format!(
            "names schema `{schema}`, which the case does not create"
        ));
    }
    object
        .starts_with(CATALOGUE_TABLE_START)
        .then(|| "names a table of the system catalogue".to_owned())
}

/// Why a `COMMENT ON` statement could reach outside the case: its relation, written as a dotted name rather than a table, in another database, in a schema the case does not create, or in the system catalogue.
fn comment_problem(tree: &Value, schemas: &BTreeSet<String>) -> Option<String> {
    let comment = tree.get("comment")?;
    let Some(mut parts) = comment.get("this").and_then(dotted_name) else {
        return Some("comments on no named relation".to_owned());
    };
    if comment.get("kind").and_then(Value::as_str) == Some(COLUMN_KIND) {
        parts.pop();
    }
    match parts.len() {
        1 | 2 => name_problem(&parts.join("."), schemas),
        _ => Some("names an object of another database".to_owned()),
    }
}

/// The parts of a dotted name, `schema.table.column`, lower case; `None` for any other node.
fn dotted_name(node: &Value) -> Option<Vec<String>> {
    if let Some(dot) = node.get("dot") {
        let mut parts = dotted_name(dot.get("this")?)?;
        parts.push(
            dot.get("field")?
                .get("name")?
                .as_str()?
                .to_ascii_lowercase(),
        );
        return Some(parts);
    }
    let name = node.get("identifier")?.get("name")?.as_str()?;
    Some(vec![name.to_ascii_lowercase()])
}

/// The schema a `CREATE SCHEMA` statement creates: never with `IF NOT EXISTS`, which may find one already there, and never a schema every database has.
fn created_schema(tree: &Value) -> Option<String> {
    let created = tree.get("create_object")?;
    let kind = created.get("kind")?.as_str()?;
    if kind != SCHEMA_KIND || created.get("if_not_exists") == Some(&Value::Bool(true)) {
        return None;
    }
    name_of(created.get("name")?).filter(|name| {
        !BUILT_IN_SCHEMAS.contains(&name.as_str()) && !name.starts_with(CATALOGUE_TABLE_START)
    })
}

/// The schemas a `DROP SCHEMA` statement drops: its one name, or each of its list.
fn dropped_schemas(tree: &Value) -> Vec<String> {
    let Some(dropped) = tree
        .get("drop_object")
        .filter(|dropped| dropped.get("kind").and_then(Value::as_str) == Some(SCHEMA_KIND))
    else {
        return Vec::new();
    };
    let listed = dropped
        .get("objects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|object| object.get("identifier")?.get("name")?.as_str())
        .map(str::to_ascii_lowercase);
    dropped
        .get("name")
        .and_then(name_of)
        .into_iter()
        .chain(listed)
        .collect()
}

/// The last part of a table or object name.
fn name_of(name: &Value) -> Option<String> {
    name.get("name")?
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase)
}

/// Why a statement is outside the allow-list, if it is.
fn statement_problem(tree: &Value) -> Option<String> {
    let (kind, payload) = tree.as_object()?.iter().next()?;
    let object = payload
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let allowed = match kind.as_str() {
        UTILITY_NODE => EFFECT_UTILITIES.contains(&object) && setting_allowed(payload),
        "create_view" => payload.get("materialized") != Some(&Value::Bool(true)),
        "select" => !payload.get("into").is_none_or(Value::is_null),
        kind if EFFECT_STATEMENTS.contains(&kind) => true,
        kind => EFFECT_OBJECTS
            .iter()
            .any(|(node, objects)| *node == kind && objects.contains(&object)),
    };
    match allowed {
        true => None,
        false => Some(format!(
            "is {kind} {object}, which an effect case may not run"
        )),
    }
}

/// Whether a utility statement names only settings the case may set: SET, RESET and SHOW of a named setting, nothing for other utilities.
fn setting_allowed(payload: &Value) -> bool {
    let operands: &[Value] = payload
        .get("operands")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let named = |identifier: &Value| {
        identifier
            .get("identifier")
            .and_then(|identifier| identifier.get("name"))
            .and_then(Value::as_str)
            .is_some_and(|name| EFFECT_SETTINGS.contains(&name.to_ascii_lowercase().as_str()))
    };
    match payload.get("kind").and_then(Value::as_str) {
        Some("SHOW") => operands.len() == 1 && named(&operands[0]),
        Some("SET") => {
            operands.iter().all(|operand| {
                let words: &[Value] = operand
                    .get("tuple")
                    .and_then(|tuple| tuple.get("expressions"))
                    .and_then(Value::as_array)
                    .map_or(&[], Vec::as_slice);
                let verb = words
                    .first()
                    .and_then(|word| word.get("var"))
                    .and_then(|var| var.get("this"))
                    .and_then(Value::as_str);
                verb.is_some_and(|verb| SETTING_VERBS.contains(&verb))
                    && words.get(1).is_some_and(named)
            }) && !operands.is_empty()
        }
        _ => true,
    }
}

/// Why a statement reaches outside the case, if it does: a name qualified by a catalogue or by a schema the case did not create, a table of the system catalogue, an alteration of owners, tablespaces or schemas, or a call the allow-list does not name.
fn reach_problem(tree: &Value, schemas: &BTreeSet<String>) -> Option<String> {
    match tree {
        Value::Array(items) => items.iter().find_map(|item| reach_problem(item, schemas)),
        Value::Object(fields) => {
            if fields
                .get("catalog")
                .is_some_and(|catalog| !catalog.is_null())
            {
                return Some("names an object of another database".to_owned());
            }
            if let Some(schema) = fields.get("schema").and_then(|schema| schema.get("name")) {
                let schema = schema.as_str().unwrap_or_default().to_ascii_lowercase();
                if !schemas.contains(&schema) {
                    return Some(format!(
                        "names schema `{schema}`, which the case does not create"
                    ));
                }
            }
            if fields.contains_key("schema")
                && fields
                    .get("name")
                    .and_then(|name| name.get("name"))
                    .and_then(Value::as_str)
                    .is_some_and(|name| {
                        name.to_ascii_lowercase().starts_with(CATALOGUE_TABLE_START)
                    })
            {
                return Some("names a table of the system catalogue".to_owned());
            }
            if let Some(this) = fields
                .get("var")
                .and_then(|var| var.get("this"))
                .and_then(Value::as_str)
                && OUTSIDE_ALTERATIONS.contains(&this)
            {
                return Some(format!("uses {this}, which reaches outside the case"));
            }
            if let Some(action) = fields.get("action").and_then(Value::as_str)
                && OUTSIDE_ALTERATIONS.contains(&action)
            {
                return Some(format!("uses {action}, which reaches outside the case"));
            }
            if let Some(call) = CALL_NODES.iter().find_map(|node| fields.get(*node))
                && let Some(reason) = call_problem(call, schemas)
            {
                return Some(reason);
            }
            fields
                .values()
                .find_map(|field| reach_problem(field, schemas))
        }
        _ => None,
    }
}

/// Why a function call could reach outside the case: a function the allow-list does not name, or a sequence function whose sequence is no string literal naming one the case may create.
fn call_problem(call: &Value, schemas: &BTreeSet<String>) -> Option<String> {
    let name = call
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !EFFECT_FUNCTIONS.contains(&name.as_str()) {
        return Some(format!("calls `{name}`, which no effect case may call"));
    }
    if !SEQUENCE_FUNCTIONS.contains(&name.as_str()) {
        return None;
    }
    let sequence = call
        .get("args")
        .and_then(|args| args.get(0))
        .and_then(|arg| arg.get("literal"))
        .filter(|literal| literal.get("literal_type").and_then(Value::as_str) == Some("string"))
        .and_then(|literal| literal.get("value"))
        .and_then(Value::as_str);
    match sequence {
        Some(sequence) => name_problem(sequence, schemas)
            .map(|reason| format!("calls `{name}` on a sequence that {reason}")),
        None => Some(format!(
            "calls `{name}` on a sequence no string literal names"
        )),
    }
}

//! The scope of a BigQuery effect case: every statement it runs parses whole, is one the allow-list names, names no project and no dataset but the default and those the case creates, and reads nothing outside them.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::bigquery::profile::constants::{
    DEFAULT_DATASET, EFFECT_OBJECT_KINDS, EFFECT_OPTIONS, EFFECT_STATEMENTS, FUNCTION_NAMESPACES,
    OUTSIDE_FUNCTIONS, OUTSIDE_NAMESPACES, OUTSIDE_WORDS,
};
use crate::cases::models::CaseDefinition;

/// Why `case`'s setup or statements could reach outside the default dataset and the datasets it creates, each statement read with the BigQuery parser.
pub(crate) fn effect_scope_problems(label: &str, case: &CaseDefinition) -> Vec<String> {
    let Some(effect) = &case.effect else {
        return Vec::new();
    };
    let statements: Vec<&String> = case.setup.iter().chain(&effect.statements).collect();
    let mut trees: Vec<(&String, Value)> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    for statement in &statements {
        match sqlbabel_syntax_bigquery::parse_strict(statement) {
            Ok(parsed) if parsed.statements.len() == 1 && parsed.gaps.is_empty() => {
                match serde_json::to_value(&parsed.statements[0]) {
                    Ok(tree) => trees.push((statement, tree)),
                    Err(error) => problems.push(format!(
                        "{label}: the tree of `{statement}` does not serialise: {error}"
                    )),
                }
            }
            _ => problems.push(format!(
                "{label}: the BigQuery parser does not read `{statement}` as one whole statement"
            )),
        }
    }
    let created: BTreeSet<String> = trees
        .iter()
        .filter_map(|(_, tree)| tree.pointer("/create_schema/name"))
        .filter_map(|name| match name.as_array().map(Vec::as_slice) {
            Some([dataset]) => dataset
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned),
            _ => None,
        })
        .collect();
    for (statement, tree) in &trees {
        if let Some(reason) = statement_problem(tree, &created) {
            problems.push(format!("{label}: `{statement}` {reason}"));
        }
    }
    problems
}

/// Why one statement's tree is outside the allow-list, if it is.
fn statement_problem(tree: &Value, created: &BTreeSet<String>) -> Option<String> {
    let (kind, payload) = tree.as_object()?.iter().next()?;
    if !EFFECT_STATEMENTS.contains(&kind.as_str()) {
        return Some(format!(
            "is a {kind} statement, which an effect case may not run"
        ));
    }
    let object_kind = payload
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if matches!(
        kind.as_str(),
        "create_object" | "drop_object" | "alter_object"
    ) && !EFFECT_OBJECT_KINDS.contains(&object_kind)
    {
        return Some(format!(
            "acts on a {object_kind} object, which an effect case may not touch"
        ));
    }
    if payload.get("materialized") == Some(&Value::Bool(true)) {
        return Some("creates a materialized view, which an effect case may not touch".to_owned());
    }
    if let Some(problem) = dataset_named(kind, object_kind, payload, created) {
        return Some(problem);
    }
    walk(tree, created)
}

/// Why a statement creating or dropping a dataset names a project or another dataset than its own.
fn dataset_named(
    kind: &str,
    object_kind: &str,
    payload: &Value,
    created: &BTreeSet<String>,
) -> Option<String> {
    let parts: Vec<&str> = match (kind, object_kind) {
        ("create_schema", _) => payload
            .get("name")?
            .as_array()?
            .iter()
            .filter_map(|part| part.get("name").and_then(Value::as_str))
            .collect(),
        ("drop_object", "SCHEMA") => {
            let name = payload.get("name")?;
            ["schema", "name"]
                .iter()
                .filter_map(|field| {
                    name.pointer(&format!("/{field}/name"))
                        .and_then(Value::as_str)
                })
                .collect()
        }
        _ => return None,
    };
    match parts.as_slice() {
        [dataset] => outside_dataset(dataset, created),
        _ => Some("names a project, which an effect case may not reach".to_owned()),
    }
}

/// Why a dataset is outside the case: neither the default one nor one it creates.
fn outside_dataset(dataset: &str, created: &BTreeSet<String>) -> Option<String> {
    match dataset == DEFAULT_DATASET || created.contains(dataset) {
        true => None,
        false => Some(format!(
            "names the dataset `{dataset}`, which the case does not create"
        )),
    }
}

/// Why any node under `node` reaches outside the case: a name with a project or another dataset, a parameter or system variable, time travel, a function reading outside the case, an option other than a description, or a remote function.
fn walk(node: &Value, created: &BTreeSet<String>) -> Option<String> {
    match node {
        Value::Object(object) => {
            if object.get("name").is_some_and(Value::is_object)
                && object.contains_key("schema")
                && let Some(problem) = path_problem(node, created)
            {
                return Some(problem);
            }
            for (key, value) in object {
                let problem = match (key.as_str(), value) {
                    ("parameter", _) => Some(
                        "reads a parameter or system variable, which an effect case may not"
                            .to_owned(),
                    ),
                    ("function", function) => function_problem(function, created),
                    ("options_property", options) => options
                        .get("entries")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .find_map(|entry| option_problem(entry.pointer("/key/name"))),
                    ("tuple", tuple) => tuple_problem(tuple),
                    _ => None,
                };
                if let Some(problem) = problem.or_else(|| walk(value, created)) {
                    return Some(problem);
                }
            }
            None
        }
        Value::Array(values) => values.iter().find_map(|value| walk(value, created)),
        _ => None,
    }
}

/// Why a table or object name reaches outside the case: a project, a dataset the case does not create, or a read of an earlier version.
fn path_problem(name: &Value, created: &BTreeSet<String>) -> Option<String> {
    if !name.get("catalog").is_none_or(Value::is_null) {
        return Some("names a project, which an effect case may not reach".to_owned());
    }
    if !name.get("version").is_none_or(Value::is_null) {
        return Some("reads a table as of another time, which an effect case may not".to_owned());
    }
    match name.pointer("/schema/name").and_then(Value::as_str) {
        Some(dataset) => outside_dataset(dataset, created),
        None => None,
    }
}

/// Why a function call reaches outside the case: a function the list names, a namespace reaching a model, object or key service, or a function of another dataset or project. The name's parts are split at every dot, quoted or not, so a quoted part holding one reads as more parts, never fewer.
fn function_problem(function: &Value, created: &BTreeSet<String>) -> Option<String> {
    let name = function
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let parts: Vec<&str> = name.split('.').collect();
    let upper = name.to_ascii_uppercase();
    let namespace = parts.first().map(|part| part.to_ascii_uppercase());
    if OUTSIDE_FUNCTIONS.contains(&upper.as_str())
        || namespace
            .as_deref()
            .is_some_and(|namespace| parts.len() > 1 && OUTSIDE_NAMESPACES.contains(&namespace))
    {
        return Some(format!("calls {name}, which reaches outside the case"));
    }
    match (parts.as_slice(), namespace.as_deref()) {
        ([_, _], Some(namespace)) if FUNCTION_NAMESPACES.contains(&namespace) => None,
        ([dataset, _], _) => outside_dataset(dataset, created),
        ([_, _, _, ..], _) => {
            Some("calls a function of a project, which an effect case may not reach".to_owned())
        }
        _ => None,
    }
}

/// Why an `OPTIONS (...)`, `REMOTE` or `WITH CONNECTION` item of a statement tuple reaches outside the case.
fn tuple_problem(tuple: &Value) -> Option<String> {
    let items = tuple.get("expressions")?.as_array()?;
    let word = items.first()?.pointer("/var/this")?.as_str()?;
    if OUTSIDE_WORDS.contains(&word) {
        return Some(format!("uses {word}, which reaches outside the case"));
    }
    match word {
        "OPTIONS" | "SET OPTIONS" => items
            .iter()
            .skip(1)
            .find_map(|item| option_problem(item.pointer("/eq/left/identifier/name"))),
        _ => None,
    }
}

/// Why an option is outside the allow-list: any but a description.
fn option_problem(key: Option<&Value>) -> Option<String> {
    let key = key.and_then(Value::as_str).unwrap_or_default();
    match EFFECT_OPTIONS.contains(&key.to_ascii_lowercase().as_str()) {
        true => None,
        false => Some(format!(
            "sets the option `{key}`, which an effect case may not"
        )),
    }
}

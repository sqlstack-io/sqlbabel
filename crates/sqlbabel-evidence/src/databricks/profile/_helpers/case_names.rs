//! The schemas and catalogs a Databricks effect case names as its own, `s<n>` and `c<n>`, found where the parser puts a schema or catalog name, and marked for the recorder to name for its run.

use serde_json::Value;
use sqlbabel_syntax_databricks::scan::models::{Token, TokenKind};

use crate::databricks::profile::constants::{
    CASE_NAME_MARK, FIRST_OPERAND, LIKE_PATTERN_LISTS, MARK_OPENING, NAMESPACE_DESCRIBE_KINDS,
    NAMESPACE_UTILITIES, PROBE_NAME, QUALIFIER_FIELDS,
};

/// Whether `name` is one a case gives its own schema or catalog: `s` or `c` followed by a number, in lower case.
pub(crate) fn is_case_name(name: &str) -> bool {
    name.strip_prefix(['s', 'c']).is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// `statement` with each `s<n>` or `c<n>` the parser reads as a schema or catalog name, or as the one name a `SHOW SCHEMAS` or `SHOW CATALOGS` pattern matches, written as the recorder's mark `{s<n>}`; the same text when it names none.
pub(crate) fn marked_statement(statement: &str) -> Result<String, String> {
    if statement.contains(MARK_OPENING) {
        return Err(format!(
            "`{statement}` holds `{MARK_OPENING}`, which opens the recorder's marks"
        ));
    }
    let Some(tree) = parsed_tree(statement)? else {
        return Err(format!(
            "the Databricks parser does not read `{statement}` as one whole statement"
        ));
    };
    let mut marked = statement.to_owned();
    for token in case_name_tokens(statement, &tree)?.iter().rev() {
        let mark = CASE_NAME_MARK.replace("{}", &token.value);
        let written = match token.kind {
            TokenKind::Quoted => format!("`{mark}`"),
            TokenKind::String { .. } => format!("'{mark}'"),
            _ => mark,
        };
        marked.replace_range(token.start..token.end, &written);
    }
    Ok(marked)
}

/// The tokens of `statement` spelling `s<n>` or `c<n>` that the parser reads as a schema or catalog name: replacing one changes the tree only where a schema or catalog is named.
fn case_name_tokens(statement: &str, tree: &Value) -> Result<Vec<Token>, String> {
    let mut found: Vec<Token> = Vec::new();
    for token in sqlbabel_syntax_databricks::scan::main::scan::scan(statement) {
        let spelled = matches!(
            token.kind,
            TokenKind::Word | TokenKind::Quoted | TokenKind::String { raw: false }
        ) && is_case_name(&token.value);
        if spelled && reads_as_case_name(statement, tree, &token)? {
            found.push(token);
        }
    }
    Ok(found)
}

/// Whether the parser reads `token` of `statement` as a schema or catalog name, or as a `SHOW` pattern of one: writing another name in its place changes `tree` there and nowhere else.
fn reads_as_case_name(statement: &str, tree: &Value, token: &Token) -> Result<bool, String> {
    let probe = match token.kind {
        TokenKind::Quoted => format!("`{PROBE_NAME}`"),
        TokenKind::String { .. } => format!("'{PROBE_NAME}'"),
        _ => PROBE_NAME.to_owned(),
    };
    let names = match token.kind {
        TokenKind::String { .. } => names_like_pattern,
        _ => names_schema_or_catalog,
    };
    let mut replaced = statement.to_owned();
    replaced.replace_range(token.start..token.end, &probe);
    let Some(other) = parsed_tree(&replaced)? else {
        return Ok(false);
    };
    let changed = differences(tree, &other, &[]);
    Ok(!changed.is_empty() && changed.iter().all(|path| names(tree, path)))
}

/// `statement`'s one parsed statement as JSON without source ranges, which shift when a name is replaced; `None` when the parser does not read it as one whole statement.
pub(crate) fn parsed_tree(statement: &str) -> Result<Option<Value>, String> {
    let Ok(parsed) = sqlbabel_syntax_databricks::parse_strict(statement) else {
        return Ok(None);
    };
    let ([one], true) = (parsed.statements.as_slice(), parsed.gaps.is_empty()) else {
        return Ok(None);
    };
    let mut tree = serde_json::to_value(one)
        .map_err(|error| format!("`{statement}` does not write as JSON: {error}"))?;
    strip_spans(&mut tree);
    Ok(Some(tree))
}

/// `tree` without its `span` fields.
fn strip_spans(tree: &mut Value) {
    match tree {
        Value::Object(fields) => {
            fields.remove("span");
            fields.values_mut().for_each(strip_spans);
        }
        Value::Array(items) => items.iter_mut().for_each(strip_spans),
        _ => {}
    }
}

/// The paths at which `left` and `right` differ, each the keys and indexes leading to it from `path`.
fn differences(left: &Value, right: &Value, path: &[String]) -> Vec<Vec<String>> {
    let at = |step: String| [path, &[step]].concat();
    match (left, right) {
        (Value::Object(a), Value::Object(b)) if a.len() == b.len() => a
            .iter()
            .flat_map(|(key, value)| match b.get(key) {
                Some(other) => differences(value, other, &at(key.clone())),
                None => vec![at(key.clone())],
            })
            .collect(),
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .enumerate()
            .flat_map(|(index, (value, other))| differences(value, other, &at(index.to_string())))
            .collect(),
        _ if left == right => Vec::new(),
        _ => vec![path.to_vec()],
    }
}

/// Whether `path` leads into a schema or catalog name: the schema or catalog qualifying a name, or the name a statement on a schema or catalog acts on.
fn names_schema_or_catalog(tree: &Value, path: &[String]) -> bool {
    if path
        .iter()
        .any(|key| QUALIFIER_FIELDS.contains(&key.as_str()))
    {
        return true;
    }
    let [node, field, ..] = path else {
        return false;
    };
    let kind = |key: &str| {
        tree.pointer(&format!("/{node}/{key}"))
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    match (node.as_str(), field.as_str()) {
        ("create_schema" | "drop_schema" | "use", _) => true,
        ("show", "scope" | "db") => true,
        ("describe", "target") => NAMESPACE_DESCRIBE_KINDS.contains(&kind("kind")),
        ("alter_object", "name") => NAMESPACE_DESCRIBE_KINDS.contains(&kind("kind")),
        ("utility_statement", "operands") => {
            NAMESPACE_UTILITIES.contains(&kind("kind"))
                && path.get(2).is_some_and(|index| index == FIRST_OPERAND)
        }
        _ => false,
    }
}

/// Whether `path` leads to the pattern of a `SHOW SCHEMAS` or `SHOW CATALOGS`.
fn names_like_pattern(tree: &Value, path: &[String]) -> bool {
    matches!(path, [node, field, ..] if node == "show" && field == "like")
        && tree
            .pointer("/show/this")
            .and_then(Value::as_str)
            .is_some_and(|listed| LIKE_PATTERN_LISTS.contains(&listed))
}

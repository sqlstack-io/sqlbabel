//! The scope of a Databricks effect case: every statement it runs is one the allow-list names, names only objects of the schema it runs in, and calls only functions the allow-list names.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::cases::models::CaseDefinition;
use crate::databricks::profile::_helpers::case_names::executed_literal;
use crate::databricks::profile::_helpers::case_names::is_case_name;
use crate::databricks::profile::_helpers::scratch_scope::{
    class_function_allowed, column_operand_allowed, mask_property_allowed,
    partition_location_allowed, path_problem, path_setting_allowed, scratch_problem,
};
use crate::databricks::profile::constants::{
    ALTER_OBJECT_NODE, ALTER_TABLE_ACTIONS, ALTER_VIEW_ACTIONS, BLOCK_STATEMENT_POINTER,
    CALL_NODES, CASE_FUNCTION_PREFIX, COMMENT_KINDS, CREATE_FUNCTION_NODE, CREATE_SCHEMA_NODE,
    CREATE_TABLE_NODE, CURRENT_SCHEMA_UTILITIES, DESCRIBE_KINDS, EFFECT_FUNCTIONS, EFFECT_SETTINGS,
    EFFECT_STATEMENTS, EFFECT_UTILITIES, EXECUTE_IMMEDIATE, FORMAT_PROPERTY,
    IDENTIFYING_PROPERTY_TEXT, LIKE_PATTERN_LISTS, MARK_OPENING, NAMESPACE_DESCRIBE_KINDS,
    NAMESPACE_OPTIONS, NAMESPACE_UTILITIES, PARTITION_PROPERTIES, QUALIFIER_FIELDS,
    RESERVED_PROPERTY_KEYS, RESET_NODE, SCHEMA_ACTIONS, SCHEMA_OPERANDS, SCRIPTING_BLOCK_NODE,
    SET_NODE, SHOW_LISTS, SQL_FUNCTION_BODY, SQL_LANGUAGE, TABLE_FORMAT, TABLE_PROPERTIES,
    USE_NODE, UTILITY_NODE,
};
use crate::databricks::profile::constants::{
    CASE_CATALOG_PREFIX, CASE_SCHEMA_PREFIX, FACT_DESCRIBE_KINDS, FUNCTION_DESCRIBE_KIND,
    HIVE_FORMATS, MATERIALIZED_VIEW_OPTIONS, MATERIALIZED_VIEW_UTILITIES,
    MATERIALIZED_VIEW_VALUED_OPTIONS, NAME_SEPARATOR, OPTIONS_PROPERTY, PATH_START, READ_SETTINGS,
    ROW_FORMAT_PROPERTY, SETTINGS_LIST, USE_CATALOG_KIND, USER_FUNCTIONS_LIST,
};

/// What one statement of an effect case may reach: the schemas and catalogs the case creates, whether it is a statement under test of a case recording the rows it returns, and whether its case records them at all.
#[derive(Clone, Copy)]
struct Scope<'a> {
    created: &'a BTreeSet<String>,
    returning: bool,
    case_returning: bool,
}

/// Why `case`'s setup, statements or probes could reach outside the one schema it runs in, each statement read with the Databricks parser.
pub(crate) fn effect_scope_problems(label: &str, case: &CaseDefinition) -> Vec<String> {
    let Some(effect) = &case.effect else {
        return Vec::new();
    };
    let mut problems: Vec<String> = Vec::new();
    let mut trees: Vec<(&String, Value, bool)> = Vec::new();
    let under_test = effect.statements.iter().map(|statement| (statement, true));
    for (statement, tested) in case
        .setup
        .iter()
        .map(|statement| (statement, false))
        .chain(under_test)
    {
        if statement.contains(MARK_OPENING) {
            problems.push(format!(
                "{label}: `{statement}` holds `{MARK_OPENING}`, which opens the recorder's marks"
            ));
            continue;
        }
        match sqlbabel_syntax_databricks::parse_strict(statement) {
            Ok(parsed) if parsed.statements.len() == 1 && parsed.gaps.is_empty() => {
                let tree = serde_json::to_value(&parsed.statements[0]).unwrap_or_default();
                match executed_statements(tree, false) {
                    Ok(executed) => trees.extend(
                        executed
                            .into_iter()
                            .map(|(tree, nested)| (statement, tree, tested && !nested)),
                    ),
                    Err(reason) => problems.push(format!("{label}: `{statement}` {reason}")),
                }
            }
            Ok(_) => problems.push(format!(
                "{label}: the Databricks parser does not read `{statement}` as one whole statement"
            )),
            Err(error) => problems.push(format!(
                "{label}: the Databricks parser cannot read `{statement}`: {error:?}"
            )),
        }
    }
    let created: BTreeSet<String> = trees
        .iter()
        .filter_map(|(_, tree, _)| created_name(tree))
        .collect();
    let functions: BTreeSet<String> = trees
        .iter()
        .filter_map(|(_, tree, _)| tree.get(CREATE_FUNCTION_NODE))
        .filter(|payload| function_allowed(payload))
        .filter_map(created_function)
        .map(str::to_owned)
        .collect();
    for (statement, tree, returns) in &trees {
        let scope = Scope {
            created: &created,
            returning: effect.returning && *returns,
            case_returning: effect.returning,
        };
        if let Some(reason) = statement_problem(tree, scope)
            .or_else(|| reach_problem(tree, (&created, &functions)))
            .or_else(|| path_problem(tree))
        {
            problems.push(format!("{label}: `{statement}` {reason}"));
        }
    }
    for table in effect
        .state
        .iter()
        .filter_map(|probe| probe.table.as_deref())
        .filter(|table| table.contains('.'))
    {
        problems.push(format!(
            "{label}: the probe of `{table}` names a schema, where an effect case reads only the one it runs in"
        ));
    }
    problems
}

/// The statements `tree` runs, each with whether it is nested: itself, or each plain statement of a `BEGIN ATOMIC` body or the statement of an `EXECUTE IMMEDIATE` string literal, in turn; why not, when a block holds more than plain statements or an `EXECUTE IMMEDIATE`, or `EXECUTE IMMEDIATE` runs anything but one literal statement.
pub(crate) fn executed_statements(tree: Value, nested: bool) -> Result<Vec<(Value, bool)>, String> {
    let Some((node, payload)) = tree.as_object().and_then(|fields| fields.iter().next()) else {
        return Ok(vec![(tree, nested)]);
    };
    if node == SCRIPTING_BLOCK_NODE && payload.get("atomic").and_then(Value::as_bool) == Some(true)
    {
        let body: &[Value] = payload
            .get("body")
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice);
        let mut executed: Vec<(Value, bool)> = Vec::new();
        for item in body {
            let statement = item.pointer(BLOCK_STATEMENT_POINTER).ok_or_else(|| {
                "runs something other than plain statements inside BEGIN ATOMIC, which an effect case may not".to_owned()
            })?;
            if executed_literal(statement).is_some() {
                return Err(format!(
                    "runs {EXECUTE_IMMEDIATE} inside BEGIN ATOMIC, where the recorder cannot mark the names it holds"
                ));
            }
            executed.extend(executed_statements(statement.clone(), true)?);
        }
        return Ok(executed);
    }
    if node == UTILITY_NODE
        && payload.get("kind").and_then(Value::as_str) == Some(EXECUTE_IMMEDIATE)
    {
        let text = executed_literal(&tree).ok_or_else(|| {
            format!("runs {EXECUTE_IMMEDIATE} of something other than one string literal, whose statement the case cannot judge")
        })?;
        let inner = match sqlbabel_syntax_databricks::parse_strict(text) {
            Ok(parsed) if parsed.statements.len() == 1 && parsed.gaps.is_empty() => {
                serde_json::to_value(&parsed.statements[0]).unwrap_or_default()
            }
            _ => {
                return Err(format!(
                    "runs {EXECUTE_IMMEDIATE} of `{text}`, which the Databricks parser does not read as one whole statement"
                ));
            }
        };
        return executed_statements(inner, true);
    }
    Ok(vec![(tree, nested)])
}

/// Whether the Databricks parser reads `statement` as one whole `BEGIN ATOMIC` block, whose grammar needs `;` between the statements it runs.
pub(crate) fn atomic_block(statement: &str) -> bool {
    let Ok(parsed) = sqlbabel_syntax_databricks::parse_strict(statement) else {
        return false;
    };
    let ([statement], true) = (parsed.statements.as_slice(), parsed.gaps.is_empty()) else {
        return false;
    };
    serde_json::to_value(statement).is_ok_and(|tree| {
        tree.pointer(&format!("/{SCRIPTING_BLOCK_NODE}/atomic"))
            .and_then(Value::as_bool)
            == Some(true)
    })
}

/// The schema or catalog a statement creates, where it is one the case names as its own, `s<n>` or `c<n>`.
fn created_name(tree: &Value) -> Option<String> {
    let name = match tree.as_object()?.iter().next()? {
        (node, payload) if node == CREATE_SCHEMA_NODE => payload
            .get("name")?
            .as_array()?
            .last()?
            .get("name")?
            .as_str()?,
        (node, payload)
            if node == UTILITY_NODE && payload.get("kind")?.as_str()? == NAMESPACE_UTILITIES[0] =>
        {
            payload.pointer("/operands/0/table/name/name")?.as_str()?
        }
        _ => return None,
    };
    is_case_name(name).then(|| name.to_owned())
}

/// Every name under `tree`: each `name` text it holds.
fn names_under(tree: &Value) -> Vec<String> {
    match tree {
        Value::Object(fields) => fields
            .iter()
            .flat_map(|(key, value)| match (key.as_str(), value) {
                ("name", Value::String(name)) => vec![name.clone()],
                _ => names_under(value),
            })
            .collect(),
        Value::Array(items) => items.iter().flat_map(names_under).collect(),
        _ => Vec::new(),
    }
}

/// Why a statement on schemas or catalogs, or one returning rows, is outside the allow-list, if it is; `None` too for any other statement, which `statement_problem` judges.
fn namespace_problem(kind: &str, payload: &Value, scope: Scope) -> Option<Option<String>> {
    let text = |key: &str| payload.get(key).and_then(Value::as_str).unwrap_or_default();
    let (named, reason): (Vec<&Value>, Option<String>) = match kind {
        "show" | "describe" if !scope.returning => (
            Vec::new(),
            Some(format!(
                "is a {kind} statement, which only a statement under test of a case recording the rows it returns may run"
            )),
        ),
        "show" if !SHOW_LISTS.contains(&text("this")) => (
            Vec::new(),
            Some(format!("shows {}, outside the case's own objects", text("this"))),
        ),
        "show" if LIKE_PATTERN_LISTS.contains(&text("this")) => {
            let pattern = payload
                .pointer("/like/literal/value")
                .and_then(Value::as_str)
                .filter(|pattern| scope.created.contains(*pattern));
            let reason = pattern.is_none().then(|| {
                format!(
                    "shows {} without a pattern naming exactly one the case creates, `s<n>` or `c<n>`",
                    text("this")
                )
            });
            (["scope", "db"].iter().filter_map(|key| payload.get(*key)).collect(), reason)
        }
        "show" if text("this") == USER_FUNCTIONS_LIST && qualified_function_pattern(payload) => (
            Vec::new(),
            Some(format!(
                "shows {USER_FUNCTIONS_LIST} through a qualified name or a dotted pattern, which lists another schema's functions"
            )),
        ),
        "show" => (["scope", "db"].iter().filter_map(|key| payload.get(*key)).collect(), None),
        "describe" if FACT_DESCRIBE_KINDS.contains(&text("kind")) => match text("kind") {
            FUNCTION_DESCRIBE_KIND => {
                let own = payload
                    .pointer("/target/table/name/name")
                    .and_then(Value::as_str)
                    .is_some_and(is_case_function);
                (
                    Vec::new(),
                    (!own).then(|| "describes a function other than one the case creates, `f` or `f<n>`".to_owned()),
                )
            }
            _ => (payload.get("target").into_iter().collect(), None),
        },
        "describe" if !DESCRIBE_KINDS.contains(&text("kind")) || payload.get("extended").is_some_and(|extended| extended == true) => (
            Vec::new(),
            Some("describes something other than a table, a query, or a schema, catalog or function the case creates, or describes a table extended, which reads its owner and storage".to_owned()),
        ),
        "describe" => (Vec::new(), None),
        "create_schema" => {
            let properties: &[Value] = payload.get("properties").and_then(Value::as_array).map_or(&[], Vec::as_slice);
            let reason = match properties.iter().all(schema_option_allowed) {
                true => properties_problem("schema", properties.iter().filter_map(|property| property.pointer("/properties/expressions")).filter_map(Value::as_array).flatten()),
                false => Some("creates a schema with a location, which reaches outside the case".to_owned()),
            };
            (payload.get("name").into_iter().collect(), reason)
        }
        ALTER_OBJECT_NODE if NAMESPACE_DESCRIBE_KINDS.contains(&text("kind")) => {
            let operands: &[Value] = payload.get("operands").and_then(Value::as_array).map_or(&[], Vec::as_slice);
            let reason = match SCHEMA_ACTIONS.contains(&text("action")) {
                true => properties_problem("schema", operands.iter()),
                false => Some(format!("runs {} on a schema, which names an owner, a location or tags outside the case", text("action"))),
            };
            (payload.get("name").into_iter().collect(), reason)
        }
        USE_NODE => {
            let prefix = match text("kind") == USE_CATALOG_KIND {
                true => CASE_CATALOG_PREFIX,
                false => CASE_SCHEMA_PREFIX,
            };
            let own = match payload.get("parts").and_then(Value::as_array).map(Vec::as_slice) {
                Some([part]) => part
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| name.starts_with(prefix)),
                _ => false,
            };
            let reason = (!own).then(|| {
                "uses a catalog or a schema the case does not create, or a schema qualified by a catalog; USE only a schema `s<n>` or a catalog `c<n>` the case creates".to_owned()
            });
            (payload.get("parts").into_iter().collect(), reason)
        }
        "drop_schema" => (payload.get("name").into_iter().collect(), None),
        UTILITY_NODE if NAMESPACE_UTILITIES.contains(&text("kind")) => {
            let operands: &[Value] = payload.get("operands").and_then(Value::as_array).map_or(&[], Vec::as_slice);
            let cascade = |operand: &Value| operand.pointer("/property/this/var/this").and_then(Value::as_str) == Some("CASCADE");
            let option = |operand: &Value| operand.pointer("/property/this/var/this").and_then(Value::as_str).is_some_and(|option| NAMESPACE_OPTIONS.contains(&option));
            let plain = match operands {
                [_] => true,
                [_, last] if text("kind") == NAMESPACE_UTILITIES[1] => cascade(last),
                [_, rest @ ..] => text("kind") == NAMESPACE_UTILITIES[0] && rest.iter().all(option),
                [] => false,
            };
            (
                operands.first().into_iter().collect(),
                (!plain).then(|| "creates or drops a catalog with options, which reach outside the case".to_owned()),
            )
        }
        _ => return None,
    };
    if reason.is_some() {
        return Some(reason);
    }
    let names: Vec<String> = named.into_iter().flat_map(names_under).collect();
    Some(names.into_iter().find(|name| !scope.created.contains(name)).map(|name| {
        format!("names schema or catalog `{name}`, where an effect case names only its own, `s<n>` or `c<n>`, which it creates")
    }))
}

/// Why a statement is outside the allow-list, if it is.
fn statement_problem(tree: &Value, scope: Scope) -> Option<String> {
    let (kind, payload) = tree.as_object()?.iter().next()?;
    if let Some(problem) = scratch_problem(kind, payload, scope.returning, scope.created) {
        return problem;
    }
    if let Some(problem) = namespace_problem(kind, payload, scope) {
        return problem;
    }
    if let Some(problem) = table_properties_problem(kind, payload) {
        return Some(problem);
    }
    let keywords = payload
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if kind == CREATE_TABLE_NODE
        && scope.case_returning
        && payload
            .get("clone_source")
            .is_some_and(|source| !source.is_null())
    {
        return Some(
            "clones a table in a case recording the rows its statements return, whose clone's history names the run"
                .to_owned(),
        );
    }
    let allowed = match kind.as_str() {
        UTILITY_NODE if MATERIALIZED_VIEW_UTILITIES.contains(&keywords) => {
            materialized_view_allowed(payload)
        }
        UTILITY_NODE => {
            EFFECT_UTILITIES.contains(&keywords)
                && !(CURRENT_SCHEMA_UTILITIES.contains(&keywords)
                    && names_other_schema(payload, scope.created))
        }
        SET_NODE => setting_allowed(payload, scope.case_returning, scope.returning),
        RESET_NODE => payload
            .pointer("/name/identifier/name")
            .and_then(Value::as_str)
            .is_some_and(is_effect_setting),
        "create_table" => properties_allowed(payload),
        CREATE_FUNCTION_NODE => function_allowed(payload),
        "comment" => COMMENT_KINDS.contains(&keywords),
        "insert" => payload.get("directory").is_none_or(Value::is_null),
        "alter_table" => {
            (actions_allowed(payload, ALTER_TABLE_ACTIONS) || partition_location_allowed(payload))
                && partition_actions_allowed(payload)
        }
        "cache" | "uncache" => payload
            .pointer("/table/name")
            .and_then(Value::as_str)
            .is_some_and(|name| !name.contains(NAME_SEPARATOR)),
        "alter_view" => actions_allowed(payload, ALTER_VIEW_ACTIONS),
        kind => EFFECT_STATEMENTS.contains(&kind),
    };
    match (allowed, kind.as_str()) {
        (true, _) => None,
        (false, UTILITY_NODE) if MATERIALIZED_VIEW_UTILITIES.contains(&keywords) => Some(format!(
            "runs {keywords} with an option other than an existence check, a full or synchronous refresh, a refresh policy or a schedule every so many hours, days or weeks"
        )),
        (false, UTILITY_NODE) => Some(format!("is {keywords}, which an effect case may not run")),
        (false, SET_NODE | RESET_NODE) => Some(
            "sets or resets something other than the time zone, ANSI mode, the time parser policy, the partition size, the result cache, query tags, the statement timeout or a session variable, or reads a setting other than the query tags of a case recording returned rows, or lists the settings in one"
                .to_owned(),
        ),
        (false, "create_table") => Some(
            "creates a table with a location, a format other than Delta or a Hive format stored in the case's schema, a SerDe, or options other than a Delta table's own keys and values, which reach files outside the case"
                .to_owned(),
        ),
        (false, CREATE_FUNCTION_NODE) => Some(
            "creates a function other than one in SQL named `f` or `f<n>` in the case's schema, which could run code or shadow a built-in a case may not call"
                .to_owned(),
        ),
        (false, "comment") => Some(format!("comments on a {keywords}, outside the case's tables")),
        (false, "cache" | "uncache") => Some(format!(
            "{kind}s a table named with its schema, which the recorder cannot mark and which may be another schema's; name the case's table alone"
        )),
        (false, "insert") => Some("writes files to a directory outside the case".to_owned()),
        (false, "alter_table" | "alter_view") => Some(
            "runs an action other than changing columns, the name, properties, keys, partitions or the query, which may reach outside the case"
                .to_owned(),
        ),
        (false, kind) => Some(format!("is a {kind} statement, which an effect case may not run")),
    }
}

/// Whether `CREATE FUNCTION` creates a SQL function the case names as its own, unqualified, so its calls reach it alone.
fn function_allowed(payload: &Value) -> bool {
    let sql = payload
        .get("language")
        .and_then(Value::as_str)
        .is_none_or(|language| language.eq_ignore_ascii_case(SQL_LANGUAGE))
        && payload
            .get("body")
            .is_some_and(|body| body.get(SQL_FUNCTION_BODY).is_some());
    (sql || class_function_allowed(payload)) && created_function(payload).is_some()
}

/// The function a `CREATE FUNCTION` payload creates, if it is one the case names as its own: unqualified, `f` or `f<n>`.
fn created_function(payload: &Value) -> Option<&str> {
    let name = payload.get("name")?;
    if QUALIFIER_FIELDS
        .iter()
        .any(|qualifier| name.get(qualifier).is_some_and(|value| !value.is_null()))
    {
        return None;
    }
    name.pointer("/name/name")?
        .as_str()
        .filter(|name| is_case_function(name))
}

/// Whether `name` is one a case gives its own function: `f`, optionally followed by a number.
fn is_case_function(name: &str) -> bool {
    name.strip_prefix(CASE_FUNCTION_PREFIX)
        .is_some_and(|number| number.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Whether every action of an `ALTER TABLE` or `ALTER VIEW` is one `allowed` names.
fn actions_allowed(payload: &Value, allowed: &[&str]) -> bool {
    let actions: &[Value] = payload
        .get("actions")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    actions.iter().all(|action| {
        action
            .as_object()
            .and_then(|fields| fields.keys().next())
            .is_some_and(|name| allowed.contains(&name.as_str()))
    })
}

/// Whether a `SET` stays inside the case: each item sets a session variable or gives a setting `EFFECT_SETTINGS` names a value; a statement under test of a case recording returned rows may also read a setting `READ_SETTINGS` names with a bare `SET key`, which parses with a null value; and a case not recording returned rows may list the settings with `SET` or `SET -v`, whose rows it never records.
fn setting_allowed(payload: &Value, case_returning: bool, returning: bool) -> bool {
    let items: &[Value] = payload
        .get("items")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let name = |item: &Value| {
        [
            "/name/identifier/name",
            "/name/subscript/this/identifier/name",
        ]
        .iter()
        .find_map(|pointer| item.pointer(pointer))
        .and_then(Value::as_str)
        .map(str::to_owned)
    };
    let allowed = |item: &Value| {
        let valued = item
            .get("value")
            .is_some_and(|value| value.get("null").is_none());
        let named = name(item);
        item.get("kind").is_some_and(|kind| !kind.is_null())
            || valued && named.as_deref().is_some_and(is_effect_setting)
            || path_setting_allowed(item)
            || !valued
                && returning
                && item.pointer("/name/identifier/name").is_some()
                && named.as_deref().is_some_and(|name| {
                    READ_SETTINGS
                        .iter()
                        .any(|setting| setting.eq_ignore_ascii_case(name))
                })
    };
    let listing = match items {
        [] => true,
        [item] => {
            item.get("value")
                .is_some_and(|value| value.get("null").is_some())
                && name(item).as_deref() == Some(SETTINGS_LIST)
        }
        _ => false,
    };
    match listing {
        true => !case_returning,
        false => items.iter().all(allowed),
    }
}

/// Whether `name` is a setting `EFFECT_SETTINGS` names, compared without case.
fn is_effect_setting(name: &str) -> bool {
    EFFECT_SETTINGS
        .iter()
        .any(|setting| setting.eq_ignore_ascii_case(name))
}

/// Whether a statement kept by its keywords names, in an `IN` or `FROM` operand, a schema other than one the case creates.
fn names_other_schema(payload: &Value, created: &BTreeSet<String>) -> bool {
    let operands: &[Value] = payload
        .get("operands")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    operands.iter().any(|operand| {
        operand
            .pointer("/property/this/var/this")
            .and_then(Value::as_str)
            .is_some_and(|word| SCHEMA_OPERANDS.contains(&word))
            && !operand
                .pointer("/property/value/table")
                .and_then(unqualified_name)
                .is_some_and(|name| created.contains(name))
    })
}

/// The name of `table`, written without a schema or catalog.
fn unqualified_name(table: &Value) -> Option<&str> {
    let qualified = QUALIFIER_FIELDS
        .iter()
        .any(|qualifier| table.get(*qualifier).is_some_and(|part| !part.is_null()));
    match qualified {
        true => None,
        false => table.pointer("/name/name").and_then(Value::as_str),
    }
}

/// Whether every partition action of an `ALTER TABLE` stays inside the case: each `SetProperty` renames or recovers partitions, and no `ADD PARTITION` gives a location.
fn partition_actions_allowed(payload: &Value) -> bool {
    let actions: &[Value] = payload
        .get("actions")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let located = actions
        .iter()
        .filter_map(|action| action.pointer("/AddPartition/location"))
        .any(|location| !location.is_null());
    !located
        && actions
            .iter()
            .filter_map(|action| action.pointer("/SetProperty/properties"))
            .filter_map(Value::as_array)
            .flatten()
            .all(|property| {
                property
                    .get(0)
                    .and_then(Value::as_str)
                    .is_some_and(|name| PARTITION_PROPERTIES.contains(&name))
                    || mask_property_allowed(property)
            })
}

/// Whether one option of `CREATE SCHEMA` is a comment, a collation or properties.
fn schema_option_allowed(property: &Value) -> bool {
    property.get("schema_comment_property").is_some()
        || property.pointer("/properties/expressions").is_some()
        || property
            .pointer("/property/this/var/this")
            .and_then(Value::as_str)
            .is_some_and(|option| NAMESPACE_OPTIONS.contains(&option))
}

/// Why the properties of a `subject`, each `key = 'value'` or a bare key to unset, the key quoted or not, set or unset what a case may not, if they do: an owner or a location key, or a value holding an address or a path.
fn properties_problem<'a>(
    subject: &str,
    properties: impl Iterator<Item = &'a Value>,
) -> Option<String> {
    properties
        .into_iter()
        .find_map(|property| match property.get("eq") {
            Some(pair) => pair_problem(subject, pair.get("left"), pair.get("right")),
            None => pair_problem(subject, Some(property), None),
        })
}

/// Why setting a `subject`'s property `key` to `value`, or unsetting it when `value` is `None`, reaches outside the case, if it does; a key or value that is not one literal or one bare name, such as adjacent literals read as one, is refused, because its text is not read.
fn pair_problem(subject: &str, key: Option<&Value>, value: Option<&Value>) -> Option<String> {
    let value: Option<&str> = match value {
        Some(value) => property_text(value),
        None => Some(""),
    };
    match (key.and_then(property_text), value) {
        (Some(key), Some(value)) => property_problem(subject, key, value),
        _ => Some(format!(
            "gives a {subject} property a key or a value that is not one literal or name"
        )),
    }
}

/// The text of a property's key or value when it is one literal or one bare name.
fn property_text(value: &Value) -> Option<&str> {
    value
        .pointer("/literal/value")
        .or_else(|| value.pointer("/identifier/name"))
        .and_then(Value::as_str)
}

/// Why the `TBLPROPERTIES` a `CREATE TABLE` or `CREATE VIEW` gives, or an `ALTER TABLE` sets or unsets, name an owner, a location, an address or a path, which would reach outside the case or put an address into the evidence, if they do.
fn table_properties_problem(kind: &str, payload: &Value) -> Option<String> {
    let (subject, clauses) = match kind {
        CREATE_TABLE_NODE => ("table", "properties"),
        "create_view" => ("view", "table_properties"),
        "alter_table" => {
            return payload
                .get("actions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find_map(action_properties_problem);
        }
        _ => return None,
    };
    properties_problem(
        subject,
        payload
            .get(clauses)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|property| property.pointer("/properties/expressions"))
            .filter_map(Value::as_array)
            .flatten(),
    )
}

/// Why one `ALTER TABLE` action sets or unsets a table property a case may not, if it does.
fn action_properties_problem(action: &Value) -> Option<String> {
    match action
        .pointer("/SetTableProperties/properties")
        .and_then(Value::as_array)
    {
        Some(pairs) => pairs.iter().find_map(table_pair_problem),
        None => properties_problem(
            "table",
            action
                .pointer("/UnsetTableProperties/properties")
                .and_then(Value::as_array)
                .into_iter()
                .flatten(),
        ),
    }
}

/// Why one `key value` pair `ALTER TABLE ... SET TBLPROPERTIES` writes sets what a case may not, if it does.
fn table_pair_problem(pair: &Value) -> Option<String> {
    pair_problem(
        "table",
        pair.get(0),
        Some(pair.get(1).unwrap_or(&Value::Null)),
    )
}

/// Why setting property `key` of a `subject` to `value`, empty when unset, reaches outside the case, if it does.
fn property_problem(subject: &str, key: &str, value: &str) -> Option<String> {
    if RESERVED_PROPERTY_KEYS
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(key))
    {
        return Some(format!(
            "sets or unsets the {subject} property `{key}`, which names an owner or a location"
        ));
    }
    let lower: String = value.to_ascii_lowercase();
    (value.starts_with(PATH_START)
        || IDENTIFYING_PROPERTY_TEXT
            .iter()
            .any(|text| lower.contains(text)))
    .then(|| format!("sets the {subject} property `{key}` to an address or a path"))
}

/// Whether a `SHOW USER FUNCTIONS` names its functions by a qualified name or a pattern holding a schema's name before a dot.
fn qualified_function_pattern(payload: &Value) -> bool {
    payload.pointer("/like/dot").is_some()
        || payload
            .pointer("/like/literal/value")
            .and_then(Value::as_str)
            .is_some_and(|pattern| pattern.contains(NAME_SEPARATOR))
}

/// Whether `CREATE TABLE` carries only properties of a Delta table the case's schema holds, `OPTIONS` only with `USING DELTA`.
fn properties_allowed(payload: &Value) -> bool {
    let properties: &[Value] = payload
        .get("properties")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let delta = properties.iter().any(|property| {
        property
            .pointer(&format!("/{FORMAT_PROPERTY}/this/identifier/name"))
            .and_then(Value::as_str)
            .is_some_and(|format| format.eq_ignore_ascii_case(TABLE_FORMAT))
    });
    properties
        .iter()
        .all(|property| property_allowed(property, delta))
}

/// Whether one `CREATE TABLE` property is one the allow-list names: a file format only Delta's, or a Hive format `STORED AS`; `ROW FORMAT DELIMITED` without a SerDe; and options only of a Delta table, each a key and a literal value no schema property would refuse.
fn property_allowed(property: &Value, delta: bool) -> bool {
    let Some(fields) = property.as_object() else {
        return false;
    };
    fields.iter().all(|(kind, value)| match kind.as_str() {
        OPTIONS_PROPERTY => delta && options_allowed(value),
        ROW_FORMAT_PROPERTY => value.get("serde").is_none_or(Value::is_null),
        FORMAT_PROPERTY => format_allowed(value),
        _ => TABLE_PROPERTIES.contains(&kind.as_str()),
    })
}

/// Whether a table's file format is Delta `USING`, or a Hive format `STORED AS`.
fn format_allowed(format: &Value) -> bool {
    let name = format
        .pointer("/this/identifier/name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let hive = format.pointer("/hive_format/boolean/value") == Some(&Value::Bool(true));
    match hive {
        true => HIVE_FORMATS
            .iter()
            .any(|hive_format| hive_format.eq_ignore_ascii_case(name)),
        false => name.eq_ignore_ascii_case(TABLE_FORMAT),
    }
}

/// Whether a materialized view statement names one view and gives only options `MATERIALIZED_VIEW_OPTIONS` and `MATERIALIZED_VIEW_VALUED_OPTIONS` name, a schedule's value a number; its view and its query's tables are judged as any statement's names are.
fn materialized_view_allowed(payload: &Value) -> bool {
    let operands: &[Value] = payload
        .get("operands")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let views = operands
        .iter()
        .filter(|operand| operand.get("table").is_some())
        .count();
    views == 1 && operands.iter().all(materialized_view_operand_allowed)
}

/// Whether one operand of a materialized view statement is its view or an option the allow-list names.
fn materialized_view_operand_allowed(operand: &Value) -> bool {
    if operand.get("table").is_some() {
        return true;
    }
    let Some(option) = operand
        .pointer("/property/this/var/this")
        .and_then(Value::as_str)
    else {
        return false;
    };
    let given = operand
        .pointer("/property/value")
        .filter(|value| !value.is_null());
    if column_operand_allowed(option, given) {
        return true;
    }
    match operand
        .pointer("/property/value")
        .filter(|value| !value.is_null())
    {
        None => MATERIALIZED_VIEW_OPTIONS.contains(&option),
        Some(value) if option == MATERIALIZED_VIEW_VALUED_OPTIONS[0] => {
            value.get("select").is_some()
        }
        Some(value) => {
            MATERIALIZED_VIEW_VALUED_OPTIONS.contains(&option)
                && value
                    .pointer("/literal/literal_type")
                    .and_then(Value::as_str)
                    == Some("number")
        }
    }
}

/// Whether every entry of `OPTIONS (...)` is a key and a literal value that name no owner, location, path or address.
fn options_allowed(options: &Value) -> bool {
    let entries: &[Value] = options
        .get("entries")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    entries.iter().all(|entry| {
        let key = entry.pointer("/key/name").and_then(Value::as_str);
        let value = entry
            .pointer("/value/literal/value")
            .and_then(Value::as_str);
        match (key, value) {
            (Some(key), Some(value)) => property_problem("table", key, value).is_none(),
            _ => false,
        }
    })
}

/// Why a statement reaches outside the case, if it does: a name qualified by a catalog or a schema the case does not create, a relation's `WITH (options)`, or a call to a function neither the allow-list names nor the case creates.
fn reach_problem(
    tree: &Value,
    (created, functions): (&BTreeSet<String>, &BTreeSet<String>),
) -> Option<String> {
    let own = |qualifier: &Value| {
        qualifier
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| created.contains(name))
    };
    match tree {
        Value::Array(items) => items
            .iter()
            .find_map(|item| reach_problem(item, (created, functions))),
        Value::Object(fields) => {
            if fields
                .get("table")
                .and_then(|table| table.get("options"))
                .and_then(Value::as_array)
                .is_some_and(|options| !options.is_empty())
            {
                return Some(
                    "passes options to a relation, which no page documents as leaving what it reads or writes unchanged"
                        .to_owned(),
                );
            }
            if fields
                .get("catalog")
                .is_some_and(|catalog| !catalog.is_null() && !own(catalog))
            {
                return Some("names an object of a catalog".to_owned());
            }
            if let Some(schema) = fields
                .get("schema")
                .filter(|schema| !own(schema))
                .and_then(|schema| schema.get("name"))
                .and_then(Value::as_str)
            {
                return Some(format!(
                    "names schema `{schema}`, where an effect case names only objects of the one it runs in"
                ));
            }
            if let Some(qualifier) = fields
                .get("dot")
                .and_then(dotted_column_qualifier)
                .filter(|qualifier| created.contains(*qualifier))
            {
                return Some(format!(
                    "qualifies a column with `{qualifier}`, a schema or catalog the case creates, which the recorder renames only where it names a relation; qualify the column by its table alone"
                ));
            }
            if let Some(name) = CALL_NODES
                .iter()
                .find_map(|node| fields.get(*node))
                .map(|call| {
                    call.get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                })
                .filter(|name| {
                    !EFFECT_FUNCTIONS.contains(&name.as_str()) && !functions.contains(name)
                })
            {
                return Some(format!("calls `{name}`, which no effect case may call"));
            }
            fields
                .values()
                .find_map(|value| reach_problem(value, (created, functions)))
        }
        _ => None,
    }
}

/// The first qualifier of a column reference written with more parts than a table and a column, such as `s1` in `s1.u.a`, which the parser reads as a field of column `u` of table `s1`.
fn dotted_column_qualifier(dot: &Value) -> Option<&str> {
    let mut base = dot.get("this")?;
    while let Some(inner) = base.get("dot") {
        base = inner.get("this")?;
    }
    base.pointer("/column/table/name")?.as_str()
}

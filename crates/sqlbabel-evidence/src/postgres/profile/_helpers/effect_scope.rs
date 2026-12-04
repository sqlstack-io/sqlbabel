//! The scope of a PostgreSQL effect case: every statement it runs is one the allow-list names, touches only objects the case creates, and calls only functions the allow-list names or SQL functions the case creates.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_semantics::postgres::profile::main::postgres_builtin_function::postgres_builtin_function;

use crate::cases::models::CaseDefinition;
use crate::postgres::profile::constants::{
    ALTER_NODE, BUILT_IN_SCHEMAS, CALL_NODES, CAST_NODE, CATALOGUE_TABLE_START,
    CLIENT_ENCODING_SETTING, CLOCK_FUNCTIONS, CLOCK_SHIELDS, COLUMN_KIND, CUSTOM_TYPE, DISCARD_ALL,
    DISCARD_UTILITY, DROP_NODE, EFFECT_FUNCTIONS, EFFECT_OBJECTS, EFFECT_SETTINGS,
    EFFECT_STATEMENTS, EFFECT_UTILITIES, EQUALITY_NODE, FIELD_FUNCTION, OUTSIDE_ALTERATIONS,
    PATH_FREE_PROBES, PUBLIC_SCHEMA, RANGE_TYPE, RESET_ALL_VERB, RETURN_NODE, ROUTINE_ACTIONS,
    ROUTINE_ALTERATIONS, ROUTINE_KINDS, ROUTINE_LANGUAGE, ROUTINE_OPTIONS, ROUTINE_RENAME_ACTION,
    ROUTINE_SCHEMA_ACTION, SCHEMA_KIND, SEARCH_PATH_SETTING, SEQUENCE_FUNCTIONS, SETTING_CALLS,
    SETTING_FUNCTION_SETTINGS, SETTING_VERBS, TRANSACTION_MODE_SETTINGS, TRANSACTION_MODE_VERBS,
    UTF8_ENCODING_NAMES, UTILITY_NODE, ZONE_FIELDS,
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
    let routines: BTreeSet<String> = trees
        .iter()
        .flat_map(|(_, tree)| routine_names(tree))
        .collect();
    let objects: BTreeSet<(String, String)> = trees
        .iter()
        .filter_map(|(_, tree)| created_object(tree))
        .collect();
    let scope = Reach {
        schemas: &schemas,
        routines: &routines,
        objects: &objects,
    };
    for (statement, tree) in &trees {
        let unknown_drop = dropped_schemas(tree)
            .into_iter()
            .find(|schema| !schemas.contains(schema))
            .map(|schema| format!("drops schema `{schema}`, which the case does not create"));
        let last = effect
            .statements
            .last()
            .is_some_and(|last| std::ptr::eq(last, *statement));
        let late_discard = (!last && discards_all(tree)).then(|| {
            "discards all session state, which resets the recorder's own settings too, before a later statement".to_owned()
        });
        let compared = effect.returning
            && effect
                .statements
                .iter()
                .any(|effect_statement| std::ptr::eq(effect_statement, *statement));
        if let Some(reason) = statement_problem(tree, &schemas, compared)
            .or(late_discard)
            .or(unknown_drop)
            .or_else(|| {
                SETTING_CALLS
                    .iter()
                    .find_map(|call| setting_text_problem(statement, *call))
            })
            .or_else(|| clock_problem(tree, false))
            .or_else(|| comment_problem(tree, &schemas))
            .or_else(|| routine_problem(tree, scope))
            .or_else(|| reach_problem(tree, scope))
        {
            problems.push(format!("{label}: `{statement}` {reason}"));
        }
    }
    let set: Vec<(String, Vec<String>)> =
        trees.iter().flat_map(|(_, tree)| settings(tree)).collect();
    if set
        .iter()
        .any(|(setting, _)| setting == SEARCH_PATH_SETTING)
    {
        for probe in effect.state.iter().filter(
            |probe| !matches!(probe.catalogue, Some(kind) if PATH_FREE_PROBES.contains(&kind)),
        ) {
            problems.push(format!(
                "{label}: the probe of `{}` reads names through the search path the case moves, which the recorder's probes after its statements keep",
                probe.table.as_deref().unwrap_or("its catalogue")
            ));
        }
    }
    let foreign_encoding = set
        .iter()
        .any(|(setting, values)| setting == CLIENT_ENCODING_SETTING && foreign(values));
    if foreign_encoding
        && !trees
            .iter()
            .all(|(statement, tree)| ascii_only(statement, tree))
    {
        problems.push(format!(
            "{label}: sets a client encoding other than UTF-8 and may write text beyond ASCII, which the recorder would read in that encoding"
        ));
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

/// The one exemption from the no-`;` rule, since `BEGIN ATOMIC` ends each inner statement with one: one `CREATE FUNCTION` with that body, as PostgreSQL's parser reads it; widen it to no other statement.
pub(crate) fn begin_atomic_function(statement: &str) -> bool {
    let Ok(parsed) = sqlbabel_syntax_postgres::parse_strict(statement) else {
        return false;
    };
    let [statement] = parsed.statements.as_slice() else {
        return false;
    };
    serde_json::to_value(statement).is_ok_and(|tree| {
        tree.get("create_function")
            .and_then(|created| created.get("body"))
            .is_some_and(|body| body.get("Statements").is_some())
    })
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

/// Why a statement's text calls the setting function `function` other than on a plain string literal naming an allowed setting, followed by one of `followers`: the parser folds `E''`, `U&''` and dollar-quoted strings into the literal node the call check reads, so the text decides; a comment or a cast there refuses too.
fn setting_text_problem(statement: &str, (function, followers): (&str, &[char])) -> Option<String> {
    let lower = statement.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let refusal = Some(format!("calls `{function}`, which no effect case may call"));
    let mut from = 0;
    while let Some(found) = lower[from..].find(function) {
        let start = from + found;
        from = start + function.len();
        let word = |at: usize| {
            bytes
                .get(at)
                .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        };
        if (start > 0 && word(start - 1)) || word(from) {
            continue;
        }
        let rest = lower[from..].trim_start();
        let Some(rest) = rest.strip_prefix('(') else {
            return refusal;
        };
        let rest = rest.trim_start();
        let named = SETTING_FUNCTION_SETTINGS
            .iter()
            .find_map(|setting| rest.strip_prefix(format!("'{setting}'").as_str()));
        match named.map(str::trim_start) {
            Some(after) if after.starts_with(followers) => {}
            _ => return refusal,
        }
    }
    None
}

/// Why a statement is outside the allow-list, if it is; a SELECT other than SELECT INTO only where the case compares the rows it returns (`compared`), so no query runs unchecked.
fn statement_problem(tree: &Value, schemas: &BTreeSet<String>, compared: bool) -> Option<String> {
    let (kind, payload) = tree.as_object()?.iter().next()?;
    let object = payload
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let allowed = match kind.as_str() {
        UTILITY_NODE => EFFECT_UTILITIES.contains(&object) && setting_allowed(payload, schemas),
        "create_view" => true,
        "select" => compared || !payload.get("into").is_none_or(Value::is_null),
        "create_function" => true,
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

/// Whether a utility statement names only settings the case may set: SET, RESET and SHOW of a named setting, SET of the path to schemas in `schemas` and `public` (a RESET of the path names none, so it is refused), RESET ALL, and SET TRANSACTION or SET SESSION CHARACTERISTICS AS TRANSACTION of the transaction modes; nothing for other utilities.
fn setting_allowed(payload: &Value, schemas: &BTreeSet<String>) -> bool {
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
                if verb == Some(RESET_ALL_VERB) {
                    return words.len() == 1;
                }
                if verb.is_some_and(|verb| TRANSACTION_MODE_VERBS.contains(&verb)) {
                    return words.len() > 1 && words[1..].iter().all(transaction_mode);
                }
                match words.get(1).and_then(setting_name) {
                    Some(SEARCH_PATH_SETTING) => path_allowed(&words[2..], schemas),
                    _ => {
                        verb.is_some_and(|verb| SETTING_VERBS.contains(&verb))
                            && words.get(1).is_some_and(named)
                    }
                }
            }) && !operands.is_empty()
        }
        _ => true,
    }
}

/// Whether `mode`, one `(setting, value)` pair of `SET TRANSACTION` or `SET SESSION CHARACTERISTICS AS TRANSACTION`, sets a transaction mode.
fn transaction_mode(mode: &Value) -> bool {
    mode.get("tuple")
        .and_then(|tuple| tuple.get("expressions"))
        .and_then(Value::as_array)
        .and_then(|pair| pair.first())
        .and_then(|name| name.get("identifier"))
        .and_then(|identifier| identifier.get("name"))
        .and_then(Value::as_str)
        .is_some_and(|name| TRANSACTION_MODE_SETTINGS.contains(&name))
}

/// The setting a `SET` or `RESET` names, as written.
fn setting_name(word: &Value) -> Option<&str> {
    word.get("identifier")?.get("name")?.as_str()
}

/// Whether a path of `entries` names only schemas in `schemas` and `public`, at least one: never `pg_catalog`, `pg_temp` or `"$user"`, which would move where unqualified names resolve outside the case.
fn path_allowed(entries: &[Value], schemas: &BTreeSet<String>) -> bool {
    !entries.is_empty()
        && entries.iter().all(|entry| {
            let name = entry
                .get("literal")
                .and_then(|literal| literal.get("value"))
                .or_else(|| {
                    entry
                        .get("identifier")
                        .and_then(|identifier| identifier.get("name"))
                })
                .and_then(Value::as_str);
            name.is_some_and(|name| name == PUBLIC_SCHEMA || schemas.contains(name))
        })
}

/// Whether `tree` is `DISCARD ALL` or `RESET ALL`, either of which resets the recorder's own session settings.
fn discards_all(tree: &Value) -> bool {
    let Some(utility) = tree.get(UTILITY_NODE) else {
        return false;
    };
    let reset_all = utility
        .get("operands")
        .and_then(Value::as_array)
        .and_then(|operands| operands.first())
        .and_then(|operand| operand.get("tuple"))
        .and_then(|tuple| tuple.get("expressions"))
        .and_then(Value::as_array)
        .and_then(|words| words.first())
        .and_then(|word| word.get("var"))
        .and_then(|var| var.get("this"))
        .and_then(Value::as_str)
        == Some(RESET_ALL_VERB);
    if reset_all {
        return true;
    }
    let discarded = utility
        .get("operands")
        .and_then(Value::as_array)
        .and_then(|operands| operands.first())
        .and_then(|operand| operand.get("var"))
        .and_then(|var| var.get("this"))
        .and_then(Value::as_str);
    utility.get("kind").and_then(Value::as_str) == Some(DISCARD_UTILITY)
        && discarded.is_some_and(|what| what.eq_ignore_ascii_case(DISCARD_ALL))
}

/// Why a statement reaches outside the case, if it does: a name qualified by a catalogue or by a schema the case did not create, a type so qualified, as `DROP DOMAIN` and `DROP TYPE` name theirs, a table of the system catalogue, an alteration of owners, tablespaces or schemas, or a call the allow-list does not name.
fn reach_problem(tree: &Value, scope: Reach<'_>) -> Option<String> {
    let schemas = scope.schemas;
    match tree {
        Value::Array(items) => items.iter().find_map(|item| reach_problem(item, scope)),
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
            if let Some(name) = fields
                .get("data_type")
                .filter(|kind| kind.as_str() == Some(CUSTOM_TYPE))
                .and(fields.get("name"))
                .and_then(Value::as_str)
                && let Some((schema, _)) = name.to_ascii_lowercase().rsplit_once('.')
                && !schemas.contains(schema)
            {
                return Some(format!(
                    "names type `{name}` outside the schemas the case creates"
                ));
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
                && !(action == ROUTINE_SCHEMA_ACTION
                    && (routine_kind(fields.get("kind")) || moves_own_object(fields, scope)))
            {
                return Some(format!("uses {action}, which reaches outside the case"));
            }
            if let Some(call) = CALL_NODES.iter().find_map(|node| fields.get(*node))
                && let Some(reason) = call_problem(call, scope)
            {
                return Some(reason);
            }
            fields
                .values()
                .find_map(|field| reach_problem(field, scope))
        }
        _ => None,
    }
}

/// Why a statement reads the clock where its value could reach a result: a clock reading outside `pg_typeof`, `extract` of a zone field and an equality of two clock readings; `shielded` once inside one of them.
fn clock_problem(tree: &Value, shielded: bool) -> Option<String> {
    let fields = match tree {
        Value::Array(items) => return items.iter().find_map(|item| clock_problem(item, shielded)),
        Value::Object(fields) => fields,
        _ => return None,
    };
    if let Some(call) = CALL_NODES.iter().find_map(|node| fields.get(*node)) {
        let name = call_name(call);
        if CLOCK_FUNCTIONS.contains(&name.as_str()) && !shielded {
            return Some(format!(
                "reads `{name}` where its value, which differs between the engines' clocks, could reach a result; only pg_typeof, extract of a zone field or an equality of two clock readings may read it"
            ));
        }
        let zone_field = call
            .get("args")
            .and_then(|args| args.get(0))
            .and_then(|arg| arg.get("literal"))
            .and_then(|literal| literal.get("value"))
            .and_then(Value::as_str)
            .is_some_and(|field| ZONE_FIELDS.contains(&field.to_ascii_lowercase().as_str()));
        let shields =
            CLOCK_SHIELDS.contains(&name.as_str()) || (name == FIELD_FUNCTION && zone_field);
        return clock_problem(call, shielded || shields);
    }
    if let Some(equality) = fields.get(EQUALITY_NODE)
        && ["left", "right"]
            .iter()
            .all(|side| equality.get(*side).is_some_and(clock_reading))
    {
        return None;
    }
    fields
        .values()
        .find_map(|field| clock_problem(field, shielded))
}

/// Whether `tree` is a clock reading, cast any number of times.
fn clock_reading(tree: &Value) -> bool {
    if let Some(cast) = tree.get(CAST_NODE) {
        return cast.get("this").is_some_and(clock_reading);
    }
    CALL_NODES
        .iter()
        .find_map(|node| tree.get(*node))
        .is_some_and(|call| CLOCK_FUNCTIONS.contains(&call_name(call).as_str()))
}

/// A call's function name, lower case.
fn call_name(call: &Value) -> String {
    call.get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Why a function call could reach outside the case: a function neither the allow-list names nor the case creates, a qualified function outside the case's schemas, or a sequence function whose sequence is no string literal naming one the case may create.
fn call_problem(call: &Value, scope: Reach<'_>) -> Option<String> {
    let schemas = scope.schemas;
    let name = call
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.contains('.') {
        return match name.split('.').collect::<Vec<_>>()[..] {
            [schema, routine] if schemas.contains(schema) && scope.routines.contains(routine) => {
                None
            }
            [_, _] => Some(format!(
                "calls `{name}`, which is no function the case creates in a schema it creates"
            )),
            _ => Some("names an object of another database".to_owned()),
        };
    }
    if scope.routines.contains(&name) {
        return None;
    }
    let refused_call = || Some(format!("calls `{name}`, which no effect case may call"));
    if !EFFECT_FUNCTIONS.contains(&name.as_str()) {
        return refused_call();
    }
    if SETTING_CALLS.iter().any(|(function, _)| *function == name) {
        let setting = call
            .get("args")
            .and_then(|args| args.get(0))
            .and_then(|arg| arg.get("literal"))
            .filter(|literal| literal.get("literal_type").and_then(Value::as_str) == Some("string"))
            .and_then(|literal| literal.get("value"))
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase);
        return match setting {
            Some(setting) if SETTING_FUNCTION_SETTINGS.contains(&setting.as_str()) => None,
            _ => refused_call(),
        };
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

/// What a statement may reach: the schemas the case creates, and the names of the SQL functions it creates or renames one to.
#[derive(Clone, Copy)]
struct Reach<'a> {
    schemas: &'a BTreeSet<String>,
    routines: &'a BTreeSet<String>,
    objects: &'a BTreeSet<(String, String)>,
}

/// The kind and lower-case name of the object a statement creates outside the routines, or the new name `ALTER ... RENAME TO` gives one: a table, a view or materialized view, or what `CREATE kind` makes, such as a type, domain or collation; never a schema.
fn created_object(tree: &Value) -> Option<(String, String)> {
    let (node, payload) = tree.as_object()?.iter().next()?;
    let kind = match node.as_str() {
        "create_table" => "TABLE".to_owned(),
        "create_view" if payload.get("materialized") == Some(&Value::Bool(true)) => {
            "MATERIALIZED VIEW".to_owned()
        }
        "create_view" => "VIEW".to_owned(),
        "create_object" | ALTER_NODE => payload.get("kind")?.as_str()?.to_owned(),
        _ => return None,
    };
    if kind == SCHEMA_KIND || routine_kind(payload.get("kind")) {
        return None;
    }
    let name = match node.as_str() {
        ALTER_NODE
            if payload.get("action").and_then(Value::as_str) == Some(ROUTINE_RENAME_ACTION) =>
        {
            payload
                .get("operands")?
                .as_array()?
                .last()?
                .get("identifier")?
                .get("name")?
                .as_str()?
                .to_ascii_lowercase()
        }
        ALTER_NODE => return None,
        _ => name_of(payload.get("name")?)?,
    };
    Some((kind, name))
}

/// Whether an `ALTER kind name SET SCHEMA schema` moves an object the case created, or renamed to that name, of that kind, into a schema the case creates. A name pg_catalog also holds, which an unqualified name may find first, cannot move what the case does not own, since the recorder's role owns no object outside the case's database.
fn moves_own_object(fields: &serde_json::Map<String, Value>, scope: Reach<'_>) -> bool {
    let kind = fields
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let name = fields.get("name").and_then(name_of);
    let schema = fields
        .get("operands")
        .and_then(Value::as_array)
        .and_then(|operands| operands.last())
        .and_then(|operand| operand.get("identifier")?.get("name")?.as_str())
        .map(str::to_ascii_lowercase);
    match (name, schema) {
        (Some(name), Some(schema)) => {
            scope.schemas.contains(&schema) && scope.objects.contains(&(kind.to_owned(), name))
        }
        _ => false,
    }
}

/// Whether an object kind names a function: `FUNCTION` or `ROUTINE`.
fn routine_kind(kind: Option<&Value>) -> bool {
    kind.and_then(Value::as_str)
        .is_some_and(|kind| ROUTINE_KINDS.contains(&kind))
}

/// The names a statement gives SQL functions: the one `CREATE FUNCTION` creates, the new name `ALTER FUNCTION ... RENAME TO` gives, or the name of a range type `CREATE TYPE ... AS RANGE` creates, which its constructors take unless pg_catalog holds a function of that name, lower case.
fn routine_names(tree: &Value) -> Vec<String> {
    if let Some(created) = tree.get("create_function") {
        return created.get("name").and_then(name_of).into_iter().collect();
    }
    if let Some(created) = tree.get("create_object").filter(|created| {
        (
            created.get("kind").and_then(Value::as_str),
            created.get("source").and_then(Value::as_str),
        ) == (Some(RANGE_TYPE.0), Some(RANGE_TYPE.1))
    }) {
        return created
            .get("name")
            .and_then(name_of)
            .filter(|name| !postgres_builtin_function(name))
            .into_iter()
            .collect();
    }
    let renamed = tree
        .get("alter_object")
        .filter(|altered| routine_kind(altered.get("kind")))
        .filter(|altered| {
            altered.get("action").and_then(Value::as_str) == Some(ROUTINE_RENAME_ACTION)
        });
    renamed
        .and_then(|altered| altered.get("operands")?.as_array()?.last())
        .and_then(|operand| operand.get("identifier")?.get("name")?.as_str())
        .map(str::to_ascii_lowercase)
        .into_iter()
        .collect()
}

/// Why a statement that creates, alters or drops a function reaches outside the case: what `created_routine_problem` names, a function the case does not create, an alteration other than a new name, a schema the case creates or the NULL-input behaviour.
fn routine_problem(tree: &Value, scope: Reach<'_>) -> Option<String> {
    if let Some(created) = tree.get("create_function") {
        return created_routine_problem(created, scope);
    }
    let (kind, payload) = tree.as_object()?.iter().next()?;
    let dropped = kind == DROP_NODE;
    if !(dropped || kind == ALTER_NODE) || !routine_kind(payload.get("kind")) {
        return None;
    }
    let operands: &[Value] = payload
        .get(if dropped { "objects" } else { "operands" })
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let named: &[Value] = match dropped {
        true => operands,
        false => operands.get(..1).unwrap_or_default(),
    };
    for object in named {
        let name = object
            .get("function")
            .or_else(|| object.get("identifier"))
            .and_then(|node| node.get("name")?.as_str())
            .map(str::to_ascii_lowercase);
        let Some(name) = name else {
            return Some("names no function".to_owned());
        };
        let routine = name.rsplit('.').next().unwrap_or_default();
        if !scope.routines.contains(routine) {
            return Some(format!(
                "names function `{name}`, which the case does not create"
            ));
        }
    }
    if dropped {
        return None;
    }
    match payload.get("action").and_then(Value::as_str) {
        Some(ROUTINE_SCHEMA_ACTION) => {
            let schema = operands
                .last()
                .and_then(|operand| operand.get("identifier")?.get("name")?.as_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            (!scope.schemas.contains(&schema)).then(|| {
                format!("moves a function to schema `{schema}`, which the case does not create")
            })
        }
        Some(action) if ROUTINE_ACTIONS.contains(&action) => None,
        Some(action) => Some(format!(
            "alters a function with {action}, which an effect case may not"
        )),
        None => operands.iter().skip(1).find_map(|operand| {
            let word = option_word(operand).unwrap_or_default();
            (!ROUTINE_ALTERATIONS.contains(&word))
                .then(|| format!("alters a function's `{word}`, which an effect case may not"))
        }),
    }
}

/// Why a `CREATE FUNCTION` reaches outside the case: a name `pg_catalog` holds, which every call reaches first, a language other than SQL, an option beyond the language, body, NULL-input behaviour and volatility, or a body statement the case may not run, a plain query or `RETURN` aside, whether the body is a string or a `BEGIN ATOMIC` block.
fn created_routine_problem(created: &Value, scope: Reach<'_>) -> Option<String> {
    let name = created.get("name").and_then(name_of).unwrap_or_default();
    if postgres_builtin_function(&name) {
        return Some(format!(
            "creates `{name}`, which pg_catalog holds and every call reaches first"
        ));
    }
    let sql_body = created
        .get("body")
        .is_some_and(|body| body.get("Return").is_some() || body.get("Statements").is_some());
    let language = match created.get("language").and_then(Value::as_str) {
        Some(language) => language,
        None if sql_body => ROUTINE_LANGUAGE,
        None => "",
    };
    if !language.eq_ignore_ascii_case(ROUTINE_LANGUAGE) {
        return Some(format!(
            "creates a function in language `{language}`, whose body this check cannot read"
        ));
    }
    let options: &[Value] = created
        .get("options")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    if let Some(word) = options
        .iter()
        .map(|option| option_word(option).unwrap_or_default())
        .find(|word| !ROUTINE_OPTIONS.contains(word))
    {
        return Some(format!(
            "creates a function with `{word}`, which an effect case may not set"
        ));
    }
    let body = created.get("body");
    let statements: Vec<Value> = match body.and_then(|body| body.get("StringLiteral")) {
        Some(Value::String(text)) => match sqlbabel_syntax_postgres::parse_strict(text) {
            Ok(parsed) => parsed
                .statements
                .iter()
                .map(|statement| serde_json::to_value(statement).unwrap_or_default())
                .collect(),
            Err(error) => {
                return Some(format!(
                    "has a function body the PostgreSQL parser cannot read: {error:?}"
                ));
            }
        },
        _ => body
            .and_then(|body| body.get("Statements"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    };
    statements
        .iter()
        .find_map(|tree| body_statement_problem(tree, scope))
}

/// Why one statement of a function's body reaches outside the case: a plain query or `RETURN` runs anywhere a call does, any other statement as the case's own statements may.
fn body_statement_problem(tree: &Value, scope: Reach<'_>) -> Option<String> {
    let plain = tree.get(RETURN_NODE).is_some()
        || tree
            .get("select")
            .is_some_and(|select| select.get("into").is_none_or(Value::is_null));
    let kind = match (plain, discards_all(tree)) {
        (true, _) => None,
        (false, true) => Some("discards all session state".to_owned()),
        (false, false) => statement_problem(tree, scope.schemas, false),
    };
    kind.or_else(|| routine_problem(tree, scope))
        .or_else(|| reach_problem(tree, scope))
        .map(|reason| format!("has a function body statement that {reason}"))
}

/// The keyword of an option written as a tuple, as `(STRICT)` or `(LANGUAGE 'sql')` are.
fn option_word(option: &Value) -> Option<&str> {
    option
        .get("tuple")?
        .get("expressions")?
        .get(0)?
        .get("var")?
        .get("this")?
        .as_str()
}

/// Each setting `tree` SETs, lower case, with the values it writes: nothing for a statement other than SET.
fn settings(tree: &Value) -> Vec<(String, Vec<String>)> {
    let Some(utility) = tree.get(UTILITY_NODE) else {
        return Vec::new();
    };
    if utility.get("kind").and_then(Value::as_str) != Some("SET") {
        return Vec::new();
    }
    let operands: &[Value] = utility
        .get("operands")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    operands
        .iter()
        .filter_map(|operand| {
            let words = operand
                .get("tuple")
                .and_then(|tuple| tuple.get("expressions"))
                .and_then(Value::as_array)?;
            let setting = words.get(1).and_then(setting_name)?.to_ascii_lowercase();
            let values: Vec<String> = words.iter().skip(2).filter_map(word_value).collect();
            Some((setting, values))
        })
        .collect()
}

/// An encoding name as PostgreSQL reads it: lower case, every character but letters and digits dropped.
fn encoding_name(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

/// The text of one word a SET writes: a literal's value or an identifier's name.
fn word_value(word: &Value) -> Option<String> {
    word.get("literal")
        .and_then(|literal| literal.get("value"))
        .or_else(|| {
            word.get("identifier")
                .and_then(|identifier| identifier.get("name"))
        })
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Whether any of `values` names an encoding other than UTF-8.
fn foreign(values: &[String]) -> bool {
    values
        .iter()
        .any(|value| !UTF8_ENCODING_NAMES.contains(&encoding_name(value).as_str()))
}

/// Whether `statement` can write only ASCII text: its source is ASCII, it holds no escape string (`E'…'` or `U&'…'`), whose escapes write any character, and it calls no function, such as `chr`, which can.
fn ascii_only(statement: &str, tree: &Value) -> bool {
    let lower = statement.to_ascii_lowercase();
    let escape = lower
        .match_indices("e'")
        .chain(lower.match_indices("u&'"))
        .any(|(at, _)| {
            lower[..at].chars().next_back().is_none_or(|before| {
                !(before.is_ascii_alphanumeric() || before == '_' || before == '\'')
            })
        });
    statement.is_ascii() && !escape && !calls_any(tree)
}

/// Whether `tree` calls a function anywhere.
fn calls_any(tree: &Value) -> bool {
    match tree {
        Value::Array(items) => items.iter().any(calls_any),
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| CALL_NODES.contains(&key.as_str()) || calls_any(value)),
        _ => false,
    }
}

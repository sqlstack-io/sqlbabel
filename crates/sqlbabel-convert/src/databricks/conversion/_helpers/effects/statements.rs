//! One statement of an effect case as DuckDB SQL, by its kind.

use crate::analysis::main::conversion_depth::conversion_depth;
use serde_json::{Value, json};
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::databricks::clocks::constants::{CLOCK_DEFAULT_REASON, CLOCK_IN_TRANSACTION_REASON};
use crate::databricks::clocks::constants::{
    SCRIPT_ZONE_DETAIL, SCRIPT_ZONE_REASON, ZONE_INSTANT_READERS, ZONE_MIDNIGHT_ARGUMENT,
    ZONE_RECORDED_INSTANT, ZONE_RECORDED_MIDNIGHTS, ZONE_RECORDED_READS,
    ZONE_RECORDED_TIMESTAMP_ARGUMENTS,
};
use crate::databricks::clocks::main::_reads_clock::reads_clock;
use crate::databricks::conversion::_helpers::effects::alter::alter_table;
use crate::databricks::conversion::_helpers::effects::ansi::without_ansi;
use crate::databricks::conversion::_helpers::effects::catalog::Catalog;
use crate::databricks::conversion::_helpers::effects::functions::{
    case_calls, create_function, drop_function, inlined,
};
use crate::databricks::conversion::_helpers::effects::listings::{describe, show};
use crate::databricks::conversion::_helpers::effects::masks::masked_reads;
use crate::databricks::conversion::_helpers::effects::materialized::after_materialized;
use crate::databricks::conversion::_helpers::effects::namespaces::{drop_schema, use_namespace};
use crate::databricks::conversion::_helpers::effects::objects::{
    alter_view, comment, create_table, create_view, drop_table, drop_view,
};
use crate::databricks::conversion::_helpers::effects::parser_policy::under_policy;
use crate::databricks::conversion::_helpers::effects::rejected::{
    atomic_block, cache_table, missing_raise, rejected_insert,
};
use crate::databricks::conversion::_helpers::effects::rows::{
    delete, insert, merge, truncate, update,
};
use crate::databricks::conversion::_helpers::effects::schemas::{alter_object, create_schema};
use crate::databricks::conversion::_helpers::effects::session::{declare, reset, set, utility};
use crate::databricks::conversion::_helpers::support::tree::{node_kind, refused, refused_syntax};
use crate::databricks::conversion::constants::{
    CALL_KINDS, COLLATION_KIND, COMPARISON_KINDS, COMPARISON_OPERANDS, DATE_FUNCTION_RULE,
    FOREIGN_KEYED_STATEMENTS, INSERT_KIND, LOWER_CASE_COLLATION, LOWER_CASE_SESSION_STATEMENTS,
    MAX_TREE_DEPTH, MOVED_STATEMENTS, RETURNED_UTILITIES, TIMESTAMP_TYPE_NODE, UNCACHE_KIND,
    UTC_ZONE_NAMES,
};
use crate::databricks::conversion::main::statement_keys::statement_keys;
use crate::databricks::conversion::models::{DatabricksType, SearchPath};
use crate::databricks::settings::constants::{
    ANSI_SETTING, PARSER_SETTING, SEARCH_PATH_STATEMENTS,
};
use crate::databricks::statement_keys::main::_refusal_keys::refusal_keys;

/// `tree` as DuckDB SQL, the catalog updated with what it defines.
pub(crate) fn effect_statement(
    tree: &Expression,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if conversion_depth(tree)? > MAX_TREE_DEPTH {
        return Err(refused(
            "statement",
            format!("the statement nests beyond the {MAX_TREE_DEPTH} levels conversion accepts"),
        ));
    }
    let node = serde_json::to_value(tree)
        .map_err(|error| refused("statement", format!("the tree does not serialise: {error}")))?;
    effect_node(node, (catalog, log))
}

/// What a statement runs as under a search path `SET PATH` set other than the default, `None` where it converts as under the default path. Only an INSERT and the session statements convert. A call of a temporary function the case created is refused, as `SYSTEM_PATH` leaves out the session's functions. Under `SYSTEM_PATH` alone, a call of the case's other functions fails as of a missing routine, as Databricks resolves the name only on the built-in functions.
fn under_search_path(
    node: &Value,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<Option<String>, Refusal> {
    let Some((path, key)) = catalog.path else {
        return Ok(None);
    };
    let kind = node_kind(node).map_or("statement", |(kind, _)| kind);
    if !SEARCH_PATH_STATEMENTS.contains(&kind) {
        return Err(refused_syntax(
            key,
            "no rule converts this statement after SET PATH set a search path other than the default".to_owned(),
        ));
    }
    let called = case_calls(node, catalog);
    if called.iter().any(|function| function.temporary) {
        return Err(refused_syntax(
            key,
            "no rule converts a call of a temporary function after SET PATH left the session's functions off the search path".to_owned(),
        ));
    }
    match (path, called.first()) {
        (SearchPath::System, Some(function)) => Ok(Some(missing_raise(
            &format!("the routine `{}` on the search path", function.name),
            log,
        ))),
        _ => Ok(None),
    }
}

/// The statement `node`, a parsed tree as JSON, as DuckDB SQL, the catalog updated with what it defines.
pub(crate) fn effect_node(
    node: Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if catalog.in_transaction && reads_clock(&node) {
        return Err(refused("statement", CLOCK_IN_TRANSACTION_REASON.to_owned()));
    }
    if let Some(raised) = under_search_path(&node, (catalog, log))? {
        return Ok(raised);
    }
    let node = match node_kind(&node) {
        Some(("create_function", _)) => node,
        Some((kind @ ("create_table" | "alter_table"), _)) if defaults_read_clock(&node) => {
            return Err(refused(kind, CLOCK_DEFAULT_REASON.to_owned()));
        }
        Some((kind @ ("create_view" | "alter_view"), _)) => {
            let kind = kind.to_owned();
            let node = masked_reads(node, catalog)?;
            if !matches!(inlined(&node, (catalog, log)), Ok(same) if same == node) {
                return Err(refused(
                    &kind,
                    "no rule converts a view that calls a SQL function the case created, which Databricks resolves each time the view is read"
                        .to_owned(),
                ));
            }
            node
        }
        Some((kind @ ("create_table" | "alter_table"), _))
            if defaults_call_case_functions(&node, (catalog, log)) =>
        {
            return Err(refused(
                kind,
                "no rule converts a column default that calls a SQL function the case created, which Databricks rejects: a default calls only built-in functions"
                    .to_owned(),
            ));
        }
        _ => inlined(&masked_reads(node, catalog)?, (catalog, log))?,
    };
    let node = match catalog.lower_case_session {
        true => lower_case_session(node)?,
        false => node,
    };
    let session_statement = matches!(
        node_kind(&node),
        Some(("set_statement" | "reset_statement", _))
    );
    let without_ansi_mode = catalog.ansi_off
        && catalog
            .unreset
            .iter()
            .all(|(setting, _)| setting == ANSI_SETTING);
    let (node, parser_error) = match (catalog.unreset.as_slice(), session_statement) {
        ([(setting, _)], false) if setting == PARSER_SETTING => {
            under_policy(node, catalog.parser_policy.as_deref())?
        }
        ([(_, key)], false) if without_ansi_mode => (without_ansi(node, key)?, None),
        ([(setting, key), ..], false) => {
            return Err(refused_syntax(
                key,
                format!(
                    "no rule converts a statement after SET {setting} changed how Databricks evaluates it"
                ),
            ));
        }
        _ => (node, None),
    };
    let Some((kind, payload)) = node_kind(&node) else {
        return Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        ));
    };
    if let Some(key) = catalog.foreign_key
        && !(FOREIGN_KEYED_STATEMENTS.contains(&kind)
            && payload.get("or_replace") != Some(&Value::Bool(true)))
    {
        return Err(refused_syntax(
            key,
            "no rule converts a statement after an informational foreign key, which may drop, replace or describe the tables and keys it ties"
                .to_owned(),
        ));
    }
    if catalog
        .relations
        .iter()
        .any(|relation| relation.materialized)
    {
        for view in after_materialized(kind, payload, catalog)? {
            if !catalog.stale_views.contains(&view) {
                catalog.stale_views.push(view);
            }
        }
    }
    if let Some(position) = &catalog.position
        && !moved_statement(kind, payload)
    {
        return Err(own_key(
            refused(
                kind,
                format!(
                    "no rule converts this statement after USE moved the session to `{}`, where its names may resolve otherwise",
                    position.schema_key()
                ),
            ),
            kind,
            &node,
        ));
    }
    if let Some(sql) = rejected_insert((kind, payload), (catalog, log)) {
        return Ok(sql);
    }
    let convert: Convert = match kind {
        "create_table" => create_table,
        "create_view" => create_view,
        "alter_table" => alter_table,
        "alter_view" => alter_view,
        "drop_table" => drop_table,
        "drop_view" => drop_view,
        "comment" => comment,
        "insert" => insert,
        "update" => update,
        "delete" => delete,
        "merge" => merge,
        "truncate" => truncate,
        "declare" => declare,
        "set_statement" => set,
        "reset_statement" => reset,
        "utility_statement" => utility,
        "create_schema" => create_schema,
        "alter_object" => alter_object,
        "show" => show,
        "describe" => describe,
        "drop_schema" => drop_schema,
        "use" => use_namespace,
        "create_function" => create_function,
        "drop_function" => drop_function,
        "scripting_block" => atomic_block,
        "cache" | UNCACHE_KIND => return cache_table(kind, payload, (catalog, log)),
        kind => {
            return Err(own_key(
                refused(kind, format!("no rule converts a {kind} statement")),
                kind,
                &node,
            ));
        }
    };
    if let Some(zone) = catalog
        .zone
        .as_deref()
        .filter(|zone| !UTC_ZONE_NAMES.contains(zone))
        && reads_times(payload, convert, catalog)
        && !zone_read_recorded(payload, catalog)
    {
        let reason = format!("{SCRIPT_ZONE_REASON} `{zone}`, {SCRIPT_ZONE_DETAIL}");
        return Err(match catalog.zone_key {
            Some(key) => refused_syntax(key, reason),
            None => own_key(refused(kind, reason), kind, &node),
        });
    }
    let sql = convert(payload, (catalog, log)).map_err(|refusal| own_key(refusal, kind, &node))?;
    Ok(parser_error.unwrap_or(sql))
}

/// A refusal of the whole statement `node`, of kind `kind`, under the statement's own key, so it counts against that statement's form alone and not every form the node kind covers; any other refusal as it is. The own key is the first statement key `refusal_keys` holds: an ALTER TABLE's actions or a SET's items parse only as one kind repeated, so they share it. Each of those keys has a `syntax:` link or a `[[no_form]]` entry in coverage/translation-databricks/form-links.toml.
pub(crate) fn own_key(mut refusal: Refusal, kind: &str, node: &Value) -> Refusal {
    let whole: Construct = Construct::new(ConstructFamily::Node, kind);
    if refusal.construct.as_ref() == Some(&whole)
        && let Some(key) = statement_keys(node)
            .into_iter()
            .find(|key| refusal_keys().contains(key))
    {
        refusal.construct = Some(Construct::new(ConstructFamily::Syntax, key));
    }
    refusal
}

/// Whether the statement `payload` of kind `kind` may run after `USE` moved the session: a `USE`, a `SHOW`, a `CREATE` or `DROP CATALOG`, a `CREATE TABLE` of its own columns or an `INSERT` of `VALUES`, whose names resolve where the session moved to.
fn moved_statement(kind: &str, payload: &Value) -> bool {
    let set = |name: &str| payload.get(name).is_some_and(|value| !value.is_null());
    MOVED_STATEMENTS.contains(&kind)
        && match kind {
            "create_table" => !set("as_select") && !set("clone_source"),
            "insert" => !set("query") && !set("source"),
            "utility_statement" => payload
                .get("kind")
                .and_then(Value::as_str)
                .is_some_and(|utility| RETURNED_UTILITIES.contains(&utility)),
            _ => true,
        }
}

/// The statement `node` under `SET COLLATION UTF8_LCASE`: a session statement, or an INSERT whose string literals stand only as an operand of a comparison, which then compares by its lower case, or as a value the INSERT stores. Any other statement, or a string literal anywhere else, such as a function's argument whose result the collation may change, is refused.
fn lower_case_session(mut node: Value) -> Result<Value, Refusal> {
    let kind = node_kind(&node)
        .map_or("statement", |(kind, _)| kind)
        .to_owned();
    if !LOWER_CASE_SESSION_STATEMENTS.contains(&kind.as_str()) {
        return Err(own_key(
            refused(
                &kind,
                format!(
                    "no rule converts a {kind} statement under the session collation UTF8_LCASE"
                ),
            ),
            &kind,
            &node,
        ));
    }
    if kind == INSERT_KIND {
        node = lower_case_literals(node, false)?;
    }
    Ok(node)
}

/// `node` with each string literal it compares marked `COLLATE UTF8_LCASE`, as a UTF8_LCASE session compares it; a string literal that is not a comparison's operand is refused unless `stored`, a value a SELECT list or VALUES row returns as it is.
fn lower_case_literals(node: Value, stored: bool) -> Result<Value, Refusal> {
    let text = |value: &Value| {
        value
            .pointer("/literal/literal_type")
            .and_then(Value::as_str)
            == Some("string")
    };
    if text(&node) {
        return match stored {
            true => Ok(node),
            false => Err(refused(
                COLLATION_KIND,
                "no rule shows how the session collation UTF8_LCASE changes this string literal's use"
                    .to_owned(),
            )),
        };
    }
    let kind = node_kind(&node).map(|(kind, _)| kind.to_owned());
    match (kind.as_deref(), node) {
        (Some(kind), Value::Object(mut fields)) if COMPARISON_KINDS.contains(&kind) => {
            if let Some(payload) = fields.get_mut(kind) {
                for side in COMPARISON_OPERANDS {
                    let Some(operand) = payload.get_mut(*side) else {
                        continue;
                    };
                    let taken = operand.take();
                    *operand = match text(&taken) {
                        true => json!({COLLATION_KIND: {
                            "this": taken,
                            "collation": LOWER_CASE_COLLATION,
                            "quoted": false,
                            "double_quoted": false,
                        }}),
                        false => lower_case_literals(taken, false)?,
                    };
                }
            }
            Ok(Value::Object(fields))
        }
        (Some("alias"), Value::Object(mut fields)) => {
            if let Some(aliased) = fields
                .get_mut("alias")
                .and_then(|alias| alias.get_mut("this"))
            {
                *aliased = lower_case_literals(aliased.take(), stored)?;
            }
            Ok(Value::Object(fields))
        }
        (Some(kind @ ("select" | "insert")), Value::Object(mut fields)) => {
            let listed = match kind {
                "select" => "expressions",
                _ => "values",
            };
            if let Some(Value::Object(payload)) = fields.get_mut(kind) {
                for (name, value) in payload.iter_mut() {
                    *value = match (name == listed, value.take()) {
                        (true, Value::Array(items)) => Value::Array(
                            items
                                .into_iter()
                                .map(stored_values)
                                .collect::<Result<_, _>>()?,
                        ),
                        (_, value) => lower_case_literals(value, false)?,
                    };
                }
            }
            Ok(Value::Object(fields))
        }
        (_, Value::Object(fields)) => fields
            .into_iter()
            .map(|(key, value)| Ok((key, lower_case_literals(value, false)?)))
            .collect::<Result<_, Refusal>>()
            .map(Value::Object),
        (_, Value::Array(items)) => items
            .into_iter()
            .map(|value| lower_case_literals(value, false))
            .collect::<Result<_, _>>()
            .map(Value::Array),
        (_, node) => Ok(node),
    }
}

/// One item of a SELECT list or VALUES row, whose string literals the statement returns or stores as they are.
fn stored_values(item: Value) -> Result<Value, Refusal> {
    match item {
        Value::Array(cells) => cells
            .into_iter()
            .map(|cell| lower_case_literals(cell, true))
            .collect::<Result<_, _>>()
            .map(Value::Array),
        item => lower_case_literals(item, true),
    }
}

/// The conversion of one statement kind.
type Convert = fn(&Value, (&mut Catalog, &ProvenanceLog)) -> Result<String, Refusal>;

/// Whether the statement `payload` reads or writes times, which Databricks reads in the session's zone: a TIMESTAMP type or literal, a column, table or variable the case typed TIMESTAMP, a table whose columns have defaults, which Databricks evaluates when a row is written, a `DEFAULT` that sets a value from its declared default, which Databricks evaluates again, or a date or time function its conversion applies, found by converting it against a copy of the catalog.
fn reads_times(payload: &Value, convert: Convert, catalog: &Catalog) -> bool {
    let zoned = |data_type: DatabricksType| {
        data_type
            .name()
            .replace("TIMESTAMP_NTZ", "")
            .contains("TIMESTAMP")
    };
    let mut timed: Vec<&str> = Vec::new();
    for relation in &catalog.relations {
        let columns: Vec<&str> = relation
            .columns
            .iter()
            .filter(|column| zoned(column.data_type))
            .map(|column| column.name.as_str())
            .collect();
        if !columns.is_empty()
            || relation
                .columns
                .iter()
                .any(|column| column.default.is_some())
        {
            timed.push(&relation.name);
            timed.extend(columns);
        }
    }
    timed.extend(
        catalog
            .variables
            .iter()
            .filter(|variable| zoned(variable.data_type))
            .map(|variable| variable.name.as_str()),
    );
    let log = ProvenanceLog::default();
    let functions = match convert(payload, (&mut catalog.clone(), &log)) {
        Ok(_) => log.finish().rules.contains(DATE_FUNCTION_RULE),
        Err(_) => false,
    };
    functions || holds_timestamp(payload, &timed)
}

/// Whether the statement `payload` reads times only as recorded under a session zone other than UTC: through ZONE_RECORDED_READS, with no TIMESTAMP type, literal, column or variable, while every default the case defined does the same.
fn zone_read_recorded(payload: &Value, catalog: &Catalog) -> bool {
    let defaults = catalog
        .relations
        .iter()
        .flat_map(|relation| &relation.columns)
        .all(|column| column.default_zoned)
        && catalog
            .variables
            .iter()
            .all(|variable| variable.default_zoned);
    let timed: Vec<&str> = catalog
        .relations
        .iter()
        .flat_map(|relation| &relation.columns)
        .filter(|column| column.data_type == DatabricksType::Timestamp)
        .map(|column| column.name.as_str())
        .chain(
            catalog
                .variables
                .iter()
                .filter(|variable| variable.data_type == DatabricksType::Timestamp)
                .map(|variable| variable.name.as_str()),
        )
        .collect();
    let midnights = catalog
        .zone
        .as_deref()
        .is_some_and(|zone| ZONE_RECORDED_MIDNIGHTS.contains(&zone));
    defaults && zone_recorded(payload, &timed, midnights)
}

/// Whether `node` reads times only as recorded under a session zone: through ZONE_RECORDED_READS, TIMESTAMP_SECONDS of a literal only as the argument of ZONE_INSTANT_READERS, TIMESTAMP of a literal only on both sides of `=`, a DATE literal there only where `midnights` says the zone is among ZONE_RECORDED_MIDNIGHTS, and no TIMESTAMP type or literal and no name among `timed`.
pub(crate) fn zone_recorded(node: &Value, timed: &[&str], midnights: bool) -> bool {
    match node {
        Value::Object(fields) => {
            if let Some(("eq", pair)) = node_kind(node)
                && [field_of(pair, "left"), field_of(pair, "right")]
                    .iter()
                    .all(|side| literal_call(side, TIMESTAMP_TYPE_NODE, midnights))
            {
                return true;
            }
            fields
                .iter()
                .all(|(key, value)| match (key.as_str(), value) {
                    (kind, call) if CALL_KINDS.contains(&kind) => {
                        recorded_call(call, timed, midnights)
                    }
                    ("data_type", Value::String(name)) => name != TIMESTAMP_TYPE_NODE,
                    ("literal_type", Value::String(kind)) => !kind.starts_with(TIMESTAMP_TYPE_NODE),
                    ("name", Value::String(name)) => !names_timed(name, timed),
                    _ => zone_recorded(value, timed, midnights),
                })
        }
        Value::Array(items) => items
            .iter()
            .all(|item| zone_recorded(item, timed, midnights)),
        _ => true,
    }
}

/// The field `name` of a node's payload, or null.
fn field_of<'a>(payload: &'a Value, name: &str) -> &'a Value {
    payload.get(name).unwrap_or(&Value::Null)
}

/// The upper-cased name of a call's payload.
fn call_name(call: &Value) -> String {
    call.get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_uppercase()
}

/// Whether the call `call` is among ZONE_RECORDED_READS, each argument recorded or, for ZONE_INSTANT_READERS, TIMESTAMP_SECONDS of a literal.
fn recorded_call(call: &Value, timed: &[&str], midnights: bool) -> bool {
    let name = call_name(call);
    let args = call.get("args").and_then(Value::as_array);
    ZONE_RECORDED_READS.contains(&name.as_str())
        && args.is_none_or(|args| {
            args.iter().all(|arg| {
                (ZONE_INSTANT_READERS.contains(&name.as_str())
                    && literal_call(arg, ZONE_RECORDED_INSTANT, false))
                    || zone_recorded(arg, timed, midnights)
            })
        })
}

/// Whether `node` calls `function`, compared without case, of one or more literals among ZONE_RECORDED_TIMESTAMP_ARGUMENTS, or ZONE_MIDNIGHT_ARGUMENT where `midnights`, each possibly negated.
fn literal_call(node: &Value, function: &str, midnights: bool) -> bool {
    let literal = |arg: &Value| {
        let arg = field_of(arg, "neg").get("this").unwrap_or(arg);
        field_of(arg, "literal")
            .get("literal_type")
            .and_then(Value::as_str)
            .is_some_and(|kind| {
                ZONE_RECORDED_TIMESTAMP_ARGUMENTS.contains(&kind)
                    || (midnights && kind == ZONE_MIDNIGHT_ARGUMENT)
            })
    };
    CALL_KINDS.iter().any(|kind| {
        node.get(kind).is_some_and(|call| {
            call_name(call).eq_ignore_ascii_case(function)
                && call
                    .get("args")
                    .and_then(Value::as_array)
                    .is_some_and(|args| !args.is_empty() && args.iter().all(literal))
        })
    })
}

/// Whether `name` is among `timed`, compared without case.
fn names_timed(name: &str, timed: &[&str]) -> bool {
    timed.iter().any(|known| known.eq_ignore_ascii_case(name))
}

/// Whether `node` holds a TIMESTAMP type, literal or function-style cast, a `DEFAULT` value, or a name among `timed`.
fn holds_timestamp(node: &Value, timed: &[&str]) -> bool {
    match node {
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| match (key.as_str(), value) {
                ("data_type", Value::String(name)) => name == TIMESTAMP_TYPE_NODE,
                ("literal_type", Value::String(kind)) => kind.starts_with("timestamp"),
                ("var", Value::Object(var)) if var.get("this") == Some(&json!("DEFAULT")) => true,
                ("name", Value::String(name)) => {
                    names_timed(name, timed) || name.eq_ignore_ascii_case(TIMESTAMP_TYPE_NODE)
                }
                _ => holds_timestamp(value, timed),
            }),
        Value::Array(items) => items.iter().any(|item| holds_timestamp(item, timed)),
        _ => false,
    }
}

/// Whether a column default in `node` reads the clock.
fn defaults_read_clock(node: &Value) -> bool {
    match node {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            (matches!(key.as_str(), "default" | "SetDefault") && reads_clock(value))
                || defaults_read_clock(value)
        }),
        Value::Array(items) => items.iter().any(defaults_read_clock),
        _ => false,
    }
}

/// Whether a column default in `node`, a `DEFAULT` of a column definition or an `ALTER COLUMN ... SET DEFAULT`, calls a SQL function the case created: inlining it changes it.
fn defaults_call_case_functions(node: &Value, (catalog, log): (&Catalog, &ProvenanceLog)) -> bool {
    match node {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            let calls = matches!(key.as_str(), "default" | "SetDefault")
                && !value.is_null()
                && !matches!(inlined(value, (catalog, log)), Ok(same) if same == *value);
            calls || defaults_call_case_functions(value, (catalog, log))
        }),
        Value::Array(items) => items
            .iter()
            .any(|item| defaults_call_case_functions(item, (catalog, log))),
        _ => false,
    }
}

//! The scratch part of a Databricks effect case's scope: volumes of the case's own schema and the files in them, the recorder's staging directory, streaming tables, column masks and the function search path, each reaching only objects the case creates.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::databricks::profile::constants::{
    CASE_FUNCTION_PREFIX, COPY_FILE_PARAMS, FILE_FUNCTIONS, FILE_TARGETS, FILE_UTILITIES,
    HIVE_UDF_PREFIX, LOCATION_ACTION, MASK_PROPERTIES, PARENT_PART, PATH_ELEMENTS, PATH_OPTION,
    PATH_SETTING, POLICY_LISTING, SCHEMA_OPERANDS, SCRATCH_DESCRIBE_KIND, SCRATCH_REFUSED_OPTIONS,
    SCRATCH_SHOW_LIST, SCRATCH_UTILITIES, STAGING_ROOT, UTILITY_NODE, VOLUME_PREFIX, VOLUME_ROOT,
};

/// Why a scratch statement is outside the scope, `Some(None)` when it is inside, and `None` for a statement this part does not judge.
pub(crate) fn scratch_problem(
    kind: &str,
    payload: &Value,
    returning: bool,
    created: &BTreeSet<String>,
) -> Option<Option<String>> {
    let text = |key: &str| payload.get(key).and_then(Value::as_str).unwrap_or_default();
    let reason: Option<String> = match kind {
        UTILITY_NODE if SCRATCH_UTILITIES.contains(&text("kind")) => utility_problem(payload, created),
        "describe" if text("kind") == SCRATCH_DESCRIBE_KIND => returning.then(|| {
            "describes a volume in a case recording returned rows, whose owner column no receipt records; record only its outcome".to_owned()
        }),
        "show" if text("this") == SCRATCH_SHOW_LIST && !returning => None,
        "undrop" => (text("kind") != SCRATCH_DESCRIBE_KIND)
            .then(|| "undrops something other than a volume of the case's schema".to_owned()),
        "copy" => copy_problem(payload),
        "load_data" => (payload.get("local") == Some(&Value::Bool(true)))
            .then(|| "loads a local file, outside the case".to_owned()),
        "insert" if payload.get("directory").is_some_and(|directory| !directory.is_null()) => {
            (payload.pointer("/directory/local") == Some(&Value::Bool(true)))
                .then(|| "writes files to a local directory, outside the case".to_owned())
        }
        _ => return None,
    };
    Some(reason)
}

/// Why a statement kept by its keywords that `SCRATCH_UTILITIES` names reaches outside the case, if it does: an option naming an owner, a location or a credential, or a policy listing of something other than a table or a schema the case creates.
fn utility_problem(payload: &Value, created: &BTreeSet<String>) -> Option<String> {
    let operands: &[Value] = payload
        .get("operands")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let option = |operand: &Value| {
        operand
            .pointer("/property/this/var/this")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    if let Some(refused) = operands
        .iter()
        .filter_map(option)
        .find(|option| refused_option(option))
    {
        return Some(format!(
            "gives `{refused}`, which names an owner, a location, a credential or a catalog outside the case"
        ));
    }
    if let Some(schema) = operands
        .iter()
        .filter(|operand| {
            option(operand).is_some_and(|word| SCHEMA_OPERANDS.contains(&word.as_str()))
        })
        .find(|operand| foreign_schema(operand, created))
    {
        return Some(format!(
            "names a schema other than one the case creates in `{}`",
            option(schema).unwrap_or_default()
        ));
    }
    if let Some(mask) = operands
        .iter()
        .find(|operand| option(operand).as_deref() == Some("SET MASK"))
        && !column_operand_allowed("SET MASK", mask.pointer("/property/value"))
    {
        return Some(
            "sets a mask other than a function the case creates, `f` or `f<n>`".to_owned(),
        );
    }
    if payload.get("kind").and_then(Value::as_str) != Some(POLICY_LISTING) {
        return None;
    }
    operands
        .iter()
        .find_map(|operand| listing_problem(option(operand).as_deref(), operand, created))
}

/// Whether an option word names an owner, a location, a credential or a catalog outside the case.
fn refused_option(option: &str) -> bool {
    SCRATCH_REFUSED_OPTIONS
        .iter()
        .any(|refused| option.contains(refused))
}

/// Whether a schema operand names something other than a schema the case creates.
fn foreign_schema(operand: &Value, created: &BTreeSet<String>) -> bool {
    operand
        .pointer("/property/value/table")
        .filter(|table| table.get("schema").is_none_or(Value::is_null))
        .and_then(|table| table.pointer("/name/name"))
        .and_then(Value::as_str)
        .is_none_or(|name| !created.contains(name))
}

/// Why one operand of a policy listing, given after `word`, reaches outside the case, if it does: it lists only a table, or a schema the case creates.
fn listing_problem(
    word: Option<&str>,
    operand: &Value,
    created: &BTreeSet<String>,
) -> Option<String> {
    match word {
        Some("TABLE") => None,
        Some("SCHEMA") => operand
            .pointer("/property/value/table/name/name")
            .and_then(Value::as_str)
            .filter(|name| created.contains(*name))
            .map_or_else(
                || Some("lists the policies of a schema the case does not create".to_owned()),
                |_| None,
            ),
        _ => Some(
            "lists policies of something other than a table or a schema of the case".to_owned(),
        ),
    }
}

/// Why a `COPY INTO` reaches outside the case, if it does: source credentials, or a target credential other than one the case names as its own, `c<n>`, which no credential of the workspace is.
fn copy_problem(payload: &Value) -> Option<String> {
    if payload
        .get("credentials")
        .is_some_and(|credentials| !credentials.is_null())
    {
        return Some("reads its files with credentials, outside the case".to_owned());
    }
    let named: Vec<&Value> = payload
        .pointer("/target_credentials/credentials")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |credentials| credentials.iter().collect());
    named
        .iter()
        .any(|pair| {
            pair.get(1)
                .and_then(Value::as_str)
                .is_none_or(|name| !is_numbered(name, 'c'))
        })
        .then(|| {
            "names a credential other than the case's own `c<n>`, which no workspace credential is"
                .to_owned()
        })
}

/// Whether `name` is `prefix` followed by a number.
fn is_numbered(name: &str, prefix: char) -> bool {
    name.strip_prefix(prefix).is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// Why `tree` names a path outside the case, if it does: every string literal and path a statement holds that reads as a path or a URL is a file of one of the case's own volumes, `/Volumes/<home_catalog>/<case_schema>/v<n>/...`, or one of the recorder's staging directory, `<staging>/<file>`; and every place that takes a file path takes one such literal, never a path the warehouse builds when the statement runs.
pub(crate) fn path_problem(tree: &Value) -> Option<String> {
    match tree {
        Value::Object(fields) => {
            let literal = fields
                .get("literal")
                .filter(|literal| {
                    literal.get("literal_type").and_then(Value::as_str) == Some("string")
                })
                .and_then(|literal| literal.get("value"))
                .and_then(Value::as_str);
            let named = ["path", "inpath", "location"]
                .iter()
                .filter_map(|key| fields.get(*key).and_then(Value::as_str));
            if let Some(path) = literal
                .into_iter()
                .chain(named)
                .find(|text| !path_allowed(text))
            {
                return Some(format!(
                    "names the path `{path}`, where an effect case names only files of its own volumes, `{VOLUME_ROOT}v<n>/...`, or of the recorder's staging directory, `{STAGING_ROOT}<file>`"
                ));
            }
            if file_positions(fields)
                .into_iter()
                .any(|position| !file_literal(position))
            {
                return Some(format!(
                    "gives a file path as something other than one string literal naming a file of its own volumes, `{VOLUME_ROOT}v<n>/...`, or of the recorder's staging directory, `{STAGING_ROOT}<file>`"
                ));
            }
            if let Some(name) = copy_file_names(fields)
                .into_iter()
                .find(|name| !relative_name_allowed(name))
            {
                return Some(format!(
                    "selects the source files with `{name}`, where FILES and PATTERN name files inside the source as one string literal, never with a `..` part, a leading `/` or a path of their own"
                ));
            }
            fields.values().find_map(path_problem)
        }
        Value::Array(items) => items.iter().find_map(path_problem),
        _ => None,
    }
}

/// The places in one node that take a file path, each of which must be one string literal: `read_files`' first argument, each source of `COPY INTO` (or the one source its query reads), the path of `LIST`, `PUT`, `GET` and `REMOVE` and the one after `INTO` or `TO`, and a directory's `path` option.
fn file_positions(fields: &serde_json::Map<String, Value>) -> Vec<&Value> {
    let mut positions: Vec<&Value> = Vec::new();
    if let Some(call) = fields.get("function").filter(|call| {
        call.get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| named_in(name, FILE_FUNCTIONS))
    }) {
        positions.push(call.pointer("/args/0").unwrap_or(&Value::Null));
    }
    if let Some(files) = fields
        .get("copy")
        .and_then(|copy| copy.get("files"))
        .and_then(Value::as_array)
    {
        positions.extend(files.iter().map(copy_source));
    }
    if let Some(utility) = fields.get(UTILITY_NODE).filter(|utility| {
        utility
            .get("kind")
            .and_then(Value::as_str)
            .is_some_and(|kind| FILE_UTILITIES.contains(&kind))
    }) {
        let operands: &[Value] = utility
            .get("operands")
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice);
        positions.push(operands.first().unwrap_or(&Value::Null));
        positions.extend(
            operands
                .iter()
                .skip(1)
                .filter(|operand| {
                    operand
                        .pointer("/property/this/var/this")
                        .and_then(Value::as_str)
                        .is_some_and(|keyword| FILE_TARGETS.contains(&keyword))
                })
                .map(|operand| operand.pointer("/property/value").unwrap_or(&Value::Null)),
        );
    }
    if let Some(options) = fields
        .get("directory")
        .and_then(|directory| directory.get("options"))
        .and_then(Value::as_array)
    {
        positions.extend(options.iter().filter_map(path_option_value));
    }
    positions
}

/// Whether `name` is one of `names`, ignoring case.
fn named_in(name: &str, names: &[&str]) -> bool {
    names.iter().any(|known| name.eq_ignore_ascii_case(known))
}

/// The source one `COPY INTO` file entry reads: the entry itself, or the one source its query reads.
fn copy_source(file: &Value) -> &Value {
    file.pointer("/subquery/this/select/from/expressions")
        .and_then(Value::as_array)
        .filter(|sources| sources.len() == 1)
        .map_or(file, |sources| &sources[0])
}

/// The value of a directory option when the option is its `path`.
fn path_option_value(option: &Value) -> Option<&Value> {
    ["/0/literal/value", "/0/identifier/name"]
        .iter()
        .find_map(|pointer| option.pointer(pointer))
        .and_then(Value::as_str)
        .filter(|key| key.eq_ignore_ascii_case(PATH_OPTION))
        .map(|_| option.get(1).unwrap_or(&Value::Null))
}

/// Each name or glob `COPY INTO` gives in `FILES` or `PATTERN`, read relative to its source; a value that is not a string literal is given as empty, which no rule allows.
fn copy_file_names(fields: &serde_json::Map<String, Value>) -> Vec<&str> {
    let params: &[Value] = fields
        .get("copy")
        .and_then(|copy| copy.get("params"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    params
        .iter()
        .filter(|param| {
            param
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| named_in(name, COPY_FILE_PARAMS))
        })
        .flat_map(param_values)
        .map(|value| string_literal(value).unwrap_or_default())
        .collect()
}

/// The values one `COPY INTO` parameter gives: its single value, if it has one, then its list.
fn param_values(param: &Value) -> impl Iterator<Item = &Value> {
    let values: &[Value] = param
        .get("values")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    param
        .get("value")
        .filter(|value| !value.is_null())
        .into_iter()
        .chain(values)
}

/// The text of `value` when it is one string literal.
fn string_literal(value: &Value) -> Option<&str> {
    value
        .get("literal")
        .filter(|literal| literal.get("literal_type").and_then(Value::as_str) == Some("string"))
        .and_then(|literal| literal.get("value"))
        .and_then(Value::as_str)
}

/// Whether a `FILES` or `PATTERN` value stays inside its source: not empty, not a path of its own, with no `..` part, and with no glob braces, whose alternatives could hold one.
fn relative_name_allowed(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['{', '}'])
        && !name.starts_with('/')
        && !pathlike(name)
        && name.split(['/', '\\']).all(|part| part != PARENT_PART)
}

/// Whether `value` is one string literal that reads as a path; the walk below then judges which path it names.
fn file_literal(value: &Value) -> bool {
    string_literal(value).is_some_and(pathlike)
}

/// Whether `text` reads as a path or a URL: absolute, home-relative, a recorder mark, or starting with a scheme such as `dbfs:` or `s3:`.
fn pathlike(text: &str) -> bool {
    let scheme = text.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
    });
    text.starts_with('/') && text.len() > 1
        || text.starts_with('<')
        || text.starts_with('~')
        || scheme
}

/// Whether `ALTER TABLE` only sets a partition's location, which `path_problem` then judges; a table's own location is outside the case.
pub(crate) fn partition_location_allowed(payload: &Value) -> bool {
    let actions: &[Value] = payload
        .get("actions")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    payload
        .get("partition")
        .is_some_and(|partition| !partition.is_null())
        && !actions.is_empty()
        && actions
            .iter()
            .all(|action| action.get(LOCATION_ACTION).is_some())
}

/// Whether `text` is no path, or a path `path_problem` allows.
fn path_allowed(text: &str) -> bool {
    if !pathlike(text) {
        return true;
    }
    if let Some(file) = text.strip_prefix(STAGING_ROOT) {
        return plain_part(file);
    }
    let Some(rest) = text.strip_prefix(VOLUME_ROOT) else {
        return false;
    };
    let mut parts = rest.split('/');
    let volume = parts.next().unwrap_or_default();
    let rest: Vec<&str> = parts.collect();
    let trailing = rest.last() == Some(&"");
    let inner = &rest[..rest.len() - usize::from(trailing)];
    is_numbered(volume, VOLUME_PREFIX) && inner.iter().all(|part| plain_part(part))
}

/// Whether `part` is one plain file or directory name: letters, digits, `_`, `-` and `.`, not starting with `.`.
fn plain_part(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('.')
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

/// Whether one `SET` item sets the function search path to elements that name only the system's and the case's current schema.
pub(crate) fn path_setting_allowed(item: &Value) -> bool {
    let named = item
        .pointer("/name/identifier/name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.eq_ignore_ascii_case(PATH_SETTING));
    let elements: &[Value] = item
        .pointer("/value/tuple/expressions")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    named
        && !elements.is_empty()
        && elements.iter().all(|element| {
            element
                .pointer("/var/this")
                .and_then(Value::as_str)
                .is_some_and(|word| PATH_ELEMENTS.contains(&word))
        })
}

/// Whether `CREATE FUNCTION ... AS` names a Hive built-in class with no resources, for a function the case names as its own; the warehouse refuses it, and a recording proves so.
pub(crate) fn class_function_allowed(payload: &Value) -> bool {
    let class = payload
        .pointer("/body/StringLiteral")
        .and_then(Value::as_str)
        .is_some_and(|class| class.starts_with(HIVE_UDF_PREFIX));
    let resources = payload
        .get("using_resources")
        .and_then(Value::as_array)
        .is_some_and(|resources| !resources.is_empty());
    class && !resources
}

/// Whether one `ALTER TABLE ... SetProperty` names a column mask set to a function the case creates, `f` or `f<n>`, or dropped.
pub(crate) fn mask_property_allowed(property: &Value) -> bool {
    let Some(name) = property.get(0).and_then(Value::as_str) else {
        return false;
    };
    if !MASK_PROPERTIES.contains(&name) {
        return false;
    }
    let function = property
        .pointer("/1/tuple/expressions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|expression| expression.pointer("/masking_policy_column_constraint/this/table"))
        .next();
    match function {
        None => true,
        Some(table) => {
            table.get("schema").is_none_or(Value::is_null)
                && table
                    .pointer("/name/name")
                    .and_then(Value::as_str)
                    .is_some_and(is_case_function)
        }
    }
}

/// Whether one operand of a materialized view or streaming table statement alters a column: its name, a mask set to a function the case creates or dropped, or a comment.
pub(crate) fn column_operand_allowed(option: &str, value: Option<&Value>) -> bool {
    match (option, value) {
        ("ALTER COLUMN", Some(column)) => {
            column.pointer("/table/schema").is_none_or(Value::is_null)
        }
        ("SET MASK", Some(function)) => {
            function.pointer("/table/schema").is_none_or(Value::is_null)
                && function
                    .pointer("/table/name/name")
                    .and_then(Value::as_str)
                    .is_some_and(is_case_function)
        }
        ("DROP MASK", None) => true,
        ("COMMENT", Some(comment)) => {
            comment
                .pointer("/literal/literal_type")
                .and_then(Value::as_str)
                == Some("string")
        }
        _ => false,
    }
}

/// Whether `name` is one a case gives its own function: `f`, optionally followed by a number.
fn is_case_function(name: &str) -> bool {
    name.strip_prefix(CASE_FUNCTION_PREFIX)
        .is_some_and(|number| number.bytes().all(|byte| byte.is_ascii_digit()))
}

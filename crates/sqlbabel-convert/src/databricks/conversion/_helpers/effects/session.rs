//! Transactions, the session time zone and session variables, as DuckDB runs them.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::clocks::constants::{TIME_ZONE_NAMES, UNKNOWN_ICU_ZONE, UTC_ZONE};
use crate::databricks::conversion::_helpers::effects::catalog::{
    Catalog, Variable, plain_name, stored, value,
};
use crate::databricks::conversion::_helpers::effects::functions::drop_temporary_function;
use crate::databricks::conversion::_helpers::effects::maintenance::{
    analyze_tables, cache_select, table_maintenance,
};
use crate::databricks::conversion::_helpers::effects::materialized::materialized_view;
use crate::databricks::conversion::_helpers::effects::namespaces::{create_catalog, drop_catalog};
use crate::databricks::conversion::_helpers::effects::objects::drop_temporary_table;
use crate::databricks::conversion::_helpers::effects::rejected::{
    clear_cache, drop_bloom_filter_index, refresh_function, repair_table,
};
use crate::databricks::conversion::_helpers::effects::statement_forms::set_keys;
use crate::databricks::conversion::_helpers::effects::statements::zone_recorded;
use crate::databricks::conversion::_helpers::effects::volumes::{
    create_volume, drop_volume, show_volumes,
};
use crate::databricks::conversion::_helpers::queries::query::defined_query;
use crate::databricks::conversion::_helpers::support::tree::{
    digits_value, field, identifier, list, node_kind, quoted, refused, refused_syntax,
    string_literal, understood,
};
use crate::databricks::conversion::constants::{
    ANALYZE_TABLES_COMPUTED, BINARY_COLLATION, INERT_STATEMENT, LOWER_CASE_COLLATION,
    MATERIALIZED_VIEW_UTILITIES, QUERY_ROW_NAME, SESSION_RULE, SESSION_START,
};
use crate::databricks::conversion::main::_setting_key::setting_key;
use crate::databricks::conversion::models::{DatabricksType, Emitted, InertValue, SearchPath};
use crate::databricks::settings::constants::{
    ANSI_OFF, ANSI_SETTING, BYTE_SIZE_UNITS, EVALUATION_SETTINGS, PARSER_SETTING, PATH_SETTING,
    STATEMENT_TIMEOUT_MAX, TIME_ZONE_RESETS, UNSET_TAG, VERBOSE_SETTING,
};
use crate::databricks::settings::main::_inert_kind::inert_kind;
use crate::databricks::settings::main::_search_path::search_path_named;
use crate::databricks::statement_keys::constants::{QUERY_TAGS_KEY, QUERY_TAGS_LIST_KEY};

/// `BEGIN TRANSACTION | WORK`, `COMMIT`, `ROLLBACK`, `DROP TEMPORARY VARIABLE [IF EXISTS] name`, and the utility statements on a SQL function or a table the case created.
pub(crate) fn utility(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let utility = understood(payload, "utility_statement", &["kind", "operands"])?;
    let _rule = log.rule(SESSION_RULE);
    let kind = field(utility, "kind").as_str().unwrap_or_default();
    let operands = list(utility, "operands");
    let words: Vec<&str> = operands
        .iter()
        .filter_map(|operand| {
            operand
                .pointer("/property/this/var/this")
                .and_then(Value::as_str)
        })
        .collect();
    let unopened = || {
        refused(
            "utility_statement",
            "Databricks and DuckDB raise differently worded errors outside a transaction"
                .to_owned(),
        )
    };
    match (kind, words.as_slice()) {
        ("BEGIN TRANSACTION" | "BEGIN WORK", []) if operands.is_empty() => {
            if catalog.in_transaction {
                return Err(refused(
                    "utility_statement",
                    "Databricks and DuckDB raise differently worded errors for a nested BEGIN"
                        .to_owned(),
                ));
            }
            catalog.in_transaction = true;
            Ok("BEGIN TRANSACTION".to_owned())
        }
        ("COMMIT" | "ROLLBACK", [] | ["TRANSACTION" | "WORK"]) if operands.len() == words.len() => {
            if !catalog.in_transaction {
                return Err(unopened());
            }
            catalog.in_transaction = false;
            Ok(kind.to_owned())
        }
        ("DROP TEMPORARY VARIABLE", _) => drop_variable(operands, (catalog, log)),
        ("DROP TEMPORARY FUNCTION", _) => drop_temporary_function(operands, (catalog, log)),
        ("DROP TEMPORARY TABLE" | "DROP TEMP TABLE", _) => {
            drop_temporary_table(operands, (catalog, log))
        }
        ("REFRESH FUNCTION", _) => refresh_function(operands, (catalog, log)),
        ("ANALYZE TABLE" | "REFRESH TABLE", _)
        | ("REPAIR TABLE" | "MSCK REPAIR TABLE", ["SYNC METADATA"]) => {
            table_maintenance(kind, operands, (catalog, log))
        }
        ("ANALYZE TABLES" | ANALYZE_TABLES_COMPUTED, _) => {
            analyze_tables(kind, operands, (catalog, log))
        }
        ("CACHE SELECT", _) => cache_select(operands, (catalog, log)),
        (utility, _) if MATERIALIZED_VIEW_UTILITIES.contains(&utility) => {
            materialized_view(utility, operands, (catalog, log))
        }
        ("CLEAR CACHE", _) => clear_cache(operands, (catalog, log)),
        ("REPAIR TABLE" | "MSCK REPAIR TABLE", _) => repair_table(operands, (catalog, log)),
        ("DROP BLOOMFILTER INDEX ON", _) => drop_bloom_filter_index(operands, (catalog, log)),
        ("SET COLLATION", _) => session_collation(operands, (catalog, log)),
        ("CREATE CATALOG", _) => create_catalog(operands, (catalog, log)),
        ("DROP CATALOG", _) => drop_catalog(operands, (catalog, log)),
        ("CREATE VOLUME", _) => create_volume(operands, (catalog, log)),
        ("DROP VOLUME", _) => drop_volume(operands, (catalog, log)),
        ("SHOW VOLUMES", _) => show_volumes(operands, (catalog, log)),
        (kind, _) => Err(refused(
            "utility_statement",
            format!("no rule converts {kind}"),
        )),
    }
}

/// `SET COLLATION UTF8_LCASE` or `SET COLLATION UTF8_BINARY`, which changes how the session compares string literals; DuckDB is not told, as the statements after it convert under it.
fn session_collation(
    operands: &[Value],
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    catalog.outside_transaction("utility_statement")?;
    let name = match operands {
        [name] => name
            .pointer("/identifier/name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_uppercase(),
        _ => String::new(),
    };
    catalog.lower_case_session = match name.as_str() {
        LOWER_CASE_COLLATION => true,
        BINARY_COLLATION => false,
        _ => {
            return Err(refused(
                "utility_statement",
                format!("no rule compares under the collation `{name}`"),
            ));
        }
    };
    Ok(INERT_STATEMENT.to_owned())
}

/// `DROP TEMPORARY VARIABLE [IF EXISTS] name` as DuckDB's `RESET VARIABLE`.
fn drop_variable(
    operands: &[Value],
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    catalog.outside_transaction("utility_statement")?;
    let (if_exists, name) = match operands {
        [name] => (false, name),
        [guard, name]
            if guard
                .pointer("/property/this/var/this")
                .and_then(Value::as_str)
                == Some("IF EXISTS") =>
        {
            (true, name)
        }
        _ => {
            return Err(refused(
                "utility_statement",
                "no rule reads this DROP VARIABLE".to_owned(),
            ));
        }
    };
    let name = match node_kind(name) {
        Some(("table", table)) => {
            identifier(field(understood(table, "table", &["name"])?, "name"))?
        }
        _ => {
            return Err(refused(
                "utility_statement",
                "the DROP VARIABLE names no plain variable".to_owned(),
            ));
        }
    };
    let name = plain_name(&name, "utility_statement")?;
    if catalog.variable(&name).is_none() && !if_exists {
        return Err(refused(
            "utility_statement",
            format!(
                "this script doesn't declare the variable `{name}`, so Databricks raises an error DuckDB lacks"
            ),
        ));
    }
    catalog
        .variables
        .retain(|variable| !variable.name.eq_ignore_ascii_case(&name));
    Ok(format!("RESET VARIABLE {name}"))
}

/// `DECLARE [OR REPLACE] [VARIABLE] name [type] [DEFAULT | =] expression` as a DuckDB variable set to its default.
pub(crate) fn declare(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let declare = understood(payload, "declare", &["expressions", "keyword", "replace"])?;
    let _rule = log.rule(SESSION_RULE);
    catalog.outside_transaction("declare")?;
    let [item] = list(declare, "expressions") else {
        return Err(refused(
            "declare",
            "no rule converts a DECLARE of other than one variable".to_owned(),
        ));
    };
    let Some(("declare_item", item)) = node_kind(item) else {
        return Err(refused("declare", "no rule reads this DECLARE".to_owned()));
    };
    let item = understood(item, "declare_item", &["this", "kind", "default", "equals"])?;
    let name = match node_kind(field(item, "this")) {
        Some(("identifier", name)) => plain_name(&identifier(name)?, "declare")?,
        _ => {
            return Err(refused(
                "declare",
                "the DECLARE names no variable".to_owned(),
            ));
        }
    };
    if catalog.variable(&name).is_some() && field(declare, "replace") != &Value::Bool(true) {
        return Err(refused(
            "declare",
            format!("`{name}` is declared, and Databricks raises an error DuckDB lacks"),
        ));
    }
    let declared = match field(item, "kind").as_str() {
        Some(kind) => Some(variable_type(kind)?),
        None => None,
    };
    let default_zoned = zone_recorded(field(item, "default"), &[], false);
    let default = match field(item, "default") {
        Value::Null => None,
        node => Some(value(node, (catalog, log))?),
    };
    let data_type = match (declared, &default) {
        (Some(data_type), _) => data_type,
        (None, Some(default)) if default.data_type != DatabricksType::Null => default.data_type,
        _ => {
            return Err(refused(
                "declare",
                "the variable has neither a type nor a typed default".to_owned(),
            ));
        }
    };
    let default = match default {
        Some(default) => stored(&default, data_type)?,
        None => format!("CAST(NULL AS {})", data_type.duckdb_name()),
    };
    catalog
        .variables
        .retain(|variable| !variable.name.eq_ignore_ascii_case(&name));
    let sql = format!("SET VARIABLE {name} = {default}");
    catalog.variables.push(Variable {
        name,
        data_type,
        default,
        default_zoned,
    });
    Ok(sql)
}

/// A variable's declared type, one a table column stores alike.
fn variable_type(kind: &str) -> Result<DatabricksType, Refusal> {
    use DatabricksType as T;
    let upper = kind.to_ascii_uppercase();
    let decimal: Option<(u8, u8)> = upper
        .strip_prefix("DECIMAL(")
        .and_then(|rest| rest.strip_suffix(')'))
        .and_then(|rest| rest.split_once(','))
        .and_then(|(precision, scale)| Some((small_number(precision)?, small_number(scale)?)))
        .filter(|(precision, scale)| (1..=38).contains(precision) && scale <= precision);
    match (upper.as_str(), decimal) {
        (_, Some((precision, scale))) => Ok(T::Decimal { precision, scale }),
        ("BOOLEAN", _) => Ok(T::Boolean),
        ("TINYINT" | "BYTE", _) => Ok(T::TinyInt),
        ("SMALLINT" | "SHORT", _) => Ok(T::SmallInt),
        ("INT" | "INTEGER", _) => Ok(T::Int),
        ("BIGINT" | "LONG", _) => Ok(T::BigInt),
        ("DOUBLE", _) => Ok(T::Double),
        ("STRING", _) => Ok(T::String),
        ("DATE", _) => Ok(T::Date),
        (other, _) => Err(refused(
            "declare",
            format!("no rule converts a variable of type {other}"),
        )),
    }
}

/// A decimal's precision or scale as written, `None` unless it is digits that fit a byte.
fn small_number(text: &str) -> Option<u8> {
    match digits_value(text.trim()).map(u8::try_from) {
        Some(Ok(number)) => Some(number),
        _ => None,
    }
}

/// `SET TIME ZONE 'zone'`, `SET TIMEZONE = 'zone'`, `SET VAR name = value | DEFAULT, ...`, or a setting that changes nothing on DuckDB, which converts to nothing.
pub(crate) fn set(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let set = understood(payload, "set_statement", &["items"])?;
    let _rule = log.rule(SESSION_RULE);
    catalog.outside_transaction("set_statement")?;
    let items = list(set, "items");
    if let Some(listing) = listed_settings(items, catalog)? {
        return Ok(listing);
    }
    if set_keys(payload).contains(&QUERY_TAGS_LIST_KEY) {
        return listed_tags(catalog, QUERY_TAGS_LIST_KEY);
    }
    let (mut written, mut tagged): (Vec<String>, bool) = (Vec::new(), false);
    for item in items {
        let item = understood(item, "set_item", &["kind", "name", "value"])?;
        if field(item, "kind").is_null()
            && let Some((setting, key, default)) = evaluation_setting(item)
        {
            if setting == ANSI_SETTING {
                catalog.ansi_off = field(item, "value")
                    .pointer("/var/this")
                    .and_then(Value::as_str)
                    .is_some_and(|value| value.eq_ignore_ascii_case(ANSI_OFF));
            } else if setting == PARSER_SETTING {
                catalog.parser_policy = field(item, "value")
                    .pointer("/var/this")
                    .and_then(Value::as_str)
                    .map(str::to_ascii_uppercase);
            }
            catalog.unreset.retain(|(set, _)| *set != setting);
            if !default {
                catalog.unreset.push((setting, key));
            }
            continue;
        }
        if field(item, "kind").is_null() && names(field(item, "name"), PATH_SETTING) {
            catalog.path = search_path(item, catalog)?.zip(setting_key(field(item, "name")));
            continue;
        }
        if field(item, "kind").is_null() && inert_setting(item)? {
            match query_tag(item) {
                Some((tag, Some(value))) => {
                    catalog.query_tags.retain(|(key, _)| *key != tag);
                    catalog.query_tags.push((tag, value));
                    tagged = true;
                }
                Some((tag, None)) => catalog.query_tags = unset_tag(&tag, catalog)?,
                None => {}
            }
            continue;
        }
        written.push(match field(item, "kind") {
            Value::Null => {
                let zone = time_zone(item)?;
                let written = format!("SET TimeZone = '{zone}'");
                catalog.zone = Some(zone);
                catalog.zone_key = setting_key(field(item, "name"));
                written
            }
            _ => set_variable(item, (catalog, log))?,
        });
    }
    match (written.is_empty(), tagged) {
        (true, true) => listed_tags(catalog, QUERY_TAGS_KEY),
        (true, false) => Ok(INERT_STATEMENT.to_owned()),
        (false, _) => Ok(written.join("; ")),
    }
}

/// What a SET of query tags returns where the case records it: the session's tags as `key` and `value` rows, which a case without returned rows does not read. More than one tag is refused, as no recording shows in which order Databricks lists them.
fn listed_tags(catalog: &Catalog, key: &'static str) -> Result<String, Refusal> {
    if !catalog.returning {
        return Ok(INERT_STATEMENT.to_owned());
    }
    match catalog.query_tags.as_slice() {
        [] => Ok("SELECT CAST(NULL AS VARCHAR) AS \"key\", CAST(NULL AS VARCHAR) AS \"value\" WHERE false".to_owned()),
        [(tag, value)] => Ok(format!(
            "SELECT '{}' AS \"key\", '{}' AS \"value\"",
            tag.replace('\'', "''"),
            value.replace('\'', "''")
        )),
        _ => Err(refused_syntax(
            key,
            "no recording shows in which order Databricks lists more than one query tag".to_owned(),
        )),
    }
}

/// `SET` and `SET -v`, which list the session's settings and change nothing: nothing on DuckDB where the case does not read what they return, and refused where it does, as no rule lists Databricks's settings; `None` for any other SET.
fn listed_settings(items: &[Value], catalog: &Catalog) -> Result<Option<String>, Refusal> {
    let verbose = match items {
        [] => false,
        [item]
            if item
                .get("value")
                .is_some_and(|value| value.is_null() || value.get("null").is_some())
                && item
                    .get("name")
                    .is_some_and(|name| names(name, VERBOSE_SETTING)) =>
        {
            true
        }
        _ => return Ok(None),
    };
    if !catalog.returning {
        return Ok(Some(INERT_STATEMENT.to_owned()));
    }
    let reason = "no rule lists the settings of a Databricks session".to_owned();
    Err(match verbose {
        true => refused_setting(items[0].get("name").unwrap_or(&Value::Null), reason),
        false => refused("set_statement", reason),
    })
}

/// Whether the name node `name` of a SET item names the setting `setting`, compared without case.
fn names(name: &Value, setting: &str) -> bool {
    name.pointer("/identifier/name")
        .and_then(Value::as_str)
        .is_some_and(|named| named.eq_ignore_ascii_case(setting))
}

/// The search path `SET PATH = ...` sets, `None` for the default path. A path other than those SEARCH_PATHS lists is refused, as is one set after `USE` moved the session, whose current schema is no longer the case's.
fn search_path(
    item: &serde_json::Map<String, Value>,
    catalog: &Catalog,
) -> Result<Option<SearchPath>, Refusal> {
    let name = field(item, "name");
    if catalog.position.is_some() {
        return Err(refused_setting(
            name,
            "no rule converts SET PATH after USE moved the session".to_owned(),
        ));
    }
    let path = search_path_named(field(item, "value"));
    match path {
        Some(SearchPath::Default) => Ok(None),
        Some(path) => Ok(Some(path)),
        None => Err(refused_setting(
            name,
            "no rule converts a search path other than DEFAULT_PATH, SYSTEM_PATH, or SYSTEM_PATH, CURRENT_SCHEMA".to_owned(),
        )),
    }
}

/// The session's query tags after `SET QUERY_TAGS['key'] = UNSET` removes the tag `key`. Unsetting a tag the session does not hold is refused, as is one where the case reads what the SET returns: no recording shows either.
fn unset_tag(tag: &str, catalog: &Catalog) -> Result<Vec<(String, String)>, Refusal> {
    let held = catalog.query_tags.iter().any(|(key, _)| key == tag);
    if !held || catalog.returning {
        return Err(refused_syntax(
            QUERY_TAGS_KEY,
            "no recording shows SET QUERY_TAGS of UNSET for a tag the session does not hold, or what it returns".to_owned(),
        ));
    }
    Ok(catalog
        .query_tags
        .iter()
        .filter(|(key, _)| key != tag)
        .cloned()
        .collect())
}

/// The key one `SET QUERY_TAGS['key'] = ...` item sets, with its value, `None` for `UNSET`.
fn query_tag(item: &serde_json::Map<String, Value>) -> Option<(String, Option<String>)> {
    let subscript = field(item, "name").get("subscript")?;
    let key = subscript.get("index").and_then(string_literal)?;
    let value = field(item, "value");
    if unset(value) {
        return Some((key.to_owned(), None));
    }
    Some((key.to_owned(), Some(string_literal(value)?.to_owned())))
}

/// Whether a SET item's value is the word `UNSET`.
fn unset(value: &Value) -> bool {
    value
        .pointer("/var/this")
        .and_then(Value::as_str)
        .is_some_and(|word| word.eq_ignore_ascii_case(UNSET_TAG))
}

/// The setting one SET item sets, with the key of its SET and whether it sets the value a session starts with, when it changes how Databricks evaluates later statements, such as `ANSI_MODE`: it converts to nothing; to any other value, no later statement converts until a RESET or a SET restores it.
fn evaluation_setting(
    item: &serde_json::Map<String, Value>,
) -> Option<(String, &'static str, bool)> {
    let name = field(item, "name");
    let named = name.pointer("/identifier/name").and_then(Value::as_str)?;
    let (setting, start) = EVALUATION_SETTINGS
        .iter()
        .find(|(setting, _)| setting.eq_ignore_ascii_case(named))?;
    let default = field(item, "value")
        .pointer("/var/this")
        .and_then(Value::as_str)
        .is_some_and(|value| start.is_some_and(|start| value.eq_ignore_ascii_case(start)));
    Some(((*setting).to_owned(), setting_key(name)?, default))
}

/// `RESET` of a setting that changes nothing on DuckDB, which converts to nothing; of a setting that changes how Databricks evaluates later statements, which restores it; or of the time zone, which DuckDB sets back to the zone a Databricks session starts in. Resetting any other setting is refused.
pub(crate) fn reset(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let reset = understood(payload, "reset_statement", &["name"])?;
    let _rule = log.rule(SESSION_RULE);
    catalog.outside_transaction("reset_statement")?;
    let named = field(reset, "name")
        .pointer("/identifier/name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if TIME_ZONE_RESETS
        .iter()
        .any(|reset| reset.eq_ignore_ascii_case(named))
    {
        catalog.zone = None;
        catalog.zone_key = None;
        return Ok(SESSION_START.to_owned());
    }
    if named.eq_ignore_ascii_case(PATH_SETTING) {
        catalog.path = None;
        return Ok(INERT_STATEMENT.to_owned());
    }
    if EVALUATION_SETTINGS
        .iter()
        .any(|(setting, _)| setting.eq_ignore_ascii_case(named))
    {
        catalog
            .unreset
            .retain(|(setting, _)| !setting.eq_ignore_ascii_case(named));
        return Ok(INERT_STATEMENT.to_owned());
    }
    match inert_kind(named) {
        Some(_) => Ok(INERT_STATEMENT.to_owned()),
        None => Err(refused(
            "reset_statement",
            format!("no rule converts resetting `{named}`"),
        )),
    }
}

/// Whether one SET item sets a setting that changes nothing on DuckDB to a value Databricks accepts; refused when it gives such a setting a value Databricks may reject.
fn inert_setting(item: &serde_json::Map<String, Value>) -> Result<bool, Refusal> {
    let name = field(item, "name");
    let (named, key) = match name.get("subscript") {
        Some(subscript) => (
            subscript.pointer("/this/identifier/name"),
            subscript.get("index").and_then(string_literal),
        ),
        None => (name.pointer("/identifier/name"), None),
    };
    let Some(kind) = named.and_then(Value::as_str).and_then(inert_kind) else {
        return Ok(false);
    };
    let value = field(item, "value");
    let written = value.pointer("/var/this").and_then(Value::as_str);
    let accepted = match kind {
        InertValue::Boolean => written.is_some_and(|text| {
            text.eq_ignore_ascii_case("true") || text.eq_ignore_ascii_case("false")
        }),
        InertValue::ByteSize => written.is_some_and(byte_size),
        InertValue::Tag => key.is_some() && (string_literal(value).is_some() || unset(value)),
        InertValue::Seconds => written
            .and_then(digits_value)
            .is_some_and(|seconds| seconds <= STATEMENT_TIMEOUT_MAX),
    };
    match accepted {
        true => Ok(true),
        false => Err(refused_setting(
            name,
            "the SET gives a setting that changes nothing on DuckDB a value Databricks may reject"
                .to_owned(),
        )),
    }
}

/// A refusal of a SET of the setting `name`: of its own key when it is a form of its own, so the refusal counts against that form alone, otherwise of the SET.
fn refused_setting(name: &Value, reason: String) -> Refusal {
    match setting_key(name) {
        Some(key) => refused_syntax(key, reason),
        None => refused("set_statement", reason),
    }
}

/// Whether `text` is a whole number of bytes, optionally followed by a unit.
fn byte_size(text: &str) -> bool {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let (number, unit) = text.split_at(digits);
    !number.is_empty()
        && BYTE_SIZE_UNITS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(unit))
}

/// The time zone one SET item sets, for DuckDB's `TimeZone`; only `UTC` and `Area/Place` names, which both engines read alike.
fn time_zone(item: &serde_json::Map<String, Value>) -> Result<String, Refusal> {
    let named = field(item, "name")
        .pointer("/identifier/name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !TIME_ZONE_NAMES
        .iter()
        .any(|name| name.eq_ignore_ascii_case(named))
    {
        return Err(refused_setting(
            field(item, "name"),
            format!("no rule converts the setting `{named}`"),
        ));
    }
    let value = field(item, "value");
    let written = value.pointer("/var/this").and_then(Value::as_str);
    if written.is_some_and(|text| text.starts_with('\'')) {
        return Err(refused(
            "set_statement",
            "`SET TIMEZONE =` takes its value as written, so Databricks reads the quotes as part of the zone and rejects it"
                .to_owned(),
        ));
    }
    let zone = string_literal(value).or(written).map(str::to_owned);
    match zone {
        Some(zone) if zone == UNKNOWN_ICU_ZONE => Err(refused(
            "set_statement",
            format!("`{zone}` is no zone Databricks knows, and DuckDB reads times in UTC there without an error"),
        )),
        Some(zone) if zone == UTC_ZONE || zone_name(&zone) => Ok(zone),
        Some(zone) => Err(refused(
            "set_statement",
            format!("`{zone}` is no zone name Databricks and DuckDB read alike; offsets and abbreviations differ"),
        )),
        None => Err(refused(
            "set_statement",
            "no rule converts a time zone that is no zone name, such as LOCAL, which is the server's".to_owned(),
        )),
    }
}

/// Whether `zone` is `Area/Place`: the area a capital then lower-case letters, each place a capital then letters and underscores.
fn zone_name(zone: &str) -> bool {
    let named = |part: &str, rest: fn(u8) -> bool| {
        let mut bytes = part.bytes();
        part.len() > 1
            && bytes.next().is_some_and(|first| first.is_ascii_uppercase())
            && bytes.all(rest)
    };
    let mut parts = zone.split('/');
    let area = parts.next().unwrap_or_default();
    let places: Vec<&str> = parts.collect();
    named(area, |byte| byte.is_ascii_lowercase())
        && !places.is_empty()
        && places
            .iter()
            .all(|place| named(place, |byte| byte.is_ascii_alphabetic() || byte == b'_'))
}

/// `SET VAR name = value | DEFAULT`, the variable declared and the value stored as its type.
fn set_variable(
    item: &serde_json::Map<String, Value>,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let column = match node_kind(field(item, "name")) {
        Some(("column", column)) => column,
        Some(("tuple", tuple)) => {
            return set_from_query(tuple, field(item, "value"), (catalog, log));
        }
        _ => {
            return Err(refused(
                "set_statement",
                "no rule reads the variables this SET names".to_owned(),
            ));
        }
    };
    let variable = declared(column, catalog)?;
    let assigned = field(item, "value");
    let written = match assigned.pointer("/var/this").and_then(Value::as_str) {
        Some("DEFAULT") => variable.default.clone(),
        _ => stored(&value(assigned, (catalog, log))?, variable.data_type)?,
    };
    Ok(format!("SET VARIABLE {} = {written}", variable.name))
}

/// The variable a `column` node names, which the case must have declared.
fn declared<'a>(column: &Value, catalog: &'a Catalog) -> Result<&'a Variable, Refusal> {
    let name = identifier(field(understood(column, "column", &["name"])?, "name"))?;
    catalog.variable(&name).ok_or_else(|| {
        refused(
            "set_statement",
            format!("this script doesn't declare the variable `{name}`"),
        )
    })
}

/// `SET VAR (x, ...) = (query)`, each variable set to its column of the query's one row: NULL for no row and an error for several, in both engines.
fn set_from_query(
    tuple: &Value,
    query: &Value,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let names = list(understood(tuple, "tuple", &["expressions"])?, "expressions");
    let mut variables: Vec<&Variable> = Vec::new();
    for name in names {
        let Some(("column", column)) = node_kind(name) else {
            return Err(refused(
                "set_statement",
                "the SET names something other than a variable".to_owned(),
            ));
        };
        variables.push(declared(column, catalog)?);
    }
    let (sql, columns) = defined_query(query, log, &catalog.readable())?;
    if columns.len() != variables.len() {
        return Err(refused(
            "set_statement",
            "the query returns another number of columns than the SET names variables, which Databricks rejects"
                .to_owned(),
        ));
    }
    let mut written: Vec<String> = Vec::new();
    for (variable, (column, data_type)) in variables.iter().zip(&columns) {
        let read = Emitted {
            sql: format!(
                "(SELECT {} FROM ({sql}) AS {})",
                quoted(column),
                quoted(QUERY_ROW_NAME)
            ),
            data_type: *data_type,
            literal: None,
            srid: None,
        };
        written.push(format!(
            "SET VARIABLE {} = {}",
            variable.name,
            stored(&read, variable.data_type)?
        ));
    }
    Ok(written.join("; "))
}

//! Transactions and savepoints, `SET`, `RESET` and `SHOW` of the time zone, the client encoding, `DISCARD` and `DEALLOCATE`, as DuckDB runs them.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{
    Catalog, keyword_tuple, literal_text,
};
use crate::postgres::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside_syntax, quoted, refused, refused_syntax, understood,
};
use crate::postgres::conversion::constants::{
    CLIENT_ENCODING_SETTING, DEFAULT_SCHEMAS, ETC_ZONE_AREA, PUBLIC_SCHEMA, RESET_ALL, RESET_VERB,
    SEARCH_PATH_SETTING, SESSION_RULE, SET_STATEMENT_SYNTAX, SETTING_FUNCTION, SKIPPED_VARIABLE,
    TIME_ZONE_COLUMN, TIME_ZONE_SETTING, UTC_ZONE, UTF8_ENCODING_NAMES, ZONE_IN_TRANSACTION,
};

/// The schemas a `SET search_path` leaves in force, `None` for the profile's own path.
type SearchPath = Option<Vec<String>>;

/// One utility statement: BEGIN, START TRANSACTION, COMMIT, ROLLBACK, SAVEPOINT, RELEASE, SET, RESET or SHOW of the time zone, SET of the client encoding, DISCARD, or DEALLOCATE.
pub(crate) fn utility(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let utility = understood(payload, "utility_statement", &["kind", "operands"])?;
    let _rule = log.rule(SESSION_RULE);
    let kind = field(utility, "kind").as_str().unwrap_or_default();
    match (kind, list(utility, "operands")) {
        ("BEGIN" | "START TRANSACTION", []) => {
            catalog.begin().map(|()| "BEGIN TRANSACTION".to_owned())
        }
        ("COMMIT", []) => catalog.end(true).map(|()| "COMMIT".to_owned()),
        ("ROLLBACK", []) => catalog.end(false).map(|()| "ROLLBACK".to_owned()),
        ("SET", [operand]) => {
            let (sql, search_path) = setting(operand, catalog)?;
            catalog.search_path = search_path;
            Ok(sql)
        }
        ("SAVEPOINT" | "RELEASE", [name]) => {
            let (sql, savepoints) = savepoint(kind, name, catalog)?;
            catalog.savepoints = savepoints;
            Ok(sql)
        }
        ("DISCARD", [what]) => discard(what),
        ("SHOW", [name]) => show(name),
        ("DEALLOCATE", [name]) => {
            let name = identifier(node_kind(name).map_or(name, |(_, payload)| payload))?;
            catalog.prepared.retain(|(existing, _)| *existing != name);
            Ok(format!("DEALLOCATE {}", quoted(&name)))
        }
        (kind, _) => Err(refused(
            "utility_statement",
            format!("no rule converts {kind}, which DuckDB has no counterpart of"),
        )),
    }
}

/// `SHOW TimeZone` as the one row PostgreSQL returns, the setting in a text column named `TimeZone`; other settings PostgreSQL writes in its own words, which DuckDB has no setting for.
fn show(name: &Value) -> Result<String, Refusal> {
    let name = identifier(node_kind(name).map_or(name, |(_, payload)| payload))?;
    match name == TIME_ZONE_SETTING {
        true => Ok(format!(
            "SELECT current_setting('{TIME_ZONE_COLUMN}') AS \"{TIME_ZONE_COLUMN}\""
        )),
        false => Err(refused(
            "show",
            format!("no rule converts SHOW of the setting `{name}`"),
        )),
    }
}

/// `SET TimeZone = 'Area/Place'`, or `RESET TimeZone` as a SET of the UTC zone the PostgreSQL profile pins as the server's default, which PostgreSQL returns to where DuckDB's RESET would read the machine's own zone; other settings change how PostgreSQL writes values, which DuckDB has no setting for.
fn setting(operand: &Value, catalog: &Catalog) -> Result<(String, SearchPath), Refusal> {
    let (verb, rest) = keyword_tuple(operand)?;
    if verb == RESET_ALL {
        return Err(refused_syntax(
            "stmt_reset_all",
            "no rule converts RESET ALL, which returns every setting to its default, settings DuckDB has no counterpart of".to_owned(),
        ));
    }
    let name = match rest.first() {
        Some(name) => identifier(node_kind(name).map_or(name, |(_, payload)| payload))?,
        None => String::new(),
    };
    if name == CLIENT_ENCODING_SETTING {
        return client_encoding(&verb, &rest[1..]).map(|sql| (sql, catalog.search_path.clone()));
    }
    if name == SEARCH_PATH_SETTING {
        return search_path(&verb, &rest[1..], catalog);
    }
    if name != TIME_ZONE_SETTING {
        return Err(refused_syntax(
            SET_STATEMENT_SYNTAX,
            format!("no rule converts the setting `{name}`"),
        ));
    }
    if catalog.before_transaction.is_some() {
        return Err(refused_syntax(
            SET_STATEMENT_SYNTAX,
            ZONE_IN_TRANSACTION.to_owned(),
        ));
    }
    let sql = match (verb.as_str(), &rest[1..]) {
        ("RESET", []) => Ok(format!("SET TimeZone = '{UTC_ZONE}'")),
        ("SET", [value]) => {
            let zone = literal_text(value).unwrap_or_default();
            match zone == UTC_ZONE || zone_name(zone) {
                true => Ok(format!("SET TimeZone = '{zone}'")),
                false => Err(refused_syntax(
                    SET_STATEMENT_SYNTAX,
                    format!(
                        "`{zone}` is no zone name PostgreSQL and DuckDB read alike; offsets and abbreviations differ"
                    ),
                )),
            }
        }
        (verb, _) => Err(refused_syntax(
            SET_STATEMENT_SYNTAX,
            format!("no rule converts this {verb}"),
        )),
    }?;
    Ok((sql, catalog.search_path.clone()))
}

/// `SET search_path` or `SET SCHEMA` to schemas the script created or `public`, DuckDB's `main`, outside a transaction, whose ROLLBACK PostgreSQL undoes; `RESET` returns to the profile's path. Each schema is a lower-case name, which PostgreSQL reads as written. The catalog keeps the path, which the next statements' conversion reads.
fn search_path(
    verb: &str,
    values: &[Value],
    catalog: &Catalog,
) -> Result<(String, SearchPath), Refusal> {
    let refusal = |why: String| Err(refused_syntax(SET_STATEMENT_SYNTAX, why));
    if catalog.before_transaction.is_some() {
        return refusal("no rule converts a search path set inside a transaction, which PostgreSQL's ROLLBACK undoes and DuckDB's keeps".to_owned());
    }
    if verb == RESET_VERB {
        return Ok((format!("SET search_path = '{}'", DEFAULT_SCHEMAS.1), None));
    }
    let mut path: Vec<String> = Vec::new();
    for value in values {
        let schema = match literal_text(value) {
            Some(text) => text.to_owned(),
            None => identifier(node_kind(value).map_or(value, |(_, payload)| payload))?,
        };
        let plain = schema
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
        if !plain || !(schema == PUBLIC_SCHEMA || catalog.schemas.contains(&schema)) {
            return refusal(format!(
                "no rule converts a search path naming `{schema}`: only public and schemas the script created, by lower-case names, convert"
            ));
        }
        path.push(schema);
    }
    if path.is_empty() {
        return refusal("no rule converts this search path".to_owned());
    }
    let written: Vec<&str> = path
        .iter()
        .map(|schema| match schema.as_str() {
            PUBLIC_SCHEMA => DEFAULT_SCHEMAS.1,
            schema => schema,
        })
        .collect();
    let sql = format!("SET search_path = '{}'", written.join(","));
    let search_path = match path.as_slice() {
        [only] if only == PUBLIC_SCHEMA => None,
        _ => Some(path),
    };
    Ok((sql, search_path))
}

/// `SELECT set_config('TimeZone', 'zone', false) [AS name]` alone, as a SET of the zone and a SELECT of the name PostgreSQL returns: `UTC` for any case of `utc`, else a region's name as written, which PostgreSQL returns unchanged; `None` where the statement selects no lone call to it, so a query converts it, where a call nested in it is refused; the call with a `FROM` or another clause is refused. A local setting, an `Etc/` zone, which the session probe reads back as PostgreSQL does not, and a call inside a transaction, whose ROLLBACK PostgreSQL undoes and DuckDB keeps, are refused.
pub(crate) fn time_zone_select(
    select: &Value,
    catalog: &Catalog,
) -> Option<Result<String, Refusal>> {
    let [item] = select
        .as_object()
        .map_or(&[][..], |select| list(select, "expressions"))
    else {
        return None;
    };
    let (call, alias) = match node_kind(item) {
        Some(("alias", alias)) => (alias.get("this")?, alias.get("alias")),
        _ => (item, None),
    };
    let Some(("function", function)) = node_kind(call) else {
        return None;
    };
    let named = function.get("name").and_then(Value::as_str) == Some(SETTING_FUNCTION)
        && function.get("quoted").and_then(Value::as_bool) != Some(true);
    if !named {
        return None;
    }
    if let Err(refusal) = understood(select, "select", &["expressions"]) {
        return Some(Err(refusal));
    }
    let column = match alias.map(identifier) {
        Some(Ok(column)) => column,
        Some(Err(refusal)) => return Some(Err(refusal)),
        None => SETTING_FUNCTION.to_owned(),
    };
    let refusal = |why: String| Some(Err(refused("set_config", why)));
    let args = function
        .get("args")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let [setting, value, local] = args else {
        return refusal("set_config takes a setting, a value and whether it is local".to_owned());
    };
    if !literal_text(setting).is_some_and(|text| text.eq_ignore_ascii_case(TIME_ZONE_SETTING)) {
        return refusal(
            "no rule converts set_config of a setting other than a literal TimeZone".to_owned(),
        );
    }
    if local
        .get("boolean")
        .and_then(|boolean| boolean.get("value"))
        != Some(&Value::Bool(false))
    {
        return refusal("a local or unwritten is_local sets the zone only until the transaction ends, which DuckDB's SET LOCAL does not implement".to_owned());
    }
    if catalog.before_transaction.is_some() {
        return refusal(ZONE_IN_TRANSACTION.to_owned());
    }
    let zone = match literal_text(value) {
        Some(zone) if zone.eq_ignore_ascii_case(UTC_ZONE) => UTC_ZONE,
        Some(zone) if zone_name(zone) && !zone.starts_with(ETC_ZONE_AREA) => zone,
        _ => {
            return refusal("the zone is no literal UTC or region name PostgreSQL and DuckDB read alike and PostgreSQL returns as written".to_owned());
        }
    };
    Some(Ok(format!(
        "SET TimeZone = '{zone}'; SELECT '{zone}' AS {}",
        quoted(&column)
    )))
}

/// Whether `zone` is a region's name both engines read alike, as `ZONE_NAME_TEXT` matches it: `Area/Place`, the area a capital then lower-case letters, each place a capital then letters and underscores.
fn zone_name(zone: &str) -> bool {
    let mut parts = zone.split('/');
    let area = parts.next().unwrap_or_default();
    let mut area_bytes = area.bytes();
    let area_named = area_bytes
        .next()
        .is_some_and(|first| first.is_ascii_uppercase())
        && area.len() > 1
        && area_bytes.all(|byte| byte.is_ascii_lowercase());
    let places: Vec<&str> = parts.collect();
    area_named && !places.is_empty() && places.iter().all(|place| place_name(place))
}

/// Whether one place of a zone name is a capital then letters and underscores.
fn place_name(place: &str) -> bool {
    let mut bytes = place.bytes();
    bytes.next().is_some_and(|first| first.is_ascii_uppercase())
        && place.len() > 1
        && bytes.all(|byte| byte.is_ascii_alphabetic() || byte == b'_')
}

/// `SET NAMES` or `SET client_encoding` to UTF-8, by any name PostgreSQL reads as it, as a statement with nothing to run: DuckDB reads and writes only UTF-8. Another encoding, and `DEFAULT` or `RESET`, whose encoding the session profile does not pin, are refused.
fn client_encoding(verb: &str, values: &[Value]) -> Result<String, Refusal> {
    let refusal = || {
        refused_syntax(
            SET_STATEMENT_SYNTAX,
            "no rule converts this client encoding: DuckDB reads and writes only UTF-8, and the session profile pins no default"
                .to_owned(),
        )
    };
    let ("SET", [value]) = (verb, values) else {
        return Err(refusal());
    };
    let name = match literal_text(value) {
        Some(text) => text.to_owned(),
        None => identifier(value)?,
    };
    match UTF8_ENCODING_NAMES.contains(&encoding_key(&name).as_str()) {
        true => Ok(skipped("SET client_encoding")),
        false => Err(refusal()),
    }
}

/// An encoding name as PostgreSQL compares it: lower case, every character but letters and digits dropped.
fn encoding_key(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

/// `SAVEPOINT name` or `RELEASE [SAVEPOINT] name` as a statement with nothing to run, inside a transaction of a script that never rolls back to a savepoint, so no savepoint is ever used; `RELEASE` only of a savepoint set earlier in the transaction, which also releases those set after it. Also the transaction's savepoints after it.
fn savepoint(
    kind: &str,
    name: &Value,
    catalog: &Catalog,
) -> Result<(String, Vec<String>), Refusal> {
    let name = identifier(node_kind(name).map_or(name, |(_, payload)| payload))?;
    let syntax = match kind {
        "RELEASE" => "stmt_release_savepoint",
        _ => "stmt_savepoint",
    };
    if catalog.before_transaction.is_none() {
        return Err(outside_syntax(
            syntax,
            format!("PostgreSQL rejects {kind} outside a transaction block"),
        ));
    }
    if catalog.partial_rollback {
        return Err(refused_syntax(
            "stmt_rollback_to_savepoint",
            format!(
                "no rule converts {kind} in a script that rolls back to a savepoint: DuckDB has no savepoints"
            ),
        ));
    }
    let mut savepoints = catalog.savepoints.clone();
    match kind {
        "RELEASE" => {
            let Some(index) = savepoints.iter().rposition(|existing| *existing == name) else {
                return Err(outside_syntax(
                    syntax,
                    format!(
                        "PostgreSQL rejects releasing `{name}`, which no SAVEPOINT of this transaction set"
                    ),
                ));
            };
            savepoints.truncate(index);
            Ok((skipped("RELEASE SAVEPOINT"), savepoints))
        }
        _ => {
            savepoints.push(name);
            Ok((skipped("SAVEPOINT"), savepoints))
        }
    }
}

/// `DISCARD PLANS`, which only empties PostgreSQL's plan caches, and `DISCARD TEMP`, which drops the session's temporary objects, of which a converted script holds none, since no rule creates one: each a statement with nothing to run. `DISCARD SEQUENCES` and `DISCARD ALL` are refused.
fn discard(what: &Value) -> Result<String, Refusal> {
    let what = match node_kind(what) {
        Some(("var", var)) => var.get("this").and_then(Value::as_str).unwrap_or_default(),
        _ => "",
    };
    match what.to_ascii_uppercase().as_str() {
        "PLANS" => Ok(skipped("DISCARD PLANS")),
        "TEMP" | "TEMPORARY" => Ok(skipped("DISCARD TEMP")),
        _ => Err(refused_syntax(
            "stmt_discard",
            format!(
                "no rule converts DISCARD {what}, which resets session state DuckDB has no counterpart of"
            ),
        )),
    }
}

/// The DuckDB statement standing for PostgreSQL's `statement`, which has nothing to run there: it sets a variable no probe reads.
pub(crate) fn skipped(statement: &str) -> String {
    format!("SET VARIABLE {SKIPPED_VARIABLE} = '{statement}'")
}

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
    CLIENT_ENCODING_SETTING, RESET_ALL, SESSION_RULE, SET_STATEMENT_SYNTAX, SKIPPED_VARIABLE,
    TIME_ZONE_COLUMN, TIME_ZONE_SETTING, UTC_ZONE, UTF8_ENCODING_NAMES,
};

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
        ("SET", [operand]) => setting(operand),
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
fn setting(operand: &Value) -> Result<String, Refusal> {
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
        return client_encoding(&verb, &rest[1..]);
    }
    if name != TIME_ZONE_SETTING {
        return Err(refused_syntax(
            SET_STATEMENT_SYNTAX,
            format!("no rule converts the setting `{name}`"),
        ));
    }
    match (verb.as_str(), &rest[1..]) {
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
    }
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
fn skipped(statement: &str) -> String {
    format!("SET VARIABLE {SKIPPED_VARIABLE} = '{statement}'")
}

//! Transactions, `SET`, `RESET` and `SHOW` of the time zone, and `DEALLOCATE`, as DuckDB runs them.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{
    Catalog, keyword_tuple, literal_text,
};
use crate::postgres::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, quoted, refused, understood,
};
use crate::postgres::conversion::constants::{
    RESET_ALL, SESSION_RULE, TIME_ZONE_COLUMN, TIME_ZONE_SETTING, UTC_ZONE,
};

/// One utility statement: BEGIN, START TRANSACTION, COMMIT, ROLLBACK, SET, RESET or SHOW of the time zone, or DEALLOCATE.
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
        return Err(refused(
            "set",
            "no rule converts RESET ALL, which returns every setting to its default, settings DuckDB has no counterpart of".to_owned(),
        ));
    }
    let name = match rest.first() {
        Some(name) => identifier(node_kind(name).map_or(name, |(_, payload)| payload))?,
        None => String::new(),
    };
    if name != TIME_ZONE_SETTING {
        return Err(refused(
            "set",
            format!("no rule converts the setting `{name}`"),
        ));
    }
    match (verb.as_str(), &rest[1..]) {
        ("RESET", []) => Ok(format!("SET TimeZone = '{UTC_ZONE}'")),
        ("SET", [value]) => {
            let zone = literal_text(value).unwrap_or_default();
            match zone == UTC_ZONE || zone_name(zone) {
                true => Ok(format!("SET TimeZone = '{zone}'")),
                false => Err(refused(
                    "set",
                    format!(
                        "`{zone}` is no zone name PostgreSQL and DuckDB read alike; offsets and abbreviations differ"
                    ),
                )),
            }
        }
        (verb, _) => Err(refused("set", format!("no rule converts this {verb}"))),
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

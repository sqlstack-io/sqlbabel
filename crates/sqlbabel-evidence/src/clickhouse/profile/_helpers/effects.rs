//! Local table operations in a fresh database per recording, with no qualified names or external engines.

use sqlbabel_syntax_clickhouse::parse::main::parse::parse;
use sqlbabel_syntax_clickhouse::scan::main::scan::scan;
use sqlbabel_syntax_clickhouse::scan::models::TokenKind;

use crate::cases::models::{CatalogueKind, StateProbe};
use crate::clickhouse::profile::constants::EFFECT_WORDS;

/// Only a single local statement using the fixture vocabulary, including any inline VALUES data.
pub(crate) fn local_statement(sql: &str) -> bool {
    let tokens = scan(sql);
    if !tokens.iter().all(|token| match token.kind {
        TokenKind::BareWord => EFFECT_WORDS.contains(&token.value.to_ascii_uppercase().as_str()),
        TokenKind::Number => token.value.as_bytes().iter().all(u8::is_ascii_digit),
        TokenKind::StringLiteral => token.value.starts_with('\'') && token.value.ends_with('\''),
        TokenKind::OpeningRoundBracket
        | TokenKind::ClosingRoundBracket
        | TokenKind::Comma
        | TokenKind::Plus
        | TokenKind::Minus
        | TokenKind::Asterisk
        | TokenKind::Equals
        | TokenKind::Less
        | TokenKind::Greater => true,
        _ => false,
    }) {
        return false;
    }
    let [verb, object, rest @ ..] = tokens.as_slice() else {
        return false;
    };
    let local = match (
        verb.value.to_ascii_uppercase().as_str(),
        object.value.to_ascii_uppercase().as_str(),
    ) {
        ("ATTACH" | "DETACH", "TABLE") => {
            matches!(rest, [name] if name.kind == TokenKind::BareWord)
        }
        ("CREATE", "OR") => {
            matches!(rest, [replace, table, ..] if replace.value.eq_ignore_ascii_case("REPLACE") && table.value.eq_ignore_ascii_case("TABLE"))
        }
        ("CREATE", "MATERIALIZED") => {
            matches!(rest, [view, _, to, ..] if view.value.eq_ignore_ascii_case("VIEW") && to.value.eq_ignore_ascii_case("TO"))
        }
        ("CREATE" | "DROP", "TABLE" | "VIEW")
        | ("ALTER" | "TRUNCATE" | "RENAME", "TABLE")
        | ("EXCHANGE", "TABLES")
        | ("INSERT", "INTO")
        | ("DELETE", "FROM")
        | ("UPDATE", _) => true,
        _ => false,
    };
    local && parse(sql).is_ok_and(|parsed| parsed.statements.len() == 1 && parsed.gaps.is_empty())
}

/// Read only the current recording database, never another schema or a remote table.
pub(crate) fn probe_sql(probe: &StateProbe) -> Result<String, String> {
    let table = probe.table.as_deref();
    if table.is_some_and(|name| !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')) {
        return Err("a ClickHouse probe needs an unqualified table".to_owned());
    }
    match (probe.catalogue, table) {
        (None, Some(name)) => Ok(format!("SELECT * FROM `{name}` ORDER BY ALL")),
        (Some(CatalogueKind::Tables), None) => Ok("SELECT multiIf(engine = 'View', 'view', engine = 'MaterializedView', 'materialized view', 'table') AS kind, name, comment, total_rows, replaceAll(create_table_query, concat(currentDatabase(), '.'), '') AS definition FROM system.tables WHERE database = currentDatabase() ORDER BY kind, name".to_owned()),
        (Some(CatalogueKind::Columns), Some(name)) => Ok(format!("SELECT name, type, default_kind, default_expression, comment FROM system.columns WHERE database = currentDatabase() AND table = '{name}' ORDER BY position")),
        _ => Err("unsupported ClickHouse state probe".to_owned()),
    }
}

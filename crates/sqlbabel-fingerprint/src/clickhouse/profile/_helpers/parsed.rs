//! ClickHouse's parse of a query, which decides where a word's case carries no meaning.

use sqlbabel_parse::clickhouse::parse_strict;
use sqlbabel_syntax::Parsed;

/// The statements ClickHouse's parser reads in `sql`; `None` when it leaves a gap or fails, whatever the failure, since then no word is known to read the same upper-cased.
pub(crate) fn clickhouse_parsed(sql: &str) -> Option<Parsed> {
    match parse_strict(sql) {
        Ok(parsed) if parsed.gaps.is_empty() => Some(parsed),
        Ok(_) | Err(_) => None,
    }
}

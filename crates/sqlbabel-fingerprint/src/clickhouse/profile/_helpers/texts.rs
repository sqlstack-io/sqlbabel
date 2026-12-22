//! ClickHouse's own lexer's token texts.

use sqlbabel_parse::clickhouse::scan::main::scan::scan as clickhouse_scan;

use crate::fingerprint::errors::FingerprintError;

/// ClickHouse's significant tokens; a lexical error fails the whole stream.
pub(crate) fn clickhouse_texts(sql: &str) -> Result<Vec<&str>, FingerprintError> {
    clickhouse_scan(sql)
        .into_iter()
        .map(|token| {
            if token.kind.is_error() {
                return Err(FingerprintError::Tokenize(
                    token.kind.error_description().to_owned(),
                ));
            }
            sql.get(token.start..token.end)
                .ok_or(FingerprintError::TokenRange(token.start))
        })
        .collect()
}

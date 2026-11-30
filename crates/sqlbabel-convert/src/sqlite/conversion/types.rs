//! Type aliases of SQLite conversion.

/// A statement's tree and its SQLite text.
pub(crate) type SourcedStatement = (sqlbabel_syntax::Expression, String);

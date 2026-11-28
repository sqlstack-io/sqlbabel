//! Type aliases and traits of parser.

use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::tables::models::TiDBTableOption;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::tokens::models::{Span, TokenType};
use sqlbabel_tokenize::tokens::models::TokenizerConfig;

/// Configuration hooks and per-expression behaviour that distinguish one dialect from another.
pub(crate) trait DialectImpl {
    /// This dialect's tokenizer settings: quoting, string escapes, comment styles and other lexing.
    fn tokenizer_config(&self) -> TokenizerConfig {
        TokenizerConfig::default()
    }
}

/// MySQL table options and the TiDB options among them.
pub(crate) type MySqlTableOptions = (Vec<(String, String)>, Vec<TiDBTableOption>);

/// Snowflake inline table properties and the `WITH` properties parsed beside them.
pub(crate) type CreateTableInlineProperties = (Vec<Expression>, Vec<(String, String)>);

/// The `PARTITION BY` expression and the `PARTITION (...)` values of an `INSERT`.
pub(crate) type InsertPartition = (
    Option<Box<Expression>>,
    Vec<(Identifier, Option<Expression>)>,
);

/// Each significant token's span and type, in the order the parser read them.
pub(crate) type SignificantTokens = Vec<(Span, TokenType)>;

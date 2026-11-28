//! Data models of format.

use std::collections::HashMap;

use sqlbabel_syntax::ParseOptions;

use crate::format::constants::DEFAULT_INDENT;

/// The SQL dialects the formatter knows; each is laid out only when the crate is built with its feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatDialect {
    Snowflake,
    DuckDB,
    PostgreSQL,
    BigQuery,
    Databricks,
    SqlServer,
}

/// How SQL is laid out.
#[derive(Debug, Clone)]
pub struct FormatOptions {
    /// The dialect the SQL is tokenized and parsed in.
    pub dialect: FormatDialect,
    /// Lines longer than this are re-broken; absent, only the parse-tree layout applies.
    pub line_width: Option<usize>,
    /// Spaces per indent step.
    pub indent: usize,
    /// Whether every token keeps the case it is written in; otherwise keywords and called names are upper-cased.
    pub keep_case: bool,
    /// Printed widths of tokens that stand in for longer text, keyed by upper-case token text.
    pub token_widths: HashMap<String, usize>,
    /// Complexity guards for the validating parse.
    pub parse: ParseOptions,
}

impl FormatOptions {
    /// Default layout for `dialect`: no line width, two-space indent, keywords and called names upper-cased.
    pub fn new(dialect: FormatDialect) -> Self {
        Self {
            dialect,
            line_width: None,
            indent: DEFAULT_INDENT,
            keep_case: false,
            token_widths: HashMap::new(),
            parse: ParseOptions::default(),
        }
    }
}

/// Formatted SQL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formatted {
    /// The laid-out SQL; the input when nothing changed.
    pub sql: String,
    /// Whether `sql` differs from the input.
    pub changed: bool,
}

/// Why SQL was left as it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatRefusal {
    /// The reason, for display.
    pub reason: String,
}

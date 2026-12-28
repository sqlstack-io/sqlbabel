//! The one way to reach a parser: SQL parsed in the dialect it is written in.

#![forbid(unsafe_code)]

pub mod naming;
pub mod parsing;

pub use crate::naming::main::adapter_dialect::adapter_dialect;
pub use crate::naming::main::dialect_name::dialect_name;
pub use crate::naming::main::plain_relation_name::plain_relation_name;
pub use crate::naming::main::quote_identifier::quote_identifier;
pub use crate::naming::main::reserves_name::reserves_name;
pub use crate::naming::main::resolved_column_name::resolved_column_name;
pub use crate::naming::main::resolved_relation_name::resolved_relation_name;
pub use crate::naming::main::same_column_name::same_column_name;
pub use crate::naming::main::same_relation_name::same_relation_name;
pub use crate::parsing::main::parse_native::parse_native;
pub use crate::parsing::main::row_generators::row_generators;
pub use sqlbabel_syntax::tokens::errors::ParseFailure;
pub use sqlbabel_syntax::{Dialect, Gap, ParsedBatch as Parsed, StatementRange};

#[cfg(feature = "bigquery")]
pub use sqlbabel_syntax_bigquery as bigquery;
#[cfg(feature = "clickhouse")]
pub use sqlbabel_syntax_clickhouse as clickhouse;
#[cfg(feature = "databricks")]
pub use sqlbabel_syntax_databricks as databricks;
#[cfg(feature = "duckdb")]
pub use sqlbabel_syntax_duckdb as duckdb;
#[cfg(feature = "postgres")]
pub use sqlbabel_syntax_postgres as postgres;
pub use sqlbabel_syntax_snowflake::{
    StrictFailure, TolerantParse, TolerantStatement, dialect_tokens, parse_expressions,
    parse_statements, parse_statements_with, parse_strict, parse_tolerant, tokenize,
};
#[cfg(feature = "sqlite")]
pub use sqlbabel_syntax_sqlite as sqlite;
#[cfg(feature = "sqlserver")]
pub use sqlbabel_syntax_sqlserver as sqlserver;

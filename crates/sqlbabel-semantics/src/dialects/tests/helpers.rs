use std::collections::HashMap;
use std::fmt::Debug;

use sqlbabel_parse::parse_statements_with;
use sqlbabel_syntax::{CallMode, Expression, ParseOptions};
#[cfg(feature = "bigquery")]
use sqlbabel_syntax_bigquery::parse as bigquery_parse;
#[cfg(feature = "clickhouse")]
use sqlbabel_syntax_clickhouse::parse as clickhouse_parse;
#[cfg(feature = "databricks")]
use sqlbabel_syntax_databricks::parse as databricks_parse;
#[cfg(feature = "duckdb")]
use sqlbabel_syntax_duckdb::parse as duckdb_parse;
#[cfg(feature = "postgres")]
use sqlbabel_syntax_postgres::parse as postgres_parse;
#[cfg(feature = "sqlite")]
use sqlbabel_syntax_sqlite::parse as sqlite_parse;
#[cfg(feature = "sqlserver")]
use sqlbabel_syntax_sqlserver::parse as sqlserver_parse;

use crate::dialects::constants::{
    BIGQUERY, CLICKHOUSE, DATABRICKS, DUCKDB, POSTGRES, SNOWFLAKE, SQL_SERVER, SQLITE,
};
use crate::dialects::tests::test_types::{FieldAccessTestCase, FirstStatement};
use crate::dialects::types::DialectProfile;
use crate::lineage::tests::helpers::typed_column;
use crate::lineage::tests::test_types::TypedShopSchema;

/// Each dialect with a native parser: its profile and the first statement that parser reads.
pub(crate) fn native_profiles() -> [(&'static dyn DialectProfile, FirstStatement); 8] {
    [
        (&SNOWFLAKE, |sql| {
            first_statement(
                sql,
                parse_statements_with(
                    sql,
                    SNOWFLAKE.dialect(),
                    &ParseOptions::default(),
                    CallMode::FaithfulLocated,
                ),
            )
        }),
        (&DUCKDB, |sql| {
            first_statement(sql, duckdb_parse(sql).map(|p| p.statements))
        }),
        (&POSTGRES, |sql| {
            first_statement(sql, postgres_parse(sql).map(|p| p.statements))
        }),
        (&BIGQUERY, |sql| {
            first_statement(sql, bigquery_parse(sql).map(|p| p.statements))
        }),
        (&DATABRICKS, |sql| {
            first_statement(sql, databricks_parse(sql).map(|p| p.statements))
        }),
        (&SQLITE, |sql| {
            first_statement(sql, sqlite_parse(sql).map(|p| p.statements))
        }),
        (&CLICKHOUSE, |sql| {
            first_statement(sql, clickhouse_parse(sql).map(|p| p.statements))
        }),
        (&SQL_SERVER, |sql| {
            first_statement(sql, sqlserver_parse(sql).map(|p| p.statements))
        }),
    ]
}

/// The first statement `parsed` holds, failing the test with `sql` when it holds none.
fn first_statement(sql: &str, parsed: Result<Vec<Expression>, impl Debug>) -> Expression {
    parsed
        .unwrap_or_else(|error| panic!("{sql}: {error:?}"))
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("{sql}: no statement"))
}

/// Orders with a struct column and a schema-qualified products table, named as `profile` resolves unquoted names.
pub(crate) fn struct_shop_schema(profile: &dyn DialectProfile) -> TypedShopSchema {
    let named = |name: &str| profile.resolved_identifier(name, false);
    TypedShopSchema {
        closed: HashMap::from([
            (
                named("orders"),
                vec![
                    typed_column(&named("id"), "INTEGER"),
                    typed_column(&named("status"), "VARCHAR"),
                    typed_column(&named("item"), "STRUCT(a STRUCT(b INTEGER), b INTEGER)"),
                ],
            ),
            (
                named("shop.products"),
                vec![typed_column(&named("sku"), "INTEGER")],
            ),
        ]),
        ..TypedShopSchema::default()
    }
}

/// Whether `test_case` leaves out `profile`'s dialect, whose parser reads its SQL another way.
pub(crate) fn skips(test_case: &FieldAccessTestCase, profile: &dyn DialectProfile) -> bool {
    test_case
        .skipped
        .iter()
        .any(|skipped| skipped.dialect() == profile.dialect())
}

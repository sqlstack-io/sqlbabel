//! `measured_sql`: the SQL of a recorded case whose constructs and calls count.

use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::constants::{INPUT_RELATION, ORDINAL_COLUMN};
use sqlbabel_policy::policy::models::EvidenceDialect;

use crate::statements::_helpers::input_fixture::sqlite_query;

/// The SQL whose constructs count: a Databricks, PostgreSQL or SQLite case's own query, without the input fixture every case shares.
pub fn measured_sql(case: &LoadedCase) -> &str {
    if case.source_dialect.is_snowflake() {
        return &case.source_sql;
    }
    if case.source_dialect == EvidenceDialect::Sqlite {
        return sqlite_query(case);
    }
    let mut names: Vec<&str> = vec![ORDINAL_COLUMN];
    names.extend(case.inputs.iter().map(|input| input.column.name.as_str()));
    let marker = format!(" AS {INPUT_RELATION}({})) ", names.join(", "));
    case.source_sql
        .split_once(&marker)
        .map_or(case.source_sql.as_str(), |(_, query)| query)
}

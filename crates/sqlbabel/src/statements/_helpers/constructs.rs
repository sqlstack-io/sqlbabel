//! The constructs a recorded statement uses, the case's own functions as one project key.

use sqlbabel_syntax::Dialect;
use std::collections::BTreeSet;

use sqlbabel_diagnostics::classification::constants::PROJECT_FUNCTION_CONSTRUCT;
use sqlbabel_diagnostics::classification::main::classify::classify;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::snowflake::classification::main::cast_type_name::cast_type_name;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::constants::{INPUT_RELATION, ORDINAL_COLUMN};
use sqlbabel_parse::clickhouse::parse::main::parse::parse as parse_clickhouse;
use sqlbabel_parse::databricks::parse::main::parse::parse as parse_databricks;
use sqlbabel_parse::parsing::main::parse_source::parse_source;
use sqlbabel_parse::postgres::parse::main::parse::parse as parse_postgres;
use sqlbabel_parse::sqlite::parse::main::parse::parse as parse_sqlite;
use sqlbabel_policy::policy::models::EvidenceDialect;
use sqlbabel_syntax::tokens::models::SourceLines;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::statements::_helpers::clickhouse_spellings::clickhouse_token_spellings;
use crate::statements::_helpers::postgres_effect_spellings::postgres_effect_spellings;
use crate::statements::_helpers::postgres_spellings::postgres_token_spellings;
use crate::statements::_helpers::spellings::{
    databricks_token_spellings, token_spellings, tree_spellings,
};
use crate::statements::_helpers::sqlite_spellings::sqlite_token_spellings;
use crate::statements::constants::SPELLING;

/// The upper-case names of the functions the case itself defines.
pub(crate) fn own_functions(case: &LoadedCase) -> BTreeSet<String> {
    case.functions
        .iter()
        .map(|function| function.name.to_ascii_uppercase())
        .collect()
}

/// `key`, or the project function key when it calls one of the case's own functions.
pub(crate) fn project_key(key: String, own: &BTreeSet<String>) -> String {
    let prefix = format!("{}:", ConstructFamily::Function.prefix());
    match key
        .strip_prefix(&prefix)
        .is_some_and(|name| own.contains(name))
    {
        true => Construct::new(ConstructFamily::Function, PROJECT_FUNCTION_CONSTRUCT).key(),
        false => key,
    }
}

/// Every construct and spelling key of the case's statement, own functions as one key and, for Databricks, spaces in a name as `_` and the EXCEPT spelling only for an EXCEPT set operation, not MINUS, as `* EXCEPT (...)` tokenizes the same; a declared compile error may not parse.
pub(crate) fn constructs(case: &LoadedCase, own: &BTreeSet<String>) -> Result<Vec<String>, String> {
    let sql = measured_sql(case);
    let lines = SourceLines::new(sql);
    let statements = match parsed(sql, case.source_dialect) {
        Ok(statements) => statements,
        Err(_) if case.compile_error || !case.source_dialect.is_snowflake() => Vec::new(),
        Err(failure) => {
            return Err(format!(
                "{}: a recorded statement does not parse: {failure}",
                case.reference
            ));
        }
    };
    let mut keys: BTreeSet<String> = match case.source_dialect {
        EvidenceDialect::Postgres if case.effect.is_some() => {
            let mut keys = postgres_token_spellings(sql, &case.inputs);
            keys.extend(postgres_effect_spellings(sql));
            keys
        }
        EvidenceDialect::Postgres => postgres_token_spellings(sql, &case.inputs),
        EvidenceDialect::Sqlite => sqlite_token_spellings(sql),
        EvidenceDialect::ClickHouse => clickhouse_token_spellings(sql),
        EvidenceDialect::Databricks => {
            let mut keys = token_spellings(sql);
            keys.extend(databricks_token_spellings(sql));
            keys
        }
        EvidenceDialect::Snowflake => token_spellings(sql),
    };
    for statement in &statements {
        keys.extend(tree_spellings(statement, case.source_dialect));
        for occurrence in classify(statement, &lines, cast_type_name) {
            let key = project_key(occurrence.construct.key(), own);
            keys.insert(match case.source_dialect {
                EvidenceDialect::Databricks => key.replace(' ', "_"),
                _ => key,
            });
        }
    }
    if case.source_dialect == EvidenceDialect::Databricks
        && !statements.is_empty()
        && !statements.iter().any(|statement| {
            statement
                .contains(|node| matches!(node, Expression::Except(set) if set.keyword.is_none()))
        })
    {
        keys.remove(&format!("{SPELLING}except"));
    }
    Ok(keys.into_iter().collect())
}

/// The SQL whose constructs count: a Databricks, PostgreSQL, SQLite or ClickHouse case's own query, without the input fixture every case shares.
fn measured_sql(case: &LoadedCase) -> &str {
    if case.source_dialect.is_snowflake() {
        return &case.source_sql;
    }
    if case.source_dialect == EvidenceDialect::Sqlite {
        return sqlite_query(case);
    }
    if case.source_dialect == EvidenceDialect::ClickHouse {
        return clickhouse_query(case);
    }
    let mut names: Vec<&str> = vec![ORDINAL_COLUMN];
    names.extend(case.inputs.iter().map(|input| input.column.name.as_str()));
    let marker = format!(" AS {INPUT_RELATION}({})) ", names.join(", "));
    case.source_sql
        .split_once(&marker)
        .map_or(case.source_sql.as_str(), |(_, query)| query)
}

/// The statements of `sql` as its source dialect's parser reads them, or why it cannot.
fn parsed(sql: &str, dialect: EvidenceDialect) -> Result<Vec<Expression>, String> {
    match dialect {
        EvidenceDialect::Snowflake => {
            parse_source(sql, Dialect::Snowflake).map_err(|failure| format!("{failure:?}"))
        }
        EvidenceDialect::Databricks => parse_databricks(sql)
            .map(|parsed| parsed.statements)
            .map_err(|error| error.message),
        EvidenceDialect::Postgres => parse_postgres(sql)
            .map(|parsed| parsed.statements)
            .map_err(|error| error.message),
        EvidenceDialect::Sqlite => parse_sqlite(sql)
            .map(|parsed| parsed.statements)
            .map_err(|error| error.message),
        EvidenceDialect::ClickHouse => parse_clickhouse(sql)
            .map(|parsed| parsed.statements)
            .map_err(|error| error.message),
    }
}

/// How many rows a SQLite fixture of the ordinal alone holds, `WITH input(ordinal) AS (VALUES (1), …) `, or 0 when the SQL starts with none.
fn ordinal_rows(source_sql: &str) -> usize {
    let prefix = format!("WITH {INPUT_RELATION}({ORDINAL_COLUMN}) AS (VALUES (1)");
    let Some(mut rest) = source_sql.strip_prefix(&prefix) else {
        return 0;
    };
    let mut rows = 1;
    while let Some(after) = rest.strip_prefix(&format!(", ({})", rows + 1)) {
        rest = after;
        rows += 1;
    }
    rows
}

/// Row `row` of a SQLite case's fixture as its `VALUES` list writes it: the ordinal, then each input's cell.
fn sqlite_row(case: &LoadedCase, row: usize) -> String {
    let mut cells: Vec<String> = vec![(row + 1).to_string()];
    for input in &case.inputs {
        cells.push(input.cells.get(row).cloned().unwrap_or_default());
    }
    format!("({})", cells.join(", "))
}

/// A SQLite case's own query: its source SQL after `WITH input(ordinal, …) AS (VALUES (1, …), …) `.
fn sqlite_query(case: &LoadedCase) -> &str {
    let mut names: Vec<&str> = vec![ORDINAL_COLUMN];
    names.extend(case.inputs.iter().map(|input| input.column.name.as_str()));
    let rows = case
        .inputs
        .first()
        .map_or_else(|| ordinal_rows(&case.source_sql), |input| input.cells.len());
    let written: Vec<String> = (0..rows).map(|row| sqlite_row(case, row)).collect();
    let fixture = format!(
        "WITH {INPUT_RELATION}({}) AS (VALUES {}) ",
        names.join(", "),
        written.join(", ")
    );
    case.source_sql
        .strip_prefix(&fixture)
        .unwrap_or(case.source_sql.as_str())
}

/// A ClickHouse case's own query: its source SQL after `WITH input AS (SELECT * FROM values('…', …)) `, read past quoted text with its backslash escapes.
fn clickhouse_query(case: &LoadedCase) -> &str {
    let sql = case.source_sql.as_str();
    let prefix = format!("WITH {INPUT_RELATION} AS (");
    let Some(rest) = sql.strip_prefix(&prefix) else {
        return sql;
    };
    let (mut depth, mut quoted, mut escaped) = (1usize, false, false);
    for (index, byte) in rest.bytes().enumerate() {
        match (quoted, escaped, byte) {
            (true, true, _) => escaped = false,
            (true, false, b'\\') => escaped = true,
            (true, false, b'\'') => quoted = false,
            (true, false, _) => {}
            (false, _, b'\'') => quoted = true,
            (false, _, b'(') => depth += 1,
            (false, _, b')') => {
                depth -= 1;
                if depth == 0 {
                    return rest[index + 1..].strip_prefix(' ').unwrap_or(sql);
                }
            }
            _ => {}
        }
    }
    sql
}

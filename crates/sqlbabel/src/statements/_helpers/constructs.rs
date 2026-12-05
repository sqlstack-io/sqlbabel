//! The constructs a recorded statement uses, the case's own functions as one project key.

use sqlbabel_syntax::Dialect;
use std::collections::BTreeSet;

use sqlbabel_diagnostics::classification::constants::PROJECT_FUNCTION_CONSTRUCT;
use sqlbabel_diagnostics::classification::main::classify::classify;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::snowflake::classification::main::cast_type_name::cast_type_name;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::constants::{INPUT_RELATION, ORDINAL_COLUMN};
use sqlbabel_parse::databricks::parse::main::parse::parse as parse_databricks;
use sqlbabel_parse::parsing::main::parse_source::parse_source;
use sqlbabel_parse::postgres::parse::main::parse::parse as parse_postgres;
use sqlbabel_parse::sqlite::parse::main::parse::parse as parse_sqlite;
use sqlbabel_policy::policy::models::EvidenceDialect;
use sqlbabel_syntax::tokens::models::SourceLines;
use sqlbabel_syntax::{DataType, Expression, ExpressionWalk};

use crate::statements::_helpers::databricks_effect_spellings::databricks_effect_spellings;
use crate::statements::_helpers::postgres_effect_spellings::postgres_effect_spellings;
use crate::statements::_helpers::postgres_spellings::{
    postgres_token_spellings, word_joined_calls,
};
use crate::statements::_helpers::spellings::{
    databricks_token_spellings, token_spellings, tree_spellings,
};
use crate::statements::_helpers::sqlite_effect_spellings::sqlite_effect_spellings;
use crate::statements::_helpers::sqlite_spellings::sqlite_token_spellings;
use crate::statements::constants::{CALL, CAST_PREFIX, NTZ_CAST_TYPE, SPELLING};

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
    sql_constructs(case, measured_sql(case), own)
}

/// Every construct and spelling key of the case's setup statements, read as its statement is; a setup statement that does not parse keeps its token spellings.
pub(crate) fn setup_constructs(case: &LoadedCase, own: &BTreeSet<String>) -> Vec<String> {
    let keys: BTreeSet<String> = case
        .setup
        .iter()
        .flat_map(|sql| sql_constructs(case, sql, own).unwrap_or_default())
        .collect();
    keys.into_iter().collect()
}

/// For each input column the case's statement or setup references by name, the keys its type adds when the source dialect's reader reads it as a cast target.
pub(crate) fn column_types(case: &LoadedCase) -> Vec<Vec<String>> {
    let read: Vec<Expression> = std::iter::once(measured_sql(case))
        .chain(case.setup.iter().map(String::as_str))
        .flat_map(|sql| parsed(sql, case.source_dialect).unwrap_or_default())
        .collect();
    let scaffold = type_keys(case, "INTEGER");
    let mut types: BTreeSet<Vec<String>> = BTreeSet::new();
    for input in &case.inputs {
        let name = input.column.name.as_str();
        let referenced = read.iter().any(|statement| {
            statement.contains(|node| {
                matches!(node, Expression::Column(column) if column.name.name.eq_ignore_ascii_case(name))
            })
        });
        if !referenced {
            continue;
        }
        let keys: Vec<String> = type_keys(case, &input.column.data_type)
            .into_iter()
            .filter(|key| key.starts_with(CAST_PREFIX) || !scaffold.contains(key))
            .collect();
        if keys.iter().any(|key| key.starts_with(CAST_PREFIX)) {
            types.insert(keys);
        }
    }
    types.into_iter().collect()
}

/// The keys the reader gives `SELECT CAST(NULL AS <data_type>)` in the case's dialect.
fn type_keys(case: &LoadedCase, data_type: &str) -> BTreeSet<String> {
    let sql = format!("SELECT CAST(NULL AS {data_type})");
    sql_constructs(case, &sql, &BTreeSet::new())
        .unwrap_or_default()
        .into_iter()
        .collect()
}

/// Every construct and spelling key of `sql`, one of `case`'s statements.
fn sql_constructs(
    case: &LoadedCase,
    sql: &str,
    own: &BTreeSet<String>,
) -> Result<Vec<String>, String> {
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
        EvidenceDialect::Sqlite if case.effect.is_some() => {
            let mut keys = sqlite_token_spellings(sql);
            keys.extend(sqlite_effect_spellings(sql));
            keys
        }
        EvidenceDialect::Sqlite => sqlite_token_spellings(sql),
        EvidenceDialect::Databricks => {
            let mut keys = token_spellings(sql);
            keys.extend(databricks_token_spellings(sql));
            keys
        }
        EvidenceDialect::Snowflake => token_spellings(sql),
    };
    for statement in &statements {
        keys.extend(tree_spellings(statement, case.source_dialect));
        if case.source_dialect == EvidenceDialect::Databricks && case.effect.is_some() {
            keys.extend(databricks_effect_spellings(statement));
        }
        let type_name: fn(&DataType) -> String = match case.source_dialect {
            EvidenceDialect::Databricks => databricks_cast_type_name,
            _ => cast_type_name,
        };
        let mut suffixed: Vec<String> = match case.source_dialect {
            EvidenceDialect::Databricks => {
                keys.extend(element_type_keys(statement));
                suffixed_number_keys(statement)
            }
            _ => Vec::new(),
        };
        for occurrence in classify(statement, &lines, type_name) {
            let key = project_key(occurrence.construct.key(), own);
            let key = match case.source_dialect {
                EvidenceDialect::Databricks => key.replace(' ', "_"),
                _ => key,
            };
            if let Some(position) = suffixed.iter().position(|suffix| *suffix == key) {
                suffixed.swap_remove(position);
            } else {
                keys.insert(key);
            }
        }
    }
    if case.source_dialect == EvidenceDialect::Postgres {
        for name in word_joined_calls(sql) {
            keys.remove(&format!("{CALL}{name}"));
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

/// The cast keys of each Databricks number with a type suffix under `statement`, such as `5L`: a literal of its type, which writes no cast.
fn suffixed_number_keys(statement: &Expression) -> Vec<String> {
    statement
        .dfs()
        .filter_map(|node| match node {
            Expression::Cast(cast) if cast.typed_literal => Some((node, cast)),
            _ => None,
        })
        .flat_map(|(node, cast)| {
            [
                Construct::new(ConstructFamily::Node, node.variant_name()).key(),
                Construct::new(ConstructFamily::Cast, databricks_cast_type_name(&cast.to)).key(),
            ]
        })
        .collect()
}

/// The cast keys of the element types of each ARRAY a Databricks cast names as its target, such as BIGINT in `CAST ( x AS ARRAY<BIGINT> )`, which the cast's own key, ARRAY, does not name.
fn element_type_keys(statement: &Expression) -> Vec<String> {
    statement
        .dfs()
        .filter_map(|node| match node {
            Expression::Cast(cast) | Expression::TryCast(cast) | Expression::SafeCast(cast) => {
                Some(&cast.to)
            }
            _ => None,
        })
        .flat_map(|target| {
            std::iter::successors(Some(target), |data_type| match data_type {
                DataType::Array { element_type, .. } => Some(element_type.as_ref()),
                _ => None,
            })
            .skip(1)
        })
        .map(|element| {
            Construct::new(ConstructFamily::Cast, databricks_cast_type_name(element))
                .key()
                .replace(' ', "_")
        })
        .collect()
}

/// A Databricks cast's type key: a timestamp without a time zone, spelled `TIMESTAMP_NTZ` or `TIMESTAMP WITHOUT TIME ZONE`, is its own type, not the session-zone `TIMESTAMP`.
fn databricks_cast_type_name(data_type: &DataType) -> String {
    match data_type {
        DataType::Timestamp {
            timezone: false, ..
        } => NTZ_CAST_TYPE.to_owned(),
        _ => cast_type_name(data_type),
    }
}

/// The SQL whose constructs count: a Databricks, PostgreSQL or SQLite case's own query, without the input fixture every case shares.
fn measured_sql(case: &LoadedCase) -> &str {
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

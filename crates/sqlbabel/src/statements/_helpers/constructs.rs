//! The constructs a recorded statement uses, the case's own functions as one project key.

use sqlbabel_syntax::Dialect;
use std::collections::BTreeSet;

use sqlbabel_diagnostics::classification::constants::PROJECT_FUNCTION_CONSTRUCT;
use sqlbabel_diagnostics::classification::main::classify::classify;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::snowflake::classification::main::cast_type_name::cast_type_name;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::constants::SETUP_PLACEHOLDERS;
use sqlbabel_parse::bigquery::parse::main::parse::parse as parse_bigquery;
use sqlbabel_parse::clickhouse::parse::main::parse::parse as parse_clickhouse;
use sqlbabel_parse::databricks::parse::main::parse::parse as parse_databricks;
use sqlbabel_parse::duckdb::parse as parse_duckdb;
use sqlbabel_parse::parsing::main::parse_source::parse_source;
use sqlbabel_parse::postgres::parse::main::parse::parse as parse_postgres;
use sqlbabel_parse::sqlite::parse::main::parse::parse as parse_sqlite;
use sqlbabel_policy::policy::models::EvidenceDialect;
use sqlbabel_syntax::tokens::models::SourceLines;
use sqlbabel_syntax::{DataType, Expression, ExpressionWalk};

use crate::analysis::constants::INSERT_CTE;
use crate::analysis::main::insert_cte::insert_cte;
use crate::statements::_helpers::clickhouse_spellings::{
    clickhouse_effect_spellings, clickhouse_token_spellings, remove_action_calls,
};
use crate::statements::_helpers::databricks_effect_spellings::databricks_effect_spellings;
use crate::statements::_helpers::postgres_effect_spellings::postgres_effect_spellings;
use crate::statements::_helpers::postgres_spellings::{
    postgres_token_spellings, word_joined_calls,
};
use crate::statements::_helpers::spellings::{
    databricks_token_spellings, snowflake_cast_spellings, token_spellings, tree_spellings,
};
use crate::statements::_helpers::sqlite_effect_spellings::sqlite_effect_spellings;
use crate::statements::_helpers::sqlite_spellings::{
    sqlite_token_spellings, sqlite_tree_spellings,
};
use crate::statements::constants::{
    ALIASED_EXPRESSION, CALL, CAST_PREFIX, MAP_DOT, MAP_FUNCTIONS, NTZ_CAST_TYPE, SPELLING,
    WRITTEN_CAST_TYPES,
};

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
    sql_constructs(case, &case.query_sql, own)
}

/// Narrow an outer query refusal only when both the diagnostic and the parsed clause identify it.
pub(crate) fn clickhouse_query_refusal(
    parsed: &sqlbabel_syntax::Parsed,
    refusal: (&str, &str),
) -> Option<String> {
    use sqlbabel_syntax::expressions::queries::models::JoinKind;
    let [Expression::Select(select)] = parsed.statements.as_slice() else {
        return None;
    };
    if !parsed.gaps.is_empty() || select.with.is_some() {
        return None;
    }
    match refusal {
        ("node:select", "missing rule: no rule handles `all` set on select") if select.all => {
            return Some("spelling:select_all".to_owned());
        }
        ("node:select", "missing rule: no rule handles `group_by` set on select")
            if select.group_by.is_some() =>
        {
            return Some("clause:group_by".to_owned());
        }
        (
            "node:select",
            "missing rule: no rule handles `limit_by`, `limit_by_count` set on select",
        ) if select.limit_by.is_some() => return Some("clause:limit_by".to_owned()),
        ("node:select", "missing rule: no rule handles `joins` set on select") => {
            let [join] = select.joins.as_slice() else {
                return None;
            };
            return Some(
                match join.kind {
                    JoinKind::Inner => "join:inner",
                    JoinKind::Array => "join:array",
                    JoinKind::Paste => "join:paste",
                    _ => return None,
                }
                .to_owned(),
            );
        }
        (
            "node:from",
            "missing rule: no rule converts a FROM source other than a named relation",
        ) if select.joins.is_empty() => {}
        _ => return None,
    }
    let [source] = select.from.as_ref()?.expressions.as_slice() else {
        return None;
    };
    let Expression::Function(call) = (match source {
        Expression::Alias(alias) => &alias.this,
        other => other,
    }) else {
        return None;
    };
    Some(Construct::new(ConstructFamily::Function, call.name.to_ascii_uppercase()).key())
}

/// The keys the input fixture adds to the case's statement, when one of `refused` is among them and not among the statement's own `constructs`; empty otherwise.
pub(crate) fn fixture_constructs(
    case: &LoadedCase,
    own: &BTreeSet<String>,
    (refused, constructs): (&[String], &[String]),
) -> Vec<String> {
    let outside: Vec<&String> = refused
        .iter()
        .filter(|key| !constructs.contains(key))
        .collect();
    if outside.is_empty() || case.source_sql == case.query_sql {
        return Vec::new();
    }
    let whole: Vec<String> = sql_constructs(case, &case.source_sql, own).unwrap_or_default();
    if !outside.iter().any(|key| whole.contains(key)) {
        return Vec::new();
    }
    whole
        .into_iter()
        .filter(|key| !constructs.contains(key))
        .collect()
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

/// The own keys of `sql`, one statement of an effect case: its statement-form spellings and its root node key.
pub(crate) fn own_keys(case: &LoadedCase, sql: &str) -> Vec<String> {
    let sql: String = named(sql);
    let mut keys: BTreeSet<String> = match case.source_dialect {
        EvidenceDialect::ClickHouse => clickhouse_effect_spellings(&sql),
        EvidenceDialect::Postgres => postgres_effect_spellings(&sql),
        EvidenceDialect::Sqlite => sqlite_effect_spellings(&sql),
        _ => BTreeSet::new(),
    };
    for statement in parsed(&sql, case.source_dialect).unwrap_or_default() {
        keys.insert(Construct::new(ConstructFamily::Node, statement.variant_name()).key());
        if case.source_dialect == EvidenceDialect::Databricks {
            keys.extend(databricks_effect_spellings(&statement));
        }
    }
    keys.into_iter().collect()
}

/// `sql` with each setup placeholder read as the name it stands for.
fn named(sql: &str) -> String {
    SETUP_PLACEHOLDERS
        .iter()
        .fold(sql.to_owned(), |text, placeholder| {
            text.replace(placeholder, placeholder.trim_matches(['{', '}']))
        })
}

/// For each input column the case's statement or setup references by name, or as the qualifier of a field it reads where no table or alias has that name, the keys its type adds when the source dialect's reader reads it as a cast target.
pub(crate) fn column_types(case: &LoadedCase) -> Vec<Vec<String>> {
    let read: Vec<Expression> = std::iter::once(case.query_sql.as_str())
        .chain(case.setup.iter().map(String::as_str))
        .flat_map(|sql| parsed(sql, case.source_dialect).unwrap_or_default())
        .collect();
    let scaffold = type_keys(case, "INTEGER");
    let mut types: BTreeSet<Vec<String>> = BTreeSet::new();
    for input in &case.inputs {
        let name = input.column.name.as_str();
        let relation = read.iter().any(|statement| {
            serde_json::to_value(statement).is_ok_and(|tree| names_relation(&tree, name))
        });
        let referenced = read.iter().any(|statement| {
            statement.contains(|node| match node {
                Expression::Column(column) => {
                    column.name.name.eq_ignore_ascii_case(name)
                        || (!relation
                            && column
                                .table
                                .as_ref()
                                .is_some_and(|table| table.name.eq_ignore_ascii_case(name)))
                }
                _ => false,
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

/// Whether the serialised tree names a table, or gives a table, subquery, CTE or any other node an alias, called `name`, so a qualifier `name` may read that relation.
fn names_relation(tree: &serde_json::Value, name: &str) -> bool {
    let named = |identifier: &serde_json::Value| {
        identifier
            .get("name")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|text| text.eq_ignore_ascii_case(name))
    };
    match tree {
        serde_json::Value::Object(object) => {
            object.iter().any(|(key, alias)| {
                (matches!(key.as_str(), "alias" | "aliases" | "alias_expr")
                    || key.ends_with("_alias"))
                    && mentions(alias, name)
            }) || object
                .get("table")
                .and_then(|table| table.get("name"))
                .is_some_and(named)
                || object.values().any(|child| names_relation(child, name))
        }
        serde_json::Value::Array(items) => items.iter().any(|child| names_relation(child, name)),
        _ => false,
    }
}

/// Whether `name` is any text within an alias: an identifier, a bare string, or an expression such as ROWS FROM's, never the expression an alias node renames.
fn mentions(alias: &serde_json::Value, name: &str) -> bool {
    match alias {
        serde_json::Value::String(text) => text.eq_ignore_ascii_case(name),
        serde_json::Value::Object(object) => object
            .iter()
            .any(|(key, child)| key != ALIASED_EXPRESSION && mentions(child, name)),
        serde_json::Value::Array(items) => items.iter().any(|child| mentions(child, name)),
        _ => false,
    }
}

/// The keys the reader gives `SELECT CAST(NULL AS <data_type>)` in the case's dialect.
fn type_keys(case: &LoadedCase, data_type: &str) -> BTreeSet<String> {
    let sql = format!("SELECT CAST(NULL AS {data_type})");
    sql_constructs(case, &sql, &BTreeSet::new())
        .unwrap_or_default()
        .into_iter()
        .collect()
}

/// Every construct and spelling key of `sql`, one of `case`'s statements, each setup placeholder read as the name it stands for.
fn sql_constructs(
    case: &LoadedCase,
    sql: &str,
    own: &BTreeSet<String>,
) -> Result<Vec<String>, String> {
    let named: String = named(sql);
    let sql: &str = &named;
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
        EvidenceDialect::ClickHouse if case.effect.is_some() => {
            let mut keys = clickhouse_token_spellings(sql);
            keys.extend(clickhouse_effect_spellings(sql));
            keys
        }
        EvidenceDialect::ClickHouse => clickhouse_token_spellings(sql),
        EvidenceDialect::Databricks => {
            let mut keys = token_spellings(sql, case.source_dialect);
            keys.extend(databricks_token_spellings(sql));
            keys
        }
        EvidenceDialect::Snowflake | EvidenceDialect::Bigquery | EvidenceDialect::Duckdb => {
            token_spellings(sql, case.source_dialect)
        }
    };
    for statement in &statements {
        keys.extend(tree_spellings(statement, case.source_dialect));
        if case.source_dialect == EvidenceDialect::Snowflake {
            let date = |operand: &Expression| match operand {
                Expression::Cast(cast) => cast.to == DataType::Date,
                Expression::Column(column) if column.table.is_none() => {
                    case.inputs.iter().any(|input| {
                        input.column.name.eq_ignore_ascii_case(&column.name.name)
                            && input.column.data_type.eq_ignore_ascii_case("DATE")
                    })
                }
                _ => false,
            };
            if statement.contains(
                |node| matches!(node, Expression::Sub(op) if date(&op.left) && date(&op.right)),
            ) {
                keys.insert(format!("{SPELLING}date_subtraction"));
            }
        }
        if case.source_dialect == EvidenceDialect::Databricks && case.effect.is_some() {
            keys.extend(databricks_effect_spellings(statement));
        }
        if case.source_dialect == EvidenceDialect::Sqlite {
            keys.extend(sqlite_tree_spellings(statement));
        }
        let type_name: fn(&DataType) -> String = match case.source_dialect {
            EvidenceDialect::ClickHouse => |ty| match ty {
                DataType::ClickHouse { clickhouse_type } => {
                    clickhouse_type.name.to_ascii_uppercase()
                }
                DataType::Struct { .. } => "TUPLE".to_owned(),
                DataType::Nullable { .. } => "NULLABLE".to_owned(),
                _ => cast_type_name(ty),
            },
            EvidenceDialect::Databricks => databricks_cast_type_name,
            EvidenceDialect::Duckdb => |ty| match ty {
                DataType::Bit { .. } => "BIT".to_owned(),
                _ => cast_type_name(ty),
            },
            _ => cast_type_name,
        };
        let mut replaced_keys: Vec<String> = match case.source_dialect {
            EvidenceDialect::Duckdb => {
                if insert_cte(statement) {
                    keys.insert(INSERT_CTE.to_owned());
                }
                if statement.contains(|node| {
                    matches!(node, Expression::Select(select)
                    if select.with.as_ref().is_some_and(|with| with.ctes.iter().any(|cte|
                        cte.key_items.iter().any(|item| matches!(item, Expression::Function(_))))))
                }) {
                    keys.insert("node:using_key_aggregate".to_owned());
                }
                let ops = duckdb_bit_keys(statement);
                keys.extend(ops.iter().map(|op| format!("{SPELLING}bit_{op}")));
                ops.into_iter().map(|op| format!("node:{op}")).collect()
            }
            EvidenceDialect::Databricks => {
                keys.extend(element_type_keys(statement));
                let mut replaced = suffixed_number_keys(statement);
                let map_dots = map_dot_keys(statement);
                if !map_dots.is_empty() {
                    keys.insert(MAP_DOT.to_owned());
                }
                replaced.extend(map_dots);
                replaced
            }
            _ => Vec::new(),
        };
        for occurrence in classify(statement, &lines, type_name) {
            let key = project_key(occurrence.construct.key(), own);
            let key = match case.source_dialect {
                EvidenceDialect::Databricks | EvidenceDialect::Bigquery => key.replace(' ', "_"),
                _ => key,
            };
            if let Some(position) = replaced_keys.iter().position(|original| *original == key) {
                replaced_keys.swap_remove(position);
            } else {
                keys.insert(key);
            }
        }
    }
    if case.source_dialect == EvidenceDialect::Snowflake {
        for prefix in ["fn:", CALL] {
            if keys.remove(&format!("{prefix}GROUPING SETS")) {
                keys.insert(format!("{prefix}GROUPING_SETS"));
            }
        }
        let written = snowflake_cast_spellings(sql);
        if !written.is_empty() {
            keys.retain(|key| {
                !WRITTEN_CAST_TYPES
                    .iter()
                    .any(|name| key == &format!("{CAST_PREFIX}{name}"))
            });
            keys.extend(written);
        }
    }
    if case.source_dialect == EvidenceDialect::ClickHouse && case.effect.is_some() {
        keys = remove_action_calls(keys);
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

/// Return the operator keys whose left operand is explicitly a DuckDB bit string.
fn duckdb_bit_keys(statement: &Expression) -> Vec<&'static str> {
    let bit = |arg: &Expression| matches!(arg, Expression::Cast(cast) if matches!(cast.to, DataType::Bit { .. }));
    let mut replaced: Vec<&str> = Vec::new();
    for node in statement.dfs() {
        match node {
            Expression::BitwiseAnd(op)
            | Expression::BitwiseOr(op)
            | Expression::BitwiseLeftShift(op)
            | Expression::BitwiseRightShift(op)
                if bit(&op.left) =>
            {
                replaced.push(node.variant_name());
            }
            Expression::BitwiseNot(op) if bit(&op.this) => {
                replaced.push(node.variant_name());
            }
            _ => {}
        }
    }
    replaced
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

/// The `node:dot` key of each dot under `statement` whose base is a MAP, such as `map('a', x).a`, which keys `MAP_DOT` instead: a dot reads a STRUCT field or a MAP value, two forms.
fn map_dot_keys(statement: &Expression) -> Vec<String> {
    statement
        .dfs()
        .filter_map(|node| match node {
            Expression::Dot(dot) if holds_map(&dot.this) => {
                Some(Construct::new(ConstructFamily::Node, node.variant_name()).key())
            }
            _ => None,
        })
        .collect()
}

/// Whether `expression` is a MAP its syntax shows: a call of a function that returns one, or a cast to MAP, in parentheses or not.
fn holds_map(expression: &Expression) -> bool {
    match expression {
        Expression::Paren(paren) => holds_map(&paren.this),
        Expression::Cast(cast) | Expression::TryCast(cast) => {
            matches!(cast.to, DataType::Map { .. })
        }
        Expression::Map(_)
        | Expression::MapFunc(_)
        | Expression::VarMap(_)
        | Expression::MapFromEntries(_)
        | Expression::MapFromArrays(_)
        | Expression::MapConcat(_)
        | Expression::StrToMap(_) => true,
        Expression::Function(function) => MAP_FUNCTIONS
            .iter()
            .any(|name| function.name.eq_ignore_ascii_case(name)),
        _ => false,
    }
}

/// The cast keys of the types each ARRAY, MAP or STRUCT a Databricks cast names as its target holds, such as BIGINT in `CAST ( x AS ARRAY<BIGINT> )`, STRING and DOUBLE in `MAP<STRING, DOUBLE>` or DOUBLE in `STRUCT<a: DOUBLE>`, which the cast's own key does not name.
fn element_type_keys(statement: &Expression) -> Vec<String> {
    let mut elements: Vec<&DataType> = statement
        .dfs()
        .filter_map(|node| match node {
            Expression::Cast(cast) | Expression::TryCast(cast) | Expression::SafeCast(cast) => {
                Some(&cast.to)
            }
            _ => None,
        })
        .flat_map(nested_types)
        .collect();
    let mut keys: Vec<String> = Vec::new();
    while let Some(element) = elements.pop() {
        keys.push(
            Construct::new(ConstructFamily::Cast, databricks_cast_type_name(element))
                .key()
                .replace(' ', "_"),
        );
        elements.extend(nested_types(element));
    }
    keys
}

/// The types an ARRAY, MAP or STRUCT type holds directly: its element type, its key and value types, or its fields' types.
fn nested_types(data_type: &DataType) -> Vec<&DataType> {
    match data_type {
        DataType::Array { element_type, .. } => vec![element_type.as_ref()],
        DataType::Map {
            key_type,
            value_type,
        } => vec![key_type.as_ref(), value_type.as_ref()],
        DataType::Struct { fields, .. } => fields.iter().map(|field| &field.data_type).collect(),
        _ => Vec::new(),
    }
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
        EvidenceDialect::Bigquery => parse_bigquery(sql)
            .map(|parsed| parsed.statements)
            .map_err(|error| error.message),
        EvidenceDialect::Duckdb => parse_duckdb(sql)
            .map(|parsed| parsed.statements)
            .map_err(|error| error.message),
        EvidenceDialect::ClickHouse => parse_clickhouse(sql)
            .map(|parsed| parsed.statements)
            .map_err(|error| error.message),
    }
}

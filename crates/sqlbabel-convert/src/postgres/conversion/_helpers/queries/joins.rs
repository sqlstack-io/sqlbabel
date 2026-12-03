//! The relations a query block reads: none, one relation, a comma list of them, or a chain of joins.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{assignable, row_site};
use crate::postgres::conversion::_helpers::effects::routines::record_column;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::operators::{boolean, coerced};
use crate::postgres::conversion::_helpers::functions::routine_calls::record_call;
use crate::postgres::conversion::_helpers::queries::json_table::json_table_source;
use crate::postgres::conversion::_helpers::queries::query::{block, values_rows};
use crate::postgres::conversion::_helpers::queries::records::record_source;
use crate::postgres::conversion::_helpers::support::scope::{Columns, Routine, Scope, Site};
use crate::postgres::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, quoted, refused, refused_syntax, understood,
};
use crate::postgres::conversion::_helpers::support::typing::{CastTarget, cast_target};
use crate::postgres::conversion::constants::{
    COLUMN_DEFINITIONS, CROSS_JOIN_WORDS, DATABASE_QUALIFIED_NAME_SYNTAX, JOIN_RULE, STORED_TYPES,
    VALUES_RELATION,
};
use crate::postgres::conversion::models::{Emitted, PostgresType};

/// One `FROM` item: its DuckDB SQL, the name that qualifies its columns, and its columns.
struct Item {
    sql: String,
    name: String,
    columns: Columns,
}

/// How a join combines its sides: DuckDB's join words, and whether PostgreSQL merges the columns both sides name.
struct Kind {
    words: &'static str,
    natural: bool,
    outer: Merge,
}

/// Which side a merged `USING` column takes its value from.
#[derive(Clone, Copy)]
enum Merge {
    Left,
    Right,
    Either,
}

/// The scope of a block's `FROM` clause and joins over the relations `tables` defines; a join's `ON` condition reads the relations joined so far.
pub(crate) fn from_scope(
    (from, joins): (&Value, &Value),
    (tables, routines): (&[(String, Columns)], &[Routine]),
    log: &ProvenanceLog,
) -> Result<Scope, Refusal> {
    if from.is_null() {
        return Ok(Scope::default());
    }
    let from = understood(from, "from", &["expressions"])?;
    let items = list(from, "expressions");
    let joins: &[Value] = joins.as_array().map_or(&[], Vec::as_slice);
    if let ([source], []) = (items, joins) {
        let item = item(source, &Scope::default(), (tables, routines, log))?;
        return Ok(Scope {
            relation: Some(item.name),
            columns: item.columns,
            from: Some(item.sql),
            ..Scope::default()
        });
    }
    if items.len() > 1 && !joins.is_empty() {
        return Err(refused(
            "join",
            "no rule converts a FROM list beside a JOIN, whose ON reads only its side of the comma"
                .to_owned(),
        ));
    }
    let _rule = log.rule(JOIN_RULE);
    let mut scope = Scope {
        tables: tables.to_vec(),
        ..Scope::default()
    };
    let mut sql = String::new();
    for source in items {
        let item = item(source, &scope, (tables, routines, log))?;
        sql = match sql.is_empty() {
            true => item.sql.clone(),
            false => format!("{sql}, {}", item.sql),
        };
        let row = unmerged(&scope.row, &item);
        scope = add(scope, item, row)?;
    }
    for join in joins {
        (sql, scope) = joined(join, sql, scope, (tables, routines, log))?;
    }
    scope.from = Some(sql);
    Ok(scope)
}

/// `FROM` SQL `left` joined to the next relation as `join` says, and `scope` reading both sides.
fn joined(
    join: &Value,
    left: String,
    mut scope: Scope,
    (tables, routines, log): (&[(String, Columns)], &[Routine], &ProvenanceLog),
) -> Result<(String, Scope), Refusal> {
    let join = understood(
        join,
        "join",
        &[
            "this",
            "kind",
            "on",
            "using",
            "using_alias",
            "use_inner_keyword",
            "use_outer_keyword",
        ],
    )?;
    let alias = match field(join, "using_alias") {
        Value::Null => None,
        alias => Some(identifier(alias)?),
    };
    let kind = join_kind(field(join, "kind").as_str().unwrap_or_default())?;
    let item = item(field(join, "this"), &scope, (tables, routines, log))?;
    let on = field(join, "on");
    let using: Vec<String> = match kind.natural {
        true => common_names(&scope.row, &item.columns),
        false => list(join, "using")
            .iter()
            .map(identifier)
            .collect::<Result<_, _>>()?,
    };
    if kind.words == CROSS_JOIN_WORDS || kind.natural {
        if !on.is_null() || !list(join, "using").is_empty() {
            return Err(refused(
                "join",
                "no rule converts a CROSS or NATURAL join with a condition".to_owned(),
            ));
        }
    } else if on.is_null() == using.is_empty() {
        return Err(refused(
            "join",
            "no rule converts a join without exactly one of ON and USING".to_owned(),
        ));
    }
    let condition = match on {
        Value::Null => None,
        on => {
            let row = unmerged(&scope.row, &item);
            let reading = add(
                scope.clone(),
                Item {
                    sql: item.sql.clone(),
                    name: item.name.clone(),
                    columns: item.columns.clone(),
                },
                row,
            )?;
            let condition = expression(
                on,
                Site {
                    log,
                    scope: &reading,
                    outputs: false,
                    aggregates: false,
                    windows: false,
                    filter: true,
                },
            )?;
            Some(boolean(&condition, "join")?)
        }
    };
    let (merged, keys) = merged(&using, &scope.row, &item, kind.outer)?;
    let sql = match (condition, keys.is_empty(), kind.words) {
        (_, _, "CROSS JOIN") | (None, true, "JOIN") => format!("{left} CROSS JOIN {}", item.sql),
        (Some(condition), _, words) => format!("{left} {words} {} ON {condition}", item.sql),
        (None, true, words) => format!("{left} {words} {} ON TRUE", item.sql),
        (None, false, words) => format!("{left} {words} {} ON {}", item.sql, keys.join(" AND ")),
    };
    for name in &using {
        if !scope.merged.contains(name) {
            scope.merged.push(name.clone());
        }
    }
    if let Some(alias) = alias {
        let named = |name: &str| {
            name == item.name
                || scope.joined.iter().any(|(joined, _)| joined == name)
                || scope.join_alias(name).is_some()
        };
        if named(&alias) {
            return Err(outside(
                "join",
                format!(
                    "PostgreSQL rejects the relation name `{alias}` given more than once in FROM"
                ),
            ));
        }
        scope.join_aliases.push((alias, merged.clone()));
    }
    let mut row = merged;
    row.extend(
        unmerged(&scope.row, &item)
            .into_iter()
            .filter(|(name, _)| !using.contains(name)),
    );
    let mut scope = add(scope, item, row)?;
    scope.outer |= !matches!(kind.words, "JOIN" | CROSS_JOIN_WORDS);
    Ok((sql, scope))
}

/// DuckDB's words for the join kind `kind`; the kinds PostgreSQL has no syntax for are refused.
fn join_kind(kind: &str) -> Result<Kind, Refusal> {
    let (words, natural, outer) = match kind {
        "Inner" => ("JOIN", false, Merge::Left),
        "Left" => ("LEFT JOIN", false, Merge::Left),
        "Right" => ("RIGHT JOIN", false, Merge::Right),
        "Full" => ("FULL JOIN", false, Merge::Either),
        "Cross" => ("CROSS JOIN", false, Merge::Left),
        "Natural" => ("JOIN", true, Merge::Left),
        "NaturalLeft" => ("LEFT JOIN", true, Merge::Left),
        "NaturalRight" => ("RIGHT JOIN", true, Merge::Right),
        "NaturalFull" => ("FULL JOIN", true, Merge::Either),
        other => {
            return Err(refused(
                "join",
                format!("no rule converts a join of kind {other}"),
            ));
        }
    };
    Ok(Kind {
        words,
        natural,
        outer,
    })
}

/// The names both sides' columns share, in the left row's order, as a NATURAL join merges them.
fn common_names(left: &[(String, Emitted)], right: &Columns) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (name, _) in left {
        if right.iter().any(|(column, _)| column == name) && !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

/// The merged columns of a join by name, in order, each with its value.
type MergedColumns = Vec<(String, Emitted)>;

/// The merged column of each name in `using`, in that order, and the equality of the two sides each joins on. Each side must hold the name once, and both its type; PostgreSQL takes the left value of an inner or left join, the right of a right join, and the one that is not NULL of a full join.
fn merged(
    using: &[String],
    left: &[(String, Emitted)],
    item: &Item,
    merge: Merge,
) -> Result<(MergedColumns, Vec<String>), Refusal> {
    let mut merged: MergedColumns = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    for name in using {
        let mut on_left = left.iter().filter(|(column, _)| column == name);
        let mut on_right = item.columns.iter().filter(|(column, _)| column == name);
        let (Some((_, left)), None, Some((_, data_type)), None) = (
            on_left.next(),
            on_left.next(),
            on_right.next(),
            on_right.next(),
        ) else {
            return Err(outside(
                "join",
                format!(
                    "PostgreSQL merges the column `{name}` only where each side of the join has exactly one"
                ),
            ));
        };
        if left.data_type != *data_type
            || matches!(data_type, PostgresType::Json | PostgresType::JsonText)
        {
            return Err(refused(
                "join",
                format!(
                    "no rule merges `{name}` of {} and {}, which PostgreSQL compares by its own rule for the pair",
                    left.data_type.name(),
                    data_type.name()
                ),
            ));
        }
        let right = format!("{}.{}", quoted(&item.name), quoted(name));
        keys.push(format!("{} = {right}", left.sql));
        let sql = match merge {
            Merge::Left => left.sql.clone(),
            Merge::Right => right,
            Merge::Either => format!("COALESCE({}, {right})", left.sql),
        };
        merged.push((
            name.clone(),
            Emitted {
                sql,
                data_type: *data_type,
                literal: None,
            },
        ));
    }
    Ok((merged, keys))
}

/// The row of `left` followed by `item`'s columns, each read through its relation's name.
fn unmerged(left: &[(String, Emitted)], item: &Item) -> Vec<(String, Emitted)> {
    let mut row = left.to_vec();
    for (name, data_type) in &item.columns {
        row.push((
            name.clone(),
            Emitted {
                sql: format!("{}.{}", quoted(&item.name), quoted(name)),
                data_type: *data_type,
                literal: None,
            },
        ));
    }
    row
}

/// `scope` reading `item` too, its joined row now `row`; a relation name given twice is refused, as PostgreSQL rejects it.
fn add(mut scope: Scope, item: Item, row: Vec<(String, Emitted)>) -> Result<Scope, Refusal> {
    if scope.joined.iter().any(|(name, _)| *name == item.name)
        || scope.join_alias(&item.name).is_some()
    {
        return Err(outside(
            "join",
            format!(
                "PostgreSQL rejects the relation name `{}` given more than once in FROM",
                item.name
            ),
        ));
    }
    scope.joined.push((item.name, item.columns));
    scope.columns = row
        .iter()
        .map(|(name, emitted)| (name.clone(), emitted.data_type))
        .collect();
    scope.row = row;
    Ok(scope)
}

/// A call of a function of the script returning `record`, with the column definition list PostgreSQL requires: its table macro read with each column cast to its defined type as PostgreSQL's assignment does, aliased as written or by the function's name.
fn record_item(
    call: &Value,
    (routines, log): (&[Routine], &ProvenanceLog),
) -> Result<Item, Refusal> {
    let call = understood(call, "keyword_call", &["kind", "operands", "options"])?;
    let (function, alias) = match list(call, "operands") {
        [function] => (function, None),
        [function, alias] | [function, _, alias] => (
            function,
            Some(identifier(
                node_kind(alias).map_or(alias, |(_, payload)| payload),
            )?),
        ),
        _ => {
            return Err(refused(
                "function",
                "no rule reads this call with a column definition list".to_owned(),
            ));
        }
    };
    let scope = Scope {
        routines: routines.to_vec(),
        ..Scope::default()
    };
    let refusal = || {
        refused(
            "function",
            "no rule reads FROM a function other than a SQL function of the script returning record".to_owned(),
        )
    };
    let payload = match node_kind(function) {
        Some(("function", payload)) => payload,
        _ => return Err(refusal()),
    };
    let (sql, columns) = record_call(payload, row_site(&scope, log)).ok_or_else(refusal)??;
    let name = match alias {
        Some(alias) => alias,
        None => payload
            .get("name")
            .and_then(Value::as_str)
            .and_then(|name| name.rsplit('.').next())
            .ok_or_else(refusal)?
            .to_owned(),
    };
    let mut defined: Columns = Vec::new();
    for definition in list(call, "options") {
        let parts = match node_kind(definition) {
            Some(("tuple", tuple)) => tuple
                .get("expressions")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice),
            _ => &[][..],
        };
        let [column, data_type] = parts else {
            return Err(refused(
                "function",
                "no rule reads this column definition".to_owned(),
            ));
        };
        let column = identifier(node_kind(column).map_or(column, |(_, payload)| payload))?;
        let data_type =
            match cast_target(node_kind(data_type).map_or(data_type, |(_, payload)| payload))? {
                CastTarget::Exact(data_type) if STORED_TYPES.contains(&data_type) => data_type,
                target => {
                    return Err(refused(
                        "function",
                        format!("no rule defines a record column of {}", target.name()),
                    ));
                }
            };
        if defined.iter().any(|(existing, _)| *existing == column) {
            return Err(outside(
                "function",
                format!("PostgreSQL rejects the column name `{column}` defined twice"),
            ));
        }
        defined.push((column, data_type));
    }
    if defined.len() != columns.len() {
        return Err(outside(
            "function",
            format!(
                "PostgreSQL raises a return type mismatch where {} columns are defined for a function returning {}",
                defined.len(),
                columns.len()
            ),
        ));
    }
    let mut cast: Vec<String> = Vec::new();
    for (index, (column, (_, target))) in columns.iter().zip(&defined).enumerate() {
        assignable(column, *target)?;
        let read = Emitted {
            sql: record_column(index),
            data_type: column.data_type,
            literal: None,
        };
        cast.push(coerced(&read, *target, "function")?);
    }
    let names: Vec<String> = defined.iter().map(|(column, _)| quoted(column)).collect();
    let plain = cast
        .iter()
        .enumerate()
        .all(|(index, sql)| *sql == record_column(index));
    let sql = match plain {
        true => format!("{sql} AS {}({})", quoted(&name), names.join(", ")),
        false => {
            let items: Vec<String> = cast
                .iter()
                .zip(&names)
                .map(|(sql, column)| format!("{sql} AS {column}"))
                .collect();
            format!(
                "(SELECT {} FROM {sql}) AS {}",
                items.join(", "),
                quoted(&name)
            )
        }
    };
    Ok(Item {
        sql,
        name,
        columns: defined,
    })
}

/// One `FROM` item: a relation the statement defines, by its name or an alias, an aliased subquery, a JSON record function or `JSON_TABLE` whose arguments read the items before it in `scope`, or a SQL function of the script returning `record` under a column definition list. `ONLY` changes nothing, since a relation the statement defines has no inheritance children.
fn item(
    source: &Value,
    scope: &Scope,
    (tables, routines, log): (&[(String, Columns)], &[Routine], &ProvenanceLog),
) -> Result<Item, Refusal> {
    let site = Site {
        log,
        scope,
        outputs: false,
        aggregates: false,
        windows: false,
        filter: false,
    };
    if let Some(record) =
        record_source(source, site, tables).or_else(|| json_table_source(source, site))
    {
        let (sql, name, columns) = record?;
        return Ok(Item { sql, name, columns });
    }
    let table = match node_kind(source) {
        Some(("table", table)) => table,
        Some(("subquery", subquery)) => return derived(subquery, (tables, log)),
        Some(("keyword_call", call))
            if call.get("kind").and_then(Value::as_str) == Some(COLUMN_DEFINITIONS) =>
        {
            return record_item(call, (routines, log));
        }
        other => {
            let kind = other.map_or("from", |(kind, _)| kind);
            return Err(refused(kind, format!("no rule reads FROM a {kind}")));
        }
    };
    if !table.get("catalog").is_none_or(Value::is_null) {
        return Err(refused_syntax(
            DATABASE_QUALIFIED_NAME_SYNTAX,
            "no rule reads a relation qualified by a database, which PostgreSQL reads only when it names the session's own".to_owned(),
        ));
    }
    let table = understood(
        table,
        "table",
        &["name", "alias", "alias_explicit_as", "only"],
    )?;
    let name = identifier(field(table, "name"))?;
    let Some((defined, columns)) = tables.iter().find(|(table, _)| *table == name) else {
        return Err(refused(
            "table",
            format!("`{name}` is no relation the statement defines"),
        ));
    };
    Ok(match field(table, "alias") {
        Value::Null => Item {
            sql: quoted(defined),
            name: defined.clone(),
            columns: columns.clone(),
        },
        alias => {
            let alias = identifier(alias)?;
            Item {
                sql: format!("{} AS {}", quoted(defined), quoted(&alias)),
                name: alias,
                columns: columns.clone(),
            }
        }
    })
}

/// `(SELECT ...) AS alias [(names)]` over the relations `tables` defines, each of whose columns is named by an alias, a column or `*`, as PostgreSQL names them; or `(VALUES ...) [AS alias [(names)]]`, whose columns PostgreSQL names `column1`, `column2`, ... unless renamed.
fn derived(
    subquery: &Value,
    (tables, log): (&[(String, Columns)], &ProvenanceLog),
) -> Result<Item, Refusal> {
    let subquery = understood(
        subquery,
        "subquery",
        &["this", "alias", "alias_explicit_as", "column_aliases"],
    )?;
    let renamed: Vec<String> = list(subquery, "column_aliases")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    let alias = match field(subquery, "alias") {
        Value::Null => None,
        alias => Some(identifier(alias)?),
    };
    let (sql, columns) = match node_kind(field(subquery, "this")) {
        Some(("select", select)) if alias.is_some() => {
            let unnamed = select
                .get("expressions")
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    items.iter().any(|item| {
                        !matches!(node_kind(item), Some(("alias" | "column" | "star", _)))
                    })
                });
            if unnamed {
                return Err(refused(
                    "subquery",
                    "no rule names a subquery's unaliased result column as PostgreSQL does"
                        .to_owned(),
                ));
            }
            let (sql, columns) = block(select, log, (tables, &[]), false)?;
            (format!("({sql})"), columns)
        }
        Some(("values", values)) => {
            let values = understood(values, "values", &["expressions"])?;
            let width = list(values, "expressions")
                .first()
                .and_then(|row| row.get("expressions"))
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let names: Vec<String> = (1..=width).map(|index| format!("column{index}")).collect();
            let (rows, columns) = values_rows(values, &names, (log, true))?;
            let quoted_names: Vec<String> = names.iter().map(|name| quoted(name)).collect();
            (
                format!(
                    "(SELECT * FROM (VALUES {rows}) AS v({}))",
                    quoted_names.join(", ")
                ),
                columns,
            )
        }
        Some(("select", _)) => {
            return Err(refused(
                "subquery",
                "no rule converts a subquery in FROM without an alias".to_owned(),
            ));
        }
        _ => {
            return Err(refused(
                "subquery",
                "no rule converts a subquery in FROM that is no SELECT or VALUES".to_owned(),
            ));
        }
    };
    if renamed.len() > columns.len() {
        return Err(outside(
            "subquery",
            format!(
                "PostgreSQL rejects {} column aliases for {} columns",
                renamed.len(),
                columns.len()
            ),
        ));
    }
    let columns: Columns = columns
        .into_iter()
        .enumerate()
        .map(|(index, (name, data_type))| {
            let name = renamed.get(index).cloned().unwrap_or(name);
            match data_type {
                PostgresType::Null => (name, PostgresType::Text),
                data_type => (name, data_type),
            }
        })
        .collect();
    let name = alias.unwrap_or_else(|| VALUES_RELATION.to_owned());
    let quoted_names: Vec<String> = columns.iter().map(|(column, _)| quoted(column)).collect();
    Ok(Item {
        sql: format!("{sql} AS {}({})", quoted(&name), quoted_names.join(", ")),
        name,
        columns,
    })
}

//! The relations a query reads: `WITH` relations of literal rows or of queries, recursive ones included; a `FROM` of relations, subqueries and joins; compound selects; and `VALUES`.

use std::rc::Rc;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::expressions::dispatch::{
    boolean, expression, one_class, truth,
};
use crate::sqlite::conversion::_helpers::expressions::json::json_table;
use crate::sqlite::conversion::_helpers::expressions::operators::comparison;
use crate::sqlite::conversion::_helpers::queries::aggregates::{
    compares_exactly, holds_aggregate, holds_window,
};
use crate::sqlite::conversion::_helpers::queries::query::{Block, bare, holds_collation, query};
use crate::sqlite::conversion::_helpers::support::scope::{Columns, Read, Relation, Scope, Site};
use crate::sqlite::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, outside, quoted, refused, refused_clause,
    refused_function, understood,
};
use crate::sqlite::conversion::_helpers::support::values::{literal_sql, literal_value};
use crate::sqlite::conversion::constants::{
    COMPOUND_KINDS, COMPOUND_RULE, CTE_RULE, JOIN_RULE, JSON_RULE, JSON_TABLE_FUNCTIONS,
    SUBQUERY_RULE, UNION_KIND, VALUES_RULE,
};
use crate::sqlite::conversion::models::{Emitted, Literal, StorageClass};

/// A `FROM` as far as it is read: its DuckDB SQL, the relations it reads, the merged join columns and its rows when known.
struct Joined {
    sql: String,
    reads: Vec<Read>,
    merged: Vec<(String, usize)>,
    rows: Option<usize>,
    literal: bool,
}

/// The `WITH` clause's DuckDB SQL, empty without one, and the scope naming the relations it and `outer` define; a relation of the clause may name those before it, and a recursive one itself.
pub(crate) fn with_clause(
    with: &Value,
    outer: &Scope,
    log: &ProvenanceLog,
) -> Result<(String, Scope), Refusal> {
    let mut relations: Vec<Relation> = outer.relations.as_ref().clone();
    let defining = |relations: &[Relation]| Scope {
        relations: Rc::new(relations.to_vec()),
        source: outer.source.clone(),
        ..Scope::default()
    };
    if with.is_null() {
        return Ok((String::new(), defining(&relations)));
    }
    let with = understood(with, "with", &["ctes", "recursive"])?;
    let recursive = flag(with, "recursive");
    let mut definitions: Vec<String> = Vec::new();
    let mut defined: Vec<String> = Vec::new();
    let ctes = list(with, "ctes");
    let mut any_recursive = false;
    for (index, cte) in ctes.iter().enumerate() {
        let cte = understood(
            cte,
            "cte",
            &["alias", "columns", "this", "alias_first", "materialized"],
        )?;
        let name = identifier(field(cte, "alias"))?;
        if defined
            .iter()
            .any(|other| other.eq_ignore_ascii_case(&name))
        {
            return Err(refused("cte", format!("`{name}` is defined twice")));
        }
        let names: Vec<String> = list(cte, "columns")
            .iter()
            .map(identifier)
            .collect::<Result<_, _>>()?;
        distinct_names(&name, &names)?;
        let node = field(cte, "this");
        if let Some(later) = later_names(&ctes[index + 1..])?
            .into_iter()
            .find(|later| relation_reads(node, later) > 0)
        {
            return Err(refused(
                "cte",
                format!(
                    "no rule converts `{name}` reading `{later}`, a later relation of its WITH clause, which SQLite resolves there"
                ),
            ));
        }
        let reads_itself = relation_reads(node, &name) > 0;
        if reads_itself && !recursive {
            return Err(refused(
                "cte",
                format!(
                    "no rule converts `{name}` reading itself without RECURSIVE, which SQLite runs as recursive"
                ),
            ));
        }
        any_recursive |= reads_itself;
        let literal = matches!(node_kind(node), Some(("values", _)));
        let (sql, columns, rows) = match node_kind(node) {
            Some(("values", _)) => {
                let (sql, columns, rows) = literal_rows(&name, &names, node, log)?;
                (sql, columns, Some(rows))
            }
            _ => {
                let _rule = log.rule(CTE_RULE);
                let scope = defining(&relations);
                let block = match reads_itself {
                    true => recursive_block((&name, &names, node), &scope, log)?,
                    false => query(node, &scope, log)?,
                };
                let columns = derived(&block, &names, &name)?;
                (block.sql, columns, block.rows)
            }
        };
        let column_list = match names.is_empty() {
            true => String::new(),
            false => format!(
                "({})",
                names
                    .iter()
                    .map(|name| quoted(name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        definitions.push(format!("{}{column_list} AS ({sql})", quoted(&name)));
        relations.retain(|relation| !relation.name.eq_ignore_ascii_case(&name));
        relations.push(Relation {
            name: name.clone(),
            columns,
            rows,
            literal,
        });
        defined.push(name);
    }
    if recursive && !any_recursive {
        return Err(refused(
            "cte",
            "no rule converts WITH RECURSIVE without a relation reading itself".to_owned(),
        ));
    }
    let keyword = match recursive {
        true => "WITH RECURSIVE",
        false => "WITH",
    };
    Ok((
        format!("{keyword} {} ", definitions.join(", ")),
        defining(&relations),
    ))
}

/// Refuses a relation naming a column twice.
fn distinct_names(name: &str, names: &[String]) -> Result<(), Refusal> {
    for (index, column) in names.iter().enumerate() {
        if names[..index]
            .iter()
            .any(|other| other.eq_ignore_ascii_case(column))
        {
            return Err(refused("cte", format!("`{name}` names `{column}` twice")));
        }
    }
    Ok(())
}

/// The names of the relations `ctes` define.
fn later_names(ctes: &[Value]) -> Result<Vec<String>, Refusal> {
    ctes.iter()
        .map(|cte| {
            identifier(field(
                understood(
                    cte,
                    "cte",
                    &["alias", "columns", "this", "alias_first", "materialized"],
                )?,
                "alias",
            ))
        })
        .collect()
}

/// How many times `node` reads a relation called `name`.
fn relation_reads(node: &Value, name: &str) -> usize {
    match node {
        Value::Array(items) => items.iter().map(|item| relation_reads(item, name)).sum(),
        Value::Object(fields) => {
            let reads = matches!(node_kind(node), Some(("table", table))
                if table.get("name").and_then(|named| named.get("name")).and_then(Value::as_str)
                    .is_some_and(|named| named.eq_ignore_ascii_case(name)));
            usize::from(reads)
                + fields
                    .values()
                    .map(|value| relation_reads(value, name))
                    .sum::<usize>()
        }
        _ => 0,
    }
}

/// Refuses a recursive select SQLite rejects or runs otherwise than DuckDB: one that is not a plain select reading `name` once, directly in its own `FROM`, or that aggregates, uses a window, or has `DISTINCT`, `ORDER BY` or `LIMIT`, which SQLite applies to each queued row and DuckDB to each round.
fn recursive_step(step: &Value, name: &str) -> Result<(), Refusal> {
    let refusal = |reason: &str| {
        Err(refused(
            "cte",
            format!("no rule converts the recursive select of `{name}` {reason}"),
        ))
    };
    let Some(("select", select)) = node_kind(step) else {
        return refusal("unless it is one select");
    };
    let Some(select) = select.as_object() else {
        return refusal("unless it is one select");
    };
    let set = |clause: &str| {
        select
            .get(clause)
            .is_some_and(|value| !value.is_null() && value != &Value::Bool(false))
    };
    if ["distinct", "order_by", "limit", "offset", "with"]
        .into_iter()
        .any(set)
    {
        return refusal("with DISTINCT, ORDER BY, LIMIT or its own WITH");
    }
    if holds_aggregate(step) || holds_window(step) {
        return refusal("with an aggregate or a window, which SQLite rejects");
    }
    let outer = list(select, "joins").iter().any(|join| {
        let kind = join.get("kind").and_then(Value::as_str).unwrap_or_default();
        kind.contains("Right")
            || kind.contains("Full")
            || (kind.contains("Left")
                && join
                    .get("this")
                    .is_some_and(|this| relation_reads(this, name) > 0))
    });
    if outer {
        return refusal(
            "joining it on the side an outer join may fill with NULLs, where SQLite joins each queued row and DuckDB each round",
        );
    }
    let sources = field(select, "from")
        .get("expressions")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .chain(
            list(select, "joins")
                .iter()
                .filter_map(|join| join.get("this")),
        );
    let direct = sources
        .filter(|source| {
            matches!(node_kind(source), Some(("table", _))) && relation_reads(source, name) == 1
        })
        .count();
    match (direct, relation_reads(step, name)) {
        (1, 1) => Ok(()),
        _ => refusal("unless it reads it once, directly in its own FROM"),
    }
}

/// A recursive relation: `initial UNION ALL recursive`, the initial select not naming the relation, the recursive one reading it as SQLite and DuckDB both run it, adding each round's rows until a round adds none.
fn recursive_block(
    (name, names, node): (&str, &[String], &Value),
    scope: &Scope,
    log: &ProvenanceLog,
) -> Result<Block, Refusal> {
    let refusal = || {
        refused(
            "cte",
            format!(
                "no rule converts the recursive `{name}` unless it is `initial UNION ALL recursive`, only the recursive select reading it"
            ),
        )
    };
    let Some(("union", payload)) = node_kind(node) else {
        return Err(refusal());
    };
    let payload = understood(payload, "union", &["left", "right", "all"])?;
    let (initial, step) = (field(payload, "left"), field(payload, "right"));
    if !flag(payload, "all") || relation_reads(initial, name) > 0 {
        return Err(refusal());
    }
    recursive_step(step, name)?;
    let initial = query(initial, scope, log)?;
    let columns: Columns = derived(&initial, names, name)?
        .into_iter()
        .map(|(column, value)| {
            (
                column,
                Emitted {
                    bound: None,
                    ..value
                },
            )
        })
        .collect();
    let mut relations = scope.relations.as_ref().clone();
    relations.retain(|relation| !relation.name.eq_ignore_ascii_case(name));
    relations.push(Relation {
        name: name.to_owned(),
        columns,
        rows: None,
        literal: false,
    });
    let inner = Scope {
        relations: Rc::new(relations),
        ..scope.clone()
    };
    let step = query(step, &inner, log)?;
    let outputs = united(&initial, &step, ("union", true))?;
    Ok(Block {
        sql: format!("{} UNION ALL {}", initial.sql, step.sql),
        collated: vec![false; outputs.len()],
        outputs: outputs
            .into_iter()
            .map(|(column, value)| {
                (
                    column,
                    Emitted {
                        bound: None,
                        ..value
                    },
                )
            })
            .collect(),
        rows: None,
    })
}

/// The columns a relation defined by `block` has, named `names` or as the block names them: each its storage class, affinity and integer bound, its values unknown in any one order.
pub(crate) fn derived(block: &Block, names: &[String], name: &str) -> Result<Columns, Refusal> {
    if !names.is_empty() && names.len() != block.outputs.len() {
        return Err(refused(
            "cte",
            format!(
                "`{name}` names {} columns for a query of {}",
                names.len(),
                block.outputs.len()
            ),
        ));
    }
    let mut columns: Columns = Vec::with_capacity(block.outputs.len());
    for (index, (output, value)) in block.outputs.iter().enumerate() {
        if block.collated[index] || value.collation.is_some() {
            return Err(refused(
                "subquery",
                format!(
                    "no rule converts the column `{output}` of `{name}`, whose collating sequence SQLite carries to the query reading it"
                ),
            ));
        }
        let column = names.get(index).unwrap_or(output).clone();
        if columns
            .iter()
            .any(|(other, _)| other.eq_ignore_ascii_case(&column))
        {
            return Err(refused(
                "subquery",
                format!("`{name}` has two columns named `{column}`"),
            ));
        }
        let mut emitted = Emitted::of(quoted(&column), value.class);
        emitted.affinity = value.affinity;
        emitted.bound = value.bound;
        columns.push((column, emitted));
    }
    Ok(columns)
}

/// Literal rows, each column of one storage class, typed in DuckDB by its first row: the `VALUES` SQL, the columns with their cells, and the row count.
pub(crate) fn literal_rows(
    name: &str,
    names: &[String],
    node: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Columns, usize), Refusal> {
    let Some(("values", values)) = node_kind(node) else {
        return Err(refused("values", format!("`{name}` is no VALUES list")));
    };
    let values = understood(values, "values", &["expressions"])?;
    let _rule = log.rule(VALUES_RULE);
    if holds_collation(node) {
        return Err(refused(
            "values",
            format!(
                "no rule converts a COLLATE in `{name}`'s rows, which SQLite gives the column it names"
            ),
        ));
    }
    let empty = Scope::default();
    let site = Site { log, scope: &empty };
    let mut cells: Vec<Vec<Option<Literal>>> = Vec::new();
    for row in list(values, "expressions") {
        let row = understood(row, "tuple", &["expressions"])?;
        let row = list(row, "expressions");
        if row.len() != names.len() {
            return Err(refused(
                "values",
                format!(
                    "a row of `{name}` has {} values for {} columns",
                    row.len(),
                    names.len()
                ),
            ));
        }
        let mut literals: Vec<Option<Literal>> = Vec::with_capacity(row.len());
        for cell in row {
            let value = expression(cell, site)?;
            match value.values.as_deref() {
                Some([value]) => literals.push(value.clone()),
                _ => {
                    return Err(refused(
                        "values",
                        format!("no rule converts a value of `{name}` that is not a literal"),
                    ));
                }
            }
        }
        cells.push(literals);
    }
    if cells.is_empty() || names.is_empty() {
        return Err(refused(
            "values",
            format!("`{name}` has no rows or no columns"),
        ));
    }
    let mut columns: Columns = Vec::with_capacity(names.len());
    for (index, column) in names.iter().enumerate() {
        let values: Vec<Option<Literal>> = cells.iter().map(|row| row[index].clone()).collect();
        let emitted: Vec<Emitted> = values.iter().map(value_emitted).collect();
        let class = one_class(&emitted.iter().collect::<Vec<_>>(), "values").map_err(|_| {
            outside(
                "values",
                format!(
                    "the column `{column}` of `{name}` holds values of several storage classes"
                ),
            )
        })?;
        columns.push((
            column.clone(),
            Emitted::of(quoted(column), class).with_values(values),
        ));
    }
    let mut rows_sql: Vec<String> = Vec::with_capacity(cells.len());
    for (at, row) in cells.iter().enumerate() {
        let written: Vec<String> = row
            .iter()
            .zip(&columns)
            .map(|(cell, (_, column))| match (cell, at) {
                (None, 0) => format!("CAST(NULL AS {})", column.class.duckdb_name()),
                (None, _) => "NULL".to_owned(),
                (Some(Literal::Integer(integer)), 0) => format!("CAST({integer} AS BIGINT)"),
                (Some(value), _) => literal_sql(value),
            })
            .collect();
        rows_sql.push(format!("({})", written.join(", ")));
    }
    Ok((
        format!("VALUES {}", rows_sql.join(", ")),
        columns,
        cells.len(),
    ))
}

/// A known value, or NULL, as an expression of its class.
fn value_emitted(value: &Option<Literal>) -> Emitted {
    match value {
        None => Emitted::of("NULL".to_owned(), StorageClass::Null).with_values(vec![None]),
        Some(value) => {
            Emitted::of(literal_sql(value), value.class()).with_values(vec![Some(value.clone())])
        }
    }
}

/// A `VALUES` statement or compound branch: its columns named `column1`, `column2` and so on, as SQLite names them.
pub(crate) fn values_block(node: &Value, log: &ProvenanceLog) -> Result<Block, Refusal> {
    let Some(("values", values)) = node_kind(node) else {
        return Err(refused("values", "no VALUES list".to_owned()));
    };
    let width = list(
        understood(values, "values", &["expressions"])?,
        "expressions",
    )
    .first()
    .and_then(|row| row.get("expressions"))
    .and_then(Value::as_array)
    .map_or(0, Vec::len);
    let names: Vec<String> = (1..=width).map(|index| format!("column{index}")).collect();
    let (sql, columns, rows) = literal_rows("VALUES", &names, node, log)?;
    let quoted_names: Vec<String> = names.iter().map(|name| quoted(name)).collect();
    Ok(Block {
        sql: format!(
            "SELECT * FROM ({sql}) AS {}({})",
            quoted("values"),
            quoted_names.join(", ")
        ),
        collated: vec![false; columns.len()],
        outputs: columns
            .into_iter()
            .map(|(name, value)| {
                (
                    name.clone(),
                    Emitted {
                        values: None,
                        ..value
                    },
                )
            })
            .collect(),
        rows: Some(rows),
    })
}

/// The `FROM` clause and its joins as DuckDB SQL, empty without one, and the scope of the block reading it.
pub(crate) fn from_clause(
    select: &Payload,
    defining: &Scope,
    log: &ProvenanceLog,
) -> Result<(String, Scope), Refusal> {
    let from = field(select, "from");
    let joins = list(select, "joins");
    if from.is_null() {
        return match joins.is_empty() {
            true => Ok((String::new(), defining.clone())),
            false => Err(refused("join", "a join without a FROM".to_owned())),
        };
    }
    let from = understood(from, "from", &["expressions"])?;
    let mut joined: Option<Joined> = None;
    for source in list(from, "expressions") {
        let before = joined
            .as_ref()
            .map_or(&[][..], |joined| joined.reads.as_slice());
        let right = source_of(source, before, defining, log)?;
        joined = Some(match joined {
            None => right,
            Some(left) => join((left, right), ("Cross", &Value::Null, &[]), defining, log)?,
        });
    }
    let Some(mut joined) = joined else {
        return Err(refused("from", "a FROM of no relation".to_owned()));
    };
    for node in joins {
        joined = join_node(joined, node, defining, log)?;
    }
    Ok((
        format!(" FROM {}", joined.sql),
        Scope {
            reads: joined.reads,
            merged: joined.merged,
            rows: joined.rows,
            literal: joined.literal,
            ..defining.clone()
        },
    ))
}

/// One relation of a `FROM`: a relation the statement defines, a subquery, joins in parentheses, or a JSON table function reading the relations `before` it.
fn source_of(
    node: &Value,
    before: &[Read],
    defining: &Scope,
    log: &ProvenanceLog,
) -> Result<Joined, Refusal> {
    match node_kind(node) {
        Some(("alias", aliased)) => {
            let aliased = understood(
                aliased,
                "alias",
                &["alias", "this", "alias_explicit_as", "alias_keyword"],
            )?;
            let alias = identifier(field(aliased, "alias"))?;
            match node_kind(field(aliased, "this")) {
                Some(("function", call)) => {
                    table_function((call, Some(alias)), before, defining, log)
                }
                other => {
                    let kind = other.map_or("from", |(kind, _)| kind);
                    Err(refused(
                        kind,
                        format!("no rule reads FROM an aliased {kind}"),
                    ))
                }
            }
        }
        Some(("function", call)) => table_function((call, None), before, defining, log),
        Some(("table", table)) => {
            let table = understood(table, "table", &["name", "alias", "alias_explicit_as"])?;
            let name = identifier(field(table, "name"))?;
            let alias = match field(table, "alias") {
                Value::Null => None,
                alias => Some(identifier(alias)?),
            };
            let Some(relation) = defining
                .relations
                .iter()
                .find(|relation| relation.name.eq_ignore_ascii_case(&name))
            else {
                return Err(refused(
                    "table",
                    format!("`{name}` is no relation the statement defines"),
                ));
            };
            let sql = match &alias {
                None => quoted(&relation.name),
                Some(alias) => format!("{} AS {}", quoted(&relation.name), quoted(alias)),
            };
            Ok(Joined {
                sql,
                reads: vec![Read {
                    name: Some(alias.unwrap_or_else(|| relation.name.clone())),
                    columns: relation.columns.clone(),
                    hidden: Vec::new(),
                }],
                merged: Vec::new(),
                rows: relation.rows,
                literal: relation.literal,
            })
        }
        Some(("subquery", subquery)) => {
            let subquery = understood(
                subquery,
                "subquery",
                &["this", "alias", "alias_explicit_as", "alias_keyword"],
            )?;
            let _rule = log.rule(SUBQUERY_RULE);
            let alias = match field(subquery, "alias") {
                Value::Null => None,
                alias => Some(identifier(alias)?),
            };
            let literal = matches!(node_kind(field(subquery, "this")), Some(("values", _)));
            let block = query(field(subquery, "this"), defining, log)?;
            let columns = derived(&block, &[], alias.as_deref().unwrap_or("subquery"))?;
            let sql = match &alias {
                None => format!("({})", block.sql),
                Some(alias) => format!("({}) AS {}", block.sql, quoted(alias)),
            };
            Ok(Joined {
                sql,
                reads: vec![Read {
                    name: alias,
                    columns,
                    hidden: Vec::new(),
                }],
                merged: Vec::new(),
                rows: block.rows,
                literal,
            })
        }
        Some(("joined_table", nested)) => {
            let nested = understood(nested, "joined_table", &["left", "joins"])?;
            let mut joined = source_of(field(nested, "left"), &[], defining, log)?;
            for node in list(nested, "joins") {
                joined = join_node(joined, node, defining, log)?;
            }
            Ok(Joined {
                sql: format!("({})", joined.sql),
                ..joined
            })
        }
        other => {
            let kind = other.map_or("from", |(kind, _)| kind);
            Err(refused(kind, format!("no rule reads FROM a {kind}")))
        }
    }
}

/// `json_each` or `json_tree` in a `FROM`, called `alias` or by its name, its arguments reading the relations `before` it, as SQLite lets a table function's arguments read them.
fn table_function(
    (call, alias): (&Value, Option<String>),
    before: &[Read],
    defining: &Scope,
    log: &ProvenanceLog,
) -> Result<Joined, Refusal> {
    let call = understood(
        call,
        "function",
        &["name", "args", "set_quantifier", "no_parens", "quoted"],
    )?;
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !JSON_TABLE_FUNCTIONS.contains(&name.as_str())
        || !matches!(field(call, "set_quantifier").as_str(), None | Some("none"))
    {
        return Err(refused_function(
            &name,
            format!("no rule reads FROM the table function `{name}`"),
        ));
    }
    let _rule = log.rule(JSON_RULE);
    let lateral = Scope {
        reads: before.to_vec(),
        merged: Vec::new(),
        rows: None,
        ..defining.clone()
    };
    let site = Site {
        log,
        scope: &lateral,
    };
    let args: Vec<Emitted> = list(call, "args")
        .iter()
        .map(|arg| expression(arg, site))
        .collect::<Result<_, _>>()?;
    let alias = alias.unwrap_or_else(|| name.clone());
    let (sql, columns) = json_table(&name, &args, &alias)?;
    Ok(Joined {
        sql,
        reads: vec![Read {
            name: Some(alias),
            columns,
            hidden: Vec::new(),
        }],
        merged: Vec::new(),
        rows: None,
        literal: false,
    })
}

/// `left` joined by a join node to the relation it names.
fn join_node(
    left: Joined,
    node: &Value,
    defining: &Scope,
    log: &ProvenanceLog,
) -> Result<Joined, Refusal> {
    let join = understood(
        node,
        "join",
        &[
            "kind",
            "this",
            "on",
            "using",
            "use_outer_keyword",
            "use_inner_keyword",
        ],
    )?;
    let kind = field(join, "kind").as_str().unwrap_or_default();
    let right = source_of(field(join, "this"), &left.reads, defining, log)?;
    self::join(
        (left, right),
        (kind, field(join, "on"), list(join, "using")),
        defining,
        log,
    )
}

/// `left` joined to `right` by a join of `kind` with its `ON` condition or `USING` names; a `NATURAL` join uses the names both relations have.
fn join(
    (left, right): (Joined, Joined),
    (kind, on, using): (&str, &Value, &[Value]),
    defining: &Scope,
    log: &ProvenanceLog,
) -> Result<Joined, Refusal> {
    let _rule = log.rule(JOIN_RULE);
    let (natural, side) = match kind.strip_prefix("Natural") {
        Some(side) => (true, side),
        None => (false, kind),
    };
    let keyword = match side {
        "Implicit" | "Cross" | "" | "Inner" => "JOIN",
        "Left" => "LEFT JOIN",
        "Right" => "RIGHT JOIN",
        "Full" => "FULL JOIN",
        other => {
            return Err(refused("join", format!("no rule converts a {other} join")));
        }
    };
    let mut names: Vec<String> = using.iter().map(identifier).collect::<Result<_, _>>()?;
    if natural {
        names = common_names(&left, &right);
    }
    if (natural || !names.is_empty()) && matches!(side, "Right" | "Full") {
        return Err(refused(
            "join",
            "no rule converts USING or NATURAL in a RIGHT or FULL join, where SQLite reads the merged column from either relation".to_owned(),
        ));
    }
    let offset = left.reads.len();
    let mut reads: Vec<Read> = left
        .reads
        .into_iter()
        .chain(right.reads)
        .map(unaligned)
        .collect();
    let mut merged = left.merged;
    merged.extend(
        right
            .merged
            .into_iter()
            .map(|(name, read)| (name, read + offset)),
    );
    let mut scope = Scope {
        reads: reads.clone(),
        merged: merged.clone(),
        rows: None,
        ..defining.clone()
    };
    let mut conditions: Vec<String> = Vec::new();
    for name in &names {
        let left_read = match merged
            .iter()
            .find(|(merged, read)| *read < offset && merged.eq_ignore_ascii_case(name))
        {
            Some((_, read)) => Some(*read),
            None => only_read(&reads[..offset], name),
        };
        let right_read = only_read(&reads[offset..], name).map(|read| read + offset);
        let (Some(left_read), Some(right_read)) = (left_read, right_read) else {
            return Err(refused(
                "join",
                format!("`{name}` is no one column of each side of the join"),
            ));
        };
        let site = Site { log, scope: &scope };
        let (Some((_, left_column)), Some((_, right_column))) = (
            scope.read_column(left_read, name),
            scope.read_column(right_read, name),
        ) else {
            return Err(refused(
                "join",
                format!("`{name}` cannot be qualified on both sides of the join"),
            ));
        };
        let equal = comparison("eq", &left_column, &right_column, site)?;
        conditions.push(truth(&equal, "join")?);
        reads[right_read].hidden.push(name.clone());
        merged.push((name.clone(), left_read));
    }
    if !on.is_null() {
        if natural || !names.is_empty() {
            return Err(refused(
                "join",
                "a join with both ON and USING or NATURAL".to_owned(),
            ));
        }
        let site = Site { log, scope: &scope };
        conditions.push(truth(&expression(on, site)?, "join")?);
    }
    scope.reads = reads;
    let sql = match (conditions.is_empty(), keyword) {
        (true, "JOIN") => format!("{} CROSS JOIN {}", left.sql, right.sql),
        (true, _) => format!("{} {keyword} {} ON true", left.sql, right.sql),
        (false, _) => format!(
            "{} {keyword} {} ON {}",
            left.sql,
            right.sql,
            conditions
                .iter()
                .map(|condition| match conditions.len() {
                    1 => bare(condition).to_owned(),
                    _ => condition.clone(),
                })
                .collect::<Vec<_>>()
                .join(" AND ")
        ),
    };
    Ok(Joined {
        sql,
        reads: scope.reads,
        merged,
        rows: None,
        literal: false,
    })
}

/// The column names both sides of a `NATURAL` join have, in the left side's order.
fn common_names(left: &Joined, right: &Joined) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for read in &left.reads {
        for (name, _) in &read.columns {
            let shared = right.reads.iter().any(|read| read.has(name));
            if shared && !names.iter().any(|other| other.eq_ignore_ascii_case(name)) {
                names.push(name.clone());
            }
        }
    }
    names
}

/// The one read among `reads` with a column `name`.
fn only_read(reads: &[Read], name: &str) -> Option<usize> {
    let mut found = reads.iter().enumerate().filter(|(_, read)| read.has(name));
    match (found.next(), found.next()) {
        (Some((index, _)), None) => Some(index),
        _ => None,
    }
}

/// A read whose rows a join repeats or drops: its columns' values no longer known row by row.
fn unaligned(read: Read) -> Read {
    Read {
        columns: read
            .columns
            .into_iter()
            .map(|(name, value)| {
                (
                    name,
                    Emitted {
                        values: None,
                        ..value
                    },
                )
            })
            .collect(),
        ..read
    }
}

/// A compound select, `left` then each operator and select in turn as SQLite reads them, with its `ORDER BY` and `LIMIT`.
pub(crate) fn compound(
    kind: &str,
    payload: &Value,
    outer: &Scope,
    log: &ProvenanceLog,
) -> Result<Block, Refusal> {
    let compound = understood(
        payload,
        kind,
        &[
            "left", "right", "all", "order_by", "limit", "offset", "with",
        ],
    )?;
    let (with_sql, defining) = with_clause(field(compound, "with"), outer, log)?;
    let _rule = log.rule(COMPOUND_RULE);
    let (left_node, right_node) = (field(compound, "left"), field(compound, "right"));
    if node_kind(right_node).is_some_and(|(kind, _)| COMPOUND_KINDS.contains(&kind)) {
        return Err(refused(
            kind,
            "no rule converts a compound select nested on the right".to_owned(),
        ));
    }
    let all = flag(compound, "all");
    if all && kind != UNION_KIND {
        return Err(refused(kind, format!("{} ALL", kind.to_ascii_uppercase())));
    }
    let left = query(left_node, &defining, log)?;
    let right = query(right_node, &defining, log)?;
    let outputs = united(&left, &right, (kind, all))?;
    let operator = match (kind, all) {
        ("union", true) => "UNION ALL",
        ("union", false) => "UNION",
        ("intersect", _) => "INTERSECT",
        _ => "EXCEPT",
    };
    let left_sql = match (kind, node_kind(left_node)) {
        ("intersect", Some(("union" | "except", _))) => format!("({})", left.sql),
        _ => left.sql.clone(),
    };
    let mut sql = format!("{with_sql}{left_sql} {operator} {}", right.sql);
    if let Some(order_by) = compound.get("order_by").filter(|order| !order.is_null()) {
        sql.push_str(&format!(
            " ORDER BY {}",
            compound_order(order_by, &outputs)?
        ));
    }
    for clause in ["limit", "offset"] {
        if compound.get(clause).is_some_and(|value| !value.is_null()) {
            return Err(refused_clause(
                clause,
                format!(
                    "no rule converts {} of a compound select, whose rows of equal keys the engines may keep differently",
                    clause.to_ascii_uppercase()
                ),
            ));
        }
    }
    Ok(Block {
        sql,
        collated: vec![false; outputs.len()],
        outputs,
        rows: match (all, left.rows, right.rows) {
            (true, Some(left), Some(right)) => Some(left + right),
            _ => None,
        },
    })
}

/// The result columns of two selects combined: named by the left one, each of one storage class or NULL in one of them, none collated or with an affinity, and none a real where duplicates are dropped, whose zeros SQLite finds equal.
fn united(left: &Block, right: &Block, (kind, all): (&str, bool)) -> Result<Columns, Refusal> {
    if left.outputs.len() != right.outputs.len() {
        return Err(refused(
            kind,
            "selects of different numbers of columns, which SQLite rejects".to_owned(),
        ));
    }
    let mut outputs: Columns = Vec::with_capacity(left.outputs.len());
    for (index, ((name, first), (_, second))) in left.outputs.iter().zip(&right.outputs).enumerate()
    {
        if left.collated[index] || right.collated[index] || first.affinity || second.affinity {
            return Err(refused(
                kind,
                format!(
                    "no rule converts the column `{name}` of a compound select, collated or with an affinity"
                ),
            ));
        }
        let class = match (first.class, second.class) {
            (class, other) if class == other => class,
            (StorageClass::Null, class) | (class, StorageClass::Null)
                if class != StorageClass::Blob =>
            {
                class
            }
            _ => {
                return Err(outside(
                    kind,
                    format!(
                        "the column `{name}` holds values of several storage classes, which DuckDB would cast to one type"
                    ),
                ));
            }
        };
        let mut emitted = Emitted::of(quoted(name), class);
        if !all && !(compares_exactly(first) && compares_exactly(second)) {
            return Err(refused(
                kind,
                format!(
                    "no rule drops duplicate rows by the real column `{name}`, whose zeros SQLite finds equal"
                ),
            ));
        }
        emitted.bound = first
            .bound
            .zip(second.bound)
            .map(|(first, second)| first.max(second));
        outputs.push((name.clone(), emitted));
    }
    Ok(outputs)
}

/// The result column, counted from 0, an `ORDER BY` key of an integer constant names among `width`; `None` for another key, which SQLite sorts by as an expression.
pub(crate) fn position(key: &Value, width: usize) -> Result<Option<usize>, Refusal> {
    let value = match node_kind(key) {
        Some(("literal", literal)) => literal_value(literal, false)?,
        Some(("neg", negated)) => {
            match node_kind(field(understood(negated, "neg", &["this"])?, "this")) {
                Some(("literal", literal)) => literal_value(literal, true)?,
                _ => return Ok(None),
            }
        }
        _ => return Ok(None),
    };
    let Some(Literal::Integer(position)) = value else {
        return Ok(None);
    };
    match usize::try_from(position) {
        Ok(position) if (1..=width).contains(&position) => Ok(Some(position - 1)),
        _ => Err(refused_clause(
            "order_by",
            format!("ORDER BY {position} is out of range, which SQLite rejects"),
        )),
    }
}

/// A compound select's `ORDER BY`: result columns by name or position, each NULL first ascending and last descending as SQLite sorts.
fn compound_order(order_by: &Value, outputs: &Columns) -> Result<String, Refusal> {
    let order_by = understood(order_by, "order_by", &["expressions"])?;
    let mut items: Vec<String> = Vec::new();
    for ordered in list(order_by, "expressions") {
        let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
        let key = field(ordered, "this");
        let index = match node_kind(key) {
            Some(("column", column)) => {
                let name = identifier(field(understood(column, "column", &["name"])?, "name"))?;
                outputs
                    .iter()
                    .position(|(output, _)| output.eq_ignore_ascii_case(&name))
            }
            _ => position(key, outputs.len())?,
        };
        let Some(index) = index else {
            return Err(refused_clause(
                "order_by",
                "no rule converts an ORDER BY of a compound select other than a result column's name or position".to_owned(),
            ));
        };
        let descending = field(ordered, "desc").as_bool() == Some(true);
        let nulls_first = field(ordered, "nulls_first")
            .as_bool()
            .unwrap_or(!descending);
        items.push(format!(
            "{}{} NULLS {}",
            quoted(&outputs[index].0),
            if descending { " DESC" } else { "" },
            if nulls_first { "FIRST" } else { "LAST" }
        ));
    }
    Ok(items.join(", "))
}

/// A subquery in an expression, reading only the relations it names itself: `EXISTS (query)`, a scalar `(query)` of at most one row, or `x [NOT] IN (query)` of one column of `x`'s storage class.
pub(crate) fn subquery_value(
    kind: &str,
    payload: &Value,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(SUBQUERY_RULE);
    let defining = Scope {
        relations: site.scope.relations.clone(),
        source: site.scope.source.clone(),
        ..Scope::default()
    };
    match kind {
        "exists" => {
            let payload = understood(payload, kind, &["this"])?;
            let block = query(field(payload, "this"), &defining, site.log)?;
            Ok(boolean(format!("EXISTS ({})", block.sql)))
        }
        "subquery" => {
            let payload = understood(payload, kind, &["this"])?;
            let block = query(field(payload, "this"), &defining, site.log)?;
            let [(_, value)] = block.outputs.as_slice() else {
                return Err(refused(
                    kind,
                    "no rule converts a scalar subquery of other than one column".to_owned(),
                ));
            };
            if block.rows.is_none_or(|rows| rows > 1)
                || block.collated[0]
                || value.collation.is_some()
            {
                return Err(refused(
                    kind,
                    "no rule converts a scalar subquery unless it returns at most one row and no collating sequence, where SQLite takes the first row and DuckDB raises".to_owned(),
                ));
            }
            let mut emitted = Emitted::of(format!("({})", block.sql), value.class);
            emitted.bound = value.bound;
            emitted.affinity = value.affinity;
            Ok(emitted)
        }
        _ => {
            let payload = understood(payload, kind, &["this", "query", "not"])?;
            let operand = expression(field(payload, "this"), site)?;
            let block = query(field(payload, "query"), &defining, site.log)?;
            let [(_, value)] = block.outputs.as_slice() else {
                return Err(refused(
                    kind,
                    "no rule converts IN of a subquery of other than one column".to_owned(),
                ));
            };
            let plain =
                |value: &Emitted| value.collation.is_none() && !value.affinity && !value.boolean;
            if block.collated[0]
                || !plain(&operand)
                || !plain(value)
                || operand.class != value.class
                || operand.class == StorageClass::Null
            {
                return Err(outside(
                    kind,
                    "no rule converts IN of a subquery unless both sides hold one storage class, without affinity or collating sequence".to_owned(),
                ));
            }
            let not = match flag(payload, "not") {
                true => " NOT",
                false => "",
            };
            Ok(boolean(format!(
                "({}{not} IN ({}))",
                operand.sql, block.sql
            )))
        }
    }
}

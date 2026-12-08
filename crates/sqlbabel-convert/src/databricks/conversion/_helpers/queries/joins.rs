//! The relations a query block joins: the scope they give its expressions and their DuckDB `FROM`.

use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::{
    expression, reads_lower_case,
};
use crate::databricks::conversion::_helpers::queries::generators::generated;
use crate::databricks::conversion::_helpers::support::scope::{
    Columns, Relation, Scope, Site, column_read, named,
};
use crate::databricks::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, quoted, refused, understood,
};
use crate::databricks::conversion::constants::{
    FUNCTION_KIND, JOIN_RULE, LATERAL_VIEW_NAME, LOWER_CASE_READ, RANGE_NAME,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// A relation a block reads: the name the block calls it by, its columns and its DuckDB SQL.
pub(crate) struct Source {
    /// The name, which a qualifier may use.
    pub(crate) name: String,
    /// Its columns, in order.
    pub(crate) columns: Columns,
    /// The DuckDB SQL reading it, with its alias.
    pub(crate) sql: String,
}

/// How one join combines the relations before it with the next.
enum Combined {
    /// Every pair of rows, or those the condition holds for: the right relation's columns follow.
    Paired(Option<String>),
    /// The rows whose keys are equal: the merged keys come first, then each side's other columns.
    Keyed(String, Vec<(String, Emitted)>),
    /// The left rows with, or without, a right row the condition holds for: only the left columns stay.
    Filtered(String),
}

/// The scope and DuckDB `FROM` of `first` joined in turn with each source, by its join node or, for `None`, a comma, with the reading flags of `flags`, a scope of no relation: `reads_values`, `derived` and `folds_null`.
pub(crate) fn joined(
    first: Source,
    rest: Vec<(Source, Option<&Value>)>,
    laterals: &[Value],
    (log, flags): (&ProvenanceLog, Scope),
) -> Result<(Scope, String), Refusal> {
    if rest.is_empty() && laterals.is_empty() {
        let scope = Scope {
            reads_values: flags.reads_values,
            derived: flags.derived,
            folds_null: flags.folds_null,
            ..Scope::reading(Some(first.name), first.columns)
        };
        return Ok((scope, first.sql));
    }
    let mut scope = added(flags, &first);
    let mut sql = first.sql.clone();
    for (right, join) in rest {
        let _rule = log.rule(JOIN_RULE);
        unnamed(&scope, &right.name)?;
        let left = scope.clone();
        let both = added(scope, &right);
        let site = Site {
            log,
            scope: &both,
            aggregates: false,
            outputs: false,
            windows: false,
            order_free: false,
        };
        let (keyword, combined) = match join {
            None => ("CROSS JOIN", Combined::Paired(None)),
            Some(join) => combined(join, (&left, &right), site)?,
        };
        let condition = match &combined {
            Combined::Paired(None) => String::new(),
            Combined::Paired(Some(on)) | Combined::Keyed(on, _) | Combined::Filtered(on) => {
                format!(" ON {on}")
            }
        };
        sql = format!("{sql} {keyword} {}{condition}", right.sql);
        scope = match combined {
            Combined::Paired(_) => both,
            Combined::Filtered(_) => left,
            Combined::Keyed(_, keys) => {
                let merged =
                    |name: &String| keys.iter().any(|(key, _)| key.eq_ignore_ascii_case(name));
                let mut visible = keys.clone();
                visible.extend(both.visible.into_iter().filter(|(name, _)| !merged(name)));
                Scope { visible, ..both }
            }
        };
    }
    for view in laterals {
        (scope, sql) = lateral(scope, sql, view, log)?;
    }
    Ok((scope, sql))
}

/// A relation of a FROM list written `LATERAL`, as the LATERAL VIEW it pairs rows like, or `None` for any other relation: `LATERAL generator(...) [AS] name(columns)` pairs each row with every row its generator returns for it, and `LATERAL (SELECT expression AS column, ...) AS name` with the one row the expressions give for it.
pub(crate) fn comma_lateral(node: &Value) -> Result<Option<Value>, Refusal> {
    match node_kind(node) {
        Some(("lateral", lateral)) => generator_lateral(lateral).map(Some),
        Some(("subquery", subquery))
            if subquery.get("lateral").and_then(Value::as_bool) == Some(true) =>
        {
            let subquery = understood(
                subquery,
                "subquery",
                &["this", "alias", "alias_explicit_as", "lateral"],
            )?;
            if field(subquery, "alias").is_null() {
                return Err(refused(
                    "subquery",
                    "no rule names a LATERAL subquery without an alias".to_owned(),
                ));
            }
            Ok(Some(json!({
                "this": field(subquery, "this"),
                "table_alias": field(subquery, "alias"),
                "column_aliases": [],
                "outer": false,
            })))
        }
        _ => Ok(None),
    }
}

/// `LATERAL generator(...) [AS] name(columns)` as `LATERAL VIEW generator(...) name AS columns`.
fn generator_lateral(lateral: &Value) -> Result<Value, Refusal> {
    let lateral = understood(
        lateral,
        "lateral",
        &[
            "this",
            "alias",
            "alias_quoted",
            "alias_explicit_as",
            "column_aliases",
            "column_aliases_quoted",
        ],
    )?;
    let name = |name: &Value, quoted: &Value| json!({ "name": name, "quoted": quoted.as_bool().unwrap_or(false) });
    let table_alias = match field(lateral, "alias") {
        Value::Null => Value::Null,
        alias => name(alias, field(lateral, "alias_quoted")),
    };
    let quoting = list(lateral, "column_aliases_quoted");
    let column_aliases: Vec<Value> = list(lateral, "column_aliases")
        .iter()
        .enumerate()
        .map(|(at, alias)| name(alias, quoting.get(at).unwrap_or(&Value::Null)))
        .collect();
    Ok(json!({
        "this": field(lateral, "this"),
        "table_alias": table_alias,
        "column_aliases": column_aliases,
        "outer": false,
    }))
}

/// The DuckDB SQL and columns of a LATERAL subquery's `SELECT expression AS column, ...`, read in the scope of the relations before it. A FROM, any other clause, or an output without AS is refused.
fn projection(select: &Value, site: Site<'_>) -> Result<(String, Columns), Refusal> {
    let select = understood(select, "select", &["expressions"])?;
    let mut items: Vec<String> = Vec::new();
    let mut columns: Columns = Vec::new();
    for item in list(select, "expressions") {
        let Some(("alias", alias)) = node_kind(item) else {
            return Err(refused(
                "subquery",
                "no rule names an output of a LATERAL subquery written without AS".to_owned(),
            ));
        };
        let alias = understood(alias, "alias", &["this", "alias"])?;
        let name = identifier(field(alias, "alias"))?;
        let emitted = expression(field(alias, "this"), site)?;
        items.push(format!("{} AS {}", emitted.sql, quoted(&name)));
        columns.push((name, emitted.data_type));
    }
    Ok((format!("SELECT {}", items.join(", ")), columns))
}

/// Refuses `name` when the scope already reads a relation by it.
fn unnamed(scope: &Scope, name: &str) -> Result<(), Refusal> {
    let named = scope.relations.iter().any(|relation| {
        relation
            .name
            .as_deref()
            .is_some_and(|relation| relation.eq_ignore_ascii_case(name))
    });
    match named {
        true => Err(refused(
            "join",
            format!("the query reads two relations called `{name}`"),
        )),
        false => Ok(()),
    }
}

/// `LATERAL VIEW [OUTER] generator(...) name AS columns`: each row joined with the rows its generator returns, or with OUTER one row of NULLs where it returns none; a LATERAL subquery from a FROM list joins each row with its one projected row. RANGE and RANGE_OUTER are refused: RANGE is a table function, not a generator, so Databricks rejects it here.
fn lateral(
    scope: Scope,
    sql: String,
    view: &Value,
    log: &ProvenanceLog,
) -> Result<(Scope, String), Refusal> {
    let view = understood(
        view,
        "lateral_view",
        &[
            "this",
            "table_alias",
            "column_aliases",
            "column_aliases_explicit_as",
            "outer",
        ],
    )?;
    let name = match field(view, "table_alias") {
        Value::Null => format!("{LATERAL_VIEW_NAME}{}", scope.relations.len()),
        alias => identifier(alias)?,
    };
    unnamed(&scope, &name)?;
    let site = Site {
        log,
        scope: &scope,
        aggregates: false,
        outputs: false,
        windows: false,
        order_free: false,
    };
    let ranged = field(view, "this")
        .pointer(&format!("/{FUNCTION_KIND}/name"))
        .and_then(Value::as_str)
        .map(str::to_ascii_uppercase)
        .is_some_and(|name| name.strip_suffix("_OUTER").unwrap_or(&name) == RANGE_NAME);
    if ranged {
        return Err(refused(
            "lateral_view",
            "no rule converts RANGE in a LATERAL VIEW, where it is no generator".to_owned(),
        ));
    }
    let (sql_of, columns, outer) = match node_kind(field(view, "this")) {
        Some(("select", select)) => {
            let (sql, columns) = projection(select, site)?;
            (sql, columns, false)
        }
        _ => {
            let generated = generated(
                field(view, "this"),
                list(view, "column_aliases"),
                false,
                site,
            )?;
            let outer = flag(view, "outer") || generated.outer;
            (generated.sql, generated.columns, outer)
        }
    };
    let source = Source {
        sql: format!("({sql_of}) AS {}", quoted(&name)),
        name,
        columns,
    };
    let joined = match outer {
        true => format!("{sql} LEFT JOIN LATERAL {} ON TRUE", source.sql),
        false => format!("{sql} CROSS JOIN LATERAL {}", source.sql),
    };
    Ok((added(scope, &source), joined))
}

/// `scope` with `source` added: its relation, and its columns read qualified.
fn added(mut scope: Scope, source: &Source) -> Scope {
    scope.relations.push(Relation {
        name: Some(source.name.clone()),
        columns: source.columns.clone(),
    });
    scope
        .visible
        .extend(source.columns.iter().map(|(column, data_type)| {
            (
                column.clone(),
                column_read(Some(&source.name), column, *data_type),
            )
        }));
    scope
}

/// The DuckDB join keyword and what the join keeps, for a join node between `left` and `right`.
fn combined(
    join: &Value,
    (left, right): (&Scope, &Source),
    site: Site<'_>,
) -> Result<(&'static str, Combined), Refusal> {
    let join = understood(
        join,
        "join",
        &[
            "kind",
            "this",
            "on",
            "using",
            "use_inner_keyword",
            "use_outer_keyword",
        ],
    )?;
    let kind = field(join, "kind").as_str().unwrap_or_default();
    let on = field(join, "on");
    let using: Vec<String> = list(join, "using")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    let collated = |name: &str| {
        let lower = |column: &str, data_type: DatabricksType| {
            column.eq_ignore_ascii_case(name) && data_type == DatabricksType::LowerCaseString
        };
        right
            .columns
            .iter()
            .any(|(column, data_type)| lower(column, *data_type))
            || left
                .visible
                .iter()
                .any(|(column, read)| lower(column, read.data_type))
    };
    let keyed_by_case = match kind {
        "Natural" => right.columns.iter().any(|(name, _)| collated(name)),
        _ => using.iter().any(|name| collated(name)),
    };
    if keyed_by_case || reads_lower_case(on, site.scope) {
        return Err(refused("join", LOWER_CASE_READ.to_owned()));
    }
    let condition = |on: &Value| -> Result<String, Refusal> {
        let condition = expression(on, site)?;
        match condition.data_type {
            DatabricksType::Boolean | DatabricksType::Null => Ok(condition.sql),
            _ => Err(refused(
                "join",
                format!(
                    "no rule reads a {} as a join condition",
                    condition.data_type.name()
                ),
            )),
        }
    };
    let keyword = match kind {
        "Inner" | "Natural" => "INNER JOIN",
        "Left" => "LEFT JOIN",
        "Right" => "RIGHT JOIN",
        "Full" => "FULL JOIN",
        "Cross" => "CROSS JOIN",
        "LeftSemi" => "SEMI JOIN",
        "LeftAnti" => "ANTI JOIN",
        _ => {
            return Err(refused("join", format!("no rule converts a {kind} join")));
        }
    };
    let filtered = matches!(kind, "LeftSemi" | "LeftAnti");
    match (kind, on.is_null(), using.is_empty()) {
        ("Natural", true, true) => {
            let names: Vec<String> = left
                .visible
                .iter()
                .map(|(name, _)| name.clone())
                .filter(|name| named(&right.columns, name).is_some())
                .collect();
            let (on, keys) = keyed(kind, &names, (left, right), site)?;
            Ok((keyword, Combined::Keyed(on, keys)))
        }
        ("Cross", true, true) => Ok((keyword, Combined::Paired(None))),
        ("Inner", true, true) => Ok(("CROSS JOIN", Combined::Paired(None))),
        ("Natural" | "Cross", _, _) => Err(refused(
            "join",
            format!("no rule converts a {kind} join with a condition"),
        )),
        (_, false, true) if filtered => Ok((keyword, Combined::Filtered(condition(on)?))),
        (_, false, true) => Ok((keyword, Combined::Paired(Some(condition(on)?)))),
        (_, true, false) => {
            let (on, keys) = keyed(kind, &using, (left, right), site)?;
            match filtered {
                true => Ok((keyword, Combined::Filtered(on))),
                false => Ok((keyword, Combined::Keyed(on, keys))),
            }
        }
        _ => Err(refused(
            "join",
            format!("no rule converts a {kind} join without one condition"),
        )),
    }
}

/// The condition equating each key `names` on both sides, and each key merged as the join kind reads it unqualified.
fn keyed(
    kind: &str,
    names: &[String],
    (left, right): (&Scope, &Source),
    site: Site<'_>,
) -> Result<(String, Vec<(String, Emitted)>), Refusal> {
    if names.is_empty() {
        return Err(refused(
            "join",
            format!("no rule converts a {kind} join of no common column"),
        ));
    }
    let mut conditions: Vec<String> = Vec::new();
    let mut keys: Vec<(String, Emitted)> = Vec::new();
    for (index, name) in names.iter().enumerate() {
        if names[..index]
            .iter()
            .any(|earlier| earlier.eq_ignore_ascii_case(name))
        {
            return Err(refused(
                "join",
                format!("the join names the key `{name}` twice"),
            ));
        }
        let (written, left_key) = left
            .read(None, name)
            .map_err(|reason| refused("join", reason))?;
        let Some(origin) = left.relations.iter().find_map(|relation| {
            let column = named(&relation.columns, name)?;
            let origin = relation.name.as_deref()?;
            (column_read(Some(origin), &column.0, column.1).sql == left_key.sql).then_some(origin)
        }) else {
            return Err(refused(
                "join",
                format!("no rule joins on `{name}`, a key an earlier join merged"),
            ));
        };
        let mut found = right
            .columns
            .iter()
            .filter(|(column, _)| column.eq_ignore_ascii_case(name));
        let (Some((right_written, right_type)), None) = (found.next(), found.next()) else {
            return Err(refused(
                "join",
                format!("`{name}` names no one column of `{}`", right.name),
            ));
        };
        if *right_type != left_key.data_type {
            return Err(refused(
                "join",
                format!(
                    "no rule joins a {} key with a {} key",
                    left_key.data_type.name(),
                    right_type.name()
                ),
            ));
        }
        let column = |table: &str, name: &str| {
            json!({ "column": {
                "name": { "name": name, "quoted": true },
                "table": { "name": table, "quoted": true },
            }})
        };
        let equal = json!({ "eq": {
            "left": column(origin, &written),
            "right": column(&right.name, right_written),
        }});
        conditions.push(expression(&equal, site)?.sql);
        let right_key = column_read(Some(&right.name), right_written, *right_type);
        let merged = match kind {
            "Right" => right_key,
            "Full" => Emitted {
                sql: format!("COALESCE({}, {})", left_key.sql, right_key.sql),
                ..left_key
            },
            _ => left_key,
        };
        keys.push((written, merged));
    }
    Ok((conditions.join(" AND "), keys))
}

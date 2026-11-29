//! The relations a query block joins: the scope they give its expressions and their DuckDB `FROM`.

use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::queries::generators::generated;
use crate::databricks::conversion::_helpers::support::scope::{
    Columns, Relation, Scope, Site, column_read, named,
};
use crate::databricks::conversion::_helpers::support::tree::{
    field, flag, identifier, list, quoted, refused, understood,
};
use crate::databricks::conversion::constants::{
    FUNCTION_KIND, JOIN_RULE, LATERAL_VIEW_NAME, RANGE_NAME,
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

/// The scope and DuckDB `FROM` of `first` joined in turn with each source, by its join node or, for `None`, a comma.
pub(crate) fn joined(
    first: Source,
    rest: Vec<(Source, Option<&Value>)>,
    laterals: &[Value],
    log: &ProvenanceLog,
) -> Result<(Scope, String), Refusal> {
    if rest.is_empty() && laterals.is_empty() {
        return Ok((Scope::reading(Some(first.name), first.columns), first.sql));
    }
    let mut scope = added(Scope::default(), &first);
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

/// `LATERAL VIEW [OUTER] generator(...) name AS columns`: each row joined with the rows its generator returns, or with OUTER one row of NULLs where it returns none. RANGE and RANGE_OUTER are refused: RANGE is a table function, not a generator, so Databricks rejects it here.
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
    let generated = generated(field(view, "this"), list(view, "column_aliases"), site)?;
    let outer = flag(view, "outer") || generated.outer;
    let source = Source {
        sql: format!("({}) AS {}", generated.sql, quoted(&name)),
        name,
        columns: generated.columns,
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

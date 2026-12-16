//! A query to DuckDB: the input fixture, one query block over it, and its clauses.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{
    coerced, common_type, expression, including_geography, rendered,
};
use crate::bigquery::conversion::_helpers::expressions::operators::may_be_nan;
use crate::bigquery::conversion::_helpers::functions::arrays::written;
use crate::bigquery::conversion::_helpers::functions::collation::{collate, collated_item};
use crate::bigquery::conversion::_helpers::functions::user_functions::{
    calls_aggregate, table_call,
};
use crate::bigquery::conversion::_helpers::functions::windows::{refined, specification};
use crate::bigquery::conversion::_helpers::queries::counters::counter;
use crate::bigquery::conversion::_helpers::queries::gap_fill::gap_fill;
use crate::bigquery::conversion::_helpers::queries::grouping::{
    group_by, groups_under_all, keyable,
};
use crate::bigquery::conversion::_helpers::queries::pipe::pipe;
use crate::bigquery::conversion::_helpers::queries::pivot::rotated;
use crate::bigquery::conversion::_helpers::queries::relations::{cross_unnested, joined, unnested};
use crate::bigquery::conversion::_helpers::queries::sessions::sessionized;
use crate::bigquery::conversion::_helpers::support::bigquery_options;
use crate::bigquery::conversion::_helpers::support::scope::{
    Columns, Fixture, Scope, Site, UserFunction,
};
use crate::bigquery::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, outside, outside_function, quoted, refused,
    understood,
};
use crate::bigquery::conversion::constants::{
    FIXTURE_RULE, GEOGRAPHY_AS_TEXT, NAN_ORDER_RULE, PIPE_ORDERED, QUERY_RULE,
};
use crate::bigquery::conversion::models::{BigqueryType, Emitted, StructShape};

/// A table a query may read by name: the input fixture or a common table after it.
pub(crate) type Relation = (String, Columns);

/// A block's select items, each with its name, and for each whether GROUP BY ALL keys it.
type SelectItems = (Vec<(String, Emitted)>, Vec<bool>);

/// What a query reads: the tables the statement's WITH names, and whether its outputs are the statement's result.
#[derive(Clone, Copy)]
pub(crate) struct Context<'a> {
    pub(crate) log: &'a ProvenanceLog,
    pub(crate) relations: &'a [Relation],
    /// The SQL functions the effect case made.
    pub(crate) functions: &'a [UserFunction],
    /// The parameters of the table function whose body the query is, which its query block reads before its columns.
    pub(crate) parameters: &'a [(String, Emitted)],
    /// The scope of the query block around a subquery in one of its expressions, which only the subquery's WHERE clause reads.
    pub(crate) outer: Option<&'a Scope>,
    /// Whether the outputs are written as the result, where BigQuery writes a NULL array as an empty one.
    pub(crate) top: bool,
}

/// The relation a query block reads: its DuckDB text, the alias it is written with, and its columns.
#[derive(Default)]
pub(crate) struct Source {
    pub(crate) sql: String,
    pub(crate) alias: Option<String>,
    /// The name a qualified column reads the relation by.
    pub(crate) qualifier: Option<String>,
    pub(crate) columns: Columns,
    /// For a join, each relation by the name it is read by.
    pub(crate) tables: Vec<(String, Columns)>,
    /// For a join, the columns its USING merges.
    pub(crate) merged: Vec<(String, Emitted)>,
}

impl Source {
    /// A converted query read as a subquery.
    pub(crate) fn subquery(sql: &str, columns: Columns) -> Self {
        Self {
            sql: format!("({sql})"),
            columns,
            ..Self::default()
        }
    }
}

/// The DuckDB SQL of a statement and its result columns, or the refusal of its first unhandled part.
pub(crate) fn statement(node: &Value, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    let mut node = node.clone();
    let (prefix, relations, rows) = match leading_with(&mut node) {
        Some(with) if !with.is_null() => common_tables(&with, log)?,
        _ => (String::new(), Vec::new(), None),
    };
    let cx = Context {
        log,
        relations: &relations,
        functions: &[],
        parameters: &[],
        outer: None,
        top: true,
    };
    let (sql, mut columns) = match node_kind(&node) {
        Some(("select", payload)) => select(payload, None, cx, rows)?,
        _ => query(&node, cx)?,
    };
    for (_, data_type) in &mut columns {
        if *data_type == BigqueryType::Geography {
            *data_type = BigqueryType::String;
        }
        if let BigqueryType::Struct(shape) = data_type {
            let fields = (1..).zip(&shape.fields).map(|(i, (name, kind))| {
                (
                    Some(name.clone().unwrap_or_else(|| format!("_field_{i}"))),
                    *kind,
                )
            });
            *data_type = StructShape::of(fields.collect());
        }
    }
    Ok((format!("{prefix}{sql}"), columns))
}

/// The DuckDB SQL of a query an effect statement runs and its columns: it reads the tables `relations` names, then each table its own WITH clause names after them; its outputs are written as stored, a NULL array as an empty one.
pub(crate) fn query_over(
    node: &Value,
    (relations, functions, parameters): (&[Relation], &[UserFunction], &[(String, Emitted)]),
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let mut node = node.clone();
    let mut relations = relations.to_vec();
    let mut tables: Vec<String> = Vec::new();
    if let Some(with) = leading_with(&mut node).filter(|with| !with.is_null()) {
        let with = understood(&with, "with", &["ctes"])?;
        for cte in list(with, "ctes") {
            let cx = Context {
                log,
                relations: &relations,
                functions,
                parameters,
                outer: None,
                top: false,
            };
            let (sql, relation) = common_table(cte, cx)?;
            tables.push(sql);
            relations.push(relation);
        }
    }
    let cx = Context {
        log,
        relations: &relations,
        functions,
        parameters,
        outer: None,
        top: true,
    };
    let (sql, columns) = query(&node, cx)?;
    if columns
        .iter()
        .any(|(_, kind)| *kind == BigqueryType::Geography)
    {
        return Err(outside(
            "select",
            "a GEOGRAPHY value cannot be stored as text implicitly".to_owned(),
        ));
    }
    match tables.is_empty() {
        true => Ok((sql, columns)),
        false => Ok((format!("WITH {} {sql}", tables.join(", ")), columns)),
    }
}

/// The WITH clause a statement starts with, taken off the first query block, which pipes and set operations nest leftmost.
fn leading_with(node: &mut Value) -> Option<Value> {
    let (kind, payload) = node.as_object_mut()?.iter_mut().next()?;
    match kind.as_str() {
        "select" => payload.get_mut("with").map(Value::take),
        "pipe_operator" => leading_with(payload.get_mut("this")?),
        "union" | "except" | "intersect" => {
            match payload.get("with").is_some_and(|with| !with.is_null()) {
                true => payload.get_mut("with").map(Value::take),
                false => leading_with(payload.get_mut("left")?),
            }
        }
        _ => None,
    }
}

/// A query: one block, a pipe of operators, or a set operation of two queries.
pub(crate) fn query(node: &Value, cx: Context<'_>) -> Result<(String, Columns), Refusal> {
    match node_kind(node) {
        Some(("select", payload)) => select(payload, None, cx, None),
        Some(("pipe_operator", _)) => pipe(node, cx),
        Some((kind @ ("union" | "except" | "intersect"), payload)) => {
            set_operation(kind, payload, cx)
        }
        Some((kind, _)) => Err(refused(
            kind,
            format!("no rule converts a {kind} statement"),
        )),
        None => Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        )),
    }
}

/// One query block: `[WITH input AS (...)] SELECT ... [FROM input]` and its filter, grouping, ordering and row-count clauses.
pub(crate) fn select(
    payload: &Value,
    source: Option<Source>,
    cx: Context<'_>,
    input_rows: Option<Fixture>,
) -> Result<(String, Columns), Refusal> {
    let log = cx.log;
    let select = understood(
        payload,
        "select",
        &[
            "expressions",
            "from",
            "where_clause",
            "group_by",
            "having",
            "qualify",
            "order_by",
            "limit",
            "offset",
            "distinct",
            "windows",
            "joins",
            PIPE_ORDERED,
        ],
    )?;
    let _rule = log.rule(QUERY_RULE);
    let joins = list(select, "joins");
    let source = match (source, field(select, "from")) {
        (Some(_), _) if !joins.is_empty() => {
            return Err(refused("select", "no rule joins in a pipe".to_owned()));
        }
        (Some(source), _) => Some(source),
        (None, Value::Null) => None,
        (None, from) if !joins.is_empty() => {
            let from = understood(from, "from", &["expressions"])?;
            let [first] = list(from, "expressions") else {
                return Err(other_relation());
            };
            Some(joined(first, joins, cx)?)
        }
        (None, from) => Some(relation(from, cx)?),
    };
    let mut scope = Scope {
        relations: cx.relations.to_vec(),
        functions: cx.functions.to_vec(),
        variables: cx.parameters.to_vec(),
        ..Scope::default()
    };
    if joins.is_empty()
        && field(select, "group_by").is_null()
        && let Some([table]) = field(select, "from")
            .get("expressions")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
        && matches!(node_kind(table), Some(("table", _)))
    {
        scope.input_rows = input_rows;
    }
    if let Some(source) = &source {
        scope.columns = source.columns.clone();
        scope.qualifier = source.qualifier.clone();
        scope.tables = source.tables.clone();
        scope.merged = source.merged.clone();
    }
    scope.windows = named_windows(list(select, "windows"))?;
    let site = Site {
        log,
        scope: &scope,
        outputs: false,
    };
    let rereads = cx.top.then(|| reread_outputs(select)).flatten();
    let (outputs, keyed) = select_items(list(select, "expressions"), site, cx.top, rereads)?;
    if outputs.is_empty() {
        return Err(refused("select", "the query projects nothing".to_owned()));
    }
    let items: Vec<String> = outputs
        .iter()
        .map(|(name, emitted)| Ok(format!("{} AS {}", output(emitted, cx.top)?, quoted(name))))
        .collect::<Result<_, Refusal>>()?;
    let distinct = flag(select, "distinct");
    if distinct {
        for (_, emitted) in &outputs {
            keyable(emitted.data_type)?;
        }
    }
    let mut sql = format!(
        "SELECT {}{}",
        ["", "DISTINCT "][usize::from(distinct)],
        items.join(", ")
    );
    if let Some(source) = &source {
        sql.push_str(&format!(" FROM {}", source.sql));
        if let Some(alias) = &source.alias {
            sql.push_str(&format!(" AS {}", quoted(alias)));
        }
    }
    let row = Site {
        log,
        scope: &scope,
        outputs: false,
    };
    if let Some(filter) = clause(select, "where_clause")? {
        let filtered = Scope {
            outer: cx.outer.cloned().map(Box::new),
            ..scope.clone()
        };
        let condition = expression(
            filter,
            Site {
                scope: &filtered,
                ..row
            },
        )?;
        match condition.data_type {
            BigqueryType::Bool | BigqueryType::Null => {
                sql.push_str(&format!(" WHERE {}", condition.sql));
            }
            data_type => {
                return Err(outside(
                    "where",
                    format!("WHERE reads a BOOL, not {}", data_type.name()),
                ));
            }
        }
    }
    if let Some(keys) = select.get("group_by").filter(|keys| !keys.is_null()) {
        sql.push_str(&format!(
            " GROUP BY {}",
            group_by(keys, &outputs, &keyed, row)?
        ));
    }
    let columns: Columns = outputs
        .iter()
        .map(|(name, emitted)| (name.clone(), result_type(emitted.data_type)))
        .collect();
    let shadowed = shadowing(&outputs, &scope);
    if flag(select, PIPE_ORDERED)
        && let Some(output) = shadowed.first()
    {
        return Err(outside(
            "order_by",
            format!(
                "the select item `{output}` shares its name with a column the pipe's earlier ORDER BY reads"
            ),
        ));
    }
    scope.outputs = outputs;
    let named = Site {
        log,
        scope: &scope,
        outputs: true,
    };
    let rows = Site {
        log,
        scope: &scope,
        outputs: false,
    };
    let mut windows: Vec<String> = Vec::new();
    for (name, spec) in &scope.windows {
        windows.push(format!(
            "{} AS {}",
            quoted(name),
            specification(spec, rows)?.sql
        ));
    }
    for (name, keyword) in [("having", "HAVING"), ("qualify", "QUALIFY")] {
        if matches!(name, "qualify") && !windows.is_empty() {
            sql.push_str(&format!(" WINDOW {}", windows.join(", ")));
        }
        if let Some(filter) = clause(select, name)? {
            if let Some(output) = shadowed.first() {
                return Err(outside(
                    name,
                    format!(
                        "the select item `{output}` shares its name with a column {keyword} could read"
                    ),
                ));
            }
            let condition = expression(filter, named)?;
            if !matches!(condition.data_type, BigqueryType::Bool | BigqueryType::Null) {
                return Err(outside(
                    name,
                    format!("{keyword} reads a BOOL, not {}", condition.data_type.name()),
                ));
            }
            sql.push_str(&format!(" {keyword} {}", condition.sql));
        }
    }
    sql.push_str(&row_clauses(select, named, &shadowed)?);
    Ok((sql, columns))
}

/// The block's ORDER BY, refused when it reads a name a select item shadows, and its LIMIT and OFFSET, refused without an ORDER BY.
fn row_clauses(select: &Payload, named: Site<'_>, shadowed: &[String]) -> Result<String, Refusal> {
    let mut tail = String::new();
    let ordered = select.get("order_by").filter(|order| !order.is_null());
    if let Some(order_by) = ordered {
        if let Some(output) = shadowed.iter().find(|name| reads_name(order_by, name)) {
            return Err(outside(
                "order_by",
                format!(
                    "the select item `{output}` shares its name with a column ORDER BY could read"
                ),
            ));
        }
        tail.push_str(&format!(" ORDER BY {}", order(order_by, named)?));
    }
    for (name, keyword) in [("limit", "LIMIT"), ("offset", "OFFSET")] {
        if let Some(count) = clause(select, name)? {
            if ordered.is_none() {
                return Err(outside(
                    name,
                    format!("BigQuery's {keyword} without ORDER BY keeps rows in no stated order"),
                ));
            }
            tail.push_str(&format!(" {keyword} {}", row_count(count, name)?));
        }
    }
    Ok(tail)
}

/// The names GROUP BY, HAVING, QUALIFY and ORDER BY write, any of which may read an output; `None` when DISTINCT, GROUP BY ALL or a key by position may read any output.
fn reread_outputs(select: &Payload) -> Option<Vec<String>> {
    if flag(select, "distinct") {
        return None;
    }
    let clauses = ["group_by", "having", "qualify", "order_by"].map(|name| field(select, name));
    let keys = |clause: &Value| -> Vec<Value> {
        clause
            .get("expressions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let literal = |key: &Value| matches!(node_kind(key), Some(("literal", _)));
    let positional = keys(clauses[0]).iter().any(literal)
        || keys(clauses[3])
            .iter()
            .any(|ordered| ordered.get("this").is_some_and(literal));
    if positional
        || clauses[0]
            .get("all")
            .is_some_and(|all| all != &Value::Bool(false))
    {
        return None;
    }
    let mut names: Vec<String> = Vec::new();
    for clause in clauses {
        names.extend(column_names(clause));
    }
    Some(names)
}

/// Every unqualified column name under `node`.
fn column_names(node: &Value) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    if let Some(("column", column)) = node_kind(node)
        && column.get("table").is_none_or(Value::is_null)
        && let Some(name) = column
            .get("name")
            .and_then(|name| name.get("name"))
            .and_then(Value::as_str)
    {
        names.push(name.to_owned());
    }
    match node {
        Value::Object(object) => names.extend(object.values().flat_map(column_names)),
        Value::Array(items) => names.extend(items.iter().flat_map(column_names)),
        _ => {}
    }
    names
}

/// The block's select items and, for each, whether GROUP BY ALL keys it; below the result an unnamed item takes BigQuery's name `f<n>_`, and in it each item's columns rely on the divergences the item and the block's sources used.
fn select_items(
    items: &[Value],
    site: Site<'_>,
    top: bool,
    rereads: Option<Vec<String>>,
) -> Result<SelectItems, Refusal> {
    let mut outputs: Vec<(String, Emitted)> = Vec::new();
    let mut keyed: Vec<bool> = Vec::new();
    let sources = 0..site.log.divergence_mark();
    for item in items {
        let (mut mark, first) = (site.log.divergence_mark(), outputs.len());
        if let Some(("star", star)) = node_kind(item) {
            for (name, emitted, key) in starred(star, site, top.then_some(first))? {
                if emitted.data_type == BigqueryType::Geography {
                    return Err(refused(
                        "star",
                        "use ST_ASTEXT instead of returning a GEOGRAPHY column".to_owned(),
                    ));
                }
                outputs.push((name, emitted));
                keyed.push(key);
            }
            mark = usize::MAX;
        } else {
            keyed.push(groups_under_all(item) && !calls_aggregate(item, &site.scope.functions));
            let unnamed = !matches!(node_kind(item), Some(("alias" | "column", _)));
            match unnamed && !top {
                true => {
                    let name = format!("f{}_", outputs.len());
                    outputs.push((name, expression(item, site)?));
                }
                false => outputs.push(projected(item, site, rereads.as_deref())?),
            }
        }
        for column in (first..outputs.len()).filter(|_| top) {
            site.log.column_divergences(mark..usize::MAX, column);
            site.log.column_divergences(sources.clone(), column);
        }
    }
    Ok((outputs, keyed))
}

/// The windows a WINDOW clause names, each one naming an earlier window written with that window's parts.
fn named_windows(defined: &[Value]) -> Result<Vec<(String, Value)>, Refusal> {
    let mut windows: Vec<(String, Value)> = Vec::new();
    for window in defined {
        let window = understood(window, "window", &["name", "spec"])?;
        let spec = field(window, "spec");
        let spec = match spec.get("window_name").filter(|name| !name.is_null()) {
            None => spec.clone(),
            Some(base) => {
                let base = identifier(base)?;
                let refinement = understood(
                    spec,
                    "window",
                    &["window_name", "partition_by", "order_by", "frame"],
                )?;
                let Some((_, base)) = windows
                    .iter()
                    .find(|(defined, _)| defined.eq_ignore_ascii_case(&base))
                else {
                    return Err(refused(
                        "window",
                        format!("`{base}` names no window defined before it"),
                    ));
                };
                refined(base, refinement)?
            }
        };
        windows.push((identifier(field(window, "name"))?, spec));
    }
    Ok(windows)
}

/// `[t.]* [EXCEPT (columns)] [REPLACE (expression AS column, ...)]`: the relation's columns in order, less those excepted, some replaced; in the result, whose columns start at `first`, a replaced column relies on the divergences its own expression used.
fn starred(
    star: &Value,
    site: Site<'_>,
    first: Option<usize>,
) -> Result<Vec<(String, Emitted, bool)>, Refusal> {
    let star = understood(star, "star", &["table", "except", "replace"])?;
    let scope = site.scope;
    let columns: Vec<(String, Emitted)> = match field(star, "table") {
        Value::Null if scope.tables.is_empty() => scope.columns.iter().map(column_output).collect(),
        Value::Null => {
            return Err(outside(
                "star",
                "no rule writes the columns `*` reads over a join".to_owned(),
            ));
        }
        table => {
            let table = identifier(table)?;
            if !scope.has_table(&table) {
                return Err(refused(
                    "star",
                    format!("`{table}` names no relation the query reads"),
                ));
            }
            let named: &Columns = match scope.tables.is_empty() {
                true => &scope.columns,
                false => scope
                    .tables
                    .iter()
                    .find(|(qualifier, _)| qualifier.eq_ignore_ascii_case(&table))
                    .map_or(&scope.columns, |(_, columns)| columns),
            };
            let mut columns: Vec<(String, Emitted)> = Vec::new();
            for (name, _) in named {
                let column = scope
                    .read_qualified(&table, name)
                    .map_err(|reason| outside("star", reason))?;
                columns.push((name.clone(), column));
            }
            columns
        }
    };
    let mut excepted: Vec<String> = Vec::new();
    for name in list(star, "except") {
        excepted.push(identifier(name)?);
    }
    let mut replaced: Vec<(String, &Value)> = Vec::new();
    for item in list(star, "replace") {
        let item = understood(item, "alias", &["this", "alias"])?;
        replaced.push((identifier(field(item, "alias"))?, field(item, "this")));
    }
    for name in excepted.iter().chain(replaced.iter().map(|(name, _)| name)) {
        if !columns
            .iter()
            .any(|(column, _)| column.eq_ignore_ascii_case(name))
        {
            return Err(outside(
                "star",
                format!("`{name}` names no column `*` reads"),
            ));
        }
    }
    let mut items: Vec<(String, Emitted, bool)> = Vec::new();
    for (name, column) in columns {
        if excepted
            .iter()
            .any(|other| other.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        match replaced
            .iter()
            .find(|(other, _)| other.eq_ignore_ascii_case(&name))
        {
            Some((_, this)) => {
                let mark = site.log.divergence_mark();
                let replacement = expression(this, site)?;
                if let Some(first) = first {
                    site.log
                        .column_divergences(mark..usize::MAX, first + items.len());
                }
                items.push((name, replacement, groups_under_all(this)));
            }
            None => items.push((name, column, true)),
        }
    }
    match items.is_empty() {
        true => Err(outside("star", "`*` leaves no column".to_owned())),
        false => Ok(items),
    }
}

/// The select items named as a column the block reads whose value is not that column's, which a clause reading the name may take for either.
fn shadowing(outputs: &[(String, Emitted)], scope: &Scope) -> Vec<String> {
    outputs
        .iter()
        .filter(|(name, emitted)| {
            scope
                .read(name)
                .is_ok_and(|column| column.sql != emitted.sql)
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// Whether `node` reads the unqualified column `name` outside its subqueries.
fn reads_name(node: &Value, name: &str) -> bool {
    match node {
        Value::Object(map) => map.iter().any(|(kind, payload)| match kind.as_str() {
            "subquery" | "select" | "exists" => false,
            "column" => {
                payload.get("table").is_none_or(Value::is_null)
                    && payload.get("name").is_some_and(|read| {
                        identifier(read).is_ok_and(|read| read.eq_ignore_ascii_case(name))
                    })
            }
            _ => reads_name(payload, name),
        }),
        Value::Array(items) => items.iter().any(|item| reads_name(item, name)),
        _ => false,
    }
}

/// An aggregate's or a window's ORDER BY keys as [`order`] writes them, refused when one is a constant.
pub(crate) fn key_order(keys: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let constant = keys.as_array().is_some_and(|keys| {
        keys.iter()
            .any(|key| matches!(node_kind(&key["this"]), Some(("literal", _))))
    });
    match constant {
        true => Err(outside(
            "ordered",
            "no rule orders by a constant, which BigQuery and DuckDB need not read alike"
                .to_owned(),
        )),
        false => order(&serde_json::json!({ "expressions": keys }), site),
    }
}

/// A LIMIT or OFFSET count, which BigQuery takes as a non-negative integer literal.
fn row_count(count: &Value, name: &str) -> Result<String, Refusal> {
    match node_kind(count) {
        Some(("literal", literal))
            if literal.get("literal_type").and_then(Value::as_str) == Some("number") =>
        {
            match literal.get("value").and_then(Value::as_str) {
                Some(digits)
                    if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) =>
                {
                    Ok(digits.to_owned())
                }
                _ => Err(refused(name, format!("no rule converts this {name} count"))),
            }
        }
        _ => Err(refused(
            name,
            format!("no rule converts a {name} count other than an integer literal"),
        )),
    }
}

/// The refusal of FROM reading anything but the input fixture or GAP_FILL over it.
fn other_relation() -> Refusal {
    refused(
        "from",
        "no rule reads a relation other than the input fixture".to_owned(),
    )
}

/// A column `SELECT *` projects, read by its name.
fn column_output((name, data_type): &(String, BigqueryType)) -> (String, Emitted) {
    (
        name.clone(),
        Emitted {
            sql: quoted(name),
            data_type: *data_type,
            constant: None,
        },
    )
}

/// The type a result column has: a bare NULL is INT64.
fn result_type(data_type: BigqueryType) -> BigqueryType {
    match data_type {
        BigqueryType::Null => BigqueryType::Int64,
        data_type => data_type,
    }
}

/// A result column's DuckDB SQL, typed as BigQuery types the column.
fn output(emitted: &Emitted, top: bool) -> Result<String, Refusal> {
    let data_type = result_type(emitted.data_type);
    Ok(match (emitted.data_type, emitted.constant.is_some()) {
        (BigqueryType::Null, _) => format!("CAST(NULL AS {})", data_type.duckdb_name()),
        (BigqueryType::ArrayStruct(shape), _) if top => {
            let fields = (1..)
                .zip(&shape.fields)
                .map(|(i, (name, _))| {
                    let name = name.as_deref().ok_or_else(|| {
                        outside("select", "an array of rows needs named fields".to_owned())
                    })?;
                    Ok(format!("{} := struct_extract(s, 'f{i}')", quoted(name)))
                })
                .collect::<Result<Vec<_>, Refusal>>()?
                .join(", ");
            format!(
                "list_transform({}, lambda s: struct_pack({fields}))",
                written(emitted)
            )
        }
        (array, _) if top && array.array_element().is_some() => written(emitted),
        (BigqueryType::Struct(shape), _) if top => {
            let mut names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
            let named = shape.fields.iter().all(|field| matches!(field,
                (Some(name), BigqueryType::String | BigqueryType::Float64) if names.insert(name.to_ascii_lowercase())));
            if !named
                && !shape.fields.iter().all(|field| {
                    matches!(field, (None, BigqueryType::String | BigqueryType::Bytes))
                })
            {
                return Err(refused(
                    "select",
                    format!(
                        "no rule writes a {} result column as BigQuery returns it",
                        data_type.name()
                    ),
                ));
            }
            let fields = (1..)
                .zip(&shape.fields)
                .map(|(i, (name, _))| {
                    let key = name
                        .as_deref()
                        .map(quoted)
                        .unwrap_or_else(|| format!("_field_{i}"));
                    format!("{key} := struct_extract(s, 'f{i}')")
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "list_transform([{}], lambda s: CASE WHEN s IS NOT NULL THEN struct_pack({fields}) END)[1]",
                emitted.sql
            )
        }
        (_, true) => rendered(emitted),
        _ => emitted.sql.clone(),
    })
}

/// A clause's expression, `None` when the clause is absent.
fn clause<'a>(select: &'a Payload, name: &str) -> Result<Option<&'a Value>, Refusal> {
    match field(select, name) {
        Value::Null => Ok(None),
        node => Ok(Some(field(understood(node, name, &["this"])?, "this"))),
    }
}

/// The relation FROM reads: a table the statement's WITH names, aliased or not, or GAP_FILL over the input fixture.
pub(crate) fn relation(from: &Value, cx: Context<'_>) -> Result<Source, Refusal> {
    let payload = understood(from, "from", &["expressions"])?;
    if let [source] = list(payload, "expressions")
        && matches!(node_kind(source), Some(("pivot" | "unpivot", _)))
    {
        return rotated(source, None, cx);
    }
    if let [source] = list(payload, "expressions")
        && let Some(source) = unnested(source, cx)?
    {
        return Ok(source);
    }
    if let [first, second] = list(payload, "expressions")
        && let Some(source) = cross_unnested(first, second, cx)?
    {
        return Ok(source);
    }
    if let [source] = list(payload, "expressions")
        && let Some(source) = sessionized(source, cx)
    {
        return source;
    }
    if let [source] = list(payload, "expressions")
        && let Some(source) = table_call(source, cx)
    {
        return source;
    }
    if let [source] = list(payload, "expressions")
        && let Some(("subquery", subquery)) = node_kind(source)
    {
        let subquery = understood(subquery, "subquery", &["this", "alias"])?;
        let (sql, columns) = query(
            field(subquery, "this"),
            Context {
                top: false,
                outer: None,
                ..cx
            },
        )?;
        let mut source = Source::subquery(&sql, columns);
        if let alias @ Value::Object(_) = field(subquery, "alias") {
            let alias = identifier(alias)?;
            source.qualifier = Some(alias.clone());
            source.alias = Some(alias);
        }
        return Ok(source);
    }
    if let [source] = list(payload, "expressions")
        && let Some(("table", table)) = node_kind(source)
    {
        let qualified = match (table.get("schema"), table.get("name")) {
            (Some(dataset @ Value::Object(_)), Some(name)) => {
                let key = format!("{}.{}", identifier(dataset)?, identifier(name)?);
                cx.relations
                    .iter()
                    .any(|(defined, _)| *defined == key)
                    .then_some(key)
            }
            _ => None,
        };
        let fields: &[&str] = match qualified {
            Some(_) => &["name", "schema", "alias"],
            None => &["name", "alias"],
        };
        let table = understood(table, "table", fields)?;
        let dotted = qualified.is_some();
        let name = match qualified {
            Some(key) => key,
            None => identifier(field(table, "name"))?,
        };
        if let Some((defined, columns)) = cx
            .relations
            .iter()
            .find(|(defined, _)| defined.eq_ignore_ascii_case(&name))
        {
            let alias = match field(table, "alias") {
                Value::Null => None,
                alias => Some(identifier(alias)?),
            };
            let (sql, own) = match (dotted, defined.split_once('.')) {
                (true, Some((dataset, own))) => (
                    format!("{}.{}", quoted(dataset), quoted(own)),
                    own.to_owned(),
                ),
                _ => (quoted(defined), name),
            };
            return Ok(Source {
                sql,
                qualifier: Some(alias.clone().unwrap_or(own)),
                alias,
                columns: columns.clone(),
                ..Source::default()
            });
        }
    }
    let Some((fixture, columns)) = cx.relations.first() else {
        return Err(other_relation());
    };
    match gap_fill(from, (fixture, columns), cx.log)? {
        Some((sql, columns)) => Ok(Source {
            sql,
            columns,
            ..Source::default()
        }),
        None => Err(other_relation()),
    }
}

/// DuckDB fills absent names with NULL. BigQuery requires each name exactly once on both sides.
fn aligned(left: &Columns, right: &Columns) -> bool {
    for (index, (name, data_type)) in left.iter().enumerate() {
        if left[..index]
            .iter()
            .any(|(prior, _)| prior.eq_ignore_ascii_case(name))
            || !right
                .iter()
                .any(|(other, kind)| other.eq_ignore_ascii_case(name) && kind == data_type)
        {
            return false;
        }
    }
    left.len() == right.len()
}

/// `left UNION ALL right`, or `UNION`, `EXCEPT` or `INTERSECT` `DISTINCT`, named and typed as the left query.
fn set_operation(
    kind: &str,
    payload: &Value,
    cx: Context<'_>,
) -> Result<(String, Columns), Refusal> {
    let node = understood(
        payload,
        kind,
        &[
            "left", "right", "all", "distinct", "by_name", "order_by", "limit", "offset",
        ],
    )?;
    let all = flag(node, "all");
    let operator = match (kind, all) {
        ("union", true) => "UNION ALL",
        ("union", false) => "UNION",
        ("except", false) => "EXCEPT",
        ("intersect", false) => "INTERSECT",
        _ => {
            return Err(outside(
                kind,
                format!("BigQuery has no {} ALL", kind.to_ascii_uppercase()),
            ));
        }
    };
    let _rule = cx.log.rule(QUERY_RULE);
    let branch = Context { top: false, ..cx };
    let (left, columns) = query(field(node, "left"), branch)?;
    let (right, other) = query(field(node, "right"), branch)?;
    let by_name = flag(node, "by_name");
    if by_name {
        for side in ["left", "right"] {
            let Some(("select", select)) = node_kind(field(node, side)) else {
                return Err(outside(kind, "BY NAME needs two SELECT blocks".to_owned()));
            };
            if !matches!(kind, "union")
                || !select
                    .get("expressions")
                    .and_then(Value::as_array)
                    .is_some_and(|items| {
                        items
                            .iter()
                            .all(|item| matches!(node_kind(item), Some(("alias" | "column", _))))
                    })
            {
                return Err(outside(
                    kind,
                    "only UNION BY NAME with named columns converts".to_owned(),
                ));
            }
        }
    }
    let alike = if by_name {
        aligned(&columns, &other)
    } else {
        columns.len() == other.len()
            && columns
                .iter()
                .zip(&other)
                .all(|((_, left), (_, right))| left == right)
    };
    if !alike {
        return Err(outside(
            kind,
            if by_name {
                "UNION BY NAME needs the same unique names and matching types"
            } else {
                "no rule combines queries whose columns differ in number or type"
            }
            .to_owned(),
        ));
    }
    if !all {
        for (_, data_type) in &columns {
            keyable(*data_type)?;
        }
    }
    let alignment = if by_name { " BY NAME" } else { "" };
    let sql = format!("({left}) {operator}{alignment} ({right})");
    let clauses: Vec<&str> = ["order_by", "limit", "offset"]
        .into_iter()
        .filter(|clause| !field(node, clause).is_null())
        .collect();
    let needs_projection = cx.top
        && columns.iter().any(|(_, data_type)| {
            data_type.array_element().is_some() || matches!(data_type, BigqueryType::Struct(_))
        });
    for column in (0..columns.len()).filter(|_| cx.top) {
        cx.log.column_divergences(0..usize::MAX, column);
    }
    if clauses.is_empty() && !needs_projection {
        return Ok((sql, columns));
    }
    let mut outer = serde_json::Map::new();
    outer.insert(
        "expressions".to_owned(),
        serde_json::json!([{ "star": {} }]),
    );
    for clause in clauses {
        let value = field(node, clause).clone();
        let value = match clause {
            "order_by" => value,
            _ => serde_json::json!({ "this": value }),
        };
        outer.insert(clause.to_owned(), value);
    }
    select(
        &Value::Object(outer),
        Some(Source::subquery(&sql, columns)),
        cx,
        None,
    )
}

/// One select-list item: `expression AS name`, or a column read by its name.
fn projected(
    item: &Value,
    site: Site<'_>,
    rereads: Option<&[String]>,
) -> Result<(String, Emitted), Refusal> {
    let (name, value) = match node_kind(item) {
        Some(("alias", alias)) => {
            let alias = understood(alias, "alias", &["this", "alias"])?;
            (identifier(field(alias, "alias"))?, field(alias, "this"))
        }
        Some(("column", column)) => {
            let name = identifier(field(
                understood(column, "column", &["name", "table"])?,
                "name",
            ))?;
            (name, item)
        }
        _ => {
            return Err(refused(
                "select",
                "no rule names a select-list expression without an alias".to_owned(),
            ));
        }
    };
    let unread =
        rereads.is_some_and(|names| !names.iter().any(|read| read.eq_ignore_ascii_case(&name)));
    let emitted = match collated_item(item).filter(|_| unread) {
        Some(arguments) => collate(arguments, false, true, site)?,
        None if unread => including_geography(value, site)?,
        None => expression(value, site)?,
    };
    if emitted.data_type == BigqueryType::Geography {
        let function = value
            .get("function")
            .and_then(|call| call.get("name"))
            .and_then(Value::as_str)
            .map(str::to_ascii_uppercase);
        if !bigquery_options::current().geography_as_text {
            let reason = "DuckDB has no spherical GEOGRAPHY type; use ST_ASTEXT or allow geography_as_text for WKT as VARCHAR".to_owned();
            return Err(match function {
                Some(function) => outside_function(&function, reason),
                None => outside("select", reason),
            });
        }
        let construct = function.map_or_else(
            || "cast:GEOGRAPHY".to_owned(),
            |function| format!("fn:{function}"),
        );
        site.log.divergence(GEOGRAPHY_AS_TEXT, &construct);
    }
    Ok((name, emitted))
}

/// `ORDER BY` keys, each with its direction and where its NULLs go, written out as BigQuery puts them unless the key says: first ascending, last descending. DuckDB's own default depends on the session.
pub(crate) fn order(order_by: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let order_by = understood(order_by, "order_by", &["expressions"])?;
    let mut keys: Vec<String> = Vec::new();
    for ordered in list(order_by, "expressions") {
        let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
        let nulls_first = field(ordered, "nulls_first")
            .as_bool()
            .unwrap_or(!flag(ordered, "desc"));
        let nulls = [" NULLS LAST", " NULLS FIRST"][usize::from(nulls_first)];
        let key = expression(field(ordered, "this"), site)?;
        if key.data_type == BigqueryType::Json {
            return Err(outside(
                "ordered",
                "BigQuery orders no JSON values".to_owned(),
            ));
        }
        if key.data_type.range_element().is_some() {
            return Err(outside(
                "ordered",
                "BigQuery orders a RANGE's NULL bounds first, which DuckDB's struct order does not"
                    .to_owned(),
            ));
        }
        let direction = ["", " DESC"][usize::from(flag(ordered, "desc"))];
        if may_be_nan(&key) {
            let _rule = site.log.rule(NAN_ORDER_RULE);
            keys.push(format!("NOT isnan({}){direction}{nulls}", key.sql));
        }
        keys.push(format!("{}{direction}{nulls}", key.sql));
    }
    Ok(keys.join(", "))
}

/// The statement's leading WITH: the input fixture, then tables each defined by a query over those before it.
fn common_tables(
    with: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Vec<Relation>, Option<Fixture>), Refusal> {
    let with = understood(with, "with", &["ctes", "alias_first", "recursive"])?;
    if flag(with, "recursive") {
        let (cte, inputs) = list(with, "ctes")
            .split_last()
            .ok_or_else(|| refused("with", "the WITH clause names no table".to_owned()))?;
        let (series, relation) = counter(cte)?;
        match inputs {
            [] => return Ok((format!("WITH {series} "), vec![relation], None)),
            [fixture] => {
                let (sql, (name, columns), _) = input_fixture(fixture, log)?;
                if !name.eq_ignore_ascii_case(&relation.0) {
                    return Ok((
                        format!("WITH {sql}, {series} "),
                        vec![(name, columns), relation],
                        None,
                    ));
                }
            }
            _ => {}
        }
        return Err(refused(
            "with",
            "no rule converts a recursive counter with more than one input table or repeated names"
                .to_owned(),
        ));
    }
    let [fixture, rest @ ..] = list(with, "ctes") else {
        return Err(refused("with", "the WITH clause names no table".to_owned()));
    };
    let (sql, input, rows) = input_fixture(fixture, log)?;
    let mut tables = vec![sql];
    let mut relations = vec![input];
    for cte in rest {
        let cx = Context {
            log,
            relations: &relations,
            functions: &[],
            parameters: &[],
            outer: None,
            top: false,
        };
        let (sql, relation) = common_table(cte, cx)?;
        tables.push(sql);
        relations.push(relation);
    }
    Ok((
        format!("WITH {} ", tables.join(", ")),
        relations,
        rest.is_empty().then_some(rows),
    ))
}

/// `name AS (query)`, its query reading the tables before it.
pub(crate) fn common_table(cte: &Value, cx: Context<'_>) -> Result<(String, Relation), Refusal> {
    let cte = understood(cte, "cte", &["alias", "this", "alias_first"])?;
    let name = identifier(field(cte, "alias"))?;
    let (sql, columns) = query(field(cte, "this"), cx)?;
    Ok((format!("{} AS ({sql})", quoted(&name)), (name, columns)))
}

/// The input fixture `input AS (SELECT 1 AS ordinal, CAST(v AS T) AS x1 UNION ALL SELECT 2, ...)` as DuckDB `VALUES`, each column of its one BigQuery type.
fn input_fixture(cte: &Value, log: &ProvenanceLog) -> Result<(String, Relation, Fixture), Refusal> {
    let cte = understood(cte, "cte", &["alias", "this", "alias_first"])?;
    let name = identifier(field(cte, "alias"))?;
    let _rule = log.rule(FIXTURE_RULE);
    let selects = union_rows(field(cte, "this"))?;
    let cells = Scope::default();
    let site = Site {
        log,
        scope: &cells,
        outputs: false,
    };
    let mut names: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<Emitted>> = Vec::new();
    for (index, select) in selects.iter().enumerate() {
        let select = understood(select, "select", &["expressions"])?;
        let mut row: Vec<Emitted> = Vec::new();
        for item in list(select, "expressions") {
            let value = match (index, node_kind(item)) {
                (0, Some(("alias", alias))) => {
                    let alias = understood(alias, "alias", &["this", "alias"])?;
                    names.push(identifier(field(alias, "alias"))?);
                    including_geography(field(alias, "this"), site)?
                }
                (0, _) => return Err(not_fixture(&name)),
                _ => including_geography(item, site)?,
            };
            if value.constant.is_none() {
                return Err(not_fixture(&name));
            }
            row.push(value);
        }
        rows.push(row);
    }
    let width = names.len();
    if width == 0 || rows.iter().any(|row| row.len() != width) {
        return Err(not_fixture(&name));
    }
    let mut columns: Columns = Vec::new();
    for (index, column) in names.iter().enumerate() {
        let cells: Vec<Emitted> = rows.iter().map(|row| row[index].clone()).collect();
        match common_type(&cells) {
            Some(data_type) if data_type != BigqueryType::Null => {
                columns.push((column.clone(), data_type));
            }
            _ => return Err(not_fixture(&name)),
        }
    }
    let values: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| fixture_row(index, row, &columns))
        .collect();
    let quoted_names: Vec<String> = names.iter().map(|column| quoted(column)).collect();
    Ok((
        format!(
            "{}({}) AS (VALUES {})",
            quoted(&name),
            quoted_names.join(", "),
            values.join(", ")
        ),
        (name, columns),
        rows.into(),
    ))
}

/// A fixture row as a `VALUES` tuple, the first row's cells typed.
fn fixture_row(index: usize, row: &[Emitted], columns: &Columns) -> String {
    let mut cells: Vec<String> = Vec::new();
    for (cell, (_, data_type)) in row.iter().zip(columns) {
        let cell = coerced(cell, *data_type);
        cells.push(match index {
            0 => typed_cell(&cell, *data_type),
            _ => cell.sql,
        });
    }
    format!("({})", cells.join(", "))
}

/// A fixture cell of the first row, cast so DuckDB types the column as BigQuery does; the later rows take that type.
fn typed_cell(cell: &Emitted, data_type: BigqueryType) -> String {
    let duckdb = data_type.duckdb_name();
    match cell.sql.starts_with("CAST(") && cell.sql.ends_with(&format!(" AS {duckdb})")) {
        true => cell.sql.clone(),
        false => format!("CAST({} AS {duckdb})", cell.sql),
    }
}

/// The one-row `SELECT`s of a `UNION ALL` chain, left to right.
fn union_rows(node: &Value) -> Result<Vec<&Value>, Refusal> {
    match node_kind(node) {
        Some(("select", select)) => Ok(vec![select]),
        Some(("union", union)) => {
            let union = understood(union, "union", &["left", "right", "all"])?;
            if !flag(union, "all") {
                return Err(refused(
                    "union",
                    "the input fixture is a UNION ALL".to_owned(),
                ));
            }
            let mut rows = union_rows(field(union, "left"))?;
            rows.extend(union_rows(field(union, "right"))?);
            Ok(rows)
        }
        _ => Err(refused(
            "cte",
            "no rule converts a common table other than the input fixture".to_owned(),
        )),
    }
}

fn not_fixture(name: &str) -> Refusal {
    refused(
        "cte",
        format!("no rule converts `{name}` unless each row selects named constants"),
    )
}

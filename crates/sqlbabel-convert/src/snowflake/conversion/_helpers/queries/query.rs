//! Queries: SELECT with its projection and clauses, and WITH.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_blocks::steps::constants::INTEGER_CASTS;
use sqlbabel_blocks::steps::main::marked_as::marked_as;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::diagnostics::constants::{
    REPEATED_RESULT_NAME, UNALIASED_OUTPUT_NAME_CONSTRUCT, UNALIASED_QUOTED_NAME,
    UNALIASED_TEXT_NAME,
};
use sqlbabel_diagnostics::provenance::constants::QUERY_CONSTRUCT;
use sqlbabel_diagnostics::provenance::models::ShapeArgument;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::main::unresolved::unresolved;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_diagnostics::snowflake::refusals::main::ilike_matches::ilike_matches;
use sqlbabel_semantics::schemas::models::LeafKind;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::conditionals::ordering_case;
use crate::snowflake::conversion::_helpers::expressions::ordered_aggregates::order_checked;
use crate::snowflake::conversion::_helpers::expressions::predicates::paired_not_in;
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_held;
use crate::snowflake::conversion::_helpers::expressions::temporal::temporal_cast;
use crate::snowflake::conversion::_helpers::expressions::windows::canonical_variant;
use crate::snowflake::conversion::_helpers::queries::clauses::{
    check_having_names, clause_condition, condition_sql, group_by, group_positions,
    order_and_limit, variant_group_keys,
};
use crate::snowflake::conversion::_helpers::queries::group_all::group_all_positions;
use crate::snowflake::conversion::_helpers::queries::hierarchy::hierarchy;
use crate::snowflake::conversion::_helpers::queries::local_clocks::delayed_clocks;
use crate::snowflake::conversion::_helpers::queries::output_names::{
    recorded_name_shape, variant_key_text,
};
use crate::snowflake::conversion::_helpers::queries::set_operations::convert_set_operation;
use crate::snowflake::conversion::_helpers::queries::sources::{convert_from, sequence_input};
use crate::snowflake::conversion::_helpers::support::collecting::suspended;
use crate::snowflake::conversion::_helpers::support::locations::Locator;
use crate::snowflake::conversion::_helpers::support::scope::read_column;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Emitted, Scope};
use crate::snowflake::conversion::_helpers::support::shapes::shape_construct;
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{
    LITERAL_DATE, LITERAL_NUMBER, LITERAL_STRING, LITERAL_TIMESTAMP, Payload, field, flag,
    function_construct, identifier_name, list, node_construct, node_kind, payload_object,
    require_understood, unexpected_fields,
};
use crate::snowflake::conversion::constants::UNALIASED_QUOTED_KINDS;
use crate::snowflake::conversion::constants::WINDOW_MARKER;
use crate::snowflake::conversion::constants::{
    ALIAS, COMMENT, COMMON_TABLE, DISTINCT, GENERATOR_SEQUENCE_COLUMN, GROUP_BY, HAVING,
    HIERARCHY_COLUMN_PREFIX, QUALIFY, SELECT, STAR, SYSTEM_TYPEOF_NAME, TYPE_SUFFIX_UNREMOVED,
    USING_ALIAS_PREFIX, VARIANT_HELD_UNREAD, WHERE,
};
use crate::snowflake::conversion::constants::{
    VALUES_COLUMN_PREFIX, VALUES_ROWS, VALUES_ROWS_LIMIT,
};
use sqlbabel_semantics::dialects::constants::SNOWFLAKE_TO_DUCKDB;
use sqlbabel_semantics::scopes::main::star_relations::star_relations;
use sqlbabel_semantics::snowflake::typing::types::ColumnSpec;
use sqlbabel_semantics::snowflake::typing::types::ScopeRelation;

/// The most characters Snowflake keeps of an unaliased item's text as its name, as recorded.
pub(super) const OUTPUT_NAME_MAX_CHARS: usize = 255;
/// Why a name written straight after a number, which Snowflake rejects, is refused.
const GLUED_ALIAS: &str = "a name written straight after a number, such as 0x1F, which Snowflake rejects as a syntax error";
/// Why a repeated name is refused inside a subquery or CTE.
pub(crate) const NESTED_REPEAT: &str =
    "inside a subquery or CTE, where DuckDB renames the second column";
/// Why a repeated name is refused where a clause could read it.
const CLAUSE_REPEAT: &str = "where ORDER BY, GROUP BY, HAVING or QUALIFY could read either column, which no recording shows";
/// Why a repeated name is refused where the converted SQL wraps the result.
const WRAPPED_REPEAT: &str = "where the converted SQL wraps the result to write VARIANT columns, and DuckDB renames the second column";
/// The SELECT clauses that could read a repeated result name.
const NAME_READING_CLAUSES: [&str; 3] = ["group_by", "having", "qualify"];
/// The SELECT clauses this rule converts; anything else set on the node is refused.
const SELECT_FIELDS: &[&str] = &[
    "expressions",
    "connect",
    "from",
    "joins",
    "where_clause",
    "group_by",
    "having",
    "qualify",
    "order_by",
    "limit",
    "top",
    "fetch",
    "offset",
    "distinct",
    "with",
];

/// A converted query and its result columns.
pub(crate) type ConvertedQuery = (String, Vec<ColumnSpec>);

/// Where a query is converted: the enclosing query's scope, the context and how its columns are written.
#[derive(Clone, Copy, Debug)]
pub(crate) struct QueryRequest<'a> {
    pub(crate) outer: Option<&'a Scope<'a>>,
    pub(crate) context: &'a Context<'a>,
    pub(crate) output: Output,
}

/// How a query's result columns are named.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Output {
    /// Whether every result column must have a Snowflake name.
    pub(crate) named: bool,
    /// Whether the select list writes its names: a later set operation branch takes the first's.
    pub(crate) written: bool,
    /// The select-list positions, as bits, whose integer literals a UNION ALL casts once around itself.
    pub(crate) bare: u64,
    /// The last projection is read only as a window ordering key in the consuming SELECT.
    pub(crate) order_only: bool,
    /// The last projection is compared by a set operation and never read by its consumer.
    pub(crate) key_only: bool,
}

/// The most digits of an integer literal written bare, so DuckDB reads it as at most a BIGINT.
const BARE_DIGITS: usize = 18;

/// A select item's integer literal text, when it is one of at most 18 digits without a leading zero.
pub(crate) fn integer_item(item: &Value) -> Option<&str> {
    let this = match node_kind(item)? {
        ("alias", alias) => alias.get("this")?,
        _ => item,
    };
    let ("literal", literal) = node_kind(this)? else {
        return None;
    };
    let text = literal.get("value")?.as_str()?;
    let integer = literal.get("literal_type").and_then(Value::as_str) == Some(LITERAL_NUMBER)
        && (1..=BARE_DIGITS).contains(&text.len())
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && (text.len() == 1 || !text.starts_with('0'));
    integer.then_some(text)
}

/// The bit of select-list position `index` in a set of positions; none past the 64th.
pub(crate) fn position_bit(index: usize) -> u64 {
    u32::try_from(index).map_or(0, |shift| 1_u64.checked_shl(shift).unwrap_or(0))
}

/// Whether the set of positions `bare` holds position `index`.
pub(crate) fn is_bare(bare: u64, index: usize) -> bool {
    bare & position_bit(index) != 0
}

/// A grouped VARIANT expression's SQL and the SQL it is grouped as.
type Regrouped = (String, String);

/// One result column: its name, when it has one, and its value.
type Projected = (Option<String>, Emitted);

/// Converts a query; `named` requires every result column to have a Snowflake name.
pub(crate) fn convert_query(
    node: &Value,
    outer: Option<&Scope<'_>>,
    context: &Context<'_>,
    named: bool,
) -> Result<ConvertedQuery, Refusal> {
    let output = Output {
        named,
        written: true,
        bare: 0,
        order_only: false,
        key_only: false,
    };
    convert_output(node, outer, context, output)
}

/// Converts a query whose result columns are named as `output` says.
pub(crate) fn convert_output(
    node: &Value,
    outer: Option<&Scope<'_>>,
    context: &Context<'_>,
    output: Output,
) -> Result<ConvertedQuery, Refusal> {
    context.log.enter(QUERY_CONSTRUCT, true);
    let converted = convert_query_kind(node, outer, context, output);
    let argument = match &converted {
        Ok(_) => Some(ShapeArgument {
            family: QUERY_CONSTRUCT.to_owned(),
            ..ShapeArgument::default()
        }),
        Err(_) => None,
    };
    context
        .log
        .leave(argument, (std::ptr::from_ref(node) as usize, None));
    let (sql, columns) = converted.map_err(|refusal| context.locator.placed(refusal, node))?;
    Ok((context.locator.identified(&sql, node), columns))
}

fn convert_query_kind(
    node: &Value,
    outer: Option<&Scope<'_>>,
    context: &Context<'_>,
    output: Output,
) -> Result<ConvertedQuery, Refusal> {
    let named = output.named;
    let Some((kind, payload)) = node_kind(node) else {
        return Err(missing(
            node_construct("unknown"),
            "a query has an unexpected shape".to_owned(),
        ));
    };
    match kind {
        "execute_immediate" if outer.is_none() => {
            let query = immediate_read(payload, context).ok_or_else(|| {
                missing(
                    node_construct(kind),
                    "EXECUTE IMMEDIATE needs a literal SELECT of an integer. A staged file, variable or USING argument needs its source context.".to_owned(),
                )
            })?;
            convert_output(&query, outer, context, output)
        }
        "operator" if outer.is_none() => {
            let query = super::flow::query(node).ok_or_else(|| {
                outside_conditions(
                    node_construct(kind),
                    "expected a closed chain of integer SELECTs reading prior flow results"
                        .to_owned(),
                )
            })?;
            convert_output(&query, outer, context, output)
        }
        "select" => {
            let construct = node_construct("select");
            let select = payload_object(payload, &construct)?;
            require_understood(select, SELECT_FIELDS, &construct)?;
            let request = QueryRequest {
                outer,
                context,
                output,
            };
            if let Some(combined) = super::bitmap_projection::combine(select, request) {
                return combined;
            }
            if let Some(projected) = super::sketch_projection::read(select, context)
                .or_else(|| super::variant_projection::read(select, context))
            {
                return convert_select(&projected, request, false);
            }
            let bitmap = super::bitmap_projection::read(select, context);
            let select = bitmap.as_ref().unwrap_or(select);
            let indexed = super::sparse::indexed_input(select, context);
            convert_select(
                indexed.as_ref().unwrap_or(select),
                request,
                indexed.is_some(),
            )
        }
        "union" | "except" | "intersect" => {
            let request = QueryRequest {
                outer,
                context,
                output,
            };
            convert_set_operation(kind, payload, request)
        }
        "subquery" => {
            let construct = node_construct("subquery");
            let payload = payload_object(payload, &construct)?;
            require_understood(payload, &["this"], &construct)?;
            let (sql, columns) =
                convert_query(field(payload, "this", &construct)?, outer, context, named)?;
            Ok((format!("({sql})"), columns))
        }
        "annotated" => {
            let construct = node_construct("annotated");
            let _rule = context.log.rule(COMMENT);
            let payload = payload_object(payload, &construct)?;
            require_understood(payload, &["this", "trailing_comments"], &construct)?;
            convert_output(field(payload, "this", &construct)?, outer, context, output)
        }
        "values" => {
            let _rule = context.log.rule(VALUES_ROWS);
            let (sql, mut columns) =
                convert_output(&values_rows(payload)?, outer, context, output)?;
            let filled = filled_columns(payload);
            for (position, column) in columns.iter_mut().enumerate() {
                column.not_null = filled.get(position).copied().unwrap_or(false);
            }
            Ok((sql, columns))
        }
        other => Err(missing(
            node_construct(other),
            command_reason(other, payload),
        )),
    }
}

fn command_reason(kind: &str, payload: &Value) -> String {
    match kind {
        "create_database" | "create_schema" if payload["define"].as_bool().unwrap_or_default() => {
            let object = kind.trim_start_matches("create_").to_ascii_uppercase();
            format!("DEFINE {object} needs a deployment plan. An immediate CREATE would change the catalog before the plan runs.")
        }
        "create_database" if matches!(payload.pointer("/properties/0/property/this/identifier/name").and_then(Value::as_str), Some("FROM LISTING")) =>
            "CREATE DATABASE FROM LISTING needs the published data and its access rights. DuckDB cannot resolve the listing.".to_owned(),
        "alter_object" | "create_object" if let Some(reason) = namespace_reason(kind, payload) => reason,
        "show" if matches!(payload["this"].as_str(), Some("INDEXES")) =>
            "SHOW INDEXES needs Snowflake index metadata, including hybrid table indexes. DuckDB indexes describe a different catalog.".to_owned(),
        "show" | "describe" => {
            let command = if matches!(kind, "show") {
                format!("SHOW {}", payload["this"].as_str().unwrap_or_default())
            } else {
                format!("DESCRIBE {}", payload["kind"].as_str().unwrap_or_default())
            };
            format!("{} needs Snowflake catalog metadata. DuckDB cannot reproduce the full result.", command.trim_end())
        }
        "put" | "stage_command" => {
            let command = payload["kind"].as_str().unwrap_or("PUT");
            format!("{command} needs access to the Snowflake stage and its files. A local binding cannot reproduce the command result.")
        }
        "alter_table" if let Some(name) = associated_metric(payload) => format!(
            "DuckDB has no metric associations or scheduler for {name}. Run the metric's SQL directly instead."
        ),
        other => format!("no rule converts node:{other} as a query"),
    }
}

fn namespace_reason(kind: &str, payload: &Value) -> Option<String> {
    let object @ ("DATABASE" | "SCHEMA") = payload["kind"].as_str()? else {
        return None;
    };
    if matches!(kind, "create_object") {
        let (clause, need) = match payload["source"].as_str()? {
            "REPLICA" => ("AS REPLICA", "a live relationship to the remote primary"),
            "SHARE" => ("FROM SHARE", "provider access and revocation"),
            "BACKUP SET" => (
                "FROM BACKUP SET",
                "the selected Snowflake backup and its contents",
            ),
            _ => return None,
        };
        return Some(format!(
            "CREATE {object} {clause} needs {need}. A local copy cannot reproduce that state."
        ));
    }
    let action = payload["action"].as_str()?;
    let need = match action {
        "ENABLE FAILOVER" | "DISABLE FAILOVER" => "account failover rights",
        "ENABLE REPLICATION" | "DISABLE REPLICATION" => {
            "a replication relationship with another account"
        }
        "PRIMARY" | "REFRESH" => "a synchronized primary and replica",
        "SET FEATURE POLICY" | "UNSET FEATURE POLICY" => "Snowflake policy enforcement",
        "ENABLE MANAGED ACCESS" | "DISABLE MANAGED ACCESS" => "Snowflake grant ownership rules",
        "SET" | "UNSET" => "the source properties, defaults and any inherited metadata",
        "RENAME" | "SWAP" => "all affected objects in the same local script",
        _ => return None,
    };
    Some(format!("ALTER {object} {action} needs {need}."))
}

/// Parse one Snowflake statement. Never forward a string to the target for execution.
fn literal_statement(text: &str, context: &Context<'_>) -> Option<Value> {
    use sqlbabel_parse::parsing::main::parse_source_within::parse_source_within;
    use sqlbabel_syntax::Dialect;
    let Ok(statements) =
        parse_source_within(text, Dialect::Snowflake, context.options.max_call_depth)
    else {
        return None;
    };
    let [statement] = statements.as_slice() else {
        return None;
    };
    let Ok(tree) = serde_json::to_value(statement) else {
        return None;
    };
    Some(tree)
}

/// Bind named strings as literal nodes, never by interpolating SQL text.
pub(super) fn constant_query(args: &[Value], context: &Context<'_>) -> Option<Value> {
    let [source, bindings @ ..] = args else {
        return None;
    };
    let LITERAL_STRING = source["literal"]["literal_type"].as_str()? else {
        return None;
    };
    let mut tree = literal_statement(source["literal"]["value"].as_str()?, context)?;
    let select = tree.get_mut("select")?.as_object_mut()?;
    if !unexpected_fields(select, &["expressions"]).is_empty() {
        return None;
    }
    let mut values: BTreeMap<&str, &Value> = BTreeMap::new();
    for binding in bindings {
        let named = &binding["named_argument"];
        let LITERAL_STRING = named["value"]["literal"]["literal_type"].as_str()? else {
            return None;
        };
        let name = named["name"]["name"].as_str()?;
        if !matches!(named["separator"].as_str(), Some("DArrow"))
            || named["name"]["quoted"].as_bool()?
            || values.insert(name, &named["value"]).is_some()
        {
            return None;
        }
    }
    for item in select.get_mut("expressions")?.as_array_mut()? {
        let expr = item.pointer_mut("/alias/this")?;
        if matches!(
            expr["literal"]["literal_type"].as_str(),
            Some(LITERAL_NUMBER | LITERAL_STRING)
        ) {
            continue;
        }
        let number = if expr.get("add").is_some() {
            integer_item(&expr["add"]["right"])?;
            &mut expr["add"]["left"]
        } else {
            expr
        };
        let function = number.get_mut("function")?.as_object_mut()?;
        if !unexpected_fields(function, &["name", "args"]).is_empty()
            || !function["name"].as_str()?.eq_ignore_ascii_case("TO_NUMBER")
            || context.schema.functions.contains_key("TO_NUMBER")
            || context.options.overrides.contains_key("TO_NUMBER")
        {
            return None;
        }
        let [arg] = function.get_mut("args")?.as_array_mut()?.as_mut_slice() else {
            return None;
        };
        let parameter = &arg["parameter"];
        if !matches!(parameter["style"].as_str(), Some("Colon"))
            || parameter["quoted"].as_bool()?
            || parameter["string_quoted"].as_bool()?
            || !parameter["expression"].is_null()
        {
            return None;
        }
        *arg = values.remove(parameter["name"].as_str()?)?.clone();
    }
    values.is_empty().then_some(tree)
}

fn immediate_read(payload: &Value, context: &Context<'_>) -> Option<Value> {
    let source = payload.pointer("/source/literal")?;
    if !unexpected_fields(payload.as_object()?, &["source"]).is_empty()
        || !matches!(
            source["literal_type"].as_str()?,
            LITERAL_STRING | crate::snowflake::conversion::constants::DOLLAR_STRING_KIND
        )
    {
        return None;
    }
    let body = source["value"].as_str()?.trim();
    let text = if body
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("declare"))
    {
        resultset_read(body)?
    } else {
        body
    };
    let tree = literal_statement(text, context)?;
    let select = tree.get("select")?.as_object()?;
    let [item] = list(select, "expressions") else {
        return None;
    };
    if !unexpected_fields(select, &["expressions"]).is_empty() || item.get("alias").is_some() {
        return None;
    }
    if let Some(operand) = item.pointer("/neg/this") {
        let name = format!("-{}", integer_item(operand)?);
        if !text.eq_ignore_ascii_case(&format!("SELECT {name}")) {
            return None;
        }
        let mut query = tree.clone();
        query["select"]["expressions"][0] = serde_json::json!({
            "alias": {"this": item, "alias": {"name": name, "quoted": true}}
        });
        return Some(query);
    }
    integer_item(item)?;
    Some(tree)
}

/// Only a local string read once into the result set returned by the block.
fn resultset_read(body: &str) -> Option<&str> {
    let (declaration, rest) = body.split_once('\'')?;
    let (query, tail) = rest.split_once('\'')?;
    let declaration = declaration.to_ascii_uppercase();
    let statement = declaration
        .strip_prefix("DECLARE ")?
        .strip_suffix(" VARCHAR DEFAULT ")?;
    let tail = tail.to_ascii_uppercase();
    let (result, execution) = tail.strip_prefix("; ")?.split_once(" RESULTSET; BEGIN ")?;
    for name in [statement, result] {
        if !name.starts_with(|c: char| c.is_ascii_alphabetic())
            || name.len() > OUTPUT_NAME_MAX_CHARS
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return None;
        }
    }
    if statement == result || query.contains('\\') {
        return None;
    }
    (execution
        == format!("{result} := (EXECUTE IMMEDIATE :{statement}); RETURN TABLE({result}); END;"))
    .then_some(query)
}

/// An association schedules a metric, unlike a direct call on a table projection.
fn associated_metric(payload: &Value) -> Option<String> {
    let action = payload.pointer("/actions/0/DataMetricFunction")?;
    if !action.get("kind")?.as_str()?.eq_ignore_ascii_case("ADD") {
        return None;
    }
    let metric = action.pointer("/items/0/name")?;
    if identifier_name(&metric["catalog"]).as_deref() != Some("SNOWFLAKE")
        || identifier_name(&metric["schema"]).as_deref() != Some("CORE")
    {
        return None;
    }
    let name = identifier_name(&metric["name"])?;
    matches!(
        name.as_str(),
        "ACCEPTED_VALUES"
            | "ACCEPTED_VALUES_PERCENT"
            | "REFERENTIAL_INTEGRITY_COUNT"
            | "ROW_COUNT_DIFFERENCE"
    )
    .then_some(name)
}

/// For each VALUES column, whether every row holds a non-NULL text or number literal there.
fn filled_columns(payload: &Value) -> Vec<bool> {
    let mut filled: Vec<bool> = Vec::new();
    let rows = payload
        .as_object()
        .map(|values| list(values, "expressions"));
    for (index, row) in rows.unwrap_or_default().iter().enumerate() {
        let cells = row
            .as_object()
            .map(|row| list(row, "expressions"))
            .unwrap_or_default();
        if index == 0 {
            filled = vec![true; cells.len()];
        }
        for (position, cell) in cells.iter().enumerate() {
            let literal = matches!(
                node_kind(cell),
                Some(("literal", literal))
                    if matches!(literal.get("literal_type").and_then(Value::as_str), Some("string" | "number"))
            );
            if let Some(slot) = filled.get_mut(position) {
                *slot &= literal;
            }
        }
    }
    filled
}

/// VALUES rows as the UNION ALL of one SELECT per row, its columns named COLUMN1, COLUMN2 and so on.
fn values_rows(payload: &Value) -> Result<Value, Refusal> {
    let construct = node_construct("values");
    let values = payload_object(payload, &construct)?;
    require_understood(values, &["expressions"], &construct)?;
    if list(values, "expressions").len() > VALUES_ROWS_LIMIT {
        return Err(outside_conditions(
            construct,
            format!(
                "VALUES with more than {VALUES_ROWS_LIMIT} rows, beyond the rows the conversion is \
                 checked with"
            ),
        ));
    }
    let mut selects: Vec<Value> = Vec::new();
    let mut width: Option<usize> = None;
    for row in list(values, "expressions") {
        let row = payload_object(row, &construct)?;
        require_understood(row, &["expressions"], &construct)?;
        let cells = list(row, "expressions");
        if *width.get_or_insert(cells.len()) != cells.len() || cells.is_empty() {
            return Err(outside_conditions(
                construct.clone(),
                "VALUES rows of different or no widths".to_owned(),
            ));
        }
        let expressions: Vec<Value> = cells
            .iter()
            .enumerate()
            .map(|(position, cell)| {
                json!({"alias": {
                    "alias": {"name": format!("{VALUES_COLUMN_PREFIX}{}", position + 1)},
                    "this": cell,
                }})
            })
            .collect();
        selects.push(json!({"select": {"expressions": expressions}}));
    }
    balanced_union(selects).ok_or_else(|| missing(construct, "VALUES without rows".to_owned()))
}

/// The rows' UNION ALL in order, paired level by level so it nests log2(rows) deep, not one per row.
fn balanced_union(mut selects: Vec<Value>) -> Option<Value> {
    while selects.len() > 1 {
        let mut rows = selects.into_iter();
        let mut paired: Vec<Value> = Vec::new();
        while let Some(left) = rows.next() {
            paired.push(match rows.next() {
                Some(right) => union_all(left, right),
                None => left,
            });
        }
        selects = paired;
    }
    selects.pop()
}

/// `left UNION ALL right`, moving both trees in: `json!` would copy `left`, once per row.
fn union_all(left: Value, right: Value) -> Value {
    let union = Map::from_iter([
        ("all".to_owned(), Value::Bool(true)),
        ("left".to_owned(), left),
        ("right".to_owned(), right),
    ]);
    Value::Object(Map::from_iter([("union".to_owned(), Value::Object(union))]))
}

pub(super) fn convert_select(
    select: &Payload,
    request: QueryRequest<'_>,
    indexed: bool,
) -> Result<ConvertedQuery, Refusal> {
    let _rule = request.context.log.rule(SELECT);
    let projected = super::decimal_readers::project(select, request.context);
    select_body(
        projected.as_ref().unwrap_or(select),
        request,
        indexed,
        projected.is_some(),
    )
}

fn select_body(
    select: &Payload,
    QueryRequest {
        outer,
        context,
        output,
    }: QueryRequest<'_>,
    indexed: bool,
    decimal_text: bool,
) -> Result<ConvertedQuery, Refusal> {
    let outermost = context.result_order;
    let (with_sql, mut context) = convert_with(select, outer, context)?;
    if let Some((sql, columns)) = super::minhash::read(select, &context) {
        return Ok((format!("{with_sql}{sql}"), columns));
    }
    context.sequence_input = sequence_input(select, &context);
    let walk;
    let (select, from_sql, relations) = match select.get("connect") {
        Some(connect) if !connect.is_null() => {
            walk = hierarchy(select, outer, &context)?;
            (&walk.select, walk.from_sql.clone(), walk.relations.clone())
        }
        _ => {
            let (from_sql, relations) = convert_from(select, outer, &context, indexed)?;
            (select, from_sql, relations)
        }
    };
    let mut scope = Scope::new(relations, outer);
    scope.grouped = select.get("group_by").is_some_and(|group| !group.is_null());
    let mut grouped_variants = variant_group_keys(
        select,
        Site {
            scope: &scope,
            context: &context,
            placement: Placement::ROW,
        },
    )?;
    let group_positions = group_positions(select, &scope);
    let mut names: Vec<Option<String>> = Vec::new();
    let mut outputs: Vec<(String, Emitted)> = Vec::new();
    let mut suffixed_item: Option<&Value> = None;
    let mut origins: Vec<&Value> = Vec::new();
    for (index, item) in list(select, "expressions").iter().enumerate() {
        let site = Site {
            scope: &scope,
            context: &context,
            placement: Placement {
                order_free: context.free_projections,
                suffixed: true,
                ..Placement::PROJECTION
            },
        };
        for (name, emitted) in convert_projection(
            item,
            site,
            (output.named, decimal_text),
            output.order_only && index + 1 == list(select, "expressions").len(),
        )? {
            if emitted.suffixed {
                suffixed_item.get_or_insert(item);
            }
            outputs.push((name.clone().unwrap_or_default(), emitted));
            names.push(name);
            origins.push(item);
        }
        scope.aliases = outputs.clone();
    }
    super::set_operations::tag_key(output.key_only, &mut outputs, &context)?;
    let mut positioned: Vec<usize> = Vec::new();
    for ((index, (_, emitted)), position) in outputs.iter_mut().enumerate().zip(1_u64..) {
        if group_positions.contains(&position)
            && emitted.data_type == SnowflakeType::SemiStructured
            && !emitted.is_variant_held()
        {
            let grouped =
                canonical_variant(emitted.clone(), &node_construct("group_by"), &context)?;
            grouped_variants.push((emitted.sql.clone(), grouped.sql.clone()));
            *emitted = grouped;
            positioned.push(index);
        }
    }
    let literals = outermost
        && unexpected_fields(select, &["expressions"]).is_empty()
        && origins
            .iter()
            .all(|item| integer_projection(item).is_some());
    let mut items: Vec<String> = Vec::with_capacity(outputs.len());
    for (index, ((_, emitted), name)) in outputs.iter_mut().zip(&names).enumerate() {
        if !positioned.contains(&index) {
            for (converted, grouped) in &grouped_variants {
                emitted.sql = emitted.sql.replace(converted.as_str(), grouped);
            }
        }
        items.push(select_item(
            emitted,
            name.as_deref().filter(|_| output.written),
            (origins[index], is_bare(output.bare, index), literals),
            &context,
        ));
    }
    let columns = projected_columns(&outputs, &scope);
    if output.named {
        let refused_because = match !context.free_projections && outer.is_none() {
            false => Some(NESTED_REPEAT),
            true if NAME_READING_CLAUSES
                .iter()
                .any(|clause| select.get(*clause).is_some_and(|value| !value.is_null()))
                || order_reads_output(select, &columns) =>
            {
                Some(CLAUSE_REPEAT)
            }
            true if columns
                .iter()
                .any(|column| column.data_type == SnowflakeType::SemiStructured) =>
            {
                Some(WRAPPED_REPEAT)
            }
            true => None,
        };
        require_distinct_items(&columns, &origins, refused_because, &context)?;
    }
    let grouped_all = match select.get("group_by").and_then(Value::as_object) {
        Some(group) if flag(group, "all") => group_all_positions(select).unwrap_or_default(),
        _ => Vec::new(),
    };
    let suffix_read = (!context.free_projections || flag(select, "distinct"))
        || outputs.iter().zip(1_u64..).any(|((_, emitted), position)| {
            emitted.suffixed
                && (group_positions.contains(&position) || grouped_all.contains(&position))
        });
    if let Some(item) = suffixed_item.filter(|_| suffix_read) {
        return Err(context.locator.placed(
            outside_conditions(
                function_construct(SYSTEM_TYPEOF_NAME),
                TYPE_SUFFIX_UNREMOVED.to_owned(),
            ),
            item,
        ));
    }
    let distinct = match flag(select, "distinct") {
        true if outputs.iter().any(|(_, emitted)| {
            emitted.is_variant_held() && emitted.leaf_kind != Some(LeafKind::FloatContainer)
        }) =>
        {
            return Err(outside_conditions(
                node_construct("distinct"),
                VARIANT_HELD_UNREAD.to_owned(),
            ));
        }
        true if outputs
            .iter()
            .any(|(_, emitted)| emitted.data_type == SnowflakeType::SemiStructured) =>
        {
            let _rule = context.log.rule(DISTINCT);
            let construct = node_construct("distinct");
            items.clear();
            for (name, emitted) in &mut outputs {
                if emitted.data_type == SnowflakeType::SemiStructured && !emitted.is_variant_held()
                {
                    *emitted = canonical_variant(emitted.clone(), &construct, &context)?;
                }
                items.push(projected_sql(
                    Some(name.as_str()).filter(|name| output.written && !name.is_empty()),
                    emitted,
                    &context,
                ));
            }
            scope.aliases = outputs.clone();
            "DISTINCT "
        }
        true => {
            let _rule = context.log.rule(DISTINCT);
            "DISTINCT "
        }
        false => "",
    };
    if !distinct.is_empty() && outputs.iter().any(|(_, emitted)| emitted.unordered) {
        items = distinct_checked(&outputs, output.written, &context)?;
    }
    let tail = select_tail(
        select,
        &scope,
        &context,
        (&outputs, &grouped_variants, outermost),
    )?;
    Ok((
        format!(
            "{with_sql}SELECT {distinct}{}{from_sql}{tail}",
            items.join(", ")
        ),
        columns,
    ))
}

/// Types and provenance visible to a query reading these projections.
fn projected_columns(outputs: &[(String, Emitted)], scope: &Scope<'_>) -> Vec<ColumnSpec> {
    let plain = scope.relations.len() <= 1 && !scope.grouped;
    outputs
        .iter()
        .map(|(name, emitted)| ColumnSpec {
            holding: emitted.held,
            untainted: emitted.untainted,
            sourced: emitted.sourced,
            leaf_kind: emitted.leaf_kind,
            utc_offset: emitted.utc_offset,
            declared_offsets: emitted.declared.clone(),
            not_null: plain && (emitted.not_null || emitted.literal.is_some()),
            unordered: emitted.unordered,
            suffixed: emitted.suffixed,
            varchar_name: emitted.varchar_name.clone(),
            ..ColumnSpec::new(name.clone(), emitted.data_type)
        })
        .collect()
}

/// SELECT DISTINCT items where an unordered array of several distinct elements in a repeated row raises.
fn distinct_checked(
    outputs: &[(String, Emitted)],
    written: bool,
    context: &Context<'_>,
) -> Result<Vec<String>, Refusal> {
    let windowed = outputs
        .iter()
        .any(|(_, emitted)| emitted.sql.contains(WINDOW_MARKER));
    let partition: Vec<&str> = outputs
        .iter()
        .map(|(_, emitted)| emitted.sql.as_str())
        .collect();
    let repeated = format!("count(*) OVER (PARTITION BY {}) > 1", partition.join(", "));
    let mut items: Vec<String> = Vec::with_capacity(outputs.len());
    for (name, emitted) in outputs {
        let name = Some(name.as_str()).filter(|name| written && !name.is_empty());
        if !emitted.unordered {
            items.push(projected_sql(name, emitted, context));
            continue;
        }
        let checked = order_checked(emitted.clone(), context)?;
        let value = match windowed {
            true => checked,
            false => Emitted {
                sql: format!(
                    "(CASE WHEN {repeated} THEN {} ELSE {} END)",
                    checked.sql, emitted.sql
                ),
                ..emitted.clone()
            },
        };
        items.push(projected_sql(name, &value, context));
    }
    Ok(items)
}

/// Only mark a closed projection when every cast is covered by a bounded integer step.
fn integer_projection(item: &Value) -> Option<(&'static str, &str, bool)> {
    let value = item.pointer("/alias/this").unwrap_or(item);
    let negated = value.pointer("/neg/this");
    let digits = integer_item(negated.unwrap_or(value))?;
    Some((
        *INTEGER_CASTS.get(digits.len() - 1)?,
        digits,
        negated.is_some(),
    ))
}

/// Preserve bare integer projections and mark only casts the reader actually emitted.
fn select_item(
    emitted: &Emitted,
    name: Option<&str>,
    (origin, bare, literals): (&Value, bool, bool),
    context: &Context<'_>,
) -> String {
    let sql = if bare && let Some(digits) = integer_item(origin) {
        digits.to_owned()
    } else if literals
        && let Some((id, digits, negative)) = integer_projection(origin)
        && let Some(inner) = if negative {
            emitted
                .sql
                .strip_prefix("(-")
                .and_then(|sql| sql.strip_suffix(')'))
        } else {
            Some(emitted.sql.as_str())
        }
        && let Some(marked) = marked_as(id, (&[digits], &[]), inner, context.log)
    {
        if negative {
            format!("(-{marked})")
        } else {
            marked
        }
    } else {
        return projected_sql(name, emitted, context);
    };
    projected_sql(
        name,
        &Emitted {
            sql,
            ..emitted.clone()
        },
        context,
    )
}

fn projected_sql(name: Option<&str>, emitted: &Emitted, context: &Context<'_>) -> String {
    match name {
        Some(name) => format!(
            "{} AS {}",
            emitted.sql,
            quoted_identifier(name, context.log)
        ),
        None => emitted.sql.clone(),
    }
}

/// WHERE, GROUP BY, HAVING, QUALIFY, ORDER BY with the result's FLATTEN order after its written keys when `outermost`, and LIMIT.
fn select_tail(
    select: &Payload,
    scope: &Scope<'_>,
    context: &Context<'_>,
    (outputs, grouped_variants, outermost): (&[(String, Emitted)], &[Regrouped], bool),
) -> Result<String, Refusal> {
    let regrouped = |mut sql: String| {
        for (converted, grouped) in grouped_variants {
            sql = sql.replace(converted.as_str(), grouped);
        }
        sql
    };
    let site = Site {
        scope,
        context,
        placement: Placement::ROW,
    };
    let mut sql = String::new();
    if let Some(condition) = clause_condition(select, "where_clause") {
        let _rule = context.log.rule(WHERE);
        sql.push_str(&format!(
            " WHERE {}",
            condition_sql(condition, site.placed(Placement::FILTER))?
        ));
    }
    let mut grand_total = false;
    if select.get("group_by").is_some_and(|group| !group.is_null()) {
        let _rule = context.log.rule(GROUP_BY);
        let held: Vec<bool> = outputs
            .iter()
            .map(|(_, emitted)| emitted.is_variant_held())
            .collect();
        let (clause, totals) = group_by(select, site, &held)?;
        sql.push_str(&clause);
        grand_total = totals;
    }
    if grand_total {
        sql.push_str(" HAVING count(*) > 0");
    }
    if let Some(condition) = clause_condition(select, "having") {
        let _rule = context.log.rule(HAVING);
        let site = site.placed(Placement::GROUPED);
        check_having_names(select, condition, site, outputs)?;
        let test = regrouped(condition_sql(condition, site)?);
        if grand_total {
            sql.push_str(&format!(" AND ({test})"));
        } else {
            sql.push_str(&format!(" HAVING {test}"));
        }
    }
    if let Some(condition) = clause_condition(select, "qualify") {
        let _rule = context.log.rule(QUALIFY);
        let site = site.placed(Placement::PROJECTION);
        sql.push_str(&format!(
            " QUALIFY {}",
            regrouped(condition_sql(condition, site)?)
        ));
    }
    let tie_keys = super::flatten::result_order(select, (scope, outermost), context);
    sql.push_str(&regrouped(order_and_limit(
        select,
        site,
        (outputs, &tie_keys),
    )?));
    Ok(sql)
}

/// Only the last alias of the final CTE can have no later readers in the WITH list or projection.
fn window_key_only(select: &Payload, cte: &Payload, name: &str) -> bool {
    let Some(body) = cte
        .get("this")
        .and_then(|node| node.get("select"))
        .and_then(Value::as_object)
    else {
        return false;
    };
    let Some(alias) = list(body, "expressions")
        .last()
        .and_then(|item| item.get("alias"))
    else {
        return false;
    };
    if alias.pointer("/this/case").is_none()
        || !list(cte, "columns").is_empty()
        || !unexpected_fields(body, &["expressions", "from"]).is_empty()
        || !unexpected_fields(
            select,
            &["expressions", "from", "with", "qualify", "order_by"],
        )
        .is_empty()
    {
        return false;
    }
    let Some(key) = alias.get("alias").and_then(identifier_name) else {
        return false;
    };
    let Some(from) = select.get("from").and_then(Value::as_object) else {
        return false;
    };
    let [table] = list(from, "expressions") else {
        return false;
    };
    if table
        .pointer("/table/name")
        .and_then(identifier_name)
        .as_deref()
        != Some(name)
    {
        return false;
    }
    window_reads(select, &key)
}

/// Walk every consumer, skipping only direct references in a window's ORDER BY list.
fn window_reads(select: &Payload, key: &str) -> bool {
    let reads = |node: &Value| {
        node.pointer("/column/name")
            .and_then(identifier_name)
            .as_deref()
            == Some(key)
    };
    let mut pending: Vec<_> = ["expressions", "qualify", "order_by"]
        .iter()
        .filter_map(|field| select.get(*field))
        .collect();
    let mut seen = false;
    while let Some(node) = pending.pop() {
        if reads(node) || node.get("star").is_some() || node.get("select").is_some() {
            return false;
        }
        if let Some(window) = node.get("window_function") {
            pending.extend(window.get("this"));
            let Some(over) = window.get("over").and_then(Value::as_object) else {
                return false;
            };
            pending.extend(over.get("partition_by"));
            pending.extend(over.get("frame"));
            for item in list(over, "order_by") {
                if item.get("this").is_some_and(reads) {
                    seen = true;
                } else {
                    pending.push(item);
                }
            }
        } else if let Some(fields) = node.as_object() {
            pending.extend(fields.values());
        } else if let Some(items) = node.as_array() {
            pending.extend(items);
        }
    }
    seen
}

/// Snowflake permits omitting RECURSIVE and mixing recursive and ordinary members.
fn self_references(query: &Value, name: &str) -> usize {
    let mut references = 0;
    let mut pending = vec![query];
    while let Some(node) = pending.pop() {
        if let Some(fields) = node.as_object() {
            if let Some(table) = fields.get("table")
                && table.get("name").and_then(identifier_name).as_deref() == Some(name)
                && table["schema"].is_null()
                && table["catalog"].is_null()
            {
                references += 1;
            }
            pending.extend(fields.values());
        } else if let Some(items) = node.as_array() {
            pending.extend(items);
        }
    }
    references
}

/// DuckDB fixes column types from the anchor. Widen numbers without dropping fractional digits.
fn recursive_union(
    cte: &Payload,
    name: &str,
    context: &Context<'_>,
) -> Result<ConvertedQuery, Refusal> {
    let construct = node_construct("with");
    let refuse = || {
        outside_conditions(
            construct.clone(),
            "expected a recursive UNION ALL with named, compatible scalar columns".to_owned(),
        )
    };
    let union = cte
        .get("this")
        .and_then(|q| q.get("union"))
        .and_then(Value::as_object)
        .ok_or_else(refuse)?;
    require_understood(union, &["left", "right", "all"], &construct)?;
    if !flag(union, "all") || context.ctes.iter().any(|(existing, _)| existing == name) {
        return Err(refuse());
    }
    let names = list(cte, "columns");
    let branch = |side: &str, scope: &Context<'_>| {
        let query = field(union, side, &construct)?;
        let select = query
            .get("select")
            .and_then(Value::as_object)
            .ok_or_else(refuse)?;
        let step = matches!(side, "right");
        if self_references(query, name) != usize::from(step) {
            return Err(refuse());
        }
        if step {
            require_understood(
                select,
                &["expressions", "from", "joins", "where_clause"],
                &construct,
            )?;
        }
        let mut pending: Vec<_> = select.values().filter(|_| step).collect();
        while let Some(node) = pending.pop() {
            if let Some(fields) = node.as_object() {
                if [
                    "select",
                    "window",
                    "window_function",
                    "subquery",
                    "aggregate_function",
                    "count",
                    "min",
                    "max",
                    "avg",
                    "sum",
                ]
                .iter()
                .any(|key| fields.contains_key(*key) && !fields[*key].is_null())
                {
                    return Err(refuse());
                }
                pending.extend(fields.values());
            } else if let Some(items) = node.as_array() {
                pending.extend(items);
            }
        }
        let (sql, columns) = convert_query(query, None, scope, false)?;
        if names.is_empty() || names.len() != columns.len() {
            return Err(refuse());
        }
        Ok((sql, columns))
    };
    let (anchor, mut columns) = branch("left", context)?;
    let mut seeds: Vec<String> = Vec::new();
    let mut aliases: Vec<String> = Vec::new();
    for (column, alias) in columns.iter_mut().zip(names) {
        let key = identifier_name(alias).ok_or_else(refuse)?;
        let quoted = quoted_identifier(&key, context.log);
        aliases.push(quoted.clone());
        let ty = match column.data_type {
            SnowflakeType::Number { scale, .. } => {
                seeds.push(format!("{quoted}::DECIMAL(38,{scale})"));
                SnowflakeType::Number {
                    precision: sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION,
                    scale,
                }
            }
            ty @ (SnowflakeType::Date
            | SnowflakeType::Time { .. }
            | SnowflakeType::TimestampNtz { .. }
            | SnowflakeType::TimestampTz { .. }
            | SnowflakeType::TimestampLtz { .. }
            | SnowflakeType::Varchar
            | SnowflakeType::Boolean
            | SnowflakeType::Float
            | SnowflakeType::Binary) => {
                seeds.push(quoted);
                ty
            }
            _ => return Err(refuse()),
        };
        *column = ColumnSpec::new(key, ty);
    }
    let mut step = context.clone();
    step.ctes.push((name.to_owned(), columns.clone()));
    if columns
        .iter()
        .any(|c| matches!(c.data_type, SnowflakeType::TimestampNtz { .. }))
    {
        let probe = Context {
            log: &Default::default(),
            ..step.clone()
        };
        let inferred = suspended(|| branch("right", &probe))?.1;
        let expressions = union["right"]["select"]["expressions"]
            .as_array()
            .ok_or_else(refuse)?;
        for (index, ((seed, column), value)) in
            seeds.iter_mut().zip(&mut columns).zip(inferred).enumerate()
        {
            if let (
                SnowflakeType::TimestampNtz { precision: a },
                SnowflakeType::TimestampNtz { precision: b },
            ) = (column.data_type, value.data_type)
                && b > a
            {
                if expressions.len() != names.len() {
                    return Err(refuse());
                }
                let expr = &expressions[index];
                let operation = expr.get("alias").map_or(expr, |alias| &alias["this"]);
                let key = shape_construct(operation);
                if !context
                    .options
                    .divergences
                    .get(sqlbabel_policy::policy::constants::TIMESTAMP_RANGE)
                    .is_some_and(|allowed| allowed.constructs.contains(&key))
                {
                    return Err(refuse());
                }
                let mark = context.log.divergence_mark();
                *seed = temporal_cast(
                    seed,
                    (column.data_type, value.data_type),
                    (context, &construct),
                )
                .map_err(|reason| outside_conditions(construct.clone(), reason))?;
                context
                    .log
                    .place_divergences(mark, context.locator.locate(&names[index]));
                column.data_type = value.data_type;
            }
        }
        step.ctes.pop();
        step.ctes.push((name.to_owned(), columns.clone()));
    }
    let (recursive, next) = branch("right", &step)?;
    for (seed, value) in columns.iter().zip(next) {
        if seed.data_type != value.data_type
            && !matches!(
                (seed.data_type, value.data_type),
                (
                    SnowflakeType::Number { scale: a, .. },
                    SnowflakeType::Number { scale: b, .. }
                ) if a == b
            )
        {
            return Err(refuse());
        }
    }
    let widened = if columns
        .iter()
        .all(|c| matches!(c.data_type, SnowflakeType::Number { scale: 0, .. }))
    {
        format!("SELECT COLUMNS(*)::DECIMAL(38,0) FROM ({anchor})")
    } else {
        format!(
            "SELECT {} FROM ({anchor}) AS seed({})",
            seeds.join(", "),
            aliases.join(", ")
        )
    };
    Ok((format!("{widened} UNION ALL ({recursive})"), columns))
}

/// WITH: each CTE converted in turn, each visible to the ones after it.
pub(crate) fn convert_with<'a>(
    select: &Payload,
    outer: Option<&Scope<'_>>,
    context: &Context<'a>,
) -> Result<(String, Context<'a>), Refusal> {
    let mut extended = Context {
        result_order: false,
        ..context.clone()
    };
    let Some(with) = select.get("with").filter(|with| !with.is_null()) else {
        return Ok((String::new(), extended));
    };
    let construct = node_construct("with");
    let with = payload_object(with, &construct)?;
    require_understood(with, &["ctes", "recursive"], &construct)?;
    let mut recursive = flag(with, "recursive");
    let fixture = |name: &str| {
        outer.is_none()
            && context
                .options
                .fixture
                .as_ref()
                .is_some_and(|fixture| fixture.relation.eq_ignore_ascii_case(name))
    };
    let names: Vec<Option<String>> = list(with, "ctes")
        .iter()
        .map(|cte| cte.get("alias").and_then(identifier_name))
        .collect();
    let only_fixture = names.iter().flatten().all(|name| fixture(name));
    let _rule = (!only_fixture).then(|| context.log.rule(COMMON_TABLE));
    let mut parts: Vec<String> = Vec::new();
    for (index, cte) in list(with, "ctes").iter().enumerate() {
        let cte = payload_object(cte, &construct)?;
        require_understood(cte, &["alias", "this", "columns"], &construct)?;
        let name = identifier_name(field(cte, "alias", &construct)?)
            .ok_or_else(|| missing(construct.clone(), "a CTE has no name".to_owned()))?;
        let _muted = fixture(&name).then(|| context.log.muted());
        let (delayed, clocks) = delayed_clocks(select).unzip();
        let body = field(cte, "this", &construct)?;
        let (sql, mut columns) = if body.get("union").is_some() && self_references(body, &name) != 0
        {
            recursive = true;
            recursive_union(cte, &name, &extended)?
        } else {
            convert_output(
                delayed.as_ref().unwrap_or(body),
                outer,
                &Context {
                    fixture_body: extended.fixture_body || fixture(&name),
                    ..extended.projecting(true)
                },
                Output {
                    named: true,
                    written: true,
                    bare: 0,
                    order_only: index + 1 == names.len() && window_key_only(select, cte, &name),
                    key_only: false,
                },
            )?
        };
        extended.clock_columns = clocks.unwrap_or_default();
        let renamed = list(cte, "columns");
        let mut column_list = String::new();
        if !renamed.is_empty() {
            if renamed.len() != columns.len() {
                return Err(unresolved(
                    "a CTE column list does not match its query's columns".to_owned(),
                ));
            }
            let mut quoted: Vec<String> = Vec::with_capacity(renamed.len());
            for (column, alias) in columns.iter_mut().zip(renamed) {
                column.name = identifier_name(alias).ok_or_else(|| {
                    missing(construct.clone(), "a CTE column has no name".to_owned())
                })?;
                quoted.push(quoted_identifier(&column.name, context.log));
            }
            if let Some((index, refusal)) = repeated_name(&columns, Some(NESTED_REPEAT)) {
                return Err(context.locator.placed(refusal, &renamed[index]));
            }
            column_list = format!("({})", quoted.join(", "));
        }
        parts.push(format!(
            "{}{column_list} AS ({sql})",
            quoted_identifier(&name, context.log)
        ));
        let columns = match fixture(&name) {
            true => sourced_columns(columns),
            false => columns,
        };
        if !context.schema.functions.is_empty() {
            extended.cte_sql.push(parts[index].clone());
        }
        extended.ctes.push((name, columns));
    }
    let keyword = if recursive { "WITH RECURSIVE" } else { "WITH" };
    Ok((format!("{keyword} {} ", parts.join(", ")), extended))
}

/// A case's input fixture stands in for a source table: its VARIANTs are trusted to hold JSON.
fn sourced_columns(columns: Vec<ColumnSpec>) -> Vec<ColumnSpec> {
    columns
        .into_iter()
        .map(|column| ColumnSpec {
            sourced: column.sourced || column.data_type == SnowflakeType::SemiStructured,
            ..column
        })
        .collect()
}

fn convert_projection(
    item: &Value,
    site: Site<'_>,
    (named, decimal_text): (bool, bool),
    order_only: bool,
) -> Result<Vec<Projected>, Refusal> {
    if paired_not_in(item) {
        return Err(site.context.locator.placed(
            outside_conditions(
                node_construct("in"),
                "projecting two NOT IN probes of the same subquery joined by OR can return FALSE \
                 in Snowflake where DuckDB returns NULL"
                    .to_owned(),
            ),
            item,
        ));
    }
    match node_kind(item) {
        Some(("star", payload)) => star(payload, site, true),
        Some(("annotated", payload)) => {
            let construct = node_construct("annotated");
            let _rule = site.context.log.rule(COMMENT);
            let annotated = payload_object(payload, &construct)?;
            require_understood(annotated, &["this", "trailing_comments"], &construct)?;
            convert_projection(
                field(annotated, "this", &construct)?,
                site,
                (named, decimal_text),
                order_only,
            )
            .map_err(|refusal| site.context.locator.placed(refusal, item))
        }
        Some(("alias", payload)) => {
            let _rule = site.context.log.rule(ALIAS);
            let construct = node_construct("alias");
            let alias = payload_object(payload, &construct)?;
            require_understood(alias, &["this", "alias"], &construct)?;
            let name = identifier_name(field(alias, "alias", &construct)?)
                .ok_or_else(|| missing(construct.clone(), "an alias has no name".to_owned()))?;
            let this = field(alias, "this", &construct)?;
            if glued_to_number(site.context.locator.source_text(item).as_deref(), this) {
                return Err(site
                    .context
                    .locator
                    .placed(outside_conditions(construct, GLUED_ALIAS.to_owned()), item));
            }
            let mut emitted = if order_only {
                ordering_case(this, site)
            } else {
                super::super::expressions::strings::returned_collation(this, site)
            }
            .unwrap_or_else(|| convert_held(this, site))?;
            if decimal_text {
                emitted.sql = format!(
                    "regexp_replace(regexp_replace({}, '(\\.[0-9]*?)0+$', '\\1'), '\\.$', '')",
                    emitted.sql
                );
            }
            Ok(vec![(Some(name), emitted)])
        }
        Some(("column", payload)) => {
            let name = payload.get("name").and_then(identifier_name);
            Ok(vec![(name, convert_held(item, site)?)])
        }
        Some((kind, _)) => {
            let emitted = convert_held(item, site)?;
            if !named {
                return Ok(vec![(None, emitted)]);
            }
            let locator = site.context.locator;
            let text_of = |node: &Value| locator.source_text(node);
            let written = match kind {
                "j_s_o_n_extract" => variant_key_text(item, locator).filter(|text| text.is_ascii()),
                "literal"
                    if item
                        .pointer("/literal/literal_type")
                        .and_then(Value::as_str)
                        == Some(LITERAL_STRING) =>
                {
                    literal_text(item, locator)
                }
                _ => locator
                    .source_text(item)
                    .or_else(|| literal_text(item, locator))
                    .filter(|text| text.is_ascii() && recorded_name_shape(item, &text_of)),
            };
            match written.and_then(output_name) {
                Some(name) => {
                    let _rule = site.context.log.rule(ALIAS);
                    Ok(vec![(Some(name), emitted)])
                }
                None => Err(Refusal {
                    location: site.context.locator.locate_written(item),
                    ..missing(
                        Construct::new(ConstructFamily::Syntax, UNALIASED_OUTPUT_NAME_CONSTRUCT),
                        match UNALIASED_QUOTED_KINDS.contains(&kind) {
                            true => UNALIASED_QUOTED_NAME.to_owned(),
                            false => UNALIASED_TEXT_NAME.to_owned(),
                        },
                    )
                }),
            }
        }
        None => Err(missing(
            node_construct("unknown"),
            "a select item has an unexpected shape".to_owned(),
        )),
    }
}

/// Whether the alias item written as `written` follows its number `this` with no space, as `0x1F`.
fn glued_to_number(written: Option<&str>, this: &Value) -> bool {
    let Some(("literal", payload)) = node_kind(this) else {
        return false;
    };
    let value = payload
        .get("value")
        .and_then(Value::as_str)
        .unwrap_or_default();
    payload.get("literal_type").and_then(Value::as_str) == Some(LITERAL_NUMBER)
        && !value.is_empty()
        && written
            .and_then(|written| written.strip_prefix(value))
            .and_then(|rest| rest.chars().next())
            .is_some_and(|next| next.is_ascii_alphabetic() || next == '_')
}

/// Snowflake's name for an unaliased item written as `text`: it upper-cased, cut at 255 characters.
fn output_name(text: String) -> Option<String> {
    let recorded = !text.is_empty()
        && text.trim() == text
        && !text.contains("--")
        && !text.contains('\r')
        && !text.contains(" (")
        && text.matches('\n').count() <= 1;
    recorded.then(|| {
        text.to_uppercase()
            .chars()
            .take(OUTPUT_NAME_MAX_CHARS)
            .collect()
    })
}

/// A literal's written text: a number as parsed, a plain string quoted, NULL, TRUE or FALSE.
fn literal_text(item: &Value, locator: &Locator<'_>) -> Option<String> {
    match node_kind(item)? {
        ("literal", payload) => {
            let value = payload.get("value")?.as_str()?;
            let keyword = match payload.get("literal_type")?.as_str()? {
                LITERAL_NUMBER => return Some(value.to_owned()),
                LITERAL_STRING => {
                    let printable = value
                        .chars()
                        .all(|ch| matches!(ch, ' '..='~' | 'À'..='Þ' | 'à'..='ÿ') && ch != '\\');
                    if !printable
                        || ((!value.is_ascii() || value.contains('\''))
                            && (locator.source().contains(['\\', '$'])
                                || locator.written_literal(item)?.is_empty()))
                    {
                        return None;
                    }
                    return Some(format!("'{}'", value.replace('\'', "''")));
                }
                LITERAL_DATE => "DATE",
                LITERAL_TIMESTAMP => "TIMESTAMP",
                _ => return None,
            };
            spelled_once(item, locator, value).then(|| format!("{keyword} '{value}'"))
        }
        ("boolean", payload) => Some(
            match payload.get("value")?.as_bool()? {
                true => "TRUE",
                false => "FALSE",
            }
            .to_owned(),
        ),
        ("null", _) => Some("NULL".to_owned()),
        _ => None,
    }
}

/// Expand a star in source order. Only a SELECT item can change its expressions or names.
pub(crate) fn star(
    payload: &Value,
    site: Site<'_>,
    projection: bool,
) -> Result<Vec<Projected>, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(STAR);
    let construct = node_construct("star");
    let star = payload_object(payload, &construct)?;
    let allowed: &[&str] = if projection {
        &["table", "except", "ilike", "replace", "rename"]
    } else {
        &["table", "except", "ilike"]
    };
    require_understood(star, allowed, &construct)?;
    let qualifier = star.get("table").and_then(identifier_name);
    let excluded: Vec<String> = list(star, "except")
        .iter()
        .map(|name| {
            identifier_name(name).ok_or_else(|| {
                outside_conditions(
                    construct.clone(),
                    "an EXCLUDE entry without a name".to_owned(),
                )
            })
        })
        .collect::<Result<Vec<String>, Refusal>>()?;
    if !excluded.is_empty() && site.context.options.quoted_exclusions {
        return Err(outside_conditions(
            construct,
            "an EXCLUDE list where the source quotes a name, a quoting the parsed tree does not keep"
                .to_owned(),
        ));
    }
    let relations = star_relations(site.scope, qualifier.as_deref(), SNOWFLAKE_TO_DUCKDB)?;
    if relations
        .iter()
        .any(|relation| relation.alias.starts_with(USING_ALIAS_PREFIX))
    {
        return Err(outside_conditions(
            construct.clone(),
            "a star over a FULL or RIGHT JOIN USING, whose merged keys Snowflake lists first"
                .to_owned(),
        ));
    }
    if relations.iter().any(|relation| reads_hidden(relation)) {
        return Err(outside_conditions(
            construct.clone(),
            "a star over a generator or a CONNECT BY walk".to_owned(),
        ));
    }
    let merged = |relation: &ScopeRelation, name: &String| {
        qualifier.is_none() && relation.merged.contains(name)
    };
    let first_key = match relations.as_slice() {
        [_, joined] if qualifier.is_none() && joined.merged.len() == 1 => joined.merged.first(),
        _ => None,
    };
    if qualifier.is_none() && first_key.is_none() {
        require_leading_keys(&relations, &construct)?;
    }
    let mut read: Vec<&String> = Vec::new();
    for relation in &relations {
        for column in &relation.columns {
            if !merged(relation, &column.name) {
                read.push(&column.name);
            }
        }
    }
    for name in &excluded {
        if !read.contains(&name) {
            return Err(outside_conditions(
                construct.clone(),
                format!("EXCLUDE names `{name}`, which the star does not read"),
            ));
        }
        if read.iter().filter(|column| **column == name).count() > 1 {
            return Err(outside_conditions(
                construct.clone(),
                format!(
                    "EXCLUDE names `{name}`, which several of the star's sources hold: Snowflake \
                     was recorded rejecting it as ambiguous"
                ),
            ));
        }
    }
    let pattern = star.get("ilike").and_then(Value::as_str);
    if pattern.is_some_and(|p| {
        !p.is_ascii() || p.contains('\\') || read.iter().any(|name| !name.is_ascii())
    }) {
        return Err(outside_conditions(
            construct,
            "star ILIKE needs ASCII names and a plain ASCII pattern without escapes".to_owned(),
        ));
    }
    let selected =
        |name: &String| !excluded.contains(name) && pattern.is_none_or(|p| ilike_matches(p, name));
    read.retain(|name| selected(name));
    if pattern.is_some() && read.is_empty() {
        return Err(outside_conditions(
            construct,
            "star ILIKE matches no column".to_owned(),
        ));
    }
    let target = |identifier: &Value, modifier: &str| {
        let name = identifier_name(identifier)
            .ok_or_else(|| missing(construct.clone(), format!("{modifier} needs a column name")))?;
        if read.iter().filter(|column| column.as_str() == name).count() != 1 {
            return Err(outside_conditions(
                construct.clone(),
                format!("{modifier} needs exactly one selected column named `{name}`"),
            ));
        }
        Ok(name)
    };
    let mut replacements: BTreeMap<String, &Value> = BTreeMap::new();
    for entry in list(star, "replace") {
        let alias = payload_object(entry, &construct)?;
        require_understood(alias, &["this", "alias"], &construct)?;
        let name = target(field(alias, "alias", &construct)?, "REPLACE")?;
        if replacements
            .insert(name, field(alias, "this", &construct)?)
            .is_some()
        {
            return Err(outside_conditions(
                construct,
                "REPLACE names a column twice".to_owned(),
            ));
        }
    }
    let mut renames: BTreeMap<String, String> = BTreeMap::new();
    for pair in list(star, "rename") {
        let Some([old, new]) = pair.as_array().map(Vec::as_slice) else {
            return Err(missing(construct, "RENAME needs two names".to_owned()));
        };
        let name = target(old, "RENAME")?;
        let alias = identifier_name(new)
            .ok_or_else(|| missing(construct.clone(), "RENAME needs an alias".to_owned()))?;
        if renames.insert(name, alias).is_some() {
            return Err(outside_conditions(
                construct,
                "RENAME names a column twice".to_owned(),
            ));
        }
    }
    let mut expanded: Vec<Projected> = Vec::new();
    for relation in &relations {
        let mut columns: Vec<_> = relation
            .columns
            .iter()
            .filter(|column| !merged(relation, &column.name) && selected(&column.name))
            .collect();
        if let Some(key) = first_key {
            columns.sort_by_key(|column| column.name != *key);
        }
        for column in columns {
            let name = renames
                .remove(&column.name)
                .unwrap_or_else(|| column.name.clone());
            if let Some(value) = replacements.get(&column.name) {
                expanded.push((Some(name), convert_held(value, site)?));
                continue;
            }
            let sql = read_column(&relation.alias, column, log)?;
            site.context.typed.read((column.untainted, column.sourced));
            let emitted = Emitted {
                held: column.holding,
                untainted: column.untainted,
                sourced: column.sourced,
                leaf_kind: column.leaf_kind,
                utc_offset: column.utc_offset,
                declared: column.declared_offsets.clone(),
                not_null: column.not_null,
                unordered: column.unordered,
                suffixed: column.suffixed,
                varchar_name: column.varchar_name.clone(),
                ..Emitted::new(sql, column.data_type)
            };
            let emitted =
                match emitted.unordered && (!site.placement.order_free || site.scope.grouped) {
                    true => order_checked(emitted, site.context)?,
                    false => emitted,
                };
            expanded.push((Some(name), emitted));
        }
    }
    Ok(expanded)
}

/// A bare star over USING joins converts only where the keys already lead the first source's columns.
fn require_leading_keys(
    relations: &[&ScopeRelation],
    construct: &Construct,
) -> Result<(), Refusal> {
    let keys: Vec<&String> = relations
        .iter()
        .flat_map(|relation| &relation.merged)
        .collect();
    let leading = relations.first().is_some_and(|first| {
        first.columns.len() >= keys.len()
            && first
                .columns
                .iter()
                .zip(&keys)
                .all(|(column, key)| &&column.name == key)
    });
    match keys.is_empty() || leading {
        true => Ok(()),
        false => Err(outside_conditions(
            construct.clone(),
            "a bare star over a USING join whose keys do not lead the first source".to_owned(),
        )),
    }
}

/// Whether a relation carries a generator's or a CONNECT BY walk's hidden columns.
fn reads_hidden(relation: &ScopeRelation) -> bool {
    relation.columns.iter().any(hidden_column)
}

fn hidden_column(column: &ColumnSpec) -> bool {
    column.name == GENERATOR_SEQUENCE_COLUMN || column.name.starts_with(HIERARCHY_COLUMN_PREFIX)
}

/// Refuses repeated result names, exact repeats only for `refused_because`, which says why.
pub(crate) fn require_distinct_names(
    columns: &[ColumnSpec],
    refused_because: Option<&str>,
) -> Result<(), Refusal> {
    repeated_name(columns, refused_because).map_or(Ok(()), |(_, refusal)| Err(refusal))
}

/// Refuses repeated result names as `require_distinct_names` does, placed at the repeating item.
fn require_distinct_items(
    columns: &[ColumnSpec],
    items: &[&Value],
    refused_because: Option<&str>,
    context: &Context<'_>,
) -> Result<(), Refusal> {
    match repeated_name(columns, refused_because) {
        Some((index, refusal)) => Err(Refusal {
            location: context.locator.locate_written(items[index]),
            ..refusal
        }),
        None => Ok(()),
    }
}

/// Bare sort keys unrelated to the projection cannot select between repeated labels.
fn order_reads_output(select: &Payload, columns: &[ColumnSpec]) -> bool {
    let Some(order) = select.get("order_by").and_then(Value::as_object) else {
        return false;
    };
    let keys = list(order, "expressions");
    for key in keys {
        let Some(name) = key.pointer("/this/column/name").and_then(identifier_name) else {
            return true;
        };
        if columns
            .iter()
            .any(|output| output.name.eq_ignore_ascii_case(&name))
        {
            return true;
        }
    }
    keys.is_empty()
}

/// The first column whose name `require_distinct_names` refuses, by index, with the refusal.
pub(crate) fn repeated_name(
    columns: &[ColumnSpec],
    refused_because: Option<&str>,
) -> Option<(usize, Refusal)> {
    for (index, column) in columns.iter().enumerate() {
        let Some(earlier) = columns[..index]
            .iter()
            .find(|earlier| earlier.name.eq_ignore_ascii_case(&column.name))
        else {
            continue;
        };
        let reason = match (earlier.name == column.name, refused_because) {
            (true, None) => continue,
            (true, Some(reason)) => {
                format!(
                    "{REPEATED_RESULT_NAME} {reason}; Snowflake keeps both names, so alias one of them"
                )
            }
            (false, _) => format!(
                "{REPEATED_RESULT_NAME} in another case, which DuckDB treats as the same name"
            ),
        };
        let refusal = unresolved(format!("the result column name `{}` {reason}", column.name));
        return Some((index, refusal));
    }
    None
}

/// Whether the source writes the typed literal `item` as `keyword 'value'` with one space, everywhere.
fn spelled_once(item: &Value, locator: &Locator<'_>, value: &str) -> bool {
    !value.contains(['\'', '\\'])
        && locator
            .written_literal(item)
            .is_some_and(|found| found.iter().all(|(_, gap)| *gap == Some(" ")))
}
